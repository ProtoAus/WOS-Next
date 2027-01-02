// SPDX-License-Identifier: GPL-2.0-or-later
// Multiplayer only. The same 14 carried fields as a standard recorded run,
// on a local Body (no FTE singleton, event queue, or raw memory transfer).
// Courtyard has only velocity setters: carry from continuous pushes is zero.
#include "quakedef.h"
#include "../local.h"
#include "../tick.h"

void motion_arena_read(const MotionBody *body, float out[14])
{
    const mover_state_t *s = &body->state;
    const float values[14] = {
        s->grip, s->crouch, s->crouch_ms, s->low_box, s->held, s->tired_ms,
        s->on_ladder, s->ladder_normal[0], s->ladder_normal[1], s->ladder_normal[2],
        s->ticks_since_landing, s->climb_out_s, s->climb_out_dir[0], s->climb_out_dir[1],
    };
    memcpy(out, values, sizeof values);
}

int motion_arena_restore(MotionBody *body, const float in[14])
{
    for (int i = 0; i < 14; ++i)
        if (!isfinite(in[i]) || fabsf(in[i]) > 65536) return 0;
    if (in[0] < 0 || in[0] > 1 || in[1] < 0 || in[1] > MOVER_CROUCH_GETTING_UP ||
        in[2] < 0 || in[4] < 0 || in[4] > 7 || in[10] < 0 || in[10] > MOVER_LANDING_TICKS_MAX)
        return 0;
    motion_local_reset(body);
    mover_state_t *s = &body->state;
    s->grip = in[0];
    s->crouch = (int)in[1];
    s->crouch_ms = in[2];
    s->low_box = in[3] != 0;
    s->held = (unsigned)in[4];
    s->tired_ms = in[5];
    s->on_ladder = in[6] != 0;
    VectorSet(s->ladder_normal, in[7], in[8], in[9]);
    s->ticks_since_landing = (int)in[10];
    s->climb_out_s = in[11];
    s->climb_out_dir[0] = in[12];
    s->climb_out_dir[1] = in[13];
    return 1;
}
