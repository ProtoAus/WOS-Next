// SPDX-License-Identifier: GPL-2.0-or-later
// Build the HL2 plugin's collision loader in its original compilation context.
// Rename its private replacements for functions also defined by mathlib.c.
#include <lzma.h>
#define VectorNormalize2 VBSP_VectorNormalize2
#define vec3_origin VBSP_vec3_origin
#define BoxOnPlaneSide VBSP_BoxOnPlaneSide
#define Sys_Errorf Sys_Error
#include "hl2/mod_vbsp.c"
#include "local.h"

static void *group_alloc(struct zonegroup_s *group, size_t n)
{
    return motion_alloc(n);
}

// All model groups share the map lifetime, including a rejected hull.
static void defer_group_free(struct zonegroup_s *group) {}

static plugcorefuncs_t core = {
    .Malloc = malloc, .Free = free, .Realloc = realloc,
    .GMalloc = group_alloc, .GFreeAll = defer_group_free
};
plugcorefuncs_t *plugfuncs = &core;
static plugmodfuncs_t collision = {
    .ClipPlaneToBrush = Fragment_ClipPlaneToBrush, .BIH_Build = BIH_Build
};

static qbyte *unpack(const qbyte *bytes, size_t length, vlump_t *l, qbyte *out)
{
    if (l->fileofs > length || l->filelen > length - l->fileofs || !l->filelen)
        return NULL;
    const qbyte *src = bytes + l->fileofs;
    unsigned size = l->fourcc ? l->fourcc : l->filelen;
    if (size > 16 * 1024 * 1024)
        return NULL;
    if (!out) out = motion_alloc(size + 1);
    if (!l->fourcc) {
        memcpy(out, src, size);
    } else {
        if (l->filelen < 17 || memcmp(src, "LZMA", 4))
            return NULL;
        // Valve stores the properties after two 32-bit lengths. These streams
        // can omit the end marker: use the exact uncompressed lump size.
        lzma_filter filters[] = {{ .id = LZMA_FILTER_LZMA1EXT }, { .id = LZMA_VLI_UNKNOWN }};
        if (lzma_properties_decode(filters, NULL, src + 12, 5) != LZMA_OK)
            return NULL;
        lzma_options_lzma *opts = filters[0].options;
        opts->ext_flags = LZMA_LZMA1EXT_ALLOW_EOPM;
        lzma_set_ext_size(*opts, size);
        size_t inpos = 17, outpos = 0;
        lzma_ret status = lzma_raw_buffer_decode(filters, NULL, src, &inpos,
                                                  l->filelen, out, &outpos, size);
        lzma_filters_free(filters, NULL);
        if (status != LZMA_OK || outpos != size)
            return NULL;
    }
    l->fileofs = 0;
    l->filelen = size;
    return out;
}

static qbyte *decode(const qbyte *bytes, size_t length, vlump_t *l)
{
    return unpack(bytes, length, l, NULL);
}

// Two plugin readers need multiple lumps relative to the same base. Leave
// space for a terminating NUL after the entity text and align the second.
static qbyte *unpack_pair(const qbyte *bytes, size_t length, vlump_t *a, vlump_t *b)
{
    size_t n = a->fourcc ? a->fourcc : a->filelen;
    size_t m = b->fourcc ? b->fourcc : b->filelen;
    if (n > 16*1024*1024 || m > 16*1024*1024) return NULL;
    size_t offset = (n + 4) & ~(size_t)3;
    qbyte *base = motion_alloc(offset + m);
    if (!unpack(bytes, length, a, base) || !unpack(bytes, length, b, base + offset))
        return NULL;
    b->fileofs = offset;
    return base;
}

