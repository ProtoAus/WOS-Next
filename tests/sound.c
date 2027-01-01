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

enum { STEPS = 17 * 4, HIT = STEPS, SCRAPE = HIT + 3, STRAFE = SCRAPE + 3, AIR, CLIPS };
enum { RIDING = 512, OUTSIDE = 1024 };
typedef struct Sound Sound;
typedef struct { const float *samples; size_t frames; } Clip;
Sound *sound_open(const Clip *, size_t);
void sound_submit(Sound *, uint8_t, uint16_t, uint16_t, uint64_t, uint8_t);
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

static void capture(const char *path, uint16_t speed, uint16_t mask, uint8_t surf, const Clip *bank) {
    Sound *s = sound_open(bank, bank ? CLIPS : 0);
    CHECK(s && !strcmp(SDL_GetCurrentAudioDriver(), "disk"));
    SDL_AudioSpec spec;
    CHECK(SDL_GetAudioDeviceFormat(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, NULL));
    CHECK(spec.channels == 2 && (spec.format == SDL_AUDIO_F32 || spec.format == SDL_AUDIO_S16));
    wait_audio(path, spec, 80);
    // Missing wood families must fall back to concrete, then to synthesis.
    // An explicitly silent surface should not mute unrelated cues.
    uint64_t surfaces = (mask & (1 | 2 | 4 | 256 | RIDING)) ? 0x0505050505ull : UINT64_MAX;
    sound_submit(s, 255, speed, mask, surfaces, surf);
    bool crash = mask == 64 || mask == 128;
    if (crash) {
        wait_audio(path, spec, 550); // let all three pulses and the clinks finish
        sound_submit(s, 255, speed, mask, surfaces, surf);
    }
    wait_audio(path, spec, 140);
    if (mask == RIDING) {
        sound_submit(s, 255, 0, 0, 0, 0); // ramp level must fall even without a mute
        wait_audio(path, spec, 280);
    }
    // Muting must suppress both a fresh cue and a previous envelope/wind.
    sound_submit(s, 0, 4000, 0x7ff, 0x010105, 255);
    wait_audio(path, spec, 60);
    sound_submit(s, 255, 0, 0, 0, 0); // don't resume the cancelled third pulse
    wait_audio(path, spec, 160);
    sound_close(s);
    CHECK(!(SDL_WasInit(SDL_INIT_AUDIO) & SDL_INIT_AUDIO));
    FILE *file = fopen(path, "rb");
    CHECK(file);
    size_t frames = 0, first = SIZE_MAX, last = 0, nonzero = 0, stereo = 0;
    size_t second = SIZE_MAX, positive = 0;
    float balance = 0;
    size_t rises = 0, start = 0, end = 0;
    float prior = 0;
    float threshold = speed == 4000 ? .055f : speed == 1501 ? .009f : .125f;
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
        // Mounted loop probe: a rising edge every 64 source frames. Measure
        // many cycles after the attack, independent of callback timing.
        if (bank && speed >= 800 && first != SIZE_MAX && frames - first > (size_t)spec.freq / 20) {
            if (sample[0] > threshold && prior <= threshold) {
                if (!rises++) start = frames;
                end = frames;
            }
        }
        prior = sample[0];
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
    if (speed > 1500 || mask || surf) {
        if (first <= 128 || last + 128 >= frames || nonzero <= 128)
            fprintf(stderr, "mask=%u speed=%u PCM=%d first=%zu last=%zu frames=%zu nonzero=%zu\n",
                    mask, speed, bank != NULL, first, last, frames, nonzero);
        CHECK(first > 128 && last + 128 < frames && nonzero > 128);
        if (mask == RIDING) CHECK(stereo > 128 && balance > 1);
        else CHECK(stereo == 0); // no key-side pan on either wind layer
        if (bank) {
            // Synthetic PCM is positive, unlike a substituted noise envelope.
            CHECK(positive > nonzero * 9 / 10);
            if (mask == 1) CHECK(peak < .25f); // soft takeoff
            if (mask == 2) CHECK(peak > .42f); // firm landing
            size_t ms = (last - first) * 1000 / spec.freq;
            if (mask == RIDING) CHECK(ms > 350 && ms < 490);
            else if (speed || surf) CHECK(ms > 80 && ms < 240);
            else CHECK(ms >= 18 && ms <= 22); // exactly one 20 ms clip
        }
    } else CHECK(!nonzero);
    if (bank && speed >= 800) {
        CHECK(rises > 10);
        float rate = (float)(rises - 1) * 64 * spec.freq / (48000.f * (end - start));
        CHECK(fabsf(rate - (speed == 4000 ? 1.05f : 1.f)) < .002f);
    }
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
    // A surface change must not replace the default slide with these.
    static const float fallback[] = {-.5f};
    bank[SCRAPE + 1] = bank[SCRAPE + 2] = (Clip){fallback, 1};
    Sound *s = sound_open(bank, CLIPS);
    CHECK(s && !strcmp(SDL_GetCurrentAudioDriver(), "disk"));
    SDL_AudioSpec spec;
    CHECK(SDL_GetAudioDeviceFormat(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, NULL));
    CHECK(spec.channels == 2 && (spec.format == SDL_AUDIO_F32 || spec.format == SDL_AUDIO_S16));
    wait_audio(path, spec, 80);
    struct { uint64_t end; float level; } shots[STEPS + 3];
    for (int i = 0; i < STEPS; ++i) {
        sound_submit(s, 255, 0, 256, (i / 4) << 16, 0);
        sound_submit(s, 255, 0, 0, UINT64_MAX, 0); // no new contact
        shots[i].end = wait_audio(path, spec, 70);
        shots[i].level = .8f * markers[i][0];
    }
    sound_submit(s, 255, 0, 1 | 2 | 4, 0x02000105ull, 0);
    sound_submit(s, 255, 600, RIDING, 255ull << 32, 127); // silent slide, audible hit
    shots[STEPS].end = wait_audio(path, spec, 100);
    shots[STEPS].level = .38f * markers[20][0] + .95f * markers[4][0] +
                         .52f * markers[HIT + 1][0];
    // Invalid bytes (even the internal silent code) mean concrete, not silence.
    sound_submit(s, 128, 0, 256 | 4, 0x1f110000ull, 0);
    shots[STEPS + 1].end = wait_audio(path, spec, 100);
    shots[STEPS + 1].level = (.8f * markers[0][0] + .52f * markers[HIT][0]) * 128 / 255;
    sound_submit(s, 255, 600, 1 | 2 | 4 | 256 | RIDING, UINT64_MAX, 127);
    shots[STEPS + 2].end = wait_audio(path, spec, 100);
    shots[STEPS + 2].level = 0;

    const float ramp = markers[SCRAPE][0] * .7f * 1.45f;
    const float air = markers[AIR][0] * .155f, wind = markers[STRAFE][0] * .35f;
    const struct {
        unsigned speed, cues, surface, surf, ms;
        float centre, slide, pan;
    } runs[] = {
        {600, RIDING, 16, 0, 240, 0, ramp * .10f, -.35f},
        {600, RIDING, 5, 254, 240, 0, ramp * .10f, .35f},
        {600, RIDING, 255, 127, 400, 0, 0, 0},
        {4000, RIDING, 31, 127, 360, air, ramp * .32f, 0},
        {4000, RIDING | OUTSIDE, 0, 127, 240, 1.35f * air, 1.35f * ramp * .32f, 0},
        {4000, 0, 0, 255, 600, air + wind, 0, 0},
        {1500, 0, 0, 0, 600, 0, 0, 0},
    };
    uint64_t ends[SDL_arraysize(runs)];
    for (size_t i = 0; i < SDL_arraysize(runs); ++i) {
        sound_submit(s, 255, runs[i].speed, runs[i].cues, (uint64_t)runs[i].surface << 32, runs[i].surf);
        ends[i] = wait_audio(path, spec, runs[i].ms);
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
    float prev[2] = {0};
    for (size_t i = 0; i < SDL_arraysize(ends); ++i) {
        for (; frame < ends[i]; ++frame) {
            CHECK(read_frame(file, spec, sample));
            for (int ear = 0; ear < 2; ++ear) {
                CHECK(fabsf(sample[ear] - prev[ear]) < .001f); // no hard switch or restart
                prev[ear] = sample[ear];
                float pan = ear ? runs[i].pan : -runs[i].pan;
                float want = runs[i].centre + runs[i].slide * (1 + pan);
                if (ends[i] - frame <= (unsigned)spec.freq / 100)
                    CHECK(fabsf(sample[ear] - want) < .002f);
            }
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
    capture(path, 1500, 0, 0, NULL);
    for (int bit = 0; bit < 9; ++bit) capture(path, 0, 1u << bit, 0, NULL);
    capture(path, 600, RIDING, 0, NULL);
    capture(path, 800, 0, 255, NULL);
    capture(path, 4000, 0, 0, NULL);
    capture(path, 4000, 255, 255, NULL);
    float samples[960];
    for (size_t i = 0; i < SDL_arraysize(samples); ++i) samples[i] = i % 64 < 32 ? .25f : .5f;
    Clip bank[CLIPS] = {0};
    CHECK(!sound_open(bank, CLIPS - 1));
    bank[0].frames = 1;
    CHECK(!sound_open(bank, CLIPS)); // no sample storage for this slot
    bank[0].frames = 0;
    // Takeoff, landing and step must all find the only mounted footstep.
    bank[3] = (Clip){samples, SDL_arraysize(samples)};
    capture(path, 0, 1, 0, bank);
    capture(path, 0, 2, 0, bank);
    capture(path, 0, 256, 0, bank);
    bank[HIT] = bank[STRAFE] = bank[SCRAPE] = bank[AIR] = bank[3];
    capture(path, 0, 4, 0, bank);
    capture(path, 600, RIDING, 0, bank);
    capture(path, 800, 0, 255, bank);
    capture(path, 1501, 0, 0, bank);
    capture(path, 4000, 0, 0, bank);
    bank[SCRAPE] = (Clip){0};
    bank[SCRAPE + 2] = (Clip){samples, 1};
    capture(path, 600, RIDING, 0, bank); // one-frame fallback at fractional pitch
    CHECK(!rmdir(temp));
    SDL_Quit();
    puts("PASS SDL disk: 68 steps, merged contacts, surface loops + silence, synth + PCM cues, crashes and arcs, centered strafe, bank pan, layered ramp and speed loops, mute and reopen");
    return 0;
}
