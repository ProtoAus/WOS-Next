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

enum { STEPS = 17 * 4, HIT = STEPS, WHOOSH = HIT + 3, SCRAPE, AIR = SCRAPE + 3, CLIPS };
typedef struct Sound Sound;
typedef struct { const float *samples; size_t frames; } Clip;
Sound *sound_open(const Clip *, size_t);
void sound_submit(Sound *, uint8_t, uint8_t, uint16_t, uint64_t);
void sound_close(Sound *);

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "sound:%d: %s (%s)\n", __LINE__, #x, SDL_GetError()); exit(1); } } while (0)

// The niced mixer can start late on a busy machine. Advance on actual disk
// driver frames, not just elapsed wall time on the submitting thread.
static uint64_t wait_audio(const char *path, SDL_AudioSpec spec, unsigned ms) {
    SDL_PathInfo info;
    CHECK(SDL_GetPathInfo(path, &info));
    uint64_t target = info.size + SDL_AUDIO_FRAMESIZE(spec) * (uint64_t)spec.freq * ms / 1000;
    uint64_t deadline = SDL_GetTicks() + 5000;
    do {
        SDL_Delay(4);
        CHECK(SDL_GetTicks() < deadline && SDL_GetPathInfo(path, &info));
    } while (info.size < target);
    return info.size / SDL_AUDIO_FRAMESIZE(spec);
}

static bool read_frame(FILE *file, SDL_AudioSpec spec, float sample[2]) {
    if (spec.format == SDL_AUDIO_F32) return fread(sample, 2 * sizeof(float), 1, file) == 1;
    int16_t raw[2];
    if (fread(raw, sizeof(raw), 1, file) != 1) return false;
    for (int j = 0; j < 2; ++j) sample[j] = raw[j] / 32768.f;
    return true;
}