static int displacements(model_t *m, qbyte *bytes, size_t length, vlump_t *lumps)
{
    vlump_t *info = lumps + VLUMP_DISP_INFO, *verts = lumps + VLUMP_DISP_VERTS;
    if (!info->filelen) return !verts->filelen;
    static cvar_t enabled = { .value = 1, .ival = 1 };
    hl2_displacement_scale = hl2_dispwinding = &enabled;
    vlump_t *v = lumps + VLUMP_VERTEXES, *e = lumps + VLUMP_EDGES, *s = lumps + VLUMP_SURFEDGES;
    qbyte *vertices = decode(bytes, length, v), *edges = decode(bytes, length, e);
    qbyte *surfedges = decode(bytes, length, s);
    if (!vertices || !edges || !surfedges || !VBSP_LoadVertexes(m, vertices, v) ||
        !VBSP_LoadEdges(m, edges, e) || !VBSP_LoadSurfedges(m, surfedges, s)) return 0;

    // Only face geometry, side and mesh counts are needed by the FTE grid
    // builder. Texture coordinates go unused; no lights or materials loaded.
    vlump_t *f = lumps + (lumps[VLUMP_FACES_HDR].filelen ? VLUMP_FACES_HDR : VLUMP_FACES_LDR);
    hl2dface_t *faces = (void *)decode(bytes, length, f);
    qbyte *base = unpack_pair(bytes, length, info, verts);
    if (!faces || !base || f->version != 1 || f->filelen % sizeof(*faces) ||
        info->version || info->filelen % sizeof(hl2ddisplacement_t)) return 0;
    size_t n = f->filelen / sizeof(*faces);
    vbspinfo_t *prv = m->meshinfo;
    m->numsurfaces = n;
    m->surfaces = motion_alloc(n * sizeof(*m->surfaces));
    prv->surfdisp = motion_alloc(n * sizeof(*prv->surfdisp));
    mtexinfo_t *tex = motion_alloc(sizeof(*tex));
    hl2ddisplacement_t *d = (void *)base;
    for (size_t i = 0; i < info->filelen / sizeof(*d); i++) {
        unsigned fi = d[i].faceidx;
        if (fi >= n || d[i].power < 2 || d[i].power > 4 || d[i].firstvert < 0) return 0;
        size_t width = (1u << d[i].power) + 1;
        if (d[i].firstvert + width*width > verts->filelen / sizeof(hl2displacementvert_t)) return 0;
        msurface_t *surf = m->surfaces + fi;
        if (faces[fi].numedges != 4 || faces[fi].firstedge < 0 ||
            (size_t)faces[fi].firstedge + 4 > m->numsurfedges) return 0;
        surf->firstedge = faces[fi].firstedge;
        surf->numedges = 4;
        if (faces[fi].side) surf->flags |= SURF_PLANEBACK;
        surf->texinfo = tex;
        surf->mesh = motion_alloc(sizeof(*surf->mesh));
    }
    return VBSP_LoadDisplacements(m, base, lumps);
}

// VBSP_VPhysSolids only reads braces and quoted keys/values on these pins.
static char *token(const char *p, char *out, size_t cap, enum com_tokentype_e *type)
{
    p += strspn(p, " \t\r\n");
    if (!*p || !cap) return NULL;
    int quoted = *p == '"';
    if (quoted) p++;
    const char *end = quoted ? strchr(p, '"') : p + 1;
    if (!end) return NULL;
    size_t n = (size_t)(end - p) < cap ? (size_t)(end - p) : cap - 1;
    memcpy(out, p, n);
    out[n] = 0;
    return (char *)end + quoted;
}
static plugcmdfuncs_t parser = { .ParseToken = token };
plugcmdfuncs_t *cmdfuncs = &parser;

static char *brush_solids(model_t *world, size_t count, qbyte *bytes, size_t length, vlump_t *lumps)
{
    vlump_t *p = lumps + VLUMP_PHYSCOLLIDE;
    qbyte *base = unpack_pair(bytes, length, lumps + VLUMP_ENTITIES, p);
    if (!base) return NULL;
    size_t *sizes;
    const qbyte **solids = VBSP_VPhysSolids(base, p->fileofs + p->filelen, lumps, count, &sizes);
    if (!solids) return NULL;
    for (size_t i = 1; i < count; i++)
        if (solids[i]) VBSP_VPhysAlt(world + i, solids[i], sizes[i]);
    free(sizes);
    free(solids);
    return (char *)base;
}

// Supported maps use the classic compressed sprp v6/v10 layouts. The
// directory length is decoded length, not how much compressed input remains.
static int static_props(qbyte *bytes, size_t length, vlump_t *l, sprphdr_t *hdr)
{
    if (l->fileofs > length || l->filelen > length - l->fileofs || l->filelen < 4) return 0;
    hlgamelumpheader_t *g = (void *)(bytes + l->fileofs);
    if (g->count > (l->filelen - 4) / sizeof(*g->sl)) return 0;
    size_t end = l->fileofs + l->filelen;
    for (size_t i = 0; i < g->count; i++) {
        if (g->sl[i].id != 0x73707270) continue;
        int version = g->sl[i].version;
        if ((version != 6 && version != 10) || g->sl[i].flags != 1 || g->sl[i].ofs >= end) return 0;
        vlump_t sub = { .fileofs = g->sl[i].ofs, .filelen = end - g->sl[i].ofs, .fourcc = g->sl[i].len };
        qbyte *data = decode(bytes, length, &sub);
        size_t stride = version == 6 ? 64 : 72;
        return data && VBSP_ParseSprpHeader(data, sub.filelen, 2, stride, hdr) && hdr->stride == stride;
    }
    return 0;
}

extern void QDECL AngleVectors(const vec3_t angles, vec3_t forward, vec3_t right, vec3_t up);

