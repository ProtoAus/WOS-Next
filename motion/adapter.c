// SPDX-License-Identifier: GPL-2.0-or-later
#include "quakedef.h"
#include "local.h"
#include "tick.h"

// Keep the Rust/C boundary explicit on LP64 and LLP64 alike.
_Static_assert(sizeof(Player) == 76 && offsetof(Player, teleports) == 72, "Player ABI");
_Static_assert(sizeof(Cmd) == 68 && offsetof(Cmd, version) == 32, "Cmd ABI");

static model_t *world;
static uint64_t generation;

// The clean solver carries an explicit state. No FTE struct layout, trace
// scratch, map pointers or command buffers are part of the rewind format.
struct MotionSnapshot {
    uint64_t generation;
    Player player;
    MotionBody body;
    qbyte events[];
};

int motion_capture(MotionSnapshot *s, const Player *p)
{
    if (!world || !s || !p || s->generation != generation) return 0;
    size_t n;
    void *events = motion_event_state(&n);
    s->player = *p;
    s->body = motion_body;
    memcpy(s->events, events, n);
    return 1;
}

MotionSnapshot *motion_save(const Player *p)
{
    if (!world || !p) return NULL;
    size_t n;
    motion_event_state(&n);
    MotionSnapshot *s = malloc(sizeof *s + n);
    if (s) {
        s->generation = generation;
        motion_capture(s, p);
    }
    return s;
}

int motion_load(Player *p, const MotionSnapshot *s)
{
    if (!world || !s || !p || s->generation != generation) return 0;
    size_t n;
    void *events = motion_event_state(&n);
    *p = s->player;
    motion_body = s->body;
    memcpy(events, s->events, n);
    return 1;
}

void motion_forget(MotionSnapshot *s) { free(s); }

// Verify the complete in-memory file, not its name or a second open. The
// original plugin assumes trusted brush indices and is not a map validator.
static const struct {
    size_t length;
    char sha256[65];
    MotionProfile profile;
} pins[] = {
    { 24477993, "421fe7f8c75dd7038b692aae5d3d5c51416bef626b88bb0f30d7329326d0a5fd", {255, 259, 14, 29, 0, 1} },
    { 33681620, "497fca04cab95e076b1c46f30d044d96e76026027062f16005a23ad0804378a0", {21, 23, 1, 2, 11, 0} },
    { 89382112, "0c84a649c1afabb720dda6eac123fe9a20795207b01594246187e33a9ed1f883", {17, 17, 2, 6, 809, 0} },
    { 32899151, "18ec6f115ad3a9844984e7bafef7c9dfe3d365b55e1aafdd4f9ba8451dd17a5e", {423, 426, 18, 16, 29, 0} },
    { 30436243, "495cfa063488f1584affba8f052f1891f932667aabb0336080478239bf04e567", {117, 117, 7, 54, 17, 0} },
    { 58067231, "fcde9ad2404cc42bbf6263cd42074f1fc6e11c06bb32000b305a416ce9c6cc9c", {137, 137, 14, 90, 0, 0} },
};

static int pinned(const qbyte *bytes, size_t n, const char *expected)
{
    qbyte digest[32];
    motion_sha256(bytes, n, digest);
    const char hex[] = "0123456789abcdef";
    for (size_t i = 0; i < sizeof digest; i++)
        if (expected[2*i] != hex[digest[i] >> 4] || expected[2*i+1] != hex[digest[i] & 15])
            return 0;
    return 1;
}

static MotionMap *prepare(uint8_t *bytes, size_t n, const char *required)
{
    if (!bytes) return NULL;
    MotionMap *candidate = calloc(1, sizeof *candidate);
    if (!candidate) return NULL;
    // The plugin allocates through global callbacks. Redirect only the
    // construction context, never the live simulation, events or generation.
    MotionMap *live = motion_context;
    motion_context = candidate;
    for (size_t i = 0; i < countof(pins); i++) {
        if (n == pins[i].length && (!required || !strcmp(required, pins[i].sha256)) &&
            pinned(bytes, n, pins[i].sha256)) {
            candidate->world = motion_load_map(bytes, n, &pins[i].profile);
            break;
        }
    }
    motion_context = live;
    if (!candidate->world || !candidate->world->funcs.NativeTrace) {
        motion_discard(candidate);
        return NULL;
    }
    return candidate;
}

MotionMap *motion_prepare(uint8_t *bytes, size_t n)
{
    return prepare(bytes, n, NULL);
}

MotionMap *motion_prepare_pinned(uint8_t *bytes, size_t n, const char *required)
{
    return required ? prepare(bytes, n, required) : NULL;
}

void motion_discard(MotionMap *candidate)
{
    motion_free_map(candidate);
}

void motion_activate(MotionMap *candidate)
{
    motion_shutdown();
    motion_context = candidate;
    world = candidate->world;
    PM_InitBoxHull();
    PM_PrepareThreads();
    Player initial;
    motion_restart(&initial);
}

