// SPDX-License-Identifier: GPL-2.0-or-later
// cc -O2 -ffp-contract=off tests/walk_clip.c -o target/clip && target/clip
// Also usable as a freestanding cross-compile probe (no platform sysroot).
#include <stdint.h>
#if __STDC_HOSTED__
#include <string.h>
#else
#define memcpy __builtin_memcpy
#define memcmp __builtin_memcmp
#endif

typedef float vec3_t[3];
struct bihbox_s { vec3_t min, max; };
struct bihtrace_s { vec3_t startpos, totalmove, expand; };
#include "../motion/collision/walk_clip.h"

static uint32_t seed = 179;
static float sample(void)
{
    seed = seed * 1664525u + 1013904223u;
    return ((int)(seed >> 9) - 4194304) / 1024.0f;
}

int main(void)
{
    struct bihtrace_s tr = {{-0.f, 0.f, 1.f}, {-0.f, -0.f, 2.f}, {0.f, -0.f, 3.f}};
    struct bihbox_s move = {{0.f, -0.f, __builtin_nanf("")}, {0.f, -0.f, 8.f}};
    float nearfrac = 1.f, farfrac = -1.f;
    for (int i = 0; i < 100000; ++i) {
        struct bihbox_s expected, actual;
        BIH_WalkClipScalar(&tr, &move, nearfrac, farfrac, &expected);
        BIH_WalkClip(&tr, &move, nearfrac, farfrac, &actual);
        if (memcmp(&expected, &actual, sizeof actual)) return 1;
        BIH_WalkClip(&tr, &move, nearfrac, farfrac, &move);
        if (memcmp(&expected, &move, sizeof move)) return 2;
        for (int j = 0; j < 3; ++j) {
            tr.startpos[j] = sample();
            tr.totalmove[j] = sample();
            tr.expand[j] = sample() / 64.f;
            move.min[j] = sample();
            move.max[j] = sample();
        }
        nearfrac = sample() / 4096.f;
        farfrac = sample() / 4096.f;
    }
    return 0;
}