static void capture(const char *path, uint8_t speed, uint16_t mask, const Clip *bank) {
    Sound *s = sound_open(bank, bank ? CLIPS : 0);
    CHECK(s && !strcmp(SDL_GetCurrentAudioDriver(), "disk"));
    SDL_AudioSpec spec;
    CHECK(SDL_GetAudioDeviceFormat(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, NULL));
    CHECK(spec.channels == 2 && (spec.format == SDL_AUDIO_F32 || spec.format == SDL_AUDIO_S16));
    wait_audio(path, spec, 80);
    // Missing wood families must fall back to concrete, then to synthesis.
    // An explicitly silent surface should not mute unrelated cues.
    uint64_t surfaces = (mask & (1 | 2 | 4 | 256 | 512 | 4096)) ? 0x050505050505ull : UINT64_MAX;
    sound_submit(s, 255, speed, mask, surfaces);
    bool crash = mask == 64 || mask == 128;
    if (crash) {
        wait_audio(path, spec, 550); // let all three pulses and the clinks finish
        sound_submit(s, 255, speed, mask, surfaces);
    }
    wait_audio(path, spec, 140);
    if (mask == 4096) {
        sound_submit(s, 255, 0, 0, 0); // ramp level must fall even without a mute
        wait_audio(path, spec, 280);
    }
    // Muting must suppress both a fresh cue and a previous envelope/wind.
    sound_submit(s, 0, 255, 0x1fff, 0x010105);
    wait_audio(path, spec, 60);
    sound_submit(s, 255, 0, 0, 0); // don't resume the cancelled third pulse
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
        if (!read_frame(file, spec, sample)) break;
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

// Give each mounted slot a unique constant amplitude. Measure an entire
// one-shot's area, so submits split across callbacks still give the same sum.
static void surface_cues(const char *path) {
    static float markers[CLIPS][960];
    Clip bank[CLIPS];
    for (int i = 0; i < CLIPS; ++i) {
        for (int j = 0; j < 960; ++j) markers[i][j] = (i + 1) * .01f;
        bank[i] = (Clip){markers[i], 960};
    }
    // Switch from a long negative loop to a one-sample positive one. Reusing
    // the old cursor here would immediately read outside the new buffer.
    static float metal[48000];
    static const float wood[] = {.75f};
    for (size_t i = 0; i < SDL_arraysize(metal); ++i) metal[i] = -.5f;
    bank[SCRAPE + 1] = (Clip){metal, SDL_arraysize(metal)};
    bank[SCRAPE + 2] = (Clip){wood, 1};
    Sound *s = sound_open(bank, CLIPS);
    CHECK(s && !strcmp(SDL_GetCurrentAudioDriver(), "disk"));
    SDL_AudioSpec spec;
    CHECK(SDL_GetAudioDeviceFormat(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, NULL));
    CHECK(spec.channels == 2 && (spec.format == SDL_AUDIO_F32 || spec.format == SDL_AUDIO_S16));
    wait_audio(path, spec, 80);
    struct { uint64_t end; float level; } shots[STEPS + 3];
    for (int i = 0; i < STEPS; ++i) {
        sound_submit(s, 255, 0, 256, (i / 4) << 16);
        sound_submit(s, 255, 0, 0, UINT64_MAX); // no new contact
        shots[i].end = wait_audio(path, spec, 70);
        shots[i].level = .8f * markers[i][0];
    }
    sound_submit(s, 255, 0, 1 | 2 | 4 | 512, 0x0602000105ull);
    sound_submit(s, 255, 0, 4096, 255ull << 40); // a silent ride must not replace BOARD
    shots[STEPS].end = wait_audio(path, spec, 100);
    shots[STEPS].level = .38f * markers[20][0] + .95f * markers[4][0] +
                         .2f * markers[HIT + 2][0] + .52f * markers[HIT + 1][0];
    // Invalid bytes (even the internal silent code) mean concrete, not silence.
    sound_submit(s, 128, 0, 256 | 512 | 4, 0xfe1f110000ull);
    shots[STEPS + 1].end = wait_audio(path, spec, 100);
    shots[STEPS + 1].level = (.8f * markers[0][0] + .72f * markers[HIT][0]) * 128 / 255;
    sound_submit(s, 255, 0, 1 | 2 | 4 | 256 | 512 | 4096, UINT64_MAX);
    shots[STEPS + 2].end = wait_audio(path, spec, 100);
    shots[STEPS + 2].level = 0;

    const unsigned surfaces[] = {16, 5, 255, 31};
    const float levels[] = {-.5f, .75f, 0, markers[SCRAPE][0]};
    uint64_t ends[SDL_arraysize(surfaces)];
    for (size_t i = 0; i < SDL_arraysize(surfaces); ++i) {
        sound_submit(s, 255, 0, 4096, (uint64_t)surfaces[i] << 40);
        ends[i] = wait_audio(path, spec, 150);
    }
    sound_close(s);
    FILE *file = fopen(path, "rb");
    CHECK(file);
    uint64_t frame = 0;
    float sample[2];
    for (size_t i = 0; i < SDL_arraysize(shots); ++i) {
        double sum = 0;
        for (; frame < shots[i].end; ++frame) {
            CHECK(read_frame(file, spec, sample) && sample[0] == sample[1]);
            sum += sample[0];
        }
        CHECK(fabs(sum * 50 / spec.freq - shots[i].level) < .0005);
    }
    for (size_t i = 0; i < SDL_arraysize(ends); ++i) {
        for (; frame < ends[i]; ++frame) {
            CHECK(read_frame(file, spec, sample));
            if (ends[i] - frame <= (unsigned)spec.freq / 100)
                CHECK(fabsf(sample[0] - levels[i] * .09f) < .001f);
        }
    }
    CHECK(!fclose(file) && !unlink(path));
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
    surface_cues(path);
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
    bank[HIT] = bank[WHOOSH] = bank[SCRAPE] = bank[AIR] = bank[3];
    capture(path, 0, 4, bank);
    for (int bit = 9; bit < 13; ++bit) capture(path, 0, 1u << bit, bank);
    capture(path, 255, 0, bank);
    CHECK(!rmdir(temp));
    SDL_Quit();
    puts("PASS SDL disk: 68 steps, merged contacts, surface loops + silence, synth + PCM cues, crashes and arcs, panned strafe, ramp and wind loops, mute and reopen");
    return 0;
}
