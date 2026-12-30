// SPDX-License-Identifier: GPL-2.0-or-later
// Embedded-only assets and FTE collision. Never mount a game directory or extract files.
#include <zip.h>
#define Length MDL_Length
#define CrossProduct MDL_CrossProduct
#include "hl2/mod_hl2.c"
#include "com_bih.h"
#include "local.h"

static zip_t *pak;
// Distinct colliders per BSP, not the number of prop instances.
static model_t *models[16];
static size_t model_count;

static void *read_entry(const char *path, size_t *size)
{
    zip_stat_t info;
    if (zip_stat(pak, path, ZIP_FL_NOCASE, &info) || !info.size || info.size > (1u << 20)) return NULL;
    zip_file_t *file = zip_fopen_index(pak, info.index, 0);
    if (!file) return NULL;
    void *data = malloc(info.size);
    int read = data && zip_fread(file, data, info.size) == (zip_int64_t)info.size;
    if (zip_fclose(file) || !read) {
        free(data);
        return NULL;
    }
    *size = info.size;
    return data;
}

static void strip_extension(const char *path, char *out, int capacity)
{
    Q_strlcpy(out, path, capacity);
    char *dot = strrchr(out, '.');
    if (dot) *dot = 0;
}

static int locate(const char *path, unsigned flags, struct flocation_s *loc)
{
    return zip_name_locate(pak, path, ZIP_FL_NOCASE) >= 0;
}

static const char *extension(const char *name, const char *ignore)
{
    const char *dot = strrchr(name, '.');
    return dot ? dot : "";
}

// Mod_LoadHL2Model falls back to its render mesh when an existing .phy is
// rejected (Demise's firs). Only these pinned, rigid bind poses are supported.
static int rigid_mesh(model_t *m, hl2mdlheader_t *header)
{
    if (!(header->flags & HL2MDL_STATIC_PROP) || header->num_bones > 1) return 0;
    hl2parsecontext_t ctx = { .mod = m, .header = header, .rigid = true };
    char path[MAX_QPATH];
    size_t nv = 0, ni = 0;
    strip_extension(m->name, path, sizeof path);
    Q_strncatz(path, ".vvd", sizeof path);
    void *verts = read_entry(path, &nv);
    strip_extension(m->name, path, sizeof path);
    Q_strncatz(path, ".dx90.vtx", sizeof path);
    void *indexes = read_entry(path, &ni);
    int ok = verts && indexes && Mod_HL2_LoadVVD(&ctx, verts, nv) &&
             Mod_HL2_LoadVTX(&ctx, indexes, ni) && m->meshinfo;
    free(verts);
    free(indexes);
    if (ok) BIH_BuildAlias(m, m->meshinfo);
    return ok;
}

plugfsfuncs_t *motion_open_props(const qbyte *bytes, size_t n, plugmodfuncs_t *collision)
{
    static plugfsfuncs_t files = { .LoadFile = read_entry, .LocateFile = locate, .GetExtension = extension };
    zip_source_t *source = zip_source_buffer_create(bytes, n, 0, NULL);
    if (!source) return NULL;
    pak = zip_open_from_source(source, ZIP_RDONLY, NULL);
    if (!pak) {
        zip_source_free(source);
        return NULL;
    }
    model_count = 0;
    modfuncs = collision;
    modfuncs->StripExtension = strip_extension;
    filefuncs = fsfuncs = &files;
    return filefuncs;
}

void motion_close_props(void)
{
    zip_discard(pak);
    pak = NULL;
}

int motion_has_phy(const char *name)
{
    char phy[MAX_QPATH];
    strip_extension(name, phy, sizeof phy);
    Q_strncatz(phy, ".phy", sizeof phy);
    return zip_name_locate(pak, phy, ZIP_FL_NOCASE) >= 0;
}

model_t *motion_prop(const char *name)
{
    for (size_t i = 0; i < model_count; i++)
        if (!strcmp(name, models[i]->name)) return models[i];
    if (model_count == countof(models)) return NULL;
    size_t size;
    hl2mdlheader_t *header = read_entry(name, &size);
    if (!header || size < sizeof(*header) || memcmp(header, "IDST", 4)) {
        free(header);
        return NULL;
    }
    model_t *m = motion_alloc(sizeof *m);
    Q_strlcpy(m->name, name, sizeof m->name);
    m->type = mod_alias;
    m->loadstate = MLS_LOADED;
    VectorCopy(header->mins, m->mins);
    VectorCopy(header->maxs, m->maxs);
    for (int i = 0; i < 3; i++) {
        if (!isfinite(m->mins[i]) || !isfinite(m->maxs[i]) || m->mins[i] > m->maxs[i]) {
            free(header);
            return NULL;
        }
    }
    m->radius = RadiusFromBounds(m->mins, m->maxs);
    if (!motion_has_phy(name)) {
        // hl2_propcollision_nophy 0: never substitute a mesh for a missing PHY.
        free(header);
        models[model_count++] = m;
        return m;
    }
    galiasinfo_t *mesh = Mod_PHY_StaticCollisionMesh(m, 1, filefuncs, modfuncs, FTECONTENTS_BODY);
    if (mesh) {
        BIH_BuildAlias(m, mesh);
        // Mover 17+ uses convex pieces for swept boxes, keeping the triangle
        // tree above for points and as the engine's rejected-piece fallback.
        VBSP_MDLVPhysAlt(m);
    } else if (!rigid_mesh(m, header)) {
        free(header);
        return NULL;
    }
    free(header);
    models[model_count++] = m;
    return m;
}
