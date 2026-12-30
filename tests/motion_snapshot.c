// SPDX-License-Identifier: GPL-2.0-or-later
// Black-box snapshot checks. From repo root after building motion/libmotion.a:
// cc -O2 tests/motion_snapshot.c motion/libmotion.a -lzip -llzma -lm -o target/snapshot
// target/snapshot /absolute/path/to/surf_anubis.bsp [other pinned maps ...]
#include "../bridge.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef NDEBUG
#error Snapshot checks require assertions
#endif

enum { STEPS = 128, CONTACTS = 512 };
typedef struct {
  Player p;
  int count;
  int32_t ids[CONTACTS];
} Frame;

static Frame sample(const Player *player) {
  Frame f = {.p = *player};
  f.count = motion_contacts(f.ids, CONTACTS);
  assert(f.count >= 0 && f.count <= CONTACTS);
  return f;
}

static void matches(const Player *player, const Frame *expected) {
  Frame now = sample(player);
  assert(!memcmp(&now.p, &expected->p, sizeof(Player)));
  assert(now.count == expected->count);
  assert(!memcmp(now.ids, expected->ids, now.count * sizeof(int32_t)));
}

// Take two divergent continuations from a mid-movement state, then consume
// both again, alternating restores so a save cannot alias live engine state.
static void advance(Player *p, int tick, int direction) {
  Cmd c;
  motion_defaults(&c);
  c.forward = tick < 42 ? 450 : -100;
  c.side = direction * 375;
  c.jump = tick % 20 == 4;
  c.duck = tick % 40 < 13;
  c.noclip = tick >= 70 && tick < 85;
  p->yaw += direction * 1.15f;
  motion_step(p, &c);
}

static void branches(void) {
  Player p;
  motion_restart(&p);
  for (int i = 0; i < 8; ++i)
    advance(&p, i, 1);
  const Frame start = sample(&p);
  MotionSnapshot *root = motion_save(&p);
  assert(root);
  static Frame trace[2][STEPS];
  MotionSnapshot *fork[2];
  for (int b = 0; b < 2; ++b) {
    if (b) {
      assert(motion_load(&p, root));
      matches(&p, &start);
    }
    for (int i = 0; i < STEPS; ++i) {
      advance(&p, i, b ? -1 : 1);
      trace[b][i] = sample(&p);
      if (i == 77) {
        fork[b] = motion_save(&p);
        assert(fork[b]);
      }
    }
  }
  assert(trace[0][77].p.yaw != trace[1][77].p.yaw);
  for (int pass = 0; pass < 4; ++pass) {
    int b = pass % 2, at = pass < 2 ? 78 : 0;
    motion_restart(&p);
    assert(motion_load(&p, at ? fork[b] : root));
    matches(&p, at ? &trace[b][at - 1] : &start);
    for (int i = at; i < STEPS; ++i) {
      advance(&p, i, b ? -1 : 1);
      matches(&p, &trace[b][i]);
    }
  }
  assert(!motion_capture(NULL, &p) && !motion_capture(fork[0], NULL));
  assert(motion_capture(fork[0], &p));
  motion_restart(&p);
  assert(motion_load(&p, fork[0]));
  matches(&p, &trace[1][STEPS - 1]);
  motion_forget(fork[0]);
  motion_forget(fork[1]);
  motion_forget(root);
}

static void trigger_step(Player *p, const Cmd *c) {
  *p = (Player){.pos = {7256, 5696, -430}, .eye = 64};
  motion_step(p, c);
  motion_step(p, c);
}

static MotionMap *prepare(const char *path, int corrupt) {
  assert(path[0] == '/');
  FILE *f = fopen(path, "rb");
  assert(f && !fseek(f, 0, SEEK_END));
  long size = ftell(f);
  assert(size > 0 && size <= 128 * 1024 * 1024 && !fseek(f, 0, SEEK_SET));
  size_t n = (size_t)size;
  uint8_t *bytes = malloc(n);
  assert(bytes && fread(bytes, 1, n, f) == n);
  assert(fgetc(f) == EOF && !ferror(f) && !fclose(f));
  if (corrupt)
    bytes[n - 1] ^= 1; // Correct size, wrong pin.
  MotionMap *candidate = motion_prepare(bytes, n);
  free(bytes);
  assert(corrupt ? !candidate : candidate != NULL);
  return candidate;
}

