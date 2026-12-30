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

typedef struct Sound Sound;
Sound *sound_open(void);
void sound_submit(Sound *, uint8_t, uint8_t, uint8_t);
void sound_close(Sound *);

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "sound:%d: %s (%s)\n", __LINE__, #x, SDL_GetError()); exit(1); } } while (0)

static void capture(const char *path, uint8_t speed, uint8_t mask) {
    Sound *s = sound_open();
    CHECK(s && !strcmp(SDL_GetCurrentAudioDriver(), "disk"));
    SDL_AudioSpec spec;
    CHECK(SDL_GetAudioDeviceFormat(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, NULL));
    CHECK(spec.channels == 2 && (spec.format == SDL_AUDIO_F32 || spec.format == SDL_AUDIO_S16));
    SDL_Delay(80);
    sound_submit(s, 255, speed, mask);
    SDL_Delay(140);
    // Muting must suppress both a fresh cue and a previous envelope/wind.
    sound_submit(s, 0, 255, 63);
    SDL_Delay(160);
    sound_close(s);
    CHECK(!(SDL_WasInit(SDL_INIT_AUDIO) & SDL_INIT_AUDIO));
    FILE *file = fopen(path, "rb");
    CHECK(file);
    size_t frames = 0, first = SIZE_MAX, last = 0, nonzero = 0, stereo = 0;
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
        }
        stereo += fabsf(sample[0] - sample[1]) > .0002f;
        frames++;
    }
    CHECK(feof(file) && !ferror(file));
    CHECK(!fclose(file) && !unlink(path));
    CHECK(frames > 2048 && frames < 480000);
    if (speed || mask) {
        CHECK(first > 128 && last + 128 < frames && nonzero > 128);
        CHECK(speed ? stereo > 128 : stereo == 0);
    } else CHECK(!nonzero);
}

int main(void) {
    char temp[] = "/tmp/wos-sound-test.XXXXXX", path[128];
    CHECK(mkdtemp(temp));
    snprintf(path, sizeof path, "%s/out.raw", temp);
    CHECK(SDL_SetHintWithPriority(SDL_HINT_AUDIO_DRIVER, "disk", SDL_HINT_OVERRIDE));
    CHECK(SDL_SetHintWithPriority(SDL_HINT_AUDIO_DISK_OUTPUT_FILE, path, SDL_HINT_OVERRIDE));
    CHECK(SDL_SetHintWithPriority(SDL_HINT_AUDIO_DISK_TIMESCALE, "1", SDL_HINT_OVERRIDE));
    sound_close(NULL);
    capture(path, 0, 0);
    for (int bit = 0; bit < 6; ++bit) capture(path, 0, 1u << bit);
    capture(path, 255, 0);
    capture(path, 255, 63);
    CHECK(!rmdir(temp));
    SDL_Quit();
    puts("PASS SDL disk: silence, 6 cues, stereo wind, combined peak, mute and reopen");
    return 0;
}
