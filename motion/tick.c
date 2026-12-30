// SPDX-License-Identifier: GPL-2.0-or-later
// Next's single-player binding to the P3042 public mover.h contract. FTE
// and Rust supply alternative map queries. Neither chooses movement rules.
#include "quakedef.h"
#include "local.h"
#include "tick.h"

// pmovetst uses the FTE thread pointers even for a single client. The map
// and physents live in this query context; the solver never receives it.
playermove_t pmove;
movevars_t movevars;
FTE_TLS playermove_t *pm_ctx = &pmove;
FTE_TLS movevars_t *mv_ctx = &movevars;
MotionBody motion_body;

static void set_box(const mover_box_t *box)
{
    VectorCopy(box->mins, pmove.player_mins);
    VectorCopy(box->maxs, pmove.player_maxs);
}

static int contents_mask(unsigned mask)
{
    return ((mask & FTECONTENTS_WATER) ? MOVER_CONTENTS_WATER : 0) |
           ((mask & FTECONTENTS_LAVA) ? MOVER_CONTENTS_LAVA : 0) |
           ((mask & FTECONTENTS_SLIME) ? MOVER_CONTENTS_SLIME : 0) |
           ((mask & FTECONTENTS_LADDER) ? MOVER_CONTENTS_LADDER : 0) |
           ((mask & MASK_PLAYERSOLID) ? MOVER_CONTENTS_SOLID : 0);
}

static int point_contents(void *ctx, const vec3_t point)
{
    vec3_t p;
    VectorCopy(point, p);
    return contents_mask(PM_PointContents(p));
}

static int fits(void *ctx, const vec3_t at, const mover_box_t *box)
{
    vec3_t p;
    VectorCopy(at, p);
    set_box(box);
    return !!PM_TestPlayerPosition(p, true);
}

static void sweep(void *ctx, const vec3_t from, const vec3_t to,
                  const mover_box_t *box, int why, mover_hit_t *hit)
{
    vec3_t a, b;
    VectorCopy(from, a);
    VectorCopy(to, b);
    set_box(box);
    *hit = (mover_hit_t){.share = 1, .ent = MOVER_NO_ENT};
    VectorCopy(b, hit->end);
    if (why == MOVER_WHY_LADDER) {
        int face = PM_LadderEntPlane(a, hit->normal);
        if (face) {
            hit->contents = MOVER_CONTENTS_LADDER;
            hit->began_inside = face == 2;
            hit->ent = 0;
            hit->share = 0;
            VectorCopy(a, hit->end);
            return;
        }
    }
    trace_t tr = PM_PlayerTrace(a, b, MASK_PLAYERSOLID);
    if (!tr.startsolid && !tr.allsolid && tr.fraction == 1) return;
    hit->began_inside = tr.startsolid || tr.allsolid;
    hit->stayed_inside = !!tr.allsolid;
    hit->share = tr.allsolid ? 0 : tr.fraction;
    hit->ent = tr.entnum < 0 ? 0 : tr.entnum;
    hit->contents = MOVER_CONTENTS_SOLID | contents_mask(tr.contents);
    hit->plane_dist = tr.plane.dist;
    VectorCopy(tr.plane.normal, hit->normal);
    VectorCopy(tr.endpos, hit->end);
}

static int through(void *ctx, mover_body_t *body, const vec3_t to, mover_hit_t *hit)
{
    // No mid-sweep transform: map teleports operate on the final trigger set.
    sweep(ctx, body->origin, to, &body->box, MOVER_WHY_MOVE, hit);
    return 0;
}

static const mover_world_t queries = {
    .sweep = sweep, .through = through, .contents = point_contents, .fits = fits,
};

