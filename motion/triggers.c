// SPDX-License-Identifier: GPL-2.0-or-later
// The single-player subset of sv_player.qc and sv_entities.qc exercised by
// the pinned maps. Not a general entity interpreter or a loader for other maps.
#include "quakedef.h"
#include "bridge.h"
#include "local.h"

typedef struct {
    const char *name;
    vec3_t pos;
    float pitch, yaw;
} Destination;

typedef struct {
    vec3_t enter, leave, jump;
    int disable_on_leave;
    float enable_delay;
    float enter_speed;
    float restore_delay[3];
    size_t restores;
} Outputs;

typedef struct {
    model_t *brush;
    int model_index;
    vec3_t origin;
    const char *target;
    const Destination *exit;
    Outputs outputs;
    int landmark, velocity_mode, post_velocity;
    vec3_t push, set_speed;
    size_t edge;
} Trigger;

typedef struct {
    int inside, touched;
    double restore_at[3], enable_at;
} Edge;

struct TriggerMap {
    Destination spawn, exits[18];
    Trigger triggers[426];
    physent_t solids[128];
    size_t num_solids;
    size_t count, destinations;
    Trigger *listeners[426];
    size_t listeners_count;
};

// Keep all mutable events together. Only trigger_multiple has edge state;
// hundreds of stateless teleports need neither a timer scan nor a snapshot.
static struct {
    int contact_count, contacts[426];
    double time;
    int was_grounded;
    vec3_t pending;
    int armed;
    float speedmod;
    Edge edges[426];
} run;

void *motion_event_state(size_t *bytes)
{
    *bytes = offsetof(typeof(run), edges) + motion_context->triggers->listeners_count * sizeof(Edge);
    return &run;
}

// Nothing pending, no trigger touched or waiting: the state after a restart.
int motion_events_idle(void)
{
    if (run.armed || run.speedmod != 1 || !VectorEquals(run.pending, vec3_origin)) return 0;
    for (size_t i = 0; i < motion_context->triggers->listeners_count; i++) {
        const Edge *e = &run.edges[i];
        if (e->inside || e->touched || e->enable_at > run.time ||
            e->restore_at[0] || e->restore_at[1] || e->restore_at[2])
            return 0;
    }
    return 1;
}

static char *skip_white(char *p) { return p + strspn(p, " \t\r\n"); }

static char *quoted(char **p)
{
    char *start = skip_white(*p);
    if (*start != '"') return NULL;
    char *end = strchr(++start, '"');
    if (!end) return NULL;
    *end = 0;
    *p = end + 1;
    return start;
}

static int vector(const char *text, vec3_t out)
{
    return text && sscanf(text, "%f %f %f", out, out + 1, out + 2) == 3 &&
           isfinite(out[0]) && isfinite(out[1]) && isfinite(out[2]);
}

// Output classification: reject unknown trigger inputs, distinguish harmless
// presentation outputs from those that require tracking contact edges.
enum { UNKNOWN_OUTPUT, MOVE_OUTPUT, INERT_OUTPUT };
static int output(Outputs *out, const char *event, const char *value)
{
    if (!strcmp(event, "OnEndTouch")) {
        if (!strcmp(value, "!self,Disable,,0,-1")) {
            out->disable_on_leave = 1;
            return MOVE_OUTPUT;
        }
        if (!strcmp(value, "!self,Enable,,1,-1")) {
            out->enable_delay = 1;
            return MOVE_OUTPUT;
        }
    }
    if (!strcmp(event, "OnStartTouch") && !strncmp(value, "nojump,", 7)) {
        if (!strcmp(value, "nojump,ModifySpeed,1,0,-1")) out->enter_speed = 1;
        else if (!strcmp(value, "nojump,ModifySpeed,0.9999,0,-1")) out->enter_speed = 0.9999f;
        else return UNKNOWN_OUTPUT;
        return MOVE_OUTPUT;
    }
    if (!strcmp(event, "OnEndTouch") && out->restores < countof(out->restore_delay)) {
        float delay;
        int n = 0;
        if (sscanf(value, "nojump,ModifySpeed,1,%f,-1%n", &delay, &n) == 1 && n &&
            !value[n] && isfinite(delay) && delay >= 0) {
            out->restore_delay[out->restores++] = delay;
            return MOVE_OUTPUT;
        }
    }
    // Fog, fades, damage filters, and OnTouching (requires a TestTouch input)
    // have no movement effect here. No map output string is ever executed.
    if (!strcmp(value, "!activator,SetDamageFilter,nofall,0,-1") ||
        !strcmp(value, "!activator,SetDamageFilter,fall_damage_filter,0,-1") ||
        !strcmp(value, "!activator,SetFogController,master_fog,0,-1") ||
        !strcmp(value, "intro_fade,Fade,,0,-1") || !strcmp(value, "fade_out,Fade,,0,-1") ||
        (!strcmp(event, "OnTouching") && !strcmp(value, "nojump,ModifySpeed,1,0,-1"))) return INERT_OUTPUT;
    const char prefix[] = "!activator,AddOutput,basevelocity ";
    if (strncasecmp(value, prefix, sizeof prefix - 1)) return UNKNOWN_OUTPUT;
    value += sizeof prefix - 1;
    if (!strcmp(event, "OnStartTouch")) return vector(value, out->enter);
    if (!strcmp(event, "OnEndTouch")) return vector(value, out->leave);
    if (!strcmp(event, "OnJump")) return vector(value, out->jump);
    return UNKNOWN_OUTPUT;
}

