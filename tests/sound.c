// SPDX-License-Identifier: GPL-2.0-or-later
// Standalone acceptance probe. No speakers, microphone, game or content.
// cc -O2 -Wall -Wextra -Werror tests/sound.c audio.c -lSDL3 -lm -o target/sound-test
#include <SDL3/SDL.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { CLIPS = 8 };
typedef struct Sound Sound;
typedef struct { const float *samples; size_t frames; } Clip;
Sound *sound_open(const Clip *, size_t);
void sound_submit(Sound *, uint8_t, uint8_t, uint16_t);
void sound_close(Sound *);

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "sound:%d: %s (%s)\n", __LINE__, #x, SDL_GetError()); exit(1); } } while (0)

// The niced mixer can start late on a busy machine. Advance on actual disk
// driver frames, not just elapsed wall time on the submitting thread.
static void wait_audio(const char *path, SDL_AudioSpec spec, unsigned ms) {
    SDL_PathInfo info;
    CHECK(SDL_GetPathInfo(path, &info));
    uint64_t target = info.size + SDL_AUDIO_FRAMESIZE(spec) * (uint64_t)spec.freq * ms / 1000;
    uint64_t deadline = SDL_GetTicks() + 5000;
    do {
        SDL_Delay(4);
        CHECK(SDL_GetTicks() < deadline && SDL_GetPathInfo(path, &info));
    } while (info.size < target);
}

static void capture(const char *path, uint8_t speed, uint16_t mask, const Clip *bank) {
    Sound *s = sound_open(bank, bank ? CLIPS : 0);
    CHECK(s && !strcmp(SDL_GetCurrentAudioDriver(), "disk"));
    SDL_AudioSpec spec;
    CHECK(SDL_GetAudioDeviceFormat(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, NULL));
    CHECK(spec.channels == 2 && (spec.format == SDL_AUDIO_F32 || spec.format == SDL_AUDIO_S16));
    wait_audio(path, spec, 80);
    sound_submit(s, 255, speed, mask);
    bool crash = mask == 64 || mask == 128;
    if (crash) {
        wait_audio(path, spec, 550); // let all three pulses and the clinks finish
        sound_submit(s, 255, speed, mask);
    }
    wait_audio(path, spec, 140);
    if (mask == 4096) {
        sound_submit(s, 255, 0, 0); // ramp level must fall even without a mute
        wait_audio(path, spec, 280);
    }
    // Muting must suppress both a fresh cue and a previous envelope/wind.
    sound_submit(s, 0, 255, 0x1fff);
    wait_audio(path, spec, 60);
    sound_submit(s, 255, 0, 0); // don't resume the cancelled third pulse
    wait_audio(path, spec, 160);
    sound_close(s);
    CHECK(!(SDL_WasInit(SDL_INIT_AUDIO) & SDL_INIT_AUDIO));
    FILE *file = fopen(path, "rb");
    CHECK(file);
    size_t frames = 0, first = SIZE_MAX, last = 0, nonzero = 0, stereo = 0;
    size_t second = SIZE_MAX, positive = 0;
    float balance = 0;
    float attack[256], variation = 0, peak = 0, prev = 0, snap[3] = {0};
    for (;;) {
        float sample[2];
        if (spec.format == SDL_AUDIO_F32) {
            if (fread(sample, sizeof(sample), 1, file) != 1) break;
        } else {
            int16_t raw[2];
            if (fread(raw, sizeof(raw), 1, file) != 1) break;
            for (int j = 0; j < 2; ++j) sample[j] = raw[j] / 32768.f;
        }
        for (int j = 0; j < 2; ++j) CHECK(isfinite(sample[j]) && fabsf(sample[j]) < .951f);
        if (fabsf(sample[0]) + fabsf(sample[1]) > .0002f) {
            if (first == SIZE_MAX) first = frames;
            last = frames;
            nonzero++;
            positive += sample[0] > 0;
            peak = fmaxf(peak, fabsf(sample[0]));
            balance += fabsf(sample[0]) - fabsf(sample[1]);
        }
        if (crash && first != SIZE_MAX) {
            size_t age = frames - first, ms = age * 1000 / spec.freq;
            float x = sample[0];
            if (age < SDL_arraysize(attack)) attack[age] = x;
            // Measure sharp edges, not the bass still ringing at 50 ms.
            const size_t arc[] = {50, 145, 245};
            for (int i = 0; i < 3; ++i)
                if (ms >= arc[i] && ms < arc[i] + 5)
                    snap[i] = fmaxf(snap[i], fabsf(x - prev));
            prev = x;
            if (ms >= 400 && ms < 440) CHECK(fabsf(x) < .0001f);
            if (ms >= 440 && second == SIZE_MAX && fabsf(x) > .0001f) second = frames;
            if (second != SIZE_MAX && frames - second < SDL_arraysize(attack))
                variation += fabsf(x - attack[frames - second]);
        }
        stereo += fabsf(sample[0] - sample[1]) > .0002f;
        frames++;
    }
    CHECK(feof(file) && !ferror(file));
    CHECK(!fclose(file) && !unlink(path));
    CHECK(frames > 2048 && frames < 480000);
    if (speed || mask) {
        if (first <= 128 || last + 128 >= frames || nonzero <= 128)
            fprintf(stderr, "mask=%u speed=%u PCM=%d first=%zu last=%zu frames=%zu nonzero=%zu\n",
                    mask, speed, bank != NULL, first, last, frames, nonzero);
        CHECK(first > 128 && last + 128 < frames && nonzero > 128);
        CHECK(speed || mask == 1024 || mask == 2048 ? stereo > 128 : stereo == 0);
        if (mask == 1024) CHECK(balance > 1);
        if (mask == 2048) CHECK(balance < -1);
        if (bank) {
            // Synthetic PCM is positive, unlike a substituted noise envelope.
            CHECK(positive > nonzero * 9 / 10);
            if (mask == 1) CHECK(peak < .25f); // soft takeoff
            if (mask == 2) CHECK(peak > .42f); // firm landing
            size_t ms = (last - first) * 1000 / spec.freq;
            if (speed || mask == 4096) CHECK(ms > 80 && ms < 340);
            else CHECK(ms >= 18 && ms <= 22); // exactly one 20 ms clip
        }
    } else CHECK(!nonzero);
    if (crash) {
        CHECK(peak > .2f && peak < .8f && variation > 1);
        for (int i = 0; i < 3; ++i) CHECK(mask == 128 ? snap[i] > .06f : snap[i] < .04f);
        CHECK(second != SIZE_MAX && (last - second) * 1000 / spec.freq < 215);
    }
}