// Surf rules, in the mover's units. A legacy recording label is not an
// instruction to dispatch to a different simulation.
static mover_rules_t rules(const Cmd *c)
{
    return (mover_rules_t){
        .tick_s = c->dt, .gravity = c->gravity, .gravity_factor = 1, .gravity_parts = 2,
        .top_speed = c->maxspeed, .axis_speed_max = c->maxvelocity,
        .ground_accel = c->accelerate, .air_accel = c->airaccelerate, .air_wish_limit = 30,
        .friction = c->friction, .stop_speed = c->stopspeed, .walk_min_speed = 1,
        .crouch_speed_share = .34f, .speed_key_factor = .52f,
        .rising_grip = .25f, .keep_air_grip = 1, .crouch_weakens_air_keys = 1,
        .box_width = 32, .height_stand = STAND_HEIGHT, .height_crouch = 45,
        .eye_stand = VIEW_HEIGHT, .eye_crouch = 47, .crouch_feet_up = 8.5f,
        .crouch_down_ms = 400, .crouch_up_ms = 200,
        .jump_speed = 301.9933774f, .hold_to_jump = 1, .even_jumps = 1,
        .landing = MOVER_LANDING_SURF, .floor_steepness = .7f, .floor_gap = 2,
        .ledge_help = 1, .leave_speed = 140, .step_height = 18,
        .slides = 1, .slide_hold_reach = 64,
        .max_contacts = 4, .ramp_recovery = 1, .free_step = 1, .free_reach = 16,
        .sink_speed = 60, .water_speed_share = .8f,
        .water_rise_speed = 50, .slime_rise_speed = 50, .lava_rise_speed = 50,
        .climb_out_reach = 24, .climb_out_max_fall = 180, .climb_out_speed = 256,
        .climb_out_flat_speed = 50, .climb_out_time_s = 2,
        .ladder_speed = 200, .ladder_catch_reach = 2, .ladder_hold_reach = 10,
        .ladder_crouch_share = .34f, .ladder_jump_speed = 270,
        .ladder_dampen = .2f, .ladder_angle = -.707f,
    };
}

static void flight(mover_state_t *s, const mover_input_t *in, const Cmd *c)
{
    vec3_t ahead, right, wish;
    Mover_ViewDirs(in->view, ahead, right, NULL);
    VectorScale(ahead, in->forward, wish);
    VectorMA(wish, in->side, right, wish);
    wish[2] += in->up;
    VectorNormalize(wish);
    float factor = c->noclipspeed > 0 ? c->noclipspeed : 4;
    VectorScale(wish, c->maxspeed * factor * (c->walk ? 2 : 1), wish);
    // First-order response, 90% in 250 ms. Integrate velocity over the
    // interval; using its endpoint for the entire tick overshoots on takeoff.
    const float rate = logf(10) / .25f;
    float response = -expm1f(-rate * c->dt);
    for (int i = 0; i < 3; ++i) {
        float delta = response * (wish[i] - s->velocity[i]);
        s->origin[i] += c->dt * wish[i] - delta / rate;
        s->velocity[i] += delta;
    }
    s->on_floor = s->on_ladder = 0;
    s->grip = 1;
    s->climb_out_s = 0;
}

static void observe(MotionBody *body, const mover_report_t *report, float steepness)
{
    int riding = body->riding;
    body->riding = 0;
    VectorClear(body->normal);
    VectorClear(body->incoming);
    VectorClear(body->ramp);
    for (int i = 0; i < report->contact_count; ++i) {
        const mover_contact_t *contact = &report->contact[i];
        const float *n = contact->hit.normal;
        if (n[2] <= 0 || n[2] >= steepness) continue;
        if (!riding && !body->riding) {
            VectorCopy(n, body->normal);
            VectorCopy(contact->before, body->incoming);
        }
        body->riding = 1;
        VectorCopy(n, body->ramp);
    }
}

static float wire_angle(float value)
{
    if (!isfinite(value)) return 0;
    short encoded = (short)(int)(ANGLE2SHORT(fmodf(value, 360.0f)));
    return SHORT2ANGLE(encoded);
}

// The only movement step. Input and reporting must not depend on the map backend.
static int advance(MotionBody *body, const Player *p, const Cmd *c,
                   const vec3_t carry, const mover_world_t *world_queries, mover_box_t *box)
{
    mover_state_t *s = &body->state;
    VectorCopy(p->pos, s->origin);
    VectorCopy(p->vel, s->velocity);
    s->on_floor = !!p->grounded;
    const mover_input_t in = {
        .forward = c->forward, .side = c->side, .up = c->up,
        .carry = {carry[0], carry[1], carry[2]},
        .keys = (c->jump ? MOVER_KEY_JUMP : 0) | (c->walk ? MOVER_KEY_SPEED : 0) |
                (c->duck ? MOVER_KEY_CROUCH : 0),
        .view = {wire_angle(p->pitch), wire_angle(p->yaw), 0},
    };
    mover_rules_t r = rules(c);
    mover_report_t report;
    if (c->noclip) {
        flight(s, &in, c);
        report.contact_count = report.jumped = 0;
    } else {
        Mover_Tick(s, &in, &r, world_queries, &report);
    }
    if (box) Mover_Box(s, &r, box);
    observe(body, &report, r.floor_steepness);
    float duck = Mover_CrouchShare(s, &r);
    body->eye = r.eye_stand + (r.eye_crouch - r.eye_stand) * duck * duck * (3 - 2 * duck);
    return report.jumped;
}