static model_t *brush(model_t *models, size_t count, const char *model)
{
    if (!model || *model != '*') return NULL;
    char *end;
    long index = strtol(model + 1, &end, 10);
    if (*end || index <= 0 || (size_t)index >= count || !models[index].funcs.NativeTrace) return NULL;
    return models + index;
}

int motion_parse_entities(char *p, model_t *models, size_t count, const MotionProfile *profile)
{
    struct TriggerMap *map = motion_alloc(sizeof *map);
    motion_context->triggers = map;
    int have_start = 0, teleports = 0;
    while (*(p = skip_white(p))) {
        if (*p++ != '{') return 0;
        char *cls = NULL, *model = NULL, *origin = NULL, *angles = NULL;
        char *target = NULL, *name = NULL, *mode = NULL;
        char *scale = NULL, *solid = NULL;
        char *landmark = NULL, *pushdir = NULL, *hs_angle = NULL;
        int flags = 0, disabled = 0, solidity = 0, bad_output = 0;
        int hmode = -1, vmode = -1, strict = 0;
        float speed = 0, horizontal = 0, vertical = 0;
        Outputs outputs = {0};
        int has_output = 0, post_velocity = 0;
        while (*(p = skip_white(p)) != '}') {
            char *k = quoted(&p);
            char *v = quoted(&p);
            if (!k || !v) return 0;
            if (!strcmp(k, "classname")) cls = v;
            else if (!strcmp(k, "origin")) origin = v;
            else if (!strcmp(k, "angles")) angles = v;
            else if (!strcmp(k, "model")) model = v;
            else if (!strcmp(k, "modelscale")) scale = v;
            else if (!strcmp(k, "solid")) solid = v;
            else if (!strcmp(k, "target")) target = v;
            else if (!strcmp(k, "targetname")) name = v;
            else if (!strcasecmp(k, "VelocityMode")) mode = v;
            else if (!strcmp(k, "landmark")) landmark = v;
            else if (!strcmp(k, "spawnflags")) flags = atoi(v);
            else if (!strcmp(k, "Solidity")) solidity = atoi(v);
            else if (!strcmp(k, "StartDisabled")) disabled = atoi(v);
            else if (!strcmp(k, "pushdir")) pushdir = v;
            else if (!strcmp(k, "speed")) speed = strtof(v, NULL);
            else if (!strcmp(k, "HorizontalSpeedMode")) hmode = atoi(v);
            else if (!strcmp(k, "VerticalSpeedMode")) vmode = atoi(v);
            else if (!strcmp(k, "StrictMode")) strict = atoi(v);
            else if (!strcmp(k, "HorizontalSpeedAngle")) hs_angle = v;
            else if (!strcmp(k, "HorizontalSpeed")) horizontal = strtof(v, NULL);
            else if (!strcmp(k, "VerticalSpeed")) vertical = strtof(v, NULL);
            else if (!strncmp(k, "On", 2)) {
                // Source also uses ESC-delimited connections. Translate
                // only two exact constant velocity policies into data. No
                // scripts, console commands or arbitrary expressions run.
                for (char *s = v; *s; s++) if (*s == 27) *s = ',';
                if (!strcmp(k, "OnStartTouch")) {
                    if (!strcmp(v, "!activator,RunScriptCode,self.SetAbsVelocity(Vector(0 0 0)),0,-1")) {
                        post_velocity = 1;
                        continue;
                    }
                    if (!strcmp(v, "!activator,RunScriptCode,self.SetAbsVelocity(Vector(0 0 self.GetAbsVelocity().z)),0,-1")) {
                        post_velocity = 2;
                        continue;
                    }
                    // Damage filtering, audio and Garden's optional button
                    // lock puzzle are outside collision practice.
                    if (!strcmp(v, "!activator,SetDamageFilter,nodmg,0,-1") ||
                        !strcmp(v, "teleaudiosource,PlaySound,,0,-1") ||
                        !strcmp(v, "fountainaudiosource,PlaySound,,0,-1") ||
                        !strcmp(v, "frogbut2,Lock,,0,-1") || !strcmp(v, "frogbut3,Lock,,0,-1") ||
                        !strcmp(v, "frogbut4,Lock,,0,-1")) continue;
                }
                int status = output(&outputs, k, v);
                if (status == UNKNOWN_OUTPUT) bad_output = 1;
                if (status == MOVE_OUTPUT) has_output = 1;
            }
        }
        p++;
        if (!cls || (profile->strict && bad_output)) return 0;
        int start = !strcmp(cls, "info_player_start") ? 2 :
                    (!strcmp(cls, "info_player_terrorist") || !strcmp(cls, "info_player_counterterrorist"));
        if (start || !strcmp(cls, "info_teleport_destination")) {
            Destination *dest;
            if (start) {
                if (start == 1 && have_start) continue;
                if (have_start == 2) return 0;
                have_start = start;
                dest = &map->spawn;
            } else {
                if (!name || map->destinations == countof(map->exits)) return 0;
                dest = &map->exits[map->destinations++];
                dest->name = name;
            }
            vec3_t angle;
            if (!vector(origin, dest->pos) || !vector(angles, angle)) return 0;
            if (dest == &map->spawn) dest->pos[2] += 1;
            dest->pitch = angle[0];
            dest->yaw = angle[1];
        } else if (!strcmp(cls, "prop_dynamic") || !strcmp(cls, "prop_dynamic_override") ||
                   !strcmp(cls, "prop_physics")) {
            if (profile->strict && (!scale || !solid || strcmp(solid, "6"))) return 0;
            if (solid && !strcmp(solid, "0")) continue;
            if (!model || (solid && strcmp(solid, "6"))) return 0;
            // Other BSPs reference unmounted assets. Preserve Anubis's MDL
            // validation even for its two non-colliding dynamic instances.
            if (!profile->strict && !motion_has_phy(model)) continue;
            model_t *m = motion_prop(model);
            if (!m) return 0;
            if (!m->funcs.NativeTrace) continue;
            if (map->num_solids == countof(map->solids)) return 0;
            physent_t *pe = &map->solids[map->num_solids++];
            pe->model = m;
            pe->info = map->num_solids;
            if (!vector(origin, pe->origin) || !vector(angles, pe->angles)) return 0;
            // SV_SpawnProp + AddEntityToPmove: floor to the wire's 1/16th.
            float factor = scale ? strtof(scale, NULL) : 1;
            if (!(factor > 0 && factor <= 15.9f)) return 0;
            pe->scale = floorf(factor * 16) / 16;
            VectorScale(m->mins, pe->scale, pe->mins);
            VectorScale(m->maxs, pe->scale, pe->maxs);
        } else if ((!strcmp(cls, "func_brush") && (solidity == 2 || (!solidity && !disabled))) ||
                   (!strcmp(cls, "func_tanktrain") && !(flags & 8)) || !strcmp(cls, "func_button")) {
            model_t *m = brush(models, count, model);
            if (!m || map->num_solids == countof(map->solids)) return 0;
            physent_t *pe = &map->solids[map->num_solids++];
            pe->model = m;
            pe->info = map->num_solids;
            pe->scale = 1;
            if (!vector(origin, pe->origin) || (angles && !vector(angles, pe->angles))) return 0;
            VectorCopy(m->mins, pe->mins);
            VectorCopy(m->maxs, pe->maxs);
        } else if (!strcmp(cls, "trigger_teleport") || !strcmp(cls, "trigger_push") ||
                   !strcmp(cls, "trigger_setspeed") || !strcmp(cls, "trigger_multiple")) {
            if (bad_output || disabled || (flags && !(flags & 1))) return 0;
            if (!strcmp(cls, "trigger_multiple") && !has_output) continue;
            model_t *m = brush(models, count, model);
            if (!m || map->count == countof(map->triggers)) return 0;
            Trigger *t = &map->triggers[map->count++];
            t->brush = m;
            t->model_index = m - models;
            if (!vector(origin, t->origin)) return 0;
            if (!strcmp(cls, "trigger_teleport")) {
                if (!target || (flags & 32) || (mode && (mode[0] < '0' || mode[0] > '2' || mode[1]))) return 0;
                if (landmark && (mode || !name || strcmp(name, landmark))) return 0;
                t->landmark = !!landmark;
                t->velocity_mode = mode ? mode[0] - '0' : 0;
                t->post_velocity = post_velocity;
                t->target = target;
                teleports++;
            } else if (!strcmp(cls, "trigger_push")) {
                vec3_t a;
                if (!vector(pushdir, a) || speed <= 0 || flags != 1) return 0;
                AngleVectors(a, t->push, NULL, NULL);
                VectorScale(t->push, speed, t->push);
            } else if (!strcmp(cls, "trigger_setspeed")) {
                vec3_t a;
                // SV trigger_setspeed: SSH_SETDIR / SSV_SET, yaw only,
                // exact absolute velocity each touching tick (new dialect).
                if (hmode != 0 || vmode != 1 || strict || flags != 1 ||
                    !vector(hs_angle, a) || !(horizontal > 0) ||
                    !isfinite(horizontal) || !isfinite(vertical)) return 0;
                a[0] = a[2] = 0;
                AngleVectors(a, t->set_speed, NULL, NULL);
                VectorScale(t->set_speed, horizontal, t->set_speed);
                t->set_speed[2] = vertical;
            } else {
                t->outputs = outputs;
                map->listeners[map->listeners_count++] = t;
                t->edge = map->listeners_count; // one-based; zero means stateless
            }
        }
    }
    for (size_t i = 0; i < map->count; i++) {
        Trigger *t = &map->triggers[i];
        if (!t->target) continue;
        for (size_t j = 0; j < map->destinations; j++)
            if (!strcmp(t->target, map->exits[j].name)) t->exit = &map->exits[j];
        if (!t->exit) return 0;
    }
    return have_start && teleports == profile->teleports && map->count == profile->triggers &&
           map->num_solids == profile->solids && map->destinations == profile->exits;
}