static void triggers_and_staging(const char *target) {
  Player p;
  Cmd c;
  motion_defaults(&c);
  motion_restart(&p);
  p = (Player){.pos = {-2455, 320, -220}, .eye = 64};
  motion_step(&p, &c);
  const Frame overlap = sample(&p);
  assert(p.teleports == 1 && overlap.count == 2);
  assert((overlap.ids[0] == 89 && overlap.ids[1] == 88) ||
         (overlap.ids[0] == 88 && overlap.ids[1] == 89));
  MotionSnapshot *warp = motion_save(&p);
  assert(warp);
  motion_step(&p, &c);
  const Frame after = sample(&p);
  assert(!after.count);

  // Save *between* entering the boost and receiving its one-shot impulse.
  motion_restart(&p);
  p = (Player){.pos = {7256, 5696, -430}, .eye = 64};
  motion_step(&p, &c);
  assert(p.vel[0] == 0);
  MotionSnapshot *armed = motion_save(&p);
  assert(armed);
  motion_step(&p, &c);
  const Frame paid = sample(&p);
  // The multiplier is rounded to single precision before the impulse.
  const float impulse = 500.f * (1.f + .015f * .5f);
  assert(p.vel[0] == impulse);
  for (int i = 0; i < 15; ++i)
    motion_step(&p, &c);
  MotionSnapshot *cooling = motion_save(&p);
  assert(cooling);
  trigger_step(&p, &c);
  const Frame disabled = sample(&p);
  assert(p.vel[0] == 0);
  for (int i = 0; i < 80; ++i)
    motion_step(&p, &c);
  trigger_step(&p, &c);
  assert(p.vel[0] == impulse);

  for (int pass = 0; pass < 2; ++pass) {
    motion_restart(&p);
    assert(motion_load(&p, warp));
    matches(&p, &overlap);
    assert(!motion_load(&p, NULL) && !motion_load(NULL, armed));
    matches(&p, &overlap);
    motion_step(&p, &c);
    matches(&p, &after);
    assert(motion_load(&p, armed));
    assert(motion_contacts(NULL, 0) == 0);
    motion_step(&p, &c);
    matches(&p, &paid);
    assert(motion_load(&p, cooling));
    trigger_step(&p, &c);
    matches(&p, &disabled);
  }

  // Neither rejection nor discard may consume the pending boost or reset
  // contacts. Check live state before any restore can mask a reset.
  for (int corrupt = 1; corrupt >= 0; --corrupt) {
    assert(motion_load(&p, armed));
    const Frame pending = sample(&p);
    MotionMap *candidate = prepare(target, corrupt);
    matches(&p, &pending);
    if (candidate)
      motion_discard(candidate);
    matches(&p, &pending);
    motion_step(&p, &c);
    matches(&p, &paid);
    assert(motion_load(&p, warp));
    matches(&p, &overlap);
    motion_step(&p, &c);
    matches(&p, &after);
  }

  MotionMap *candidate = prepare(target, 0);
  assert(motion_load(&p, warp));
  matches(&p, &overlap);
  motion_activate(candidate);
  motion_restart(&p);
  const Frame spawn = sample(&p);
  assert(!motion_load(&p, warp) && !motion_capture(armed, &p));
  matches(&p, &spawn);
  advance(&p, 3, 1);
  const Frame moved = sample(&p);
  motion_shutdown();
  assert(motion_init(target));
  motion_restart(&p);
  matches(&p, &spawn);
  advance(&p, 3, 1);
  matches(&p, &moved);
  motion_forget(cooling);
  motion_forget(armed);
  motion_forget(warp);
}

int main(int argc, char **argv) {
  assert(argc >= 2);
  Player p = {0};
  assert(!motion_save(&p));
  motion_forget(NULL);
  for (int i = 1; i < argc; ++i) {
    assert(motion_init(argv[i]));
    assert(!motion_save(NULL));
    branches();
    motion_restart(&p);
    advance(&p, 3, 1);
    MotionSnapshot *old = motion_save(&p);
    assert(old);
    motion_shutdown();
    assert(!motion_load(&p, old) && !motion_save(&p));
    assert(!motion_capture(old, &p));
    assert(motion_init(argv[i])); // Same BSP, different lifetime.
    motion_restart(&p);
    const Frame fresh = sample(&p);
    assert(!motion_capture(old, &p));
    assert(!motion_load(&p, old));
    matches(&p, &fresh);
    motion_forget(old);
    if (i == 1) {
      int next = 2;
      while (next < argc && !strcmp(argv[next], argv[1]))
        ++next;
      triggers_and_staging(argv[next < argc ? next : 1]);
    }
    motion_shutdown();
  }
  puts("PASS snapshot branches, contacts, pending boost, delay and lifetime");
}
