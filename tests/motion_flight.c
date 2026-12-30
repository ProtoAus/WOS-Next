// SPDX-License-Identifier: GPL-2.0-or-later
// cc -O2 -std=c11 -ffp-contract=off tests/motion_flight.c motion/libmotion.a -llzma -lzip -lm -o target/motion_flight
// target/motion_flight /absolute/path/to/surf_anubis.bsp
#include "../bridge.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#ifdef NDEBUG
#error Flight checks require assertions
#endif

static Player fresh(void) {
    Player p = {0};
    motion_restart(&p);
    p.pitch = p.yaw = 0;
    return p;
}

// Integrate a continuous step response independently in double precision.
// Flight reaches 90% of the requested velocity in a quarter second. A
// velocity-only test misses the error from moving a full tick at final speed.
static void flight(Cmd c, int x, int y, int z) {
    const Player start = fresh();
    Player p = start;
    c.noclip = 1;
    c.forward = 450 * x;
    c.side = -450 * y;
    c.up = 450 * z;
    const int axes[] = {x, y, z};
    const double speed = c.maxspeed * c.noclipspeed * (c.walk ? 2 : 1);
    const double scale = speed / sqrt(x*x + y*y + z*z);
    const double rate = log(10.) / .25;
    for (int step = 1; step <= 12; step++) {
        if (step == 7) c.forward = c.side = c.up = 0;
        const double t = step * (double)c.dt;
        const double stop = fmax(0, t - 6. * c.dt);
        const double response = exp(-rate * stop) - exp(-rate * t);
        const double travel = (t - stop) - response / rate;
        assert(!motion_step_observed(&p, &c, NULL));
        assert(!p.grounded && !p.teleports);
        for (int i = 0; i < 3; ++i) {
            double v = axes[i] * scale;
            // Allow subpixel rounding at the spawn's world coordinates.
            assert(fabs(p.vel[i] - v * response) < .01);
            assert(fabs((p.pos[i] - start.pos[i]) - v * travel) < .01);
        }
    }
}

static void resume(Cmd c) {
    Player p = fresh();
    c.noclip = 1;
    c.up = 450;
    for (int i = 0; i < 4; i++) motion_step(&p, &c);
    const Player mid = p;
    MotionSnapshot *slot = motion_save(&p);
    assert(slot);
    // Restore after a complete restart. Include the transition to gravity,
    // then held jump, crouch and changing directions in the same sequence.
    enum { TICKS = 120 };
    Player before[TICKS], after[TICKS];
    int jumped[TICKS];
    for (int pass = 0; pass < 2; pass++) {
        if (pass) {
            motion_restart(&p);
            assert(motion_load(&p, slot) && !memcmp(&mid, &p, sizeof p));
        }
        for (int t = 0; t < TICKS; t++) {
            c.noclip = t < 2;
            c.up = 0;
            c.jump = t >= 3;
            c.duck = t >= 45 && t < 56;
            c.side = (t / 8) % 2 ? 150 : -150;
            Player pre = {0};
            int accepted = motion_step_observed(&p, &c, &pre);
            if (!pass) {
                before[t] = pre;
                after[t] = p;
                jumped[t] = accepted;
            } else {
                assert(accepted == jumped[t]);
                assert(!memcmp(&before[t], &pre, sizeof pre));
                assert(!memcmp(&after[t], &p, sizeof p));
            }
        }
    }
    motion_forget(slot);
    assert(after[5].vel[2] < after[2].vel[2]);
    int jumps = 0;
    for (int i = 0; i < TICKS; i++) jumps += jumped[i] != 0;
    assert(jumps > 0);
}

static void grounded_jump(Cmd c) {
    Player p = fresh();
    for (int i = 0; i < 300 && !p.grounded; i++) motion_step(&p, &c);
    assert(p.grounded);
    c.forward = 450;
    for (int i = 0; i < 4; i++) motion_step(&p, &c);
    assert(p.grounded && hypotf(p.vel[0], p.vel[1]) > 1);
    c.jump = 1;
    float z = p.pos[2];
    assert(motion_step_observed(&p, &c, NULL));
    assert(p.vel[2] > 200 && p.pos[2] > z && !p.grounded);
    assert(!motion_step_observed(&p, &c, NULL));
}

int main(int argc, char **argv) {
    assert(argc == 2 && motion_init(argv[1]));
    for (int v = 0; v < 2; v++) {
        Cmd c;
        motion_defaults(&c);
        c.version = v ? 18 : 24;
        resume(c);
        grounded_jump(c);
        for (int sign = -1; sign <= 1; sign += 2) {
            flight(c, sign, 0, 0);
            flight(c, 0, sign, 0);
            flight(c, 0, 0, sign);
        }
        flight(c, 1, -1, 0);
        c.walk = 1;
        flight(c, 1, -1, 0);
    }
    motion_shutdown();
    puts("PASS flight response, restore across mode change and grounded jump");
}