// The checker needs the same named destinations as the desktop, not the
// map's hallway spawn. Use only the already validated map, never a save pose.
int motion_destination(const char *name, float pos[3], float angles[2])
{
    if (!motion_context || !name || !pos || !angles) return 0;
    const struct TriggerMap *map = motion_context->triggers;
    const Destination *found = NULL;
    for (size_t i = 0; i < map->destinations; i++) {
        if (strcasecmp(name, map->exits[i].name)) continue;
        if (found) return 0;
        found = &map->exits[i];
    }
    if (!found) return 0;
    VectorCopy(found->pos, pos);
    angles[0] = found->pitch;
    angles[1] = found->yaw;
    return 1;
}

void motion_spawn(Player *player)
{
    const struct TriggerMap *map = motion_context->triggers;
    memcpy(pmove.physents + 1, map->solids, map->num_solids * sizeof(*map->solids));
    pmove.numphysent = 1 + map->num_solids;
    VectorCopy(map->spawn.pos, player->pos);
    player->yaw = map->spawn.yaw;
    memset(&run, 0, sizeof run);
    run.speedmod = 1;
}

// SV_TriggerJumpEdge sees the last command's pre-move ground and the prior
// touching set. SV_TriggerEndEdge then consumes the last command's absence.
void motion_before_move(void)
{
    const struct TriggerMap *map = motion_context->triggers;
    if (run.was_grounded && !pmove.onground && pmove.velocity[2] > 0) {
        for (size_t i = 0; i < map->listeners_count; i++) {
            const Trigger *t = map->listeners[i];
            if (run.edges[i].inside && !VectorEquals(t->outputs.jump, vec3_origin))
                VectorCopy(t->outputs.jump, run.pending);
        }
    }
    for (size_t i = 0; i < map->listeners_count; i++) {
        const Trigger *t = map->listeners[i];
        Edge *e = &run.edges[i];
        for (size_t j = 0; j < t->outputs.restores; j++) {
            if (e->restore_at[j] && e->restore_at[j] <= run.time + 1e-8) {
                run.speedmod = 1;
                e->restore_at[j] = 0;
            }
        }
        if (e->inside && !e->touched) {
            for (size_t j = 0; j < t->outputs.restores; j++) {
                float delay = t->outputs.restore_delay[j];
                if (!delay) run.speedmod = 1;
                else e->restore_at[j] = run.time + delay;
            }
            e->inside = 0;
            if (!VectorEquals(t->outputs.leave, vec3_origin))
                VectorCopy(t->outputs.leave, run.pending);
            if (t->outputs.disable_on_leave)
                e->enable_at = run.time + t->outputs.enable_delay;
        }
        e->touched = 0;
    }
    run.was_grounded = pmove.onground;
    // SV_BvCssMap selects CS:S pay for both ported booster maps. AddOutput replaces,
    // rather than adds to, an outstanding basevelocity; pay exactly once.
    movevars.maxspeed *= run.speedmod;
    if (!run.armed && !VectorEquals(run.pending, vec3_origin)) {
        float scale = 1 + movevars.ticrate * 0.5f;
        VectorMA(pmove.velocity, scale, run.pending, pmove.velocity);
        VectorClear(run.pending);
    }
    // Continuous push: apply on the next move, drain Z before a new touch.
    run.armed = 0;
    VectorCopy(run.pending, pmove.basevelocity);
    run.pending[2] = 0;
}