// Collision-only subset of VBSP_BuildBIHMain. Maintain its leaf order, NOHULL
// mask and winding tags. Static hulls get world-space bevels, not dynamic boxes.
static int build_world(model_t *world, qbyte *bytes, size_t length, vlump_t *game, size_t expected_hulls)
{
    sprphdr_t hdr;
    if (!static_props(bytes, length, game, &hdr)) return 0;
    vbspinfo_t *prv = world->meshinfo;
    cmodel_t *sub = prv->cmodels;
    size_t n = sub->num_brushes + hdr.numprops;
    for (size_t i = 0; i < prv->numdisplacements; i++) n += prv->displacements[i].numindexes / 3;
    struct bihleaf_s *leaves = calloc(n, sizeof(*leaves)), *l = leaves;
    if (!leaves) return 0;
    for (size_t i = 0; i < sub->num_brushes; i++, l++) {
        q2cbrush_t *b = prv->brushes + sub->firstbrush + i;
        VBSP_BrushLeaf(prv, l, sub->firstbrush + i);
        l->data.contents = b->contents;
        VectorCopy(b->absmins, l->mins);
        VectorCopy(b->absmaxs, l->maxs);
    }
    for (size_t i = 0; i < prv->numdisplacements; i++) {
        dispinfo_t *d = prv->displacements + i;
        unsigned contents = d->contents;
        if (d->collflags & DISPSURF_NOHULL_COLL)
            contents &= ~(FTECONTENTS_SOLID | Q2CONTENTS_WINDOW | FTECONTENTS_PLAYERCLIP |
                          FTECONTENTS_MONSTERCLIP | FTECONTENTS_BODY | FTECONTENTS_CORPSE);
        for (size_t j = 0; j < d->numindexes; j += 3, l++) {
            index_t *v = d->cidx + j;
            l->type = d->cidx != d->idx ? BIH_TRIANGLE_REWOUND : BIH_TRIANGLE;
            l->data.tri.xyz = d->xyz;
            l->data.tri.indexes = v;
            l->data.contents = contents;
            VectorCopy(d->xyz[v[0]], l->mins);
            VectorCopy(d->xyz[v[0]], l->maxs);
            AddPointToBounds(d->xyz[v[1]], l->mins, l->maxs);
            AddPointToBounds(d->xyz[v[2]], l->mins, l->maxs);
        }
    }
    size_t used = 0, solid = 0;
    struct vbsp_phypieces_s *cache = motion_alloc(hdr.nummodels * sizeof(*cache));
    int ok = 0;
    for (size_t i = 0; i < hdr.numprops; i++) {
        const qbyte *prop = hdr.prop + i * hdr.stride;
        if (!prop[30]) continue;
        unsigned model = prop[24] | (prop[25] << 8);
        if (prop[30] != 6 || model >= hdr.nummodels) goto done;
        const char *name = (const char *)hdr.modelref + model * 128;
        if (!memchr(name, 0, 128)) goto done;
        if (!motion_has_phy(name)) continue;
        model_t *m = motion_prop(name);
        if (!m || !m->funcs.NativeTrace || !m->funcs.NativeContents) goto done;
        struct bihtransform_s *tr = motion_alloc(sizeof(*tr));
        vec3_t angles;
        memcpy(tr->origin, prop, sizeof(vec3_t));
        memcpy(angles, prop + 12, sizeof(vec3_t));
        AngleVectors(angles, tr->axis[0], tr->axis[1], tr->axis[2]);
        VectorNegate(tr->axis[1], tr->axis[1]);
        struct vbsp_phypieces_s *pc = VBSP_PhyPieces(cache, &used, m);
        if (pc->ok) {
            tr->phyfix = pc->wrapped;
            VBSP_PhyBrushesT(world, tr, &pc->old, 0, NULL, &tr->phybrushes, &tr->numphybrushes, NULL);
            if (pc->wrapped && pc->fix.numledges)
                VBSP_PhyBrushesT(world, tr, &pc->fix, 0, NULL, &tr->phyfixbrushes, &tr->numphyfixbrushes, NULL);
        }
        l->type = BIH_MODEL;
        l->data.mesh.model = m;
        l->data.mesh.tr = tr;
        l->data.contents = ~0u;
        for (int k = 0; k < 3; k++) {
            l->mins[k] = tr->origin[k] - m->radius;
            l->maxs[k] = tr->origin[k] + m->radius;
        }
        l++;
        solid++;
    }
    if (solid != expected_hulls) goto done;
    BIH_Build(world, leaves, l - leaves);
    ok = 1;
done:
    for (size_t i = 0; i < used; i++) {
        free(cache[i].old.xyz); free(cache[i].old.idx); free(cache[i].old.ledgestart);
        free(cache[i].fix.xyz); free(cache[i].fix.idx); free(cache[i].fix.ledgestart);
    }
    free(leaves);
    return ok;
}

