// SPDX-License-Identifier: GPL-2.0-or-later
// Standalone, pinned Anubis only. After building motion/libmotion.a:
// cc -std=c11 -O2 -ffp-contract=off tests/motion_events.c motion/libmotion.a -llzma -lzip -lm -o target/motion_events
// target/motion_events /absolute/path/to/surf_anubis.bsp
// Coordinates, trigger ordering and impulses
// are from the map's brush/entity data, not an exported movement trace. No
// screenshots or replay seed needed.
#include "../bridge.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>

#ifdef NDEBUG
#error Enable assertions to run the motion checks
#endif

static Cmd cmd;
static Player start(float x, float y, float z) {
  Player blank;
  motion_defaults(&cmd);
  motion_restart(&blank);
  return (Player){.pos = {x, y, z}, .eye = 64};
}

static void overlap(float x, float y, float z, int winner, int next, int last,
                    float tx, float ty, float tz) {
  Player p = start(x, y, z);
  Player before = {.teleports = -1};
  motion_step_observed(&p, &cmd, &before);
  // The replay's first sample is after movement, before the winning warp.
  assert(before.teleports == 0);
  // Recovery can move the hull off the seed before contact. Compare with
  // the committed destination, not the uncorrected input position.
  assert(isfinite(before.pos[0]) && isfinite(before.pos[1]) && isfinite(before.pos[2]));
  assert(before.pos[0] != tx || before.pos[1] != ty || before.pos[2] != tz + 1.f);
  int ids[4] = {0};
  // The paired volumes lead to the same place. Destination alone cannot
  // prove which fired. Last linked brush wins, but both IDs must be visible.
  assert(motion_contacts(ids, 4) == (last ? 3 : 2));
  assert(ids[0] == winner && ids[1] == next && ids[2] == last);
  assert(p.teleports == 1 && !p.grounded);
  assert(p.pos[0] == tx && p.pos[1] == ty && p.pos[2] == tz + 1.f);
  motion_step_observed(&p, &cmd, &before);
  assert(before.teleports == 1);
  assert(p.teleports == 1 && !motion_contacts(NULL, 0));
}

static void bypass(void) {
  Player p = start(-2455, 320, -220);
  cmd.noclip = cmd.jump = 1;
  for (int i = 0; i < 4; ++i) {
    motion_step(&p, &cmd);
    assert(!p.teleports && !motion_contacts(NULL, 0));
  }
  cmd.jump = 0; // Still noclipping, still touching the volumes.
  motion_step(&p, &cmd);
  int ids[2];
  assert(motion_contacts(ids, 2) == 2 && ids[0] == 89 && ids[1] == 88);
  assert(p.teleports == 1 && p.pos[0] == 192 && p.pos[2] == -2495);
  motion_step(&p, &cmd);
  assert(p.teleports == 1 && !motion_contacts(NULL, 0));
  p = start(-2455, 320, -220);
  cmd.jump = 1; // Jump without noclip does not bypass.
  motion_step(&p, &cmd);
  assert(p.teleports == 1 && p.pos[0] == 192);
}

// All four basevelocity outputs here are trigger_multiple edges. There is
// no trigger_push in this pinned BSP and the four volumes do not overlap.
static float payment(float amount) { return amount * (1.f + .015f * .5f); }
static void jump_output(float x, float y, float z, float amount) {
  Player p = start(x, y, z);
  for (int i = 0; i < 3; ++i) {
    motion_step(&p, &cmd);
    assert(p.grounded && p.vel[2] == 0);
  }
  cmd.jump = 1;
  motion_step(&p, &cmd);
  assert(!p.grounded && p.vel[2] > 0 && p.vel[2] < 300);
  // The jump edge arms the impulse; the NEXT step pays it exactly once.
  float expected = (p.vel[2] + payment(amount)) - 12.f;
  motion_step(&p, &cmd);
  assert(p.vel[2] == expected);
  motion_step(&p, &cmd);
  assert(p.vel[2] == expected - 12.f);
}

static void enter_leave(void) {
  Player p = start(6900, 6304, -5112); // *155: X on entry, Z on departure.
  motion_step(&p, &cmd);
  assert(p.vel[0] == 0);
  motion_step(&p, &cmd);
  assert(p.vel[0] == cmd.maxvelocity); // 3500 * 1.0075 clipped to 3500
  // Continued contact isn't a new entrance. Remove our own velocity to
  // distinguish a second impulse from remaining at the speed limit.
  p.vel[0] = 0;
  motion_step(&p, &cmd);
  assert(p.vel[0] == 0);
  p = (Player){.pos = {7256, 5680, -128}, .eye = 64}; // clear of all outputs
  motion_step(&p, &cmd);
  assert(p.vel[2] == -12);
  motion_step(&p, &cmd);
  assert(p.vel[2] == payment(400) - 24.f);
  motion_step(&p, &cmd);
  assert(p.vel[2] == payment(400) - 36.f);
}

static void cooldown(int gap, int enabled) {
  Player p = start(7256, 5680, -430); // *154 disables on exit for 1 s.
  motion_step(&p, &cmd);
  assert(p.vel[0] == 0);
  motion_step(&p, &cmd);
  assert(p.vel[0] == payment(500));
  motion_step(&p, &cmd);
  assert(p.vel[0] == payment(500)); // No stacking while still inside.
  // Drive only the body pose. Keep the mover and event clocks running.
  for (int i = 0; i < gap; ++i) {
    p = (Player){.pos = {7256, 5680, -128}, .eye = 64};
    motion_step(&p, &cmd);
  }
  p = (Player){.pos = {7256, 5680, -430}, .eye = 64};
  motion_step(&p, &cmd);
  assert(p.vel[0] == 0);
  motion_step(&p, &cmd);
  assert(p.vel[0] == (enabled ? payment(500) : 0));
}

int main(int argc, char **argv) {
  if (argc != 2 || argv[1][0] != '/' || !motion_init(argv[1]))
    return 2;
  overlap(-2455, 320, -220, 89, 88, 0, 192, 6300.68f, -2496);
  overlap(4480, 1776, -1700, 240, 239, 0, -3216, 0, -192);
  overlap(6140, 4550, -1966, 281, 278, 0, 4432, 4160, -1120);
  overlap(6140, 4550, -2000, 281, 278, 187, 4432, 4160, -1120);
  bypass();
  jump_output(7676, 6524, -479, 100);   // *153
  jump_output(5132, 6384, -2239, 1500); // *156
  enter_leave();
  // Absence is first observed by the touch pass. EndTouch (and thus the
  // 1 s enable deadline) runs at the FOLLOWING command's pre-move edge.
  cooldown(67, 0); // 66 * 15 = 990 ms since EndTouch
  cooldown(68, 1); // 67 * 15 = 1005 ms since EndTouch
  motion_shutdown();
  puts("PASS teleport winners, noclip jump/release, jump boosts, entry/exit, "
       "cooldown");
}