void motion_read_player(Player *p, const MotionBody *body)
{
    VectorCopy(body->state.origin, p->pos);
    VectorCopy(body->state.velocity, p->vel);
    p->grounded = body->state.on_floor;
    p->ducked = body->state.low_box;
    p->eye = body->eye;
    p->boarding = body->riding;
    VectorCopy(body->normal, p->normal);
    VectorCopy(body->incoming, p->incoming);
}

int motion_tick(const Cmd *c, const Player *p)
{
    // FTE's before-move trigger pass may have paid a booster or speed change.
    Cmd adjusted = *c;
    adjusted.maxspeed = movevars.maxspeed;
    Player start = *p;
    VectorCopy(pmove.velocity, start.vel);
    mover_box_t box;
    int jumped = advance(&motion_body, &start, &adjusted, pmove.basevelocity, &queries, &box);
    set_box(&box);
    VectorCopy(motion_body.state.origin, pmove.origin);
    VectorCopy(motion_body.state.velocity, pmove.velocity);
    pmove.onground = motion_body.state.on_floor;
    return jumped;
}

// Per-map Free play state. No FTE world, global scratch, or persistent Rust pointers.
void motion_local_reset(MotionBody *body)
{
    *body = (MotionBody){.state = {
        .floor_ent = MOVER_NO_ENT, .floor_normal = {0, 0, 1}, .grip = 1,
        .ticks_since_landing = MOVER_LANDING_TICKS_MAX
    }};
}

// A pose from a file has no mover history. Its box must still match: a
// crouched player may be under a ceiling, with no room for the standing box.
void motion_local_pose(MotionBody *body, const Player *p)
{
    motion_local_reset(body);
    if (!p->ducked) return;
    body->state.crouch = MOVER_CROUCH_DOWN;
    body->state.low_box = 1;
}

void motion_local_copy(MotionBody *to, const MotionBody *from) { *to = *from; }

MotionBody *motion_local_create(void)
{
    MotionBody *body = malloc(sizeof *body);
    if (body) motion_local_reset(body);
    return body;
}

void motion_local_destroy(MotionBody *body) { free(body); }

typedef struct {
    const void *hulls;
    MotionSweep trace;
    MotionContents contents;
} LocalQueries;

_Static_assert(sizeof(MotionHit) == 32 && offsetof(MotionHit, contents) == 28, "MotionHit ABI");
_Static_assert(MOVER_CONTENTS_WATER == 1 && MOVER_CONTENTS_SLIME == 2 && MOVER_CONTENTS_LAVA == 4 &&
               MOVER_CONTENTS_LADDER == 8 && MOVER_CONTENTS_SOLID == 16, "MotionHit bits");

static void local_sweep(void *ctx, const vec3_t from, const vec3_t to,
                        const mover_box_t *box, int why, mover_hit_t *hit)
{
    const LocalQueries *local = ctx;
    MotionHit h;
    local->trace(local->hulls, from, to, box->mins, box->maxs, why == MOVER_WHY_LADDER, &h);
    *hit = (mover_hit_t){
        .share = h.fraction, .began_inside = h.began_inside, .stayed_inside = h.stayed_inside,
        // A floor at the very end of a probe has share 1 and a real face.
        .ent = h.contents || h.began_inside ? 0 : MOVER_NO_ENT,
        .plane_dist = h.distance, .contents = h.contents,
    };
    VectorCopy(h.normal, hit->normal);
    for (int i = 0; i < 3; ++i)
        hit->end[i] = h.fraction == 1 ? to[i] : from[i] + h.fraction * (to[i] - from[i]);
}

static int local_through(void *ctx, mover_body_t *body, const vec3_t to, mover_hit_t *hit)
{
    local_sweep(ctx, body->origin, to, &body->box, MOVER_WHY_MOVE, hit);
    return 0;
}

static int local_fits(void *ctx, const vec3_t at, const mover_box_t *box)
{
    mover_hit_t h;
    local_sweep(ctx, at, at, box, MOVER_WHY_ROOM, &h);
    return !h.began_inside && !h.stayed_inside;
}

static int local_contents(void *ctx, const vec3_t at)
{
    const LocalQueries *local = ctx;
    return local->contents(local->hulls, at);
}

int motion_local_step(MotionBody *body, Player *p, const Cmd *c, const float carry[3],
                      float ramp[3], const void *hulls, MotionSweep trace, MotionContents contents)
{
    if (!(c->dt > 0 && c->dt <= 1)) return 0;
    LocalQueries local = {hulls, trace, contents};
    const mover_world_t callbacks = {
        .ctx = &local, .sweep = local_sweep, .through = local_through,
        .contents = local_contents, .fits = local_fits,
    };
    int jumped = advance(body, p, c, carry, &callbacks, NULL);
    motion_read_player(p, body);
    VectorCopy(body->ramp, ramp);
    return jumped;
}