model_t *motion_load_map(qbyte *bytes, size_t length, const MotionProfile *profile)
{
    dvbspheader_t h;
    if (length < sizeof h) return NULL;
    memcpy(&h, bytes, sizeof h);
    if (memcmp(bytes, "VBSP", 4) || h.version != 20)
        return NULL;

    modfuncs = &collision;
    vbsp_tail1713 = vbsp_tail1748 = vbsp_tail1812 = true;
    vbspinfo_t *prv = motion_alloc(sizeof *prv);
    prv->bspversion = h.version;
    // Default hl2_contents_remap entries used by these pins.
    prv->contentsremap[0] = FTECONTENTS_SOLID;
    prv->contentsremap[1] = FTECONTENTS_WINDOW;
    prv->contentsremap[3] = FTECONTENTS_PLAYERCLIP | FTECONTENTS_MONSTERCLIP;
    prv->contentsremap[5] = FTECONTENTS_WATER;
    prv->contentsremap[8] = 1u << 8;
    prv->contentsremap[15] = Q2CONTENTS_AREAPORTAL;
    prv->contentsremap[16] = FTECONTENTS_PLAYERCLIP;
    prv->contentsremap[17] = FTECONTENTS_MONSTERCLIP;
    prv->contentsremap[27] = FTECONTENTS_DETAIL;
    prv->contentsremap[28] = Q2CONTENTS_TRANSLUCENT;
    prv->contentsremap[29] = FTECONTENTS_LADDER;

    vlump_t *ml = &h.lumps[VLUMP_MODELS];
    qbyte *md = decode(bytes, length, ml);
    if (!md || ml->filelen % sizeof(q2dmodel_t)) return NULL;
    size_t models = ml->filelen / sizeof(q2dmodel_t);
    model_t *world = motion_alloc(models * sizeof *world);
    world->meshinfo = prv;
    // LoadLeafs indexes marksurfaces but collision doesn't read face pointers.
    world->marksurfaces = motion_alloc(65536 * sizeof(*world->marksurfaces));
    ClearBounds(world->mins, world->maxs);
    struct {
        int index;
        qboolean (*load)(model_t *, qbyte *, vlump_t *);
    } jobs[] = {
        { VLUMP_PLANES, VBSP_LoadPlanes }, { VLUMP_TEXINFO, VBSP_LoadSurfaces },
        { VLUMP_BRUSHSIDES, VBSP_LoadBrushSides }, { VLUMP_BRUSHES, VBSP_LoadBrushes },
        { VLUMP_LEAFBRUSHES, VBSP_LoadLeafBrushes }, { VLUMP_LEAFS, NULL },
        { VLUMP_NODES, VBSP_LoadNodes }
    };
    for (size_t i = 0; i < countof(jobs); i++) {
        vlump_t *l = &h.lumps[jobs[i].index];
        qbyte *data = decode(bytes, length, l);
        if (!data || !(jobs[i].load ? jobs[i].load(world, data, l) :
                       VBSP_LoadLeafs(world, data, l, h.version)))
            return NULL;
    }
    if (!VBSP_LoadSubmodels(world, md, ml) || (size_t)prv->numcmodels != models)
        return NULL;
    if (!displacements(world, bytes, length, h.lumps)) return NULL;
    for (size_t i = 0; i < models; i++) {
        model_t *m = world + i;
        cmodel_t *bm = &prv->cmodels[i];
        m->fromgame = fg_new;
        m->type = mod_brush;
        m->engineflags |= MDLF_SOURCEBSP; // box traces use geometric plane selection
        m->rootnode = bm->headnode;
        m->loadstate = MLS_LOADED;
        m->meshinfo = prv;
        VectorCopy(bm->mins, m->mins);
        VectorCopy(bm->maxs, m->maxs);
        if (i && bm->num_brushes) VBSP_BuildBIHSubmodel(m, i);
    }
    char *entities = brush_solids(world, models, bytes, length, h.lumps);
    if (!entities) return NULL;
    vlump_t *zip = &h.lumps[VLUMP_ZIPFILE];
    if (zip->fileofs > length || zip->filelen > length - zip->fileofs) return NULL;
    filefuncs = motion_open_props(bytes + zip->fileofs, zip->filelen, modfuncs);
    if (!filefuncs) return NULL;
    int ok = build_world(world, bytes, length, &h.lumps[VLUMP_GAMELUMP], profile->static_hulls) &&
             motion_parse_entities(entities, world, models, profile);
    world->funcs.PointContents = VBSP_PointContents;
    motion_close_props();
    return ok ? world : NULL;
}
