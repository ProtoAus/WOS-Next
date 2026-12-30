// SPDX-License-Identifier: GPL-2.0-or-later
// Independent black-box exercise of the offline C ABI. Not a parity oracle.
#include "../bridge.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

static void valid(const Player *p) {
  for (int i = 0; i < 3; ++i) {
    assert(isfinite(p->pos[i]) && isfinite(p->vel[i]));
    assert(fabs(p->pos[i]) < 65536 && fabs(p->vel[i]) <= 32768);
    assert(isfinite(p->normal[i]));
  }
  assert(isfinite(p->pitch) && isfinite(p->yaw) && isfinite(p->eye));
}
int main(int argc, char **argv) {
  assert(argc > 1);
  for (int i = 1; i < argc; ++i) {
    fprintf(stderr, "loading %s\n", argv[i]);
    if (!motion_init(argv[i]))
      return 2;
    Player start, p, repeat;
    motion_restart(&start);
    valid(&start);
    Cmd c;
    motion_defaults(&c);
    assert(c.dt == .015f);
    fprintf(stderr, "spawn %g %g %g yaw %g\n", start.pos[0], start.pos[1],
            start.pos[2], start.yaw);
    for (int attempt = 0; attempt < 2; attempt++) {
      motion_restart(&p);
      assert(!memcmp(&p, &start, sizeof p));
      int ground = 0, boarded = 0;
      for (int j = 0; j < 600; ++j) {
        c.forward = j < 50 ? 0 : 450;
        c.jump = (j == 110);
        motion_step(&p, &c);
        valid(&p);
        ground += !!p.grounded;
        boarded += !!p.boarding;
        if (j == 49)
          fprintf(stderr, "settled %g %g %g ground %d warps %d\n", p.pos[0],
                  p.pos[1], p.pos[2], p.grounded, p.teleports);
      }
      fprintf(stderr, "end %g %g %g groundTicks %d boardTicks %d warps %d\n",
              p.pos[0], p.pos[1], p.pos[2], ground, boarded, p.teleports);
      assert(ground || boarded || p.teleports);
      if (!attempt)
        repeat = p;
      else
        assert(!memcmp(&p, &repeat, sizeof p));
    }
    motion_shutdown();
  }
  assert(motion_init("/dev/null") == 0);
  puts("PASS load, finite simulation, contacts, deterministic restart, "
       "shutdown and invalid file");
}