int main(void) {
    const char *dir = getenv("TMPDIR");
    char temp[1024], path[sizeof temp + 8];
    int len = snprintf(temp, sizeof temp, "%s/wos-sound-test.XXXXXX", dir ? dir : "/tmp");
    CHECK(len > 0 && (size_t)len < sizeof temp && mkdtemp(temp));
    snprintf(path, sizeof path, "%s/out.raw", temp);
    CHECK(SDL_SetHintWithPriority(SDL_HINT_AUDIO_DRIVER, "disk", SDL_HINT_OVERRIDE));
    CHECK(SDL_SetHintWithPriority(SDL_HINT_AUDIO_DISK_OUTPUT_FILE, path, SDL_HINT_OVERRIDE));
    CHECK(SDL_SetHintWithPriority(SDL_HINT_AUDIO_DISK_TIMESCALE, "1", SDL_HINT_OVERRIDE));
    sound_close(NULL);
    capture(path, 0, 0, NULL);
    for (int bit = 0; bit < 13; ++bit) capture(path, 0, 1u << bit, NULL);
    capture(path, 255, 0, NULL);
    capture(path, 255, 255, NULL);
    float samples[960];
    for (size_t i = 0; i < SDL_arraysize(samples); ++i) samples[i] = i % 64 < 32 ? .25f : .5f;
    Clip bank[CLIPS] = {0};
    CHECK(!sound_open(bank, CLIPS - 1));
    bank[0].frames = 1;
    CHECK(!sound_open(bank, CLIPS)); // no sample storage for this slot
    bank[0].frames = 0;
    // Takeoff, landing and step must all find the only mounted footstep.
    bank[3] = (Clip){samples, SDL_arraysize(samples)};
    capture(path, 0, 1, bank);
    capture(path, 0, 2, bank);
    capture(path, 0, 256, bank);
    for (size_t i = 4; i < SDL_arraysize(bank); ++i)
        bank[i] = bank[3];
    capture(path, 0, 4, bank);
    for (int bit = 9; bit < 13; ++bit) capture(path, 0, 1u << bit, bank);
    capture(path, 255, 0, bank);
    CHECK(!rmdir(temp));
    SDL_Quit();
    puts("PASS SDL disk: synth + PCM cues, crashes and arcs, panned strafe, ramp and wind loops, mute and reopen");
    return 0;
}