int motion_init(const char *file)
{
    if (!file || *file != '/') return 0;
    FILE *f = fopen(file, "rb");
    if (!f) return 0;
    long size = fseek(f, 0, SEEK_END) ? -1 : ftell(f);
    MotionMap *candidate = NULL;
    for (size_t i = 0; i < countof(pins); i++) {
        size_t n = pins[i].length;
        if (size < 0 || (size_t)size != n || fseek(f, 0, SEEK_SET)) continue;
        qbyte *bytes = malloc(n);
        if (bytes && fread(bytes, 1, n, f) == n && fgetc(f) == EOF && !ferror(f))
            candidate = motion_prepare(bytes, n);
        free(bytes);
        break;
    }
    fclose(f);
    if (!candidate) return 0;
    motion_activate(candidate);
    return 1;
}

void motion_shutdown(void)
{
    generation++;
    world = NULL;
    memset(&pmove, 0, sizeof pmove);
    motion_free_map(motion_context);
    motion_context = NULL;
}

#define TICK 0.015f

void motion_defaults(Cmd *c)
{
    *c = (Cmd){
        .dt = TICK, .version = 24, .gravity = 800, .airaccelerate = 150, .accelerate = 5,
        .friction = 4, .stopspeed = 75, .maxspeed = 260, .maxvelocity = 3500,
        .noclipspeed = 4
    };
}

void motion_restart(Player *p)
{
    *p = (Player){0};
    if (!world) return;
    // FTE collision context and trigger clock. The solver rules live in tick.c.
    movevars = (movevars_t){
        .physicsmode = PHYSMODE_SOURCE, .sourceversion = 24, .ticrate = TICK,
        .standheight = STAND_HEIGHT, .viewheight = VIEW_HEIGHT,
    };
    motion_local_reset(&motion_body);
    memset(&pmove, 0, sizeof pmove);
    pmove.skipent = -1;
    pmove.numphysent = 1;
    pmove.physents[0].model = world;
    VectorSet(pmove.gravitydir, 0, 0, -1);
    VectorSet(pmove.player_mins, -16, -16, 0);
    VectorSet(pmove.player_maxs, 16, 16, movevars.standheight);
    motion_spawn(p);
    p->eye = movevars.viewheight;
}

void motion_pose(const Player *p)
{
    if (!world) return;
    Player spawn;
    motion_restart(&spawn);
    motion_local_pose(&motion_body, p);
}

// mover.h lists what must be stored between ticks. All of it is small whole
// numbers or floats, so a float array keeps every value. Returns 0 while a map
// trigger has something pending that these values do not hold.
int motion_carried(float out[14])
{
    const mover_state_t *s = &motion_body.state;
    if (!world) return 0;
    const float all[14] = {
        s->grip, s->crouch, s->crouch_ms, s->low_box, s->held, s->tired_ms,
        s->on_ladder, s->ladder_normal[0], s->ladder_normal[1], s->ladder_normal[2],
        s->ticks_since_landing, s->climb_out_s, s->climb_out_dir[0], s->climb_out_dir[1],
    };
    memcpy(out, all, sizeof all);
    // What a jump does to keys and legs belongs to another kind of play. None of
    // it is in the 14 values, so a player who has any cannot be kept in them.
    if (s->dropped || s->back_left || s->speed_on || s->legs_ms || s->from_jump || s->up_from_air) return 0;
    return motion_events_idle();
}

int motion_start(const Player *p, const float in[14])
{
    if (!world) return 0;
    for (int i = 0; i < 14; ++i)
        if (!isfinite(in[i])) return 0;
    if (in[1] < 0 || in[1] > MOVER_CROUCH_GETTING_UP || in[4] < 0 || in[4] > 1024 ||
        in[10] < 0 || in[10] > MOVER_LANDING_TICKS_MAX)
        return 0;
    motion_pose(p);
    mover_state_t *s = &motion_body.state;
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

int motion_step_observed(Player *p, const Cmd *c, Player *before)
{
    if (!world || !(c->dt > 0 && c->dt <= 1)) return 0;
    movevars.sourceversion = c->version == 18 ? 18 : 24;
    movevars.ticrate = c->dt;
    movevars.maxspeed = c->maxspeed;

    VectorCopy(p->pos, pmove.origin);
    VectorCopy(p->vel, pmove.velocity);
    pmove.onground = !!p->grounded;
    motion_before_move();
    int jumped = motion_tick(c, p);
    motion_read_player(p, &motion_body);
    if (before) *before = *p;
    // The FTE trigger adapter edits the query context and player angles.
    motion_after_move(p, c);
    VectorCopy(pmove.origin, p->pos);
    VectorCopy(pmove.velocity, p->vel);
    p->grounded = pmove.onground;
    return jumped;
}

void motion_ramp_normal(float normal[3])
{
    VectorCopy(motion_body.ramp, normal);
}

void motion_step(Player *p, const Cmd *c)
{
    motion_step_observed(p, c, NULL);
}
