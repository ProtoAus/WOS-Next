// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include "mover/mover.h"

struct MotionBody {
    mover_state_t state;
    vec3_t normal, incoming, ramp;
    float eye, off; // off: seconds since the last touch of a ramp
    int riding;
};

enum { STAND_HEIGHT = 62, VIEW_HEIGHT = 64 };
extern MotionBody motion_body;
int motion_tick(const Cmd *cmd, const Player *p);
void motion_read_player(Player *p, const MotionBody *body);
