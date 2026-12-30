// SPDX-License-Identifier: GPL-2.0-or-later
// Single-threaded, one loaded map. No console, model streaming or heightmaps.
#include <stddef.h>
#include <stdarg.h>
#include "quakedef.h"
#include "local.h"

#define ENABLED { .ival = 1, .value = 1, .string = "1" }
cvar_t pm_physentcull = ENABLED, pm_rotatedboxhulls = ENABLED;
cvar_t pm_trisoup_bevels = ENABLED, r_meshpitch = ENABLED, r_meshroll = ENABLED;
cvar_t pm_dispprobe, pm_ladderprobe, pm_portalcsg_scanall, pm_skipent_portals;
cvar_t bih_tracecache; // no reuse of model pointers across restarts

cvar_t *Cvar_Get2(const char *name, const char *value, int flags,
                  const char *description, const char *group)
{
    static cvar_t prop_collision = ENABLED;
    if (strcmp(name, "sv_prop_collision")) Sys_Error("Unknown cvar %s", name);
    return &prop_collision;
}

void Con_Printf(const char *format, ...)
{
    va_list args;
    va_start(args, format);
    vfprintf(stderr, format, args);
    va_end(args);
}

void Con_DPrintf(const char *format, ...) {}
void Con_ThrottlePrintf(float *timer, int level, const char *format, ...) {}

void Sys_Error(const char *format, ...)
{
    va_list args;
    va_start(args, format);
    vfprintf(stderr, format, args);
    va_end(args);
    abort();
}

qboolean Q_snprintfz(char *dst, size_t n, const char *format, ...)
{
    va_list args;
    va_start(args, format);
    int count = vsnprintf(dst, n, format, args);
    va_end(args);
    return count < 0 || (size_t)count >= n;
}

void Q_strlcpy(char *dst, const char *src, int n)
{
    if (n > 0) snprintf(dst, (size_t)n, "%s", src);
}

void Q_strlcat(char *dst, const char *src, int n)
{
    if (n <= 0) return;
    size_t used = strnlen(dst, n);
    if (used < (size_t)n) Q_strlcpy(dst + used, src, n - used);
}

#undef Q_strncpyz
void Q_strncpyz(char *dst, const char *src, int n) { Q_strlcpy(dst, src, n); }

void *BZ_Malloc(size_t n)
{
    void *p = calloc(1, n ? n : 1);
    if (!p) Sys_Error("Out of memory loading collision data\n");
    return p;
}

void BZ_Free(void *ptr) { free(ptr); }

struct allocation { struct allocation *next; max_align_t data[]; };
struct MotionMap *motion_context;

void *motion_alloc(size_t n)
{
    if (n > SIZE_MAX - sizeof(struct allocation)) Sys_Error("Oversized map allocation\n");
    struct allocation *b = BZ_Malloc(sizeof(*b) + n);
    b->next = motion_context->data;
    motion_context->data = b;
    return b->data;
}

void *ZG_Malloc(zonegroup_t *group, size_t n) { return motion_alloc(n); }

void motion_free_map(struct MotionMap *map)
{
    if (!map) return;
    while (map->data) {
        struct allocation *b = map->data;
        map->data = b->next;
        free(b);
    }
    free(map);
}

model_t *Mod_LoadModel(model_t *mod, enum mlverbosity_e verbosity)
{
    Sys_Error("Unexpected model load during brush trace\n");
}

unsigned int Heightmap_PointContents(model_t *m, const vec3_t axis[3], const vec3_t pos)
{
    Sys_Error("Unexpected heightmap in VBSP\n");
}

qboolean Heightmap_Trace(model_t *m, int hull, const framestate_t *frame,
                         const vec3_t axis[3], const vec3_t start, const vec3_t end,
                         const vec3_t mins, const vec3_t maxs, qboolean capsule,
                         unsigned mask, trace_t *trace)
{
    Sys_Error("Unexpected heightmap in VBSP\n");
}
