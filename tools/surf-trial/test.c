// SPDX-License-Identifier: GPL-2.0-or-later
// Offline only. Pass an absolute path to the pinned surf_garden.bsp.
#include "bridge.h"
#include "motion/collision/box_sweep.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#ifdef NDEBUG
#error Trial checks require assertions
#endif

static const float *plane(const void *sides, int i) {
    const float (*p)[4] = sides;
    return p[i];
}

// A ramp normal (4/5, 0, 3/5) and, optionally, a side we are leaving.
static int cross(int mode, float start_gap, float end_gap, float leave) {
    const float sides[][4] = {{.8f, 0, .6f, 0}, {0, 1, 0, leave}};
    boxway_t way = {.start = {start_gap/.8f, 0, 0}, .end = {end_gap/.8f, 1, 0}};
    boxstop_t hit = {.side = -1, .share = 1, .limit = 1};
    int result = BoxSweep_Brush(&way, sides, 2, plane, &hit, mode);
    if (result == BOX_STOPPED) assert(hit.side == 0 && hit.share >= 0 && hit.share < 1);
    else assert(hit.side == -1 && hit.share == 1 && hit.limit == 1);
    return result;
}

static void intervals(void) {
    assert(cross(BOX_STANDARD, .25f, .01f, 2) == BOX_MISSED);
    assert(cross(BOX_TRIAL, .25f, .01f, 2) == BOX_MISSED);
    assert(cross(BOX_TRIAL_PROP, .25f, .01f, 2) == BOX_STOPPED);
    assert(cross(BOX_TRIAL_PROP, .01f, .01f, 2) == BOX_MISSED);
    assert(cross(BOX_TRIAL_PROP, .01f, .02f, 2) == BOX_MISSED);
    assert(cross(BOX_TRIAL_PROP, .25f, .04f, 2) == BOX_MISSED);
    // End of the valid interval precedes real contact but follows the backed-off stop.
    assert(cross(BOX_STANDARD, .05f, -.05f, .4f) == BOX_STOPPED);
    assert(cross(BOX_TRIAL_PROP, .05f, -.05f, .4f) == BOX_MISSED);
    assert(cross(BOX_TRIAL_PROP, .05f, -.05f, .7f) == BOX_STOPPED);
    assert(cross(BOX_STANDARD, .01f, -.09f, .02f) == BOX_STOPPED);
    assert(cross(BOX_TRIAL, .01f, -.09f, .02f) == BOX_MISSED);
}

static Player turn(Cmd c, float yaw) {
    Player p = {.pos = {-15728,4704,3216}, .yaw = yaw, .eye = 64};
    motion_pose(&p);
    c.side = 450;
    motion_step(&p, &c);
    assert(fabsf(p.vel[1] + 30) < .001f);
    return p;
}

// A stage exit in Garden, arrived at above the floor. No data file other
// than the pinned map is needed. A drop is event state, not inferred from XY.
static Player enter(Cmd c) {
    Player p = {.pos = {-11635.538f,13000.277f,2806.9285f},
                .vel = {874.75f,-350.1f,-58}, .ducked = 1, .eye = 47};
    motion_pose(&p);
    c.duck = 1;
    motion_step(&p, &c);
    assert(p.teleports == 1 && p.pos[0] == -15728 && p.pos[1] == 4704);
    assert(p.vel[0] == 0 && p.vel[1] == 0 && p.vel[2] == -70);
    return p;
}

// Synthetic flat ledge. x=0 is the end of the floor; include the hull's
// trailing edge. Exercise the final P3075 tests through the public Next ABI.
static void ledge(const void *ctx, const float *a, const float *b,
                  const float *mins, const float *maxs, int ladder, MotionHit *hit) {
    (void)ctx; (void)maxs;
    *hit = (MotionHit){.fraction = 1};
    if (ladder || b[2] >= a[2] || b[2] > 0 || a[2] < 0) return;
    float t = a[2] / (a[2] - b[2]);
    if (a[0] + t * (b[0] - a[0]) + mins[0] > 0) return;
    *hit = (MotionHit){.fraction = t, .normal = {0,0,1}, .contents = 16};
}

static int empty(const void *ctx, const float *at) {
    (void)ctx; (void)at;
    return 0;
}

static void lips(void) {
    // Approaching fast with the floor about to disappear: no gratuitous
    // friction. Early contact, a long floor and commanded jumps still land.
    for (int i = 0; i < 6; ++i) {
        Cmd cmd;
        motion_defaults(&cmd);
        if (i) cmd.version = MOTION_SURF_TRIAL;
        cmd.jump = i == 4;
        Player p = {.pos = {i == 3 ? -148 : -58, 0, 2.15f}, .vel = {3000, 0, -90}, .eye = 64};
        if (i == 2 || i == 5) {
            p.pos[2] = i == 2 ? 6 : 3;
            p.vel[2] = -490;
        }
        float carry[3] = {0}, ramp[3];
        MotionBody *body = motion_local_create();
        assert(body);
        motion_local_step(body, &p, &cmd, carry, ramp, NULL, ledge, empty);
        assert(!!p.grounded == (i != 1 && i != 2));
        motion_local_step(body, &p, &cmd, carry, ramp, NULL, ledge, empty);
        if (i == 1 || i == 2) assert(!p.grounded && p.vel[0] == 3000 && p.vel[2] == -6);
        if (i == 0 || i == 5) assert(p.vel[0] < 2900);
        if (i == 4) assert(p.vel[2] > 0);
        motion_local_destroy(body);
    }
}

int main(int argc, char **argv) {
    intervals();
    lips();
    assert(argc == 2 && motion_init(argv[1]));
    Cmd old;
    motion_defaults(&old);
    assert(old.version == 24);
    Cmd trial = old;
    trial.version = MOTION_SURF_TRIAL;
    assert(turn(old, .002f).vel[0] == 0);
    float x = turn(trial, .002f).vel[0];
    assert(x > .001f && x < .0011f && turn(trial, -.002f).vel[0] == -x);
    assert(turn(old, .002f).vel[0] == 0);
    assert(enter(old).pos[2] == 3217);
    Player p = enter(trial);
    assert(p.pos[2] == 3216);
    float carry[14];
    assert(!motion_carried(carry));
    MotionSnapshot *snap = motion_save(&p);
    assert(snap);
    trial.duck = 1;
    trial.forward = 450;
    motion_step(&p, &trial);
    assert(p.vel[0] == 0 && p.vel[1] == 0 && p.vel[2] == -82);
    Player first = p;
    motion_pose(&p);
    motion_step(&p, &trial);
    assert(p.vel[0] > 29);
    assert(motion_load(&p, snap));
    motion_step(&p, &trial);
    assert(!memcmp(&first, &p, sizeof p));
    for (int i = 0; i < 80 && !p.grounded; ++i) {
        assert(p.vel[0] == 0 && p.vel[1] == 0);
        motion_step(&p, &trial);
    }
    assert(p.grounded);
    motion_step(&p, &trial);
    assert(p.vel[0] > 0);
    motion_forget(snap);
    assert(enter(old).pos[2] == 3217);
    motion_shutdown();
    puts("PASS trial: ledges, angle precision, sweep intervals, drop, restore and release");
}
