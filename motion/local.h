// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include <stddef.h>

// The pinned file is checked in memory before passing any bytes to the plugin.
// The plugin has no allocator context argument. Only the main thread may
// temporarily redirect it while building an unpublished collision world.
struct MotionMap {
    struct allocation *data;
    struct TriggerMap *triggers;
    model_t *world;
};
extern struct MotionMap *motion_context;
void *motion_alloc(size_t bytes);
void motion_sha256(const unsigned char *bytes, size_t n, unsigned char out[32]);
void motion_free_map(struct MotionMap *map);
// Import invariants are data, not per-map paths through the simulation.
typedef struct {
    size_t teleports, triggers, exits, solids, static_hulls;
    int strict; // original reference map: every prop and output is required
} MotionProfile;
model_t *motion_load_map(qbyte *bytes, size_t length, const MotionProfile *profile);
model_t *motion_prop(const char *name);
int motion_parse_entities(char *p, model_t *models, size_t count, const MotionProfile *profile);
int motion_has_phy(const char *name);
#ifdef FTEPLUGIN
plugfsfuncs_t *motion_open_props(const qbyte *bytes, size_t n, plugmodfuncs_t *collision);
void motion_close_props(void);
#else
#include "bridge.h"
void *motion_event_state(size_t *bytes);
void motion_spawn(Player *player);
int motion_events_idle(void);
void motion_before_move(void);
void motion_after_move(Player *player, const Cmd *cmd);
#endif