static int touches(const Trigger *t)
{
    // World_TouchAllLinks: the final hull, not a centre point or swept segment.
    model_t *m = t->brush;
    vec3_t local;
    VectorSubtract(pmove.origin, t->origin, local);
    for (int k = 0; k < 3; k++) {
        if (local[k] + pmove.player_maxs[k] < m->mins[k] ||
            local[k] + pmove.player_mins[k] > m->maxs[k]) return 0;
    }
    trace_t hit = {0};
    m->funcs.NativeTrace(m, 0, NULL, NULL, local, local, pmove.player_mins,
                         pmove.player_maxs, false, ~0u, &hit);
    return hit.startsolid;
}

int motion_contacts(int32_t *out, int32_t capacity)
{
    if (capacity < run.contact_count || (run.contact_count && !out)) return -1;
    if (run.contact_count) memcpy(out, run.contacts, run.contact_count * sizeof(int32_t));
    return run.contact_count;
}

void motion_after_move(Player *player, const Cmd *cmd)
{
    const struct TriggerMap *map = motion_context->triggers;
    run.contact_count = 0;
    for (size_t i = map->count; i-- > 0;) {
        const Trigger *t = &map->triggers[i];
        Edge *e = t->edge ? &run.edges[t->edge - 1] : NULL;
        if ((e && run.time < e->enable_at) || !touches(t)) continue;
        if (t->exit) {
            if (cmd->noclip && cmd->jump) continue;
            // Retain all matching volumes for diagnostics before the first
            // teleport changes the origin. Only the winning volume fires.
            run.contacts[run.contact_count++] = t->model_index;
            for (size_t j = i; j-- > 0;) {
                const Trigger *other = &map->triggers[j];
                if (other->exit && touches(other))
                    run.contacts[run.contact_count++] = other->model_index;
            }
            pmove.onground = false;
            if (t->landmark) {
                // Tensor2's landmark is the trigger itself. No feet offset,
                // angle snap, carrier cancellation or VelocityMode on a seam.
                VectorSubtract(pmove.origin, t->origin, pmove.origin);
                VectorAdd(t->exit->pos, pmove.origin, pmove.origin);
            } else {
                VectorCopy(t->exit->pos, pmove.origin);
                pmove.origin[2] += 1;
                player->pitch = 0;
                player->yaw = t->exit->yaw;
                if (t->velocity_mode) {
                    if (t->velocity_mode == 1 || pmove.velocity[2] > 0) pmove.velocity[2] = 0;
                    pmove.velocity[0] = pmove.velocity[1] = 0.0f * pmove.velocity[2];
                    VectorClear(run.pending);
                    run.armed = 0;
                } else {
                    // Plain CS:S teleport: snap horizontal speed to exit yaw.
                    vec3_t a = {0, player->yaw, 0}, dir;
                    float hs = sqrtf(pmove.velocity[0]*pmove.velocity[0] + pmove.velocity[1]*pmove.velocity[1]);
                    AngleVectors(a, dir, NULL, NULL);
                    pmove.velocity[0] = dir[0]*hs;
                    pmove.velocity[1] = dir[1]*hs;
                }
            }
            if (t->post_velocity) {
                pmove.velocity[0] = pmove.velocity[1] = 0;
                if (t->post_velocity == 1) pmove.velocity[2] = 0;
            }
            player->teleports++;
            break;
        }
        if (!cmd->noclip && !VectorEquals(t->push, vec3_origin)) {
            VectorCopy(t->push, run.pending);
            run.armed = 1;
        }
        if (!cmd->noclip && !VectorEquals(t->set_speed, vec3_origin))
            VectorCopy(t->set_speed, pmove.velocity);
        if (!e) continue;
        if (!e->inside && t->outputs.enter_speed) run.speedmod = t->outputs.enter_speed;
        if (!e->inside && !VectorEquals(t->outputs.enter, vec3_origin))
            VectorCopy(t->outputs.enter, run.pending);
        e->inside = e->touched = 1;
    }
    run.time += cmd->dt;
}
