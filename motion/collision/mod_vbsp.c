// SPDX-License-Identifier: GPL-2.0-or-later
// From ProtoAus/ftequakers at 361f1464b, plugins/hl2/mod_vbsp.c: the parts that the timed maps' collision needs.
// Cut down on 2026-12-30.
/*
This program is free software; you can redistribute it and/or
modify it under the terms of the GNU General Public License
as published by the Free Software Foundation; either version 2
of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.

See the GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program; if not, write to the Free Software
Foundation, Inc., 59 Temple Place - Suite 330, Boston, MA  02111-1307, USA.
*/

#include "plugin.h"
#include "quakedef.h"

//what Source's light traces stop at, before movement's contents remap drops MOVEABLE.
#define VBSP_MASK_LIGHTOPAQUE (0x00000001u|0x00000080u|0x00004000u)

#include "glquake.h"

#include "prop_screen_fade.h"
#include "com_mesh.h"
#include "com_bih.h"
#include "vbsp_model_lamps.h"

static plugfsfuncs_t		*filefuncs;
static plugmodfuncs_t		*modfuncs;
static plugthreadfuncs_t	*threadfuncs;
static plugparallelfuncs_t	*parallelfuncs;	//FTESurf Patch 2719: NULL on an older exe

#define Q_strncpyz Q_strlcpy
float VectorNormalize2(const vec3_t in,vec3_t out) {float l = sqrt(DotProduct(in,in)); if (l) l = 1.0/l; VectorScale(in,l,out); return l;}
#define VectorNormalize(v) VectorNormalize2(v,v)

vec3_t vec3_origin;

#define	MAX_VBSP_AREAS		MAX_Q2MAP_AREAS

static cvar_t *hl2_displacement_scale;

cvar_t *hl2_skinfallback;		//FTESurf Patch 234: read by Mod_LoadHL2Model in mod_hl2.c, registered here with the rest

qboolean Mod_PHY_ConvexPieces (model_t *mod, plugfsfuncs_t *phy_filefuncs,
                               plugmodfuncs_t *phy_modfuncs, vecV_t **xyz,
                               index_t **idx, size_t **ledgestart, size_t *numledges,
                               int fixed, qboolean *wrapped);	//FTESurf Patch 764, 888

qboolean Mod_PHY_SolidPieces (const qbyte *solid, size_t len, vecV_t **xyz, index_t **idx,
                              size_t **ledgestart, size_t *numledges, int **ledgedata);	//FTESurf Patch 1713

/*FTESurf Patch 318 -- see the note above VBSP_FindBevels.  Up here because
  VBSP_LoadBrushes resets the counters and sits well above the generator. */
static cvar_t *hl2_brushbevels;
static volatile int vbsp_stat_bevelbrushes;	//brushes that gained at least one plane
static volatile int vbsp_stat_bevelplanes;	//planes added in total
static volatile int vbsp_stat_bevelfull;	//brushes left alone for want of room

static cvar_t *hl2_dispwinding;	//FTESurf Patch 256

void AddPointToBounds (const vec3_t v, vec3_t mins, vec3_t maxs)
{
	int		i;
	vec_t	val;

	for (i=0 ; i<3 ; i++)
	{
		val = v[i];
		if (val < mins[i])
			mins[i] = val;
		if (val > maxs[i])
			maxs[i] = val;
	}
}

void ClearBounds (vec3_t mins, vec3_t maxs)
{
	mins[0] = mins[1] = mins[2] = FLT_MAX;
	maxs[0] = maxs[1] = maxs[2] = -FLT_MAX;
}

#define Host_Error Sys_Errorf

enum hllumps_e
{	//note how this order matches q1 so well...
	//and yet the format is disturbingly similar to q2... huh... :P
	VLUMP_ENTITIES		= LUMP_ENTITIES,
	VLUMP_PLANES		= LUMP_PLANES,
	VLUMP_TEXTURES		= LUMP_TEXTURES,
	VLUMP_VERTEXES		= LUMP_VERTEXES,
	VLUMP_VISIBILITY	= LUMP_VISIBILITY,
	VLUMP_NODES			= LUMP_NODES,
	VLUMP_TEXINFO		= LUMP_TEXINFO,
	VLUMP_FACES_LDR		= LUMP_FACES,
	VLUMP_LIGHTING_LDR	= LUMP_LIGHTING,
	VLUMP_OCCLUSION		= 9,	//FTESurf Patch 2819: func_occluder (vbsp_occluders.h)
	VLUMP_LEAFS			= LUMP_LEAFS,
//	VLUMP_FOO			= 11,//LUMP_MARKSURFACES
	VLUMP_EDGES			= LUMP_EDGES,
	VLUMP_SURFEDGES		= LUMP_SURFEDGES,
	VLUMP_MODELS		= LUMP_MODELS,
	VLUMP_WORLDLIGHTS_LDR = 15,	//FTESurf Patch 302: vlightrec_t[], the direct lights VRAD used. See VBSP_LoadWorldLights.
	VLUMP_LEAFFACES		= 16,
	VLUMP_LEAFBRUSHES	= 17,
	VLUMP_BRUSHES		= 18,
	VLUMP_BRUSHSIDES	= 19,
	VLUMP_AREAS			= 20,
	VLUMP_AREAPORTALS	= 21,
//	VLUMP_FOO			= 22,
//	VLUMP_FOO			= 23,
//	VLUMP_FOO			= 24,
//	VLUMP_FOO			= 25,
	VLUMP_DISP_INFO		= 26,
//	VLUMP_FOO			= 27,
//	VLUMP_FOO			= 28,
	VLUMP_PHYSCOLLIDE	= 29,	//FTESurf Patch 1713: the models' physics shapes (VBSP_VPhysSolids)
	VLUMP_VERTNORMALS	= 30,	//FTESurf Patch 1023: VRAD's smoothed vertex normals...
	VLUMP_VERTNORMALINDICES = 31,	//...one index per face vertex, faces in lump order
	VLUMP_DISP_LMALPHA	= 32,
	VLUMP_DISP_VERTS	= 33,
	VLUMP_DISP_LMCOORDS	= 34,
	VLUMP_GAMELUMP		= 35,
	VLUMP_LEAFWATERDATA	= 36,	//FTESurf Patch 1013: a water volume's surface texinfo
//	VLUMP_FOO			= 37,
//	VLUMP_FOO			= 38,
//	VLUMP_FOO			= 39,

	VLUMP_ZIPFILE		= 40,
	VLUMP_AREAPORTALVERTS = 41,
	VLUMP_CUBEMAPS		= 42,	//FTESurf Build 13: env_cubemap origins + face size
	VLUMP_STRINGDATA	= 43,
	VLUMP_STRINGOFFSETS	= 44,
	VLUMP_OVERLAYS		= 45,	//FTESurf: baked info_overlay decals. See VBSP_LoadEntities.
//	VLUMP_FOO			= 46,
//	VLUMP_FOO			= 47,
	VLUMP_DISP_TRIFLAGS	= 48,
//	VLUMP_FOO			= 49,
//	VLUMP_FOO			= 50,
	VLUMP_LEAFLIGHTI_HDR= 51,	//indexes into VLUMP_LEAFLIGHTV_HDR, two shorts per leaf.
	VLUMP_LEAFLIGHTI_LDR= 52,
	VLUMP_LIGHTING_HDR	= 53,
	VLUMP_WORLDLIGHTS_HDR = 54,	//FTESurf Patch 302
	VLUMP_LEAFLIGHTV_HDR= 55,
	VLUMP_LEAFLIGHTV_LDR= 56,
//	VLUMP_FOO			= 57,
	VLUMP_FACES_HDR		= 58,
//	VLUMP_FOO			= 59,
//	VLUMP_FOO			= 60,
//	VLUMP_FOO			= 61,
//	VLUMP_FOO			= 62,
//	VLUMP_FOO			= 63,
	HL2_MAXLUMPS 		= 64
};
typedef struct {
	unsigned int fileofs;
	unsigned int filelen;
	unsigned int version;
	unsigned int fourcc;
} vlump_t;
typedef struct {
	unsigned int magic;
	unsigned int version;
	vlump_t lumps[HL2_MAXLUMPS];
} dvbspheader_t;

typedef struct
{
	int		numareaportals;
	int		firstareaportal;
} carea_t;
typedef struct
{
	int		floodnum;			// if two areas have equal floodnums, they are connected
	int		floodvalid;			// flags the area as having been visited (sequence numbers matching prv->floodvalid)
} careaflood_t;
typedef struct cmodel_s
{
	vec3_t		mins, maxs;
	vec3_t		origin;		// for sounds or lights
	mnode_t		*headnode;
	mleaf_t		*headleaf;
	int		numsurfaces;
	int		firstsurface;

	int firstbrush;
	int num_brushes;
} cmodel_t;
typedef struct dispinfo_s
{
    struct msurface_s *surf;
    vec3_t aamin;
    vec3_t aamax;
    pvscache_t pvs; //which pvs clusters this displacement is visible in...
    //FTESurf Patch 1626: when pvs overflowed (num_leafs -1), every cluster and real area its box reaches. NULL otherwise.
    unsigned int *pvsclusters, numpvsclusters;
    int *pvsareas;
    unsigned int numpvsareas;
    unsigned int contents;
    unsigned int collflags;	//FTESurf Patch 250: TERRAIN_* -- the mapper's marks: what may pass through.
    qboolean lightopaque;	//what Source's light traces stop at, independent of movement flags/remapping.
    unsigned int width;
    unsigned int height;
    vecV_t *xyz;    //(width+1)*(height+1)
    index_t *idx;   //width*height*6;
    index_t *cidx;  //FTESurf Patch 256: the same triangles for COLLISION, wound outward.
                    //Aliases idx unless the parent face is SURF_PLANEBACK; see the essay
                    //above VBSP_LoadDisplacements' winding block.  Never handed to a mesh.
    size_t numindexes;
    struct dispvert_s
    {
        vec3_t norm;
        vec2_t st;
        float alpha;
    } *verts;
    //unsigned short *flags;
} dispinfo_t;

//FTESurf Patch 1038: one cell of detail props -- a rigid mesh model, the box it can reach, and the
//entity submitted for it (its pvscache holds the leaves that box touches).
typedef struct detailcell_s
{
	vec3_t mins, maxs;
	entity_t ent;
	char tag[32];	//the content tag its entry holds: another map's build into the entry changes it
} detailcell_t;

typedef struct vbspinfo_s
{
	/*
	FTESurf Patch 273 -- ONE VIS CACHE PER RECURSION LEVEL.

	This was a single slot, and on any map with a sky_camera two views want it
	every frame: the player's (recurse 0) and the 3D skybox's (recurse 1).  They
	evicted each other, so NEITHER ever hit and the leaf-marking loop ran twice a
	frame standing still.  Patch 271 had to poison the slot after a recursed view
	precisely because the ONE visbuf was shared -- its own essay says so:
	"prv->vcache.visbuf is one buffer shared by every recursion level, so a
	recursed view necessarily overwrites what the main view computed".

	Giving each level its own buffer removes the hazard at the root instead of
	working around it: the poison is no longer needed, both views cache, and the
	buffers become STABLE and DISTINCT -- which is also what lets the headnode
	memo below tell the two views apart by pointer.
	*/
	struct
	{
		qbyte *vis;
		pvsbuffer_t visbuf;
		int viewcluster[2];
		//FTESurf Patch 1261 (VBSP_PVSMemo): the static props' then the displacements' PVS/area answers against
		//this vis, 0 unknown or 1 + vbsp_pvs_why, while the view's vis, clusters, area, area connections
		//(floodvalid) and map_noareas are the ones they were taken for
		qbyte *memo;
		const qbyte *memovis;
		int memocluster[2], memoarea, memoflood, memonoareas;
		unsigned int memogen;	//FTESurf Patch 1889: counts the memo's resets, so a prop candidate list knows its answers stand
	} vcache[R_MAX_RECURSE];
	struct
	{
		qbyte *row;
		int stamp;
	} marks[4]; // P2584: main, nested, two alternating forced views
	unsigned int lastforced;

	/*
	FTESurf Patch 273 -- leaves bucketed by cluster, so VBSP_MarkLeaves walks the
	VISIBLE clusters instead of every leaf in the map.  See the essay above the
	marking loop.  Built once at the tail of VBSP_LoadLeafs, allocated from
	mod->memgroup so it is freed with the model and needs no teardown.

	clusterfirstleaf == NULL means "not built", and every consumer keeps its
	original whole-map loop as the fallback.  Strictly additive by design: if the
	precompute is ever wrong, the old path is one branch away.
	*/
	struct vbspnodeclusters_s
	{
		int first, last;		//the lowest and highest cluster under the node; last -1: none
		qboolean all;			//every cluster between them is under it too
	} *nodeclusters;			//FTESurf Patch 2735: [numnodes], VBSP_NodeVisible
	unsigned int	*clusterfirstleaf;	//[numclusters+1], prefix offsets into clusterleafs
	unsigned int	*clusterleafs;		//[numclusteredleafs] leaf indices, cluster-major
	unsigned int	numclusteredleafs;

	int				numbrushsides;
	q2cbrushside_t *brushsides;

	q2mapsurface_t	*surfaces;
	dispinfo_t		**surfdisp;
	vec3_t			*vertnormals;		//FTESurf Patch 1023, VBSP_LoadVertNormals
	unsigned int	*vertnormalidx;
	unsigned int	*surfvn;			//[numsurfaces] first vertnormalidx entry; NULL: plane normals
	unsigned short	**surfprimidx;		//Patch 1559: [numsurfprims] vbsp's crack-free triangle list, or NULL: a fan
	int				numsurfprims;

	int				numleafbrushes;
	q2cbrush_t		**leafbrushes;

	int				numcmodels;
	cmodel_t		*cmodels;

	int				numbrushes;
	q2cbrush_t		*brushes;
	q2cbrush_t		**brushfarfix;	//FTESurf Patch 1748: [numbrushes], VBSP_FarBrushFix's; NULL = the exe predates mover 16
	qboolean		*brushlightopaque;
	qboolean		*brushvisopaque;	//FTESurf Patch 879: ...and hides what is behind it (VBSP_CONTENTS_LIGHTONLY)
	model_t			*wl_trace_model;	//unregistered world-only light BIH; map-owned
	struct vbsp_lightwall *lightwalls;
	struct vbsp_lightindex *lightindex;
	int numlightwalls;
	unsigned int lightwall_checks, lightwall_misses;
	struct vbsp_srcsample *srcsamples;
	qboolean srcwide;
	unsigned int src_hits, src_misses, src_bad;
	model_t			*vis_trace_model;	//FTESurf Patch 799: draw-only occluders, built on first request
	qboolean		vis_built;
	qboolean		wl_tried;	//FTESurf Patch 879: the occluder tree was built, or asked for once
	qboolean		wl_requested;	//...and the renderer has asked for it (logged once)
	struct bihtransform_s *vis_tr;		//per prop, from its own entity (not staticprops[].transform)
	qboolean		(*vis_basetrace)(struct model_s *model, int hulloverride, const framestate_t *framestate, const vec3_t axis[3], const vec3_t p1, const vec3_t p2, const vec3_t mins, const vec3_t maxs, qboolean capsule, unsigned int against, struct trace_s *trace);

	int				numvisibility;
	q2dvis_t		*vis;
	qbyte			*phscalced;

	struct vbsptexinfo_s
	{
		vec4_t lmvecs[2];
		qboolean bumped;	//FTESurf Patch 268 D1: TIHL2_BUMPLIGHT -- VRAD wrote 4 luxel sets per lightstyle for this face
		float missingtile;	//FTESurf Patch 780: material did not resolve; world units per checker tile (0 = texinfo scale)
		vec3_t reflect;		//FTESurf Patch 1191: dtexdata reflectivity (linear albedo VBSP read from the VTF); -1 = none or 0x0 texdata
		float misspattern;	//FTESurf Patch 1824: the material is a missing texture's relief pattern; world units per tile (0 = texinfo scale)
	} *texinfo;

	qbyte			*leafflags;			//FTESurf Patch 880: dleaf_t's flags (LEAF_FLAGS_SKY 0x01, SKY2D 0x04), [numleafs]
	int				*leafwater;			//FTESurf Patch 1013: dleaf_t's leafwaterid, [numleafs], -1 = no water volume
	char			(*wateroverlay)[MAX_QPATH+16];	//...per volume: "none" or ftesurf/uw/<overlay> (VBSP_LoadLeafWater)
	int				numwater;
	int				numareas;
	qboolean		area0only;			//FTESurf Patch 2179: no leaf is in any area but 0 (VBSP_LoadLeafs)
	int				floodvalid;
	int				lastreportedarea;	//FTESurf Build 8: edge-detects the area print in VBSP_PrepareFrame
	char			*asset_report;		// P2406: immutable load snapshot, owned by this world
	cvar_t			*asset_models;
	int				asset_revision;
	int				areastatframes;		//...and one-shots the area-cull cost report
	int				markstatframes;		//FTESurf Patch 273: REPEATING window for the mark census
	double			nextareareport;		//...and rate-limits it on an area boundary
	careaflood_t	areaflood[MAX_VBSP_AREAS];
	//areas have a list of portals that open into other areas.
	carea_t			*areas;	//indexes into q2areaportals for flooding
	size_t			numareaportals;
	q2dareaportal_t	*areaportals;

	//and this is the state that is actually changed. booleans.
	qbyte			portalopen[MAX_Q2MAP_AREAPORTALS];	//memset will work if it's a qbyte, really it should be a qboolean
	mplane_t		**portalplane;
	qbyte			portalquerying[MAX_Q2MAP_AREAPORTALS];
	mesh_t			*portalpoly;		//[numq2areaportals]
	int				*occlusionqueries; //[numq2areaportals]

	struct mleaflight_s
	{
		struct modelambient *point;	//FTESurf Patch 3040: the stored samples of the leaf
		int count;
	} *leaflight;

	/*
	FTESurf Patch 302 -- the map's own lamps, for models.

	The stored ambient light above is almost only light that has bounced: the map
	compiler puts a lamp into it only when the lamp is a dim glowing face without a
	switch, and marks it (VBSP_LAMP_INAMBIENT).  On surf_tensor2 that is 0 of 603.
	A model without a bake of its own therefore needs the lamps on top.  We had only
	the ambient half, so every .vhv-less prop on every map drew at roughly a fifth
	of its Source brightness.

	Measured, on one prop of surf_tensor2 in a pair of screenshots
	(models/props/surf/tensor2/stage2_detail02.mdl): the block renders at 0.40x
	the side wall beside it where CS:S renders it at 1.02x, while every other
	surface in the same frame matches CS:S to within 5%.  Summing these lights
	offline predicts a 4.44/4.66/4.77 boost; the screenshots demand 4.53/4.95/5.90.

	Kept per map, filtered at load to the set that can contribute statically.
	*/
	struct vbsp_maplamp_s
	{
		struct modellamp lamp;		//a face, point or cone lamp, nothing else
		int		cluster;			//where it is, for the PVS test
	} *worldlights;
	size_t		numworldlights;
	//FTESurf Patch 2162: Strata light_rt with no direct light and dynamic specular only (worldlights v2, mode bits in
	//kind), kept apart from worldlights[]: Strata draws them unshadowed, so no PVS or occlusion test applies.  Baked as a
	//broad fill (VBSP_StrataFill*) instead of drawn as realtime passes.
	struct modellamp *strfill;		//point and cone lamps, their colour times hl2_lt_strata_fill
	size_t		numstrfill;
	qboolean	strbake;	//FTESurf Patch 2171: baked here, as the renderer does not sum them per pixel (r_strata_inpass)
	qboolean	strinpass;	//the renderer sums them per pixel
	qboolean	strblack;	//the map's own lightmap is entirely black (VBSP_StrataFillLightmap): the ambient applies
	//FTESurf Patch 1722: the map's sun, kept out of worldlights[]: it reaches a point only by a trace that
	//ends on sky (VBSP_SunVisible)
	qboolean	sun_have;
	struct modellamp sun;			//its colour and the way it shines
	//Suppressed for exactly one population: props whose .vhv bake already
	//contains VRAD's direct light.  Set around the HL2_CalcModelLighting call in
	//the prop loop, never anywhere else.  See the essay there.
	qboolean	wl_suppress;
	int			bspversion;	//FTESurf Patch 1780: the header's (25: Strata, whose .vhv alpha is the direct sun)
	/*
	FTESurf Patch 304: enabled for exactly one population -- static props, which
	are the only models guaranteed to render through plugins/hl2/glsl/vmt/
	vertexlit.glsl and therefore the only ones that get the matching HALF-lambert
	ramp.  Set around the same HL2_CalcModelLighting call wl_suppress is.

	Note the OPPOSITE sense to wl_suppress, and it is not an inconsistency.  Patch
	302's term is consumer-agnostic: it is simply more light in the cube, and a
	player model wants it as much as a prop does.  This one is a
	RE-PARAMETERISATION of the same cube into the shader's two slots, and it is
	only correct against the half-lambert ramp.  A consumer that reads these
	fields with a plain lambert -- anything on engine/shaders/glsl/defaultskin.glsl
	-- must keep the legacy fold or it gets the new base with the old ramp, which
	measured WORSE than either (0.996 stops against today's 0.574 on bounce-only
	cubes).  So the gate is per-consumer, and it is here because here is the only
	place that knows which population the call belongs to.
	*/
	qboolean	fold_prop;
	//A PVS row of our own, because VBSP_ClusterPVS's default buffer is a single
	//file-scope static that the next caller overwrites (:6281).
	pvsbuffer_t	wl_pvs;
	int			wl_pvscluster;	//which cluster wl_pvs currently holds, -2 = none
	struct vlvc_s	*lvc;		//FTESurf Patch 1283: remembered light visibility (VBSP_LightCacheCube)
	double		lvc_framespent;	//FTESurf Patch 1283: seconds of its light traces in this view (VBSP_PrepareFrame zeroes it)
	qboolean	wl_exact;	//FTESurf Patch 1283: set round the static-prop solve and the census; they trace every light
	const struct vbsp_propseen_s *wl_seen;	//FTESurf Patch 2719: this prop's lights, traced on the workers beforehand; or NULL

	size_t numdisplacements;
	dispinfo_t *displacements;

	size_t numstaticprops;
	//FTESurf Patch 152: the prop-lighting census, accumulated as the renderer
	//actually lights each prop (see the r_texdiag block in the draw loop).  It
	//cannot be gathered at load time -- VBSP_PointLeafnum is stubbed until the
	//model reaches MLS_LOADED.
	size_t	lit_n, lit_floor, lit_solid;
	double	lit_r, lit_g, lit_b;
	qboolean lit_reported;
	size_t	lit_baked;	//FTESurf Patch 163: props lit from their own sp_N.vhv
	size_t	lit_vc;		//FTESurf Patch 259: ...of which these kept it PER VERTEX
	size_t	lit_vcverts;	//...totalling this many vertices, i.e. 4 bytes each
	size_t	lit_foreign;	//FTESurf Patch 1096: bakes dropped at first light for another model's checksum
	struct staticprop_s
	{
		vbsp_prop_fade_t fade;
		unsigned int *pvsclusters;	//FTESurf Patch 1235: the lump's own clusters, when they overflow pvscache
		unsigned int numpvsclusters;
		qboolean solid;
		struct bihtransform_s transform;
		vec3_t	authscale;	//FTESurf Patch 2150: the scale the map places it at, per axis (1 1 1 before sprp v11); collision only
		vec3_t	lightorg;
		qboolean authoredlight;	//FTESurf Patch 780: lightorg is the map's own, not the origin fallback
		//FTESurf Patch 163: the mean of VRAD's own baked per-vertex lighting for
		//THIS prop instance, 0..255 in the same gamma space res_ambient uses.
		vec3_t	baked;
		qboolean hasbaked;
		//FTESurf Patch 1096: the bake's own checksum, compared with the model's once it has loaded.
		int		vhvchecksum;
		qboolean vhvchecked;
		qboolean vhvforeign;	//...and found to be another model's: dropped, as Source drops it
		/*
		FTESurf Patch 262: this prop asked to be solid and got no BIH leaf, because
		it wants a hull and its model ships no .phy.  Recorded per prop rather than
		derived from the model, because it is a per-prop decision -- "solid" 2 keeps
		its collision on the same model -- and because by the time `prop_census`
		asks, the model still has the trace tree every OTHER user of it needs.
		*/
		qboolean nocollide;
		/*
		FTESurf Patch 259: the same bake, kept per vertex instead of collapsed to
		its mean.  A greyscale multiplier in RGBA bytes, normalised so the prop's
		brightest vertex is exactly 255; vcgain is the factor that normalisation
		took out, which goes back into `baked` so the absolute level is unchanged.
		Both NULL unless hl2_lt_baked is 2.

		Two arrays because they are in two different orders and the file arrives
		before the model does.  vcraw is what the .vhv holds, in VRAD's own LOD0
		strip-group order, read at map load; vc is the same colours scattered into
		our vertex order through the model's vhvmap, which cannot happen until the
		model has finished loading.  The first frame that lights the prop does the
		scatter and frees vcraw.
		*/
		qbyte	*vcraw;
		unsigned int vcrawverts;
		qbyte	*vc;
		unsigned int vcverts;
		float	vcgain;
		//FTESurf Patch 257: why this prop did or did not reach the scene on the last frame that drew props is
		//prv->propverdict[] (Patch 1889: out of this record, so a frame does not touch every prop to reset it);
		//when that was PROPV_PVS, which half of the test said no.
		qbyte	lastpvswhy;
		//Distinct real areas its query box spanned, when it went through
		//VBSP_FindTouchedLeafs.  >2 means pvscache's two slots could not hold them.
		qbyte	nareas;
		entity_t ent;
	} *staticprops;

	/*
	FTESurf Patch 281: the lighting lump as the FILE holds it -- Source's linear
	RGB with one exponent, 4 bytes a luxel -- and its length.  VBSP_LoadLighting converts
	the whole lump into mod->lightdata as 4-byte E5BGR9 words counted from byte 0,
	which is only right when every face's lightofs is a multiple of 4.  Nine maps
	in the Momentum library break that, and VBSP_RepackLighting needs the raw
	bytes back to convert those faces from where they really start.  Points into
	mod_base (the file buffer, or the decompressed lump table on an LZMA map), so
	it lives exactly as long as the load does; NULL when the map has no lighting
	or the server loaded it.
	lightrepacked is set only when VBSP_RepackLighting actually rewrote
	mod->lightdata (not on its early returns, not on the hl2_lightmap_repack 0
	arm), so VBSP_ProbeLightmapStride (Patch 268 D1) knows the layout is already
	one luxel set per style and no stride tag applies.
	*/
	const qbyte		*lightraw;
	size_t			lightrawsize;
	qboolean		lightrepacked;

	//FTESurf Patch 1038: the detail-prop lump kept raw at load and built into cells on the first frame
	//that draws them (VBSP_DetailBuild: creating models wants the main thread).
	qbyte			*detailraw;
	size_t			detailrawsize;
	char			detailmaterial[MAX_QPATH];	//worldspawn "detailmaterial"
	float			detailfadestart, detailfadeend;	//env_detail_controller's; -1 = none
	qboolean		csm;	//FTESurf Patch 1760: the map has a Strata env_cascade_light, so static props cast the sun's shadow
	float			detailmaxd, detailfade;		//as Source sets cl_detaildist / cl_detailfade from them
	qboolean		detailbuilt;
	size_t			numdetailcells, maxdetailcells;
	detailcell_t	*detailcells;

	unsigned int contentsremap[32];
	qboolean	lightwarm_done;		//FTESurf Patch 1364: this load's prop-lighting warm is over
	qbyte		**vpsolid;			//FTESurf Patch 1713: per submodel, a copy of the physics shape a box is swept
	size_t		*vplen;				//against (VBSP_VPhysSolids), for the submodel loop; freed after it

	//FTESurf Patch 1889: per view level, the static props its view can still draw while its PVS memo stands and its
	//eye stays within hl2_propcand of where the list was made (VBSP_PropCandidate); the others are not read at all.
	struct vbsp_propcand_s
	{
		unsigned int	*idx, n;
		qbyte			*verdict;		//per prop: the verdict a prop off the list is reported with; on it, PROPV_UNVISITED
		unsigned int	nverdict[8];	//those verdicts counted (PROPV_MAX)
		vec3_t			org;
		float			margin, reach, propdist;
		unsigned int	memogen;
		qboolean		cascademap, valid;
	} propcand[R_MAX_RECURSE];
	struct vbsp_occluders_s *occluders;	//FTESurf Patch 2819: vbsp_occluders.h; NULL without any
	vec3_t			(*propbox)[2];	//...and each prop's bounds in the world, once its model is there ([0][0] > [1][0]: not yet)
	qbyte			*propverdict;	//FTESurf Patch 1889: each prop's PROPV_* on the last frame that drew props (was staticprop_s.lastverdict)
} vbspinfo_t;

/*
FTESurf Patch 764: a static prop's .phy hull as world-space convex brushes, one
per convex piece, for BIH_RecursiveTrace to sweep at pmsrcver 7 instead of the
model's triangle prisms (ENGINE_PATCHES.md 764).  Sides are the ledge's faces,
the six axial planes and the edge-cross-axis bevels, each at the ledge's own
support so no side can cut it.  World space, so the bevel axes are the box's.
These shapes are what a pin-7 recording replays on: any change to this builder or
to Mod_PHY_ConvexPieces is a new PMSRC_VERSION, with this one kept for pin 7.
Patch 888: a hull whose old indices wrapped also gets `fix`, the pieces read with
each point array once, for mover 9; the old ones stay what pins 7/8 replay.
*/
struct vbsp_phypieceset_s
{
	vecV_t *xyz;
	index_t *idx;
	size_t *ledgestart, numledges;
};
struct vbsp_phypieces_s
{
	model_t *m;
	qboolean ok, wrapped;
	struct vbsp_phypieceset_s old, fix;	//fix: only if wrapped; numledges 0 if unusable
};
static unsigned int vbsp_stat_phyprops, vbsp_stat_phypieces, vbsp_stat_phyrefused, vbsp_stat_phyplanes;

static q2mapsurface_t vbsp_physurface = {{"phy_hull"}};

static struct vbsp_phypieces_s *VBSP_PhyPieces(struct vbsp_phypieces_s *cache, size_t *count, model_t *m)
{
	size_t j;
	for (j = 0; j < *count; j++)
		if (cache[j].m == m)
			return &cache[j];
	memset(&cache[*count], 0, sizeof(cache[*count]));
	cache[*count].m = m;
	cache[*count].ok = Mod_PHY_ConvexPieces(m, filefuncs, modfuncs, &cache[*count].old.xyz,
	                                        &cache[*count].old.idx, &cache[*count].old.ledgestart,
	                                        &cache[*count].old.numledges, 0, &cache[*count].wrapped);
	if (cache[*count].ok && cache[*count].wrapped)
	{
		struct vbsp_phypieceset_s *f = &cache[*count].fix;
		qboolean dummy;
		if (!Mod_PHY_ConvexPieces(m, filefuncs, modfuncs, &f->xyz, &f->idx, &f->ledgestart,
		                          &f->numledges, 1, &dummy))
			memset(f, 0, sizeof(*f));
	}
	return &cache[(*count)++];
}

static float VBSP_PhySupport(const vec3_t normal, const vec3_t *w, int nw)
{
	float s = DotProduct(w[0], normal), d;
	int k;
	for (k = 1; k < nw; k++)
		if ((d = DotProduct(w[k], normal)) > s)
			s = d;
	return s;
}

//Appends (normal, support) unless that plane is already there.  Returns the support.
static float VBSP_PhyPlane(vec4_t *pl, int *n, const vec3_t normal, const vec3_t *w, int nw)
{
	float s = VBSP_PhySupport(normal, w, nw);
	int k;
	for (k = 0; k < *n; k++)
		if (fabs(pl[k][0]-normal[0]) < 1e-4 && fabs(pl[k][1]-normal[1]) < 1e-4 &&
		    fabs(pl[k][2]-normal[2]) < 1e-4 && fabs(pl[k][3]-s) < 0.01)
			return s;
	VectorCopy(normal, pl[*n]);
	pl[*n][3] = s;
	(*n)++;
	return s;
}

//Model-space vector to world space: the inverse of BIH_Trace's p_m[i] = dot(p, axis[i]).
static void VBSP_PhyRotate(const struct bihtransform_s *trn, const float *m, vec3_t out)
{
	int a;
	for (a = 0; a < 3; a++)
		out[a] = m[0]*trn->axis[0][a] + m[1]*trn->axis[1][a] + m[2]*trn->axis[2][a];
}

//False refuses the prop (a ledge not convex or degenerate): it keeps its triangles.
//FTESurf Patch 1713: also a brush entity's physics shape (VBSP_VPhysAlt): `margin` stands every side that much
//proud, and `contents` (per ledge, or NULL for FTECONTENTS_BODY) replaces the prop's.  A prop passes
//0 and NULL, which builds exactly what it always did and counts in the prop statistics.
//FTESurf Patch 2722: `lock` is held around the model's memory group and those counts, NULL when nothing runs beside it.
static qboolean VBSP_PhyBrushesT(model_t *mod, const struct bihtransform_s *trn, const struct vbsp_phypieceset_s *pc,
                                 float margin, const unsigned int *contents, q2cbrush_t **outbrushes, unsigned int *outnum, void *lock)
{
	size_t li, t, nb = 0;
	int k, a, e, n, nw, *map = NULL;
	vec3_t *w = NULL, cen, u, v, nrm, axis;
	vec4_t *pl = NULL;
	q2cbrush_t *brushes;
	qboolean ok = true;
	size_t maxtris = 0, numxyz = 0;
	float len;

	for (li = 0; li < pc->numledges; li++)
		if (maxtris < (pc->ledgestart[li+1] - pc->ledgestart[li]) / 3)
			maxtris = (pc->ledgestart[li+1] - pc->ledgestart[li]) / 3;
	for (t = 0; t < pc->ledgestart[pc->numledges]; t++)
		if (numxyz < (size_t)pc->idx[t]+1)
			numxyz = (size_t)pc->idx[t]+1;
	if (lock)
		threadfuncs->LockMutex(lock);
	brushes = plugfuncs->GMalloc(&mod->memgroup, sizeof(*brushes)*pc->numledges);
	if (lock)
		threadfuncs->UnlockMutex(lock);
	map = plugfuncs->Malloc(sizeof(*map)*numxyz);
	w = plugfuncs->Malloc(sizeof(*w)*maxtris*3);
	pl = plugfuncs->Malloc(sizeof(*pl)*(maxtris*19+6));
	if (!brushes || !map || !w || !pl)
		ok = false;

	for (li = 0; ok && li < pc->numledges; li++)
	{
		const index_t *ix = pc->idx + pc->ledgestart[li];
		size_t ntri = (pc->ledgestart[li+1] - pc->ledgestart[li]) / 3;
		q2cbrush_t *b = &brushes[nb];
		mplane_t *planes;

		//this ledge's own points, into world space
		nw = 0;
		for (t = 0; t < ntri*3; t++)
			map[ix[t]] = -1;
		for (t = 0; t < ntri*3; t++)
			if (map[ix[t]] < 0)
			{
				map[ix[t]] = nw;
				VBSP_PhyRotate(trn, pc->xyz[ix[t]], w[nw]);
				VectorAdd(w[nw], trn->origin, w[nw]);
				nw++;
			}
		if (nw < 4)
		{
			ok = false;	//flat or empty: there is no solid to build
			break;
		}
		VectorClear(cen);
		for (k = 0; k < nw; k++)
			VectorAdd(cen, w[k], cen);
		VectorScale(cen, 1.0f/nw, cen);

		n = 0;
		for (t = 0; t < ntri && ok; t++)
		{	//faces, from the model-space points (smaller numbers), outward from the centroid
			const float *m0 = pc->xyz[ix[t*3+0]], *m1 = pc->xyz[ix[t*3+1]], *m2 = pc->xyz[ix[t*3+2]];
			vec3_t mn;
			VectorSubtract(m1, m0, u);
			VectorSubtract(m2, m0, v);
			CrossProduct(u, v, mn);
			len = VectorLength(mn);
			if (len < 1e-4)
				continue;
			VectorScale(mn, 1/len, mn);
			VBSP_PhyRotate(trn, mn, nrm);
			VectorSubtract(w[map[ix[t*3]]], cen, u);
			if (DotProduct(nrm, u) < 0)
				VectorNegate(nrm, nrm);
			if (VBSP_PhyPlane(pl, &n, nrm, (const vec3_t*)w, nw) - DotProduct(nrm, w[map[ix[t*3]]]) > 0.05)
				ok = false;	//a point stands in front of a face: not convex
			VectorNegate(nrm, v);
			if (DotProduct(nrm, w[map[ix[t*3]]]) + VBSP_PhySupport(v, (const vec3_t*)w, nw) < 0.01)
				ok = false;	//flat across this face: no inside to orient by
		}
		if (!ok || !n)
		{
			ok = false;
			break;
		}
		for (a = 0; a < 3; a++)
		{	//axial
			VectorClear(axis);
			axis[a] = 1;
			VBSP_PhyPlane(pl, &n, axis, (const vec3_t*)w, nw);
			axis[a] = -1;
			VBSP_PhyPlane(pl, &n, axis, (const vec3_t*)w, nw);
		}
		for (t = 0; t < ntri; t++)
		for (e = 0; e < 3; e++)
		{	//edge bevels, kept where the edge is on the hull in that direction
			const float *m0 = pc->xyz[ix[t*3+e]], *m1 = pc->xyz[ix[t*3+(e+1)%3]];
			const float *p0 = w[map[ix[t*3+e]]];
			int dir;
			VectorSubtract(m1, m0, v);
			VBSP_PhyRotate(trn, v, u);
			len = VectorLength(u);
			if (len < 1e-3)
				continue;
			VectorScale(u, 1/len, u);
			for (a = 0; a < 3; a++)
			for (dir = -1; dir <= 1; dir += 2)
			{
				int before = n;
				VectorClear(axis);
				axis[a] = dir;
				CrossProduct(u, axis, nrm);
				len = VectorLength(nrm);
				if (len < 1e-6)
					continue;	//an axial edge: its bevels are the axial planes
				VectorScale(nrm, 1/len, nrm);
				if (VBSP_PhyPlane(pl, &n, nrm, (const vec3_t*)w, nw) - DotProduct(nrm, p0) > 0.01)
					n = before;	//the edge is not on the hull in this direction
			}
		}

		if (lock)
			threadfuncs->LockMutex(lock);
		planes = plugfuncs->GMalloc(&mod->memgroup, sizeof(*planes)*n);
		b->brushside = plugfuncs->GMalloc(&mod->memgroup, sizeof(*b->brushside)*n);
		if (!contents && planes && b->brushside)
			vbsp_stat_phyplanes += n;
		if (lock)
			threadfuncs->UnlockMutex(lock);
		if (!planes || !b->brushside)
		{
			ok = false;
			break;
		}
		for (k = 0; k < n; k++)
		{
			VectorCopy(pl[k], planes[k].normal);
			planes[k].dist = pl[k][3] + margin;
			planes[k].type = (planes[k].normal[0] == 1) ? 0 : (planes[k].normal[1] == 1) ? 1 : (planes[k].normal[2] == 1) ? 2 : 3;
			planes[k].signbits = (planes[k].normal[0] < 0 ? 1 : 0) | (planes[k].normal[1] < 0 ? 2 : 0) | (planes[k].normal[2] < 0 ? 4 : 0);
			b->brushside[k].plane = &planes[k];
			b->brushside[k].surface = &vbsp_physurface;
		}
		b->numsides = n;
		b->contents = contents ? contents[li] : FTECONTENTS_BODY;	//what mod_hl2 gives the hull's triangles
		ClearBounds(b->absmins, b->absmaxs);
		for (k = 0; k < nw; k++)
			AddPointToBounds(w[k], b->absmins, b->absmaxs);
		for (k = 0; k < 3; k++)
		{	//Patch 1713: the margin moves every side out, so the box grows with it
			b->absmins[k] -= margin;
			b->absmaxs[k] += margin;
		}
		nb++;
	}

	plugfuncs->Free(map);
	plugfuncs->Free(w);
	plugfuncs->Free(pl);
	if (!ok || !nb)
		return false;
	*outbrushes = brushes;
	*outnum = nb;
	if (!contents)
	{
		if (lock)
			threadfuncs->LockMutex(lock);
		vbsp_stat_phypieces += nb;
		if (lock)
			threadfuncs->UnlockMutex(lock);
	}
	return true;
}

/*
==================
FTESurf Patch 1713: brush entities a player meets by their physics shape

A map file holds two shapes of a brush entity: its brushes, and a physics shape
made of convex pieces.  They are not the same.  In the physics shape a face that
is drawn lies half a unit further in, a clip or nodraw face lies where the brush
has it, and the helper sides are missing.  For the kinds of entity in the table
below, the player's box stops half a unit outside the physics shape.  So a drawn
face stops him where he sees it, and a clip or nodraw face half a unit earlier.

Measured on ahop_coast's func_brush *134 (16 player-clip wedges up the climb at
x 11400-12700): Momentum's ten 2026 bhop demos land on it with our floor 2.2-4.3
units down, and take off (sv_jump_z_offset 0 pins the takeoff to the floor)
0.53-0.57 above the stored shape: the half unit plus the 1/32 a sweep keeps.
Seven of those wedges also carry a helper side that cuts 22-34 units off their
top, and that is what we were standing on.

So the stored shape is built the way Patch 764 builds a prop's (faces, axial and
slanted sides at its own corners), with every side moved out VBSP_VPHYS_MARGIN.
Each piece keeps the contents of its brush, whose number is stored with it.  The
tree is the submodel's vphysalt, swept only by Source movers from 15 (bih_vphys).
Which entities: VBSP_VPhysClass.

Tried and measured against the same demos, so nobody re-runs them: a half unit
kept only ALONG the sweep (look 0.5 past the end, stop 0.5 short) fixes the two
grazing passes below but loses ten real hits on func_brush *25 that end within
0.11-0.45 of its shape (48 ticks better, 12 worse); the margin on faces and axial
planes but not on slanted sides loses two landings (40 better, 3 worse).  This one
is 42 better, 3 worse (2 graded): Momentum twice passes within 0.40/0.47 of a *134
wedge's edge mid-sweep without a hit, so its edges are probably round, and ours
are flat.
==================
*/
#define VBSP_VPHYS_MARGIN	0.5f	/*how far outside its physics shape such an entity stops a box*/

static qboolean vbsp_tail1748;	//FTESurf Patch 1748: ...plugmodeltail1748_name: farfixbrushes/farfixknown, BIH_BRUSHPAIR
static qboolean vbsp_tail1713;	//the exe answers plugmodeltail1713_name: its model_t has vphysalt (com_mesh.h)
static qboolean vbsp_tail1812;	//FTESurf Patch 1812: ...plugmodeltail1812_name: it sweeps a model's vphysalt only from mover 17

static unsigned int vbsp_stat_vphysmodels, vbsp_stat_vphysrefused, vbsp_stat_vphyspieces;

typedef struct
{
	char cls[64], name[64], parent[64];
	int model, solidbsp, spawnflags;
} vbsp_vpent_t;

//How a player's box meets entity i, a door's parent not counted: 1 by its physics shape, 2 by its brushes, 0 not in this table.
static int VBSP_VPhysClassOwn(const vbsp_vpent_t *e, int i)
{
	const char *c = e[i].cls;
	if (!Q_strcasecmp(c, "func_brush") || !Q_strcasecmp(c, "func_reflective_glass") || !Q_strcasecmp(c, "func_door_rotating") ||
		!Q_strcasecmp(c, "func_rotating") || !Q_strcasecmp(c, "momentary_rot_button"))
		return e[i].solidbsp ? 2 : 1;	//the mapper chooses with the key solidbsp
	if (!Q_strcasecmp(c, "func_rot_button") || !Q_strcasecmp(c, "func_movelinear") ||
		!Q_strcasecmp(c, "momentary_door") || !Q_strcasecmp(c, "func_water_analog") ||
		!Q_strcasecmp(c, "func_physbox") || !Q_strcasecmp(c, "func_physbox_multiplayer") ||
		!Q_strcasecmp(c, "simple_physics_brush"))
		return 1;	//always the physics shape
	if (!Q_strcasecmp(c, "func_pushable"))
		return (e[i].spawnflags & 128) ? 2 : 1;	//with spawnflag 128 it can break, and is met like a func_breakable
	if (!Q_strcasecmp(c, "func_tracktrain") || !Q_strcasecmp(c, "func_tanktrain"))
		return (e[i].spawnflags & 0x80) ? 2 : 1;	//spawnflag 128: a train of the old kind
	if (!Q_strcasecmp(c, "func_door") || !Q_strcasecmp(c, "func_water"))
		return 1;	//unless its parent says otherwise: VBSP_VPhysClass
	if (!Q_strcasecmp(c, "func_wall") || !Q_strcasecmp(c, "func_wall_toggle") || !Q_strcasecmp(c, "func_conveyor") ||
		!Q_strcasecmp(c, "func_breakable") || !Q_strcasecmp(c, "func_button") || !Q_strcasecmp(c, "func_plat") ||
		!Q_strcasecmp(c, "func_platrot") || !Q_strcasecmp(c, "func_train") || !Q_strcasecmp(c, "func_lod") ||
		!Q_strcasecmp(c, "func_vehicleclip") || !Q_strcasecmp(c, "trigger_brush"))
		return 2;
	return 0;
}
//...and with it: a func_door or func_water whose topmost parent is met by its brushes is met by its brushes too.
//The parent walk is bounded, so a parentname loop (a map can hold one) ends instead of recursing.
static int VBSP_VPhysClass(const vbsp_vpent_t *e, int n, int i)
{
	int own = VBSP_VPhysClassOwn(e, i), root = i, steps, j;
	if (own != 1 || (Q_strcasecmp(e[i].cls, "func_door") && Q_strcasecmp(e[i].cls, "func_water")))
		return own;
	for (steps = 0; steps < 64 && *e[root].parent; steps++)
	{
		for (j = 0; j < n; j++)
			if (j != root && *e[j].name && !Q_strcasecmp(e[j].name, e[root].parent))
				break;
		if (j == n)
			break;
		root = j;
	}
	if (steps == 64)
		return 1;	//a loop has no root
	if (root == i)
		return 1;
	if (!Q_strncasecmp(e[root].cls, "trigger_", 8))
		return 2;	//a trigger without a parent counts as met by its brushes
	return VBSP_VPhysClassOwn(e, root) == 2 ? 2 : 1;
}

//-> per model index (1..nummodels-1), its first physics shape when the table above says 1, else NULL.
static const qbyte **VBSP_VPhysSolids(qbyte *mod_base, size_t basesize, vlump_t *lumps, int nummodels, size_t **outlen)
{
	vlump_t *el = &lumps[VLUMP_ENTITIES], *pl = &lumps[VLUMP_PHYSCOLLIDE];
	const qbyte *d = mod_base + pl->fileofs;
	const qbyte **solid;
	size_t *len, o = 0, n = pl->filelen;
	char *text, *data, key[128], token[1024];
	vbsp_vpent_t *ents = NULL;
	int numents = 0, maxents = 0, i;
	qbyte *want;

	*outlen = NULL;
	if (nummodels < 2 || n < 16 || !el->filelen ||	//DecompressLumps skips a lump past the file, it does not drop it
		(size_t)pl->fileofs + n > basesize || (size_t)el->fileofs + el->filelen > basesize)
		return NULL;
	want = plugfuncs->Malloc(nummodels);
	text = plugfuncs->Malloc((size_t)el->filelen + 1);
	if (!want || !text)
	{
		plugfuncs->Free(want);
		plugfuncs->Free(text);
		return NULL;
	}
	memset(want, 0, nummodels);
	memcpy(text, mod_base + el->fileofs, el->filelen);
	text[el->filelen] = 0;	//not every map stores the terminator (VBSP_LoadColourCorrection)
	for (data = text;;)
	{
		vbsp_vpent_t e;
		data = cmdfuncs->ParseToken(data, token, sizeof(token), NULL);
		if (!data)
			break;
		if (*token != '{')
			continue;
		memset(&e, 0, sizeof(e));
		e.model = -1;
		for (;;)
		{
			data = cmdfuncs->ParseToken(data, key, sizeof(key), NULL);
			if (!data || *key == '}')
				break;
			data = cmdfuncs->ParseToken(data, token, sizeof(token), NULL);
			if (!data)
				break;
			if (!Q_strcasecmp(key, "classname"))		Q_strlcpy(e.cls, token, sizeof(e.cls));
			else if (!Q_strcasecmp(key, "targetname"))	Q_strlcpy(e.name, token, sizeof(e.name));
			else if (!Q_strcasecmp(key, "parentname"))
			{
				char *comma;
				Q_strlcpy(e.parent, token, sizeof(e.parent));
				if ((comma = strchr(e.parent, ',')))	//"name,attachment"
					*comma = 0;
			}
			else if (!Q_strcasecmp(key, "model") && *token == '*')	e.model = atoi(token+1);
			else if (!Q_strcasecmp(key, "solidbsp"))	e.solidbsp = atoi(token);
			else if (!Q_strcasecmp(key, "spawnflags"))	e.spawnflags = atoi(token);
		}
		if (numents == maxents)
		{
			vbsp_vpent_t *g = plugfuncs->Realloc(ents, sizeof(*ents)*(maxents = maxents ? maxents*2 : 256));
			if (!g)
				break;
			ents = g;
		}
		ents[numents++] = e;
		if (!data)
			break;
	}
	for (i = 0; i < numents; i++)
		if (ents[i].model > 0 && ents[i].model < nummodels && VBSP_VPhysClass(ents, numents, i) == 1)
			want[ents[i].model] = 1;
	plugfuncs->Free(ents);
	plugfuncs->Free(text);

	solid = plugfuncs->Malloc(sizeof(*solid)*nummodels);
	len = plugfuncs->Malloc(sizeof(*len)*nummodels);
	if (!solid || !len)
	{
		plugfuncs->Free(solid);
		plugfuncs->Free(len);
		plugfuncs->Free(want);
		return NULL;
	}
	memset(solid, 0, sizeof(*solid)*nummodels);
	memset(len, 0, sizeof(*len)*nummodels);
	while (o + 16 <= n)
	{	//a record: model number, bytes of shapes, bytes of text, number of shapes; then the shapes, then the text
		int h[4], sz;
		memcpy(h, d + o, sizeof(h));
		for (i = 0; i < 4; i++)
			h[i] = LittleLong(h[i]);
		o += 16;
		if (h[0] == -1 || h[1] < 0 || h[2] < 0 || (size_t)h[1] + (size_t)h[2] > n - o)
			break;
		if (h[0] > 0 && h[0] < nummodels && want[h[0]] && h[3] >= 1 && h[1] >= 4)
		{	//only a model's first shape stops a player
			memcpy(&sz, d + o, 4);
			sz = LittleLong(sz);
			if (sz > 0 && (size_t)sz + 4 <= (size_t)h[1])
			{
				solid[h[0]] = d + o;
				len[h[0]] = (size_t)sz + 4;
			}
		}
		o += (size_t)h[1] + (size_t)h[2];
	}
	plugfuncs->Free(want);
	*outlen = len;
	return solid;
}

//Builds submodel `sub`'s vphysalt from its physics shape.  If the shape is refused it keeps none (brushes as before).
static void VBSP_VPhysAlt(model_t *sub, const qbyte *solid, size_t len)
{
	vbspinfo_t *prv = (vbspinfo_t*)sub->meshinfo;
	struct vbsp_phypieceset_s pc;
	struct bihtransform_s trn;
	struct bihleaf_s *leafs;
	int *data = NULL;
	unsigned int *cont, nb = 0, i;
	q2cbrush_t *brushes = NULL;
	model_t *twin;

	memset(&pc, 0, sizeof(pc));
	if (!Mod_PHY_SolidPieces(solid, len, &pc.xyz, &pc.idx, &pc.ledgestart, &pc.numledges, &data))
	{
		vbsp_stat_vphysrefused++;
		return;
	}
	memset(&trn, 0, sizeof(trn));
	trn.axis[0][0] = trn.axis[1][1] = trn.axis[2][2] = 1;	//model space, as the submodel's brushes are
	cont = plugfuncs->Malloc(sizeof(*cont)*(pc.numledges+1));
	twin = plugfuncs->GMalloc(&sub->memgroup, sizeof(*twin));
	if (cont && twin)
	{
		for (i = 0; i < pc.numledges; i++)
			cont[i] = (data[i] >= 0 && data[i] < prv->numbrushes) ? prv->brushes[data[i]].contents : FTECONTENTS_SOLID;
		memset(twin, 0, sizeof(*twin));
		Q_strlcpy(twin->name, sub->name, sizeof(twin->name));
		twin->type = sub->type;
		twin->loadstate = MLS_LOADED;
		ClearBounds(twin->mins, twin->maxs);	//sub's are still the world's here (*mod = *wmod)
		if (VBSP_PhyBrushesT(twin, &trn, &pc, VBSP_VPHYS_MARGIN, cont, &brushes, &nb, NULL) &&
			(leafs = plugfuncs->Malloc(sizeof(*leafs)*nb)))
		{
			for (i = 0; i < nb; i++)
			{
				leafs[i].type = BIH_BRUSH;
				leafs[i].data.brush = &brushes[i];
				leafs[i].data.contents = brushes[i].contents;
				VectorCopy(brushes[i].absmins, leafs[i].mins);
				VectorCopy(brushes[i].absmaxs, leafs[i].maxs);
				AddPointToBounds(brushes[i].absmins, twin->mins, twin->maxs);
				AddPointToBounds(brushes[i].absmaxs, twin->mins, twin->maxs);
			}
			modfuncs->BIH_Build(twin, leafs, nb);
			plugfuncs->Free(leafs);
			sub->vphysalt = twin;	//its bounds took the pieces' margin-grown boxes: PM_TransformedHullCheck reads them
			vbsp_stat_vphysmodels++;
			vbsp_stat_vphyspieces += nb;
		}
		else
		{
			plugfuncs->GFreeAll(&twin->memgroup);
			vbsp_stat_vphysrefused++;
		}
	}
	plugfuncs->Free(cont);
	plugfuncs->Free(data);
	plugfuncs->Free(pc.xyz);
	plugfuncs->Free(pc.idx);
	plugfuncs->Free(pc.ledgestart);
}

/*FTESurf Patch 1812: a Source prop model's .phy as brushes for mover 17. Mover 7 sweeps a STATIC prop's hull as its
  convex pieces (Patch 764, world space); an entity prop (prop_dynamic, solid 6) still met the hull's triangle prisms,
  whose 4-unit back slabs a thin hull cannot hold: bhop_canals' metal_panel01a ramp (3 units thick, turned -70 90 -180)
  let the box sink through it (P1761). These are the same pieces (mover 9's reading), model space, margin 0
  as the static props'; the box is turned into model space by the trace (BIH_TraceUncached's axis path), as for Patch
  1713's turning brush entities. Only on an exe that gates it at mover 17 (vbsp_tail1812).*/
float RadiusFromBounds (const vec3_t mins, const vec3_t maxs);	//mod_hl2.c
void VBSP_MDLVPhysAlt(model_t *mod)
{
	struct vbsp_phypieceset_s pc;
	struct bihtransform_s trn;
	struct bihleaf_s *leafs;
	unsigned int *cont, nb = 0, i;
	q2cbrush_t *brushes = NULL;
	model_t *twin;
	qboolean wrapped;

	if (!vbsp_tail1713 || !vbsp_tail1812 || !modfuncs || mod->vphysalt)
		return;
	memset(&pc, 0, sizeof(pc));
	if (!Mod_PHY_ConvexPieces(mod, filefuncs, modfuncs, &pc.xyz, &pc.idx, &pc.ledgestart, &pc.numledges, 1, &wrapped))
		return;
	memset(&trn, 0, sizeof(trn));
	trn.axis[0][0] = trn.axis[1][1] = trn.axis[2][2] = 1;
	cont = pc.numledges ? plugfuncs->Malloc(sizeof(*cont)*pc.numledges) : NULL;
	twin = (cont && pc.numledges) ? plugfuncs->GMalloc(&mod->memgroup, sizeof(*twin)) : NULL;
	if (twin)
	{
		for (i = 0; i < pc.numledges; i++)
			cont[i] = FTECONTENTS_BODY;	//(an array, so the static-prop piece counts stay theirs)
		memset(twin, 0, sizeof(*twin));
		Q_strlcpy(twin->name, mod->name, sizeof(twin->name));
		twin->type = mod->type;
		twin->loadstate = MLS_LOADED;
		ClearBounds(twin->mins, twin->maxs);
		if (VBSP_PhyBrushesT(twin, &trn, &pc, 0, cont, &brushes, &nb, NULL) &&
			(leafs = plugfuncs->Malloc(sizeof(*leafs)*nb)))
		{
			for (i = 0; i < nb; i++)
			{
				leafs[i].type = BIH_BRUSH;
				leafs[i].data.brush = &brushes[i];
				leafs[i].data.contents = brushes[i].contents;
				VectorCopy(brushes[i].absmins, leafs[i].mins);
				VectorCopy(brushes[i].absmaxs, leafs[i].maxs);
				AddPointToBounds(brushes[i].absmins, twin->mins, twin->maxs);
				AddPointToBounds(brushes[i].absmaxs, twin->mins, twin->maxs);
			}
			modfuncs->BIH_Build(twin, leafs, nb);
			plugfuncs->Free(leafs);
			twin->radius = RadiusFromBounds(twin->mins, twin->maxs);
			mod->vphysalt = twin;
		}
		else
		{	//one rejected piece (flat, not convex) leaves the whole model on its triangles at 17
			plugfuncs->GFreeAll(&twin->memgroup);
			Con_DPrintf("%s: .phy pieces refused as brushes; mover 17 keeps its triangle collision\n", mod->name);
		}
	}
	plugfuncs->Free(cont);
	plugfuncs->Free(pc.xyz);
	plugfuncs->Free(pc.idx);
	plugfuncs->Free(pc.ledgestart);
}

static q2mapsurface_t	nullsurface;

typedef struct
{
	q2cbrush_t *brushes;
	void *found;	//vbsp_bevels_t[count][2]: the brush's, then VBSP_FarBrushFix's
	int count;
	qboolean want, far;
} vbsp_brushjob_t;
#define BRUSHJOB_COUNT 64	//brushes a job
static void QDECL VBSP_FinalizeBrushes(void *ctx, int worker, int idx);
static void *VBSP_BevelSpace(int count);
static void VBSP_BevelsFound(model_t *mod, q2cbrush_t *brush, void *space, int idx);
static q2cbrush_t *VBSP_FarBrushFixed(model_t *mod, const q2cbrush_t *brush, q2cbrushside_t *sides, int numsides, void *space, int idx);

static unsigned int VBSP_TranslateContentBits(vbspinfo_t *prv, unsigned int source)
{
	unsigned int ret = 0;
	if (source & 0x0000ffff)
	{
		if (source & 0x0000000f)
		{
			if (source & 0x00000001)	ret |= prv->contentsremap[ 0];
			if (source & 0x00000002)	ret |= prv->contentsremap[ 1];
			if (source & 0x00000004)	ret |= prv->contentsremap[ 2];
			if (source & 0x00000008)	ret |= prv->contentsremap[ 3];
		}
		if (source & 0x000000f0)
		{
			if (source & 0x00000010)	ret |= prv->contentsremap[ 4];
			if (source & 0x00000020)	ret |= prv->contentsremap[ 5];
			if (source & 0x00000040)	ret |= prv->contentsremap[ 6];
			if (source & 0x00000080)	ret |= prv->contentsremap[ 7];
		}
		if (source & 0x000000f00)
		{
			if (source & 0x00000100)	ret |= prv->contentsremap[ 8];
			if (source & 0x00000200)	ret |= prv->contentsremap[ 9];
			if (source & 0x00000400)	ret |= prv->contentsremap[10];
			if (source & 0x00000800)	ret |= prv->contentsremap[11];
		}
		//FTESurf Patch 250: was 0x000000f00, a copy-paste of the nibble gate above,
		//so bits 12-15 were only translated when an unrelated bit 8-11 happened to
		//be set.  CONTENTS_AREAPORTAL (0x8000) is bit 15 and areaportal brushes
		//carry nothing else, so it was dropped on essentially every one in the
		//library.  Vis only -- Q2CONTENTS_AREAPORTAL is in no solid mask, and a
		//gate can only ever remove bits, so this never made anything solid.
		if (source & 0x0000f000)
		{
			if (source & 0x00001000)	ret |= prv->contentsremap[12];
			if (source & 0x00002000)	ret |= prv->contentsremap[13];
			if (source & 0x00004000)	ret |= prv->contentsremap[14];
			if (source & 0x00008000)	ret |= prv->contentsremap[15];
		}
	}
	if (source & 0xffff0000)
	{
		if (source & 0x000f0000)
		{
			if (source & 0x00010000)	ret |= prv->contentsremap[16];
			if (source & 0x00020000)	ret |= prv->contentsremap[17];
			if (source & 0x00040000)	ret |= prv->contentsremap[18];
			if (source & 0x00080000)	ret |= prv->contentsremap[19];
		}
		if (source & 0x00f00000)
		{
			if (source & 0x00100000)	ret |= prv->contentsremap[20];
			if (source & 0x00200000)	ret |= prv->contentsremap[21];
			if (source & 0x00400000)	ret |= prv->contentsremap[22];
			if (source & 0x00800000)	ret |= prv->contentsremap[23];
		}
		if (source & 0x0f000000)
		{
			if (source & 0x01000000)	ret |= prv->contentsremap[24];
			if (source & 0x02000000)	ret |= prv->contentsremap[25];
			if (source & 0x04000000)	ret |= prv->contentsremap[26];
			if (source & 0x08000000)	ret |= prv->contentsremap[27];
		}
		if (source & 0xf0000000)
		{
			if (source & 0x10000000)	ret |= prv->contentsremap[28];
			if (source & 0x20000000)	ret |= prv->contentsremap[29];
			if (source & 0x40000000)	ret |= prv->contentsremap[30];
			if (source & 0x80000000)	ret |= prv->contentsremap[31];
		}
	}
	return ret;
}

static void VBSP_SetParent (mnode_t *node, mnode_t *parent)
{
	node->parent = parent;
	if (node->contents != -1)
		return;
	VBSP_SetParent (node->children[0], node);
	VBSP_SetParent (node->children[1], node);
}

static void VBSP_FindBrushRange (vbspinfo_t	*prv, mnode_t *node, size_t *firstbrush, size_t *lastbrush)
{
	size_t u, b;
	mleaf_t *leaf;
	while (node->contents == -1)
	{	//walk every node to find every leaf...
		VBSP_FindBrushRange(prv, node->children[0], firstbrush, lastbrush);
		node = node->children[1];
	}

	leaf = (mleaf_t*)node;
	for (u = 0; u < leaf->numleafbrushes; u++)
	{
		b = prv->leafbrushes[leaf->firstleafbrush+u]-prv->brushes;
		if (*firstbrush > b)
			*firstbrush = b;
		if (*lastbrush < b+1)
			*lastbrush = b+1;
	}
}

static qboolean VBSP_LoadVertexes (model_t *loadmodel, qbyte *mod_base, vlump_t *l)
{
	dvertex_t	*in;
	mvertex_t	*out;
	size_t			i, count;

	in = (void *)(mod_base + l->fileofs);
	count = l->filelen / sizeof(*in);
	if (l->filelen % sizeof(*in) || count > SANITY_LIMIT(*out))
	{
		Con_Printf (CON_ERROR "VBSP_LoadVertexes: funny lump size in %s\n", loadmodel->name);
		return false;
	}
	out = plugfuncs->GMalloc(&loadmodel->memgroup, count*sizeof(*out));

	loadmodel->vertexes = out;
	loadmodel->numvertexes = count;

	for ( i=0 ; i<count ; i++, in++, out++)
	{
		out->position[0] = LittleFloat (in->point[0]);
		out->position[1] = LittleFloat (in->point[1]);
		out->position[2] = LittleFloat (in->point[2]);
	}

	return true;
}
static qboolean VBSP_LoadEdges (model_t *loadmodel, qbyte *mod_base, vlump_t *l)
{
	medge_t *out;
	size_t 	i, count;
	//Strata v25 (LUMP_EDGES_VERSION 1) widened the vertex indices from 16-bit to 32-bit.
	size_t elemsz = (l->version >= 1) ? sizeof(dledge_t) : sizeof(dsedge_t);

	count = l->filelen / elemsz;
	if (l->filelen % elemsz || count > SANITY_LIMIT(*out))
	{
		Con_Printf ("VBSP_LoadEdges: funny lump size in %s\n", loadmodel->name);
		return false;
	}
	out = plugfuncs->GMalloc(&loadmodel->memgroup, (count + 1) * sizeof(*out));

	loadmodel->edges = out;
	loadmodel->numedges = count;

	if (l->version >= 1)
	{
		dledge_t *in = (void *)(mod_base + l->fileofs);
		for ( i=0 ; i<count ; i++, in++, out++)
		{
			out->v[0] = LittleLong(in->v[0]);
			out->v[1] = LittleLong(in->v[1]);
		}
	}
	else
	{
		dsedge_t *in = (void *)(mod_base + l->fileofs);
		for ( i=0 ; i<count ; i++, in++, out++)
		{
			out->v[0] = (unsigned short)LittleShort(in->v[0]);
			out->v[1] = (unsigned short)LittleShort(in->v[1]);
		}
	}

	return true;
}
static qboolean VBSP_LoadSurfedges (model_t *loadmodel, qbyte *mod_base, vlump_t *l)
{
	size_t		i, count;
	unsigned int		*in, *out;

	in = (void *)(mod_base + l->fileofs);
	count = l->filelen / sizeof(*in);
	if (l->filelen % sizeof(*in) || count > SANITY_LIMIT(*out))
	{
		Con_Printf (CON_ERROR "VBSP_LoadSurfedges: funny lump size in %s\n",loadmodel->name);
		return false;
	}
	out = plugfuncs->GMalloc(&loadmodel->memgroup, count*sizeof(*out));

	loadmodel->surfedges = out;
	loadmodel->numsurfedges = count;

	for ( i=0 ; i<count ; i++)
		out[i] = LittleLong (in[i]);

	return true;
}

/*
=================
CMod_LoadSubmodels
=================
*/
static qboolean VBSP_LoadSubmodels (model_t *loadmodel, qbyte *mod_base, vlump_t *l)
{
	vbspinfo_t	*prv = (vbspinfo_t*)loadmodel->meshinfo;
	q2dmodel_t	*in;
	cmodel_t	*out;
	int			i, j, count;
	size_t		firstbrush, lastbrush;

	in = (void *)(mod_base + l->fileofs);
	if (l->filelen % sizeof(*in))
	{
		Con_Printf (CON_ERROR "VBSP_LoadSubmodels: funny lump size\n");
		return false;
	}
	count = l->filelen / sizeof(*in);

	if (count < 1)
	{
		Con_Printf (CON_ERROR "Map with no models\n");
		return false;
	}
	if (count > SANITY_MAX_Q2MAP_MODELS)
	{
		Con_Printf (CON_ERROR "Map has too many models\n");
		return false;
	}

	out = prv->cmodels = plugfuncs->GMalloc(&loadmodel->memgroup, count * sizeof(*prv->cmodels));
	prv->numcmodels = count;

	for (i=0 ; i<count ; i++, in++, out++)
	{
		for (j=0 ; j<3 ; j++)
		{	// spread the mins / maxs by a pixel
			out->mins[j] = LittleFloat (in->mins[j]) - 1;
			out->maxs[j] = LittleFloat (in->maxs[j]) + 1;
			out->origin[j] = LittleFloat (in->origin[j]);
		}
		out->headnode = loadmodel->nodes + LittleLong (in->headnode);
		out->firstsurface = LittleLong (in->firstface);
		out->numsurfaces = LittleLong (in->numfaces);

		firstbrush = ~0u;
		lastbrush = 0u;
		VBSP_FindBrushRange(prv, out->headnode, &firstbrush, &lastbrush);
		if (lastbrush > firstbrush)
		{
			out->firstbrush = firstbrush;
			out->num_brushes = lastbrush-firstbrush;
		}
	}

	AddPointToBounds(prv->cmodels[0].mins, loadmodel->mins, loadmodel->maxs);
	AddPointToBounds(prv->cmodels[0].maxs, loadmodel->mins, loadmodel->maxs);

	return true;
}

/*
=================
CMod_LoadBrushes

=================
*/
static qboolean VBSP_LoadBrushes (model_t *mod, qbyte *mod_base, vlump_t *l)
{
	vbspinfo_t	*prv = (vbspinfo_t*)mod->meshinfo;
	q2dbrush_t	*in;
	q2cbrush_t	*out;
	int			i, count;
	vbsp_brushjob_t job;

	in = (void *)(mod_base + l->fileofs);
	if (l->filelen % sizeof(*in))
	{
		Con_Printf (CON_ERROR "VBSP_LoadBrushes: funny lump size\n");
		return false;
	}
	count = l->filelen / sizeof(*in);

	if (count > SANITY_LIMIT(*out))
	{
		Con_Printf (CON_ERROR "Map has too many brushes");
		return false;
	}

	prv->brushes = plugfuncs->GMalloc(&mod->memgroup, sizeof(*out) * (count+1));
	prv->brushlightopaque = plugfuncs->GMalloc(&mod->memgroup, sizeof(*prv->brushlightopaque) * (count+1));
	prv->brushvisopaque = plugfuncs->GMalloc(&mod->memgroup, sizeof(*prv->brushvisopaque) * (count+1));

	out = prv->brushes;

	prv->numbrushes = count;
	//FTESurf Patch 1748: an exe without tail 1748 has no BIH_BRUSHPAIR and no model_t farfix fields
	prv->brushfarfix = vbsp_tail1748 ? plugfuncs->GMalloc(&mod->memgroup, sizeof(*prv->brushfarfix) * (count+1)) : NULL;

	/*Patch 318: reset here rather than at map load, because this is the one
	  place the counters are filled and submodel brushes come out of the same
	  lump -- there is no second pass to double-count. */
	vbsp_stat_bevelbrushes = vbsp_stat_bevelplanes = vbsp_stat_bevelfull = 0;

	job.brushes = out;
	job.count = count;
	job.want = !hl2_brushbevels || hl2_brushbevels->ival;
	job.far = job.want && prv->brushfarfix;
	job.found = VBSP_BevelSpace(count);
	if (!job.found)
		return false;
	for (i=0 ; i<count ; i++)
	{
		//FIXME: missing bounds checks
		out[i].brushside = &prv->brushsides[LittleLong(in[i].firstside)];
		out[i].numsides = LittleLong(in[i].numsides);
	}
	if (parallelfuncs)
		parallelfuncs->For(VBSP_FinalizeBrushes, &job, (count+BRUSHJOB_COUNT-1)/BRUSHJOB_COUNT);
	else for (i = 0; i*BRUSHJOB_COUNT < count; i++)
		VBSP_FinalizeBrushes(&job, 0, i);

	for (i=0 ; i<count ; i++, out++, in++)
	{
		prv->brushlightopaque[i] = !!(LittleLong(in->contents) & VBSP_MASK_LIGHTOPAQUE);
		{	//FTESurf Patch 879: SOLID or MOVEABLE, or OPAQUE with a side that draws (SURF_NODRAW 0x80)
			unsigned int c = LittleLong(in->contents);
			int k;
			qboolean vis = !!(c & (0x00000001u|0x00004000u));
			if (!vis && (c & 0x00000080u))
				for (k = 0; k < out->numsides && !vis; k++)
					vis = !(out->brushside[k].surface->c.flags & 0x0080);
			prv->brushvisopaque[i] = vis;
		}
		out->contents = VBSP_TranslateContentBits(prv, LittleLong(in->contents));
		VBSP_BevelsFound(mod, out, job.found, i);
		if (prv->brushfarfix)
			prv->brushfarfix[i] = VBSP_FarBrushFixed(mod, out, &prv->brushsides[LittleLong(in->firstside)], LittleLong(in->numsides), job.found, i);
	}
	plugfuncs->Free(job.found);
	if (prv->brushfarfix)
	{	//counted from the table: two maps can load on worker threads at once (review)
		unsigned int nfix = 0;
		for (i = 0; i < count; i++)
			nfix += !!prv->brushfarfix[i];
		mod->farfixbrushes = nfix;
		mod->farfixknown = true;
	}

	return true;
}

/*
=================
CMod_LoadPlanes
=================
*/
static qboolean VBSP_LoadPlanes (model_t *mod, qbyte *mod_base, vlump_t *l)
{
	int			i, j;
	mplane_t	*out;
	dplane_t 	*in;
	int			count;
	int			bits;

	in = (void *)(mod_base + l->fileofs);
	if (l->filelen % sizeof(*in))
	{
		Con_Printf (CON_ERROR "VBSP_LoadPlanes: funny lump size\n");
		return false;
	}
	count = l->filelen / sizeof(*in);

	if (count < 1)
	{
		Con_Printf (CON_ERROR "Map with no planes\n");
		return false;
	}
	// need to save space for box planes
	if (count > SANITY_LIMIT(*out))
	{
		Con_Printf (CON_ERROR "Map has too many planes (%i)\n", count);
		return false;
	}

	mod->planes = out = plugfuncs->GMalloc(&mod->memgroup, sizeof(*out) * count);
	mod->numplanes = count;

	for ( i=0 ; i<count ; i++, in++, out++)
	{
		bits = 0;
		for (j=0 ; j<3 ; j++)
		{
			out->normal[j] = LittleFloat (in->normal[j]);
			if (out->normal[j] < 0)
				bits |= 1<<j;
		}

		out->dist = LittleFloat (in->dist);
		out->type = LittleLong (in->type);
		out->signbits = bits;
	}

	return true;
}

/*
=================
CMod_LoadLeafBrushes
=================
*/
static qboolean VBSP_LoadLeafBrushes (model_t *mod, qbyte *mod_base, vlump_t *l)
{
	vbspinfo_t	*prv = (vbspinfo_t*)mod->meshinfo;
	int			i;
	q2cbrush_t	**out;
	int			count;
	//Strata v25 (LUMP_LEAFBRUSHES_VERSION 1) widened leafbrushes from 16-bit to 32-bit.
	qboolean wide = (l->version >= 1);
	size_t elemsz = wide ? sizeof(unsigned int) : sizeof(unsigned short);
	unsigned short *ins = (void *)(mod_base + l->fileofs);
	unsigned int   *inl = (void *)(mod_base + l->fileofs);

	if (l->filelen % elemsz)
	{
		Con_Printf (CON_ERROR "VBSP_LoadLeafBrushes: funny lump size\n");
		return false;
	}
	count = l->filelen / elemsz;

	if (count < 1)
	{
		Con_Printf (CON_ERROR "Map with no planes\n");
		return false;
	}
	// need to save space for box planes
	if (count > SANITY_LIMIT(**out))
	{
		Con_Printf (CON_ERROR "Map has too many leafbrushes\n");
		return false;
	}

	//prv->numbrushes is because of submodels being weird.
	out = prv->leafbrushes = plugfuncs->GMalloc(&mod->memgroup, sizeof(*out) * (count+prv->numbrushes));
	prv->numleafbrushes = count;

	for ( i=0 ; i<count ; i++, out++)
		*out = prv->brushes + (wide ? LittleLong(inl[i]) : (unsigned short)(short)LittleShort(ins[i]));

	return true;
}

typedef struct
{
	float		vecs[2][4];		// [s/t][xyz offset]
	float		lmvecs[2][4];	//well that's awkward
	int			flags;			// miptex flags + overrides
	int			textureindex;
} hltexinfo_t;
static qboolean VBSP_LoadSurfaces (model_t *mod, qbyte *mod_base, vlump_t *l)
{
	vbspinfo_t	*prv = (vbspinfo_t*)mod->meshinfo;
	hltexinfo_t	*in;
	q2mapsurface_t	*out;
	int			i, count;

	in = (void *)(mod_base + l->fileofs);
	if (l->filelen % sizeof(*in))
	{
		Con_Printf (CON_ERROR "VBSP_LoadSurfaces: funny lump size\n");
		return false;
	}
	count = l->filelen / sizeof(*in);
	if (count < 1)
	{
		Con_Printf (CON_ERROR "Map with no surfaces\n");
		return false;
	}
//	if (count > MAX_Q2MAP_TEXINFO)
//		Host_Error ("Map has too many surfaces");

	mod->numtexinfo = count;
	out = prv->surfaces = plugfuncs->GMalloc(&mod->memgroup, count * sizeof(*prv->surfaces));

	for ( i=0 ; i<count ; i++, in++, out++)
	{
		Q_strncpyz (out->c.name, "FIXME", sizeof(out->c.name));
		Q_strncpyz (out->rname, "FIXME", sizeof(out->rname));
		out->c.flags = LittleLong (in->flags);
		out->c.value = 0;
	}

	return true;
}

typedef struct
{
	//shared with q2dnode_t
	int			planenum;
	int			children[2];	// negative numbers are -(leafs+1), not nodes
	short		mins[3];		// for frustom culling
	short		maxs[3];
	unsigned short	firstface;
	unsigned short	numfaces;	// counting both sides

	//new for hl2
	unsigned short	area;
	unsigned short pad;
} hl2dnode_t;
typedef struct
{	//Strata v25 (LUMP_NODES_VERSION 1): float bounds + 32-bit face refs
	int			planenum;
	int			children[2];
	float		mins[3];
	float		maxs[3];
	unsigned int	firstface;
	unsigned int	numfaces;
	short		area;
} strata_dnode_t;
/*FTESurf Patch 2735: which clusters lie under each node. vbsp numbers them as it walks the tree, so a node's are one run
  with nothing missing; where that cannot be shown (.all false) VBSP_NodeVisible asks the children.*/
static struct vbspnodeclusters_s VBSP_NodeClusters (model_t *mod, struct vbspnodeclusters_s *out, int nodenum)
{
	struct vbspnodeclusters_s r, a, b;
	if (nodenum < 0)
	{
		r.first = r.last = (-1-nodenum < mod->numleafs)?mod->leafs[-1-nodenum].cluster:-1;
		r.all = true;
		return r;
	}
	if (nodenum >= mod->numnodes || out[nodenum].last != -2)
	{	//a broken map's child, or done already (or being done: a loop in a broken map)
		r.first = r.last = -1;
		r.all = true;
		return nodenum < mod->numnodes?out[nodenum]:r;
	}
	out[nodenum].first = out[nodenum].last = -1;
	a = VBSP_NodeClusters(mod, out, mod->nodes[nodenum].childnum[0]);
	b = VBSP_NodeClusters(mod, out, mod->nodes[nodenum].childnum[1]);
	if (a.last < 0)
		r = b;
	else if (b.last < 0)
		r = a;
	else
	{
		r.first = min(a.first, b.first);
		r.last = max(a.last, b.last);
		r.all = a.all && b.all && a.first <= b.last+1 && b.first <= a.last+1;
	}
	out[nodenum] = r;
	return r;
}
static qboolean VBSP_LoadNodes (model_t *mod, qbyte *mod_base, vlump_t *l)
{
	int			child;
	mnode_t		*out;
	int			i, j, count;
	qboolean	wide = (l->version >= 1);
	size_t		elemsz = wide ? sizeof(strata_dnode_t) : sizeof(hl2dnode_t);
	hl2dnode_t	*ins = (void *)(mod_base + l->fileofs);
	strata_dnode_t *inl = (void *)(mod_base + l->fileofs);

	if (l->filelen % elemsz)
	{
		Con_Printf (CON_ERROR "VBSP_LoadNodes: funny lump size\n");
		return false;
	}
	count = l->filelen / elemsz;

	if (count < 1)
	{
		Con_Printf (CON_ERROR "Map has no nodes\n");
		return false;
	}
	if (count > SANITY_LIMIT(*out))
	{
		Con_Printf (CON_ERROR "Map has too many nodes\n");
		return false;
	}

	out = plugfuncs->GMalloc(&mod->memgroup, sizeof(mnode_t)*count);

	mod->nodes = out;
	mod->numnodes = count;

	for (i=0 ; i<count ; i++, out++)
	{
		int planenum, children[2];
		unsigned int firstface, numfaces;

		memset(out, 0, sizeof(*out));

		if (wide)
		{
			for (j=0 ; j<3 ; j++)
			{
				out->minmaxs[j]   = LittleFloat (inl[i].mins[j]);
				out->minmaxs[3+j] = LittleFloat (inl[i].maxs[j]);
			}
			planenum    = LittleLong(inl[i].planenum);
			firstface   = LittleLong(inl[i].firstface);
			numfaces    = LittleLong(inl[i].numfaces);
			children[0] = LittleLong(inl[i].children[0]);
			children[1] = LittleLong(inl[i].children[1]);
		}
		else
		{
			for (j=0 ; j<3 ; j++)
			{
				out->minmaxs[j]   = LittleShort (ins[i].mins[j]);
				out->minmaxs[3+j] = LittleShort (ins[i].maxs[j]);
			}
			planenum    = LittleLong(ins[i].planenum);
			firstface   = (unsigned short)LittleShort(ins[i].firstface);
			numfaces    = (unsigned short)LittleShort(ins[i].numfaces);
			children[0] = LittleLong(ins[i].children[0]);
			children[1] = LittleLong(ins[i].children[1]);
		}

		out->plane = mod->planes + planenum;
		out->firstsurface = firstface;
		out->numsurfaces = numfaces;
		out->contents = -1;	// differentiate from leafs

		for (j=0 ; j<2 ; j++)
		{
			child = children[j];
			out->childnum[j] = child;
			if (child < 0)
				out->children[j] = (mnode_t *)(mod->leafs + -1-child);
			else
				out->children[j] = mod->nodes + child;
		}
	}

	VBSP_SetParent (mod->nodes, NULL);	// sets nodes and leafs

	{	//FTESurf Patch 2735
		vbspinfo_t *prv = (vbspinfo_t*)mod->meshinfo;
		prv->nodeclusters = plugfuncs->GMalloc(&mod->memgroup, count * sizeof(*prv->nodeclusters));
		for (i = 0; i < count; i++)
			prv->nodeclusters[i].last = -2;
		for (i = 0; i < count; i++)		//each brush model has a tree of its own
			VBSP_NodeClusters(mod, prv->nodeclusters, i);
	}

	return true;
}
typedef struct
{
	//copied from q2dleaf_t
	int				contents;			// OR of all brushes (NOTE: hl2 doesn't seem to have these all set properly, at least for detail brushes)

	short			cluster;
	short			area;

	short			mins[3];			// for frustum culling
	short			maxs[3];

	unsigned short	firstleafface;
	unsigned short	numleaffaces;

	unsigned short	firstleafbrush;
	unsigned short	numleafbrushes;

	//new for hl2
	short leafwaterid;
	struct	//present in v19. gone in v20.
	{
		qbyte rgb[3];
		signed char e;
	} light[6];
	short pad;
} hl2dleaf_t;
typedef struct
{	//Strata v25 (LUMP_LEAFS_VERSION 2): 32-bit cluster + float bounds + 32-bit leafface/leafbrush refs
	int				contents;
	int				cluster;
	int				areaflags;		// area:17, flags:15
	float			mins[3];
	float			maxs[3];
	unsigned int	firstleafface;
	unsigned int	numleaffaces;
	unsigned int	firstleafbrush;
	unsigned int	numleafbrushes;
	int				leafwaterid;
} strata_dleaf_t;

static qboolean VBSP_LoadLeafs (model_t *mod, qbyte *mod_base, vlump_t *l, int ver)
{
	vbspinfo_t	*prv = (vbspinfo_t*)mod->meshinfo;
	int			i, j;
	mleaf_t		*out;
	qbyte		*inbase = mod_base + l->fileofs;
	int			count;
	qboolean	wide = (l->version >= 2);	//LUMP_LEAFS_VERSION 2 = Strata widened struct
	size_t		insize;
	struct modelambient *lightpoint = NULL;
	int			clusterbound;					//FTESurf Patch 277(b): exclusive upper bound on a leaf's cluster, see below
	int			badclusters = 0, badleaf = 0, badvalue = 0;

	if (wide)
		insize = sizeof(strata_dleaf_t);	//56, but a different layout to v19's 56
	else if (ver == 19)
		insize = 56;	//older maps have some lighting info here.
	else
		insize = 32;

	if (l->filelen % insize)
	{
		Con_Printf (CON_ERROR "VBSP_LoadLeafs: funny lump size\n");
		return false;
	}
	count = l->filelen / insize;

	if (count < 1)
	{
		Con_Printf (CON_ERROR "Map with no leafs\n");
		return false;
	}
	// need to save space for box planes
	if (count > SANITY_LIMIT(*out))
	{
		Con_Printf (CON_ERROR "Map has too many leafs\n");
		return false;
	}

	out = plugfuncs->GMalloc(&mod->memgroup, sizeof(*out) * (count+1));
	mod->numclusters = 0;

	mod->leafs = out;
	mod->numleafs = count;
	prv->leafwater = plugfuncs->GMalloc(&mod->memgroup, sizeof(*prv->leafwater) * count);

	/*
	FTESurf Patch 277(b) (Patch 273's open item b) -- A LEAF'S CLUSTER IS MAP DATA AND WAS NEVER CHECKED.

	The loop below derives mod->numclusters as max(cluster)+1, so it cannot bound the
	value against itself, and VBSP_ClusterPVS/PHS then index prv->vis->bitofs[cluster]
	with that unchecked number.  On the Strata path the read is a raw signed int32
	(a cluster of 0x7fffffff makes the +1 below signed overflow); on the classic path it
	is a uint16 with only 0xffff mapped to -1, so 0..65534 all pass.

	The bound that IS trustworthy here is the vis lump's own count: VBSP_LoadModel calls
	VBSP_LoadVisibility four lines before VBSP_LoadLeafs, and it has already checked
	numclusters against the lump length (and turned a 0-cluster header into "no vis").  When there is no vis lump prv->vis is NULL
	and the clusters are only ever used as indices into arrays sized from their own
	maximum, so the only hard bound is that a map cannot have more clusters than leafs
	(vbsp assigns one cluster per non-solid leaf);
	that keeps the unvised path working and stops a corrupt value from sizing the
	Patch 273 bucket index in the gigabytes.

	MEASURED, not assumed: a census of all 1310 library maps (lumps LZMA-decoded,
	stride from the lump version) found NO leaf this rewrites -- 0 clusters >= the vis
	count, 0 below -1, and on all 1261 vised maps max(cluster)+1 equals the vis count
	exactly.  So on a shipped map this is inert and the output is byte-identical; it
	exists for the map that is not shipped yet.  A rewritten leaf becomes -1 (no
	cluster): it is never marked from a PVS row, and if the view is in it the whole
	model is drawn (VBSP_MarkLeaves' clusters[0] == -1 branch).  If the rewritten leaf
	was its cluster's only member the derived count drops below the vis count; that is
	harmless (every row and bucket walk is sized from mod->numclusters) and it is why
	the bucketed line on a fixture reads one cluster short.  Counted and reported ONCE
	per map after the loop.
	*/
	clusterbound = prv->vis ? prv->vis->numclusters : count;

	prv->leafflags = plugfuncs->GMalloc(&mod->memgroup, count);
	if (!wide && ver == 19)
	{
		prv->leaflight = plugfuncs->GMalloc(&mod->memgroup, sizeof(*out) * count);
		lightpoint = plugfuncs->GMalloc(&mod->memgroup, sizeof(*lightpoint) * count);
	}

	for ( i=0 ; i<count ; i++, out++)
	{
		memset(out, 0, sizeof(*out));

		if (wide)
		{
			strata_dleaf_t *in = (strata_dleaf_t*)(inbase + (size_t)i*insize);
			for (j=0 ; j<3 ; j++)
			{
				out->minmaxs[j]   = LittleFloat (in->mins[j]);
				out->minmaxs[3+j] = LittleFloat (in->maxs[j]);
			}
			out->contents = VBSP_TranslateContentBits(prv, LittleLong(in->contents));
			out->cluster = LittleLong(in->cluster);		//already signed; -1 = no cluster
			out->area = LittleLong(in->areaflags) & 0x1ffff;	//low 17 bits; upper 15 are flags
			prv->leafflags[i] = ((unsigned int)LittleLong(in->areaflags) >> 17) & 0xff;
			out->firstleafbrush = LittleLong(in->firstleafbrush);
			out->numleafbrushes = LittleLong(in->numleafbrushes);
			out->firstmarksurface = mod->marksurfaces + LittleLong(in->firstleafface);
			out->nummarksurfaces = LittleLong(in->numleaffaces);
			prv->leafwater[i] = LittleLong(in->leafwaterid);
		}
		else
		{
			hl2dleaf_t *in = (hl2dleaf_t*)(inbase + (size_t)i*insize);
			for (j=0 ; j<3 ; j++)
			{
				out->minmaxs[j]   = LittleShort (in->mins[j]);
				out->minmaxs[3+j] = LittleShort (in->maxs[j]);
			}
			out->contents = VBSP_TranslateContentBits(prv, LittleLong(in->contents));
			out->cluster = (unsigned short)LittleShort (in->cluster);
			if (out->cluster == 0xffff)
				out->cluster = -1;
			out->area = (unsigned short)LittleShort (in->area) & 0x1ff;	//upper part is flags.
			prv->leafflags[i] = (unsigned short)LittleShort (in->area) >> 9;
			out->firstleafbrush = (unsigned short)LittleShort (in->firstleafbrush);
			out->numleafbrushes = (unsigned short)LittleShort (in->numleafbrushes);
			out->firstmarksurface = mod->marksurfaces + (unsigned short)LittleShort(in->firstleafface);
			out->nummarksurfaces = (unsigned short)LittleShort(in->numleaffaces);
			prv->leafwater[i] = (short)LittleShort(in->leafwaterid);

			if (lightpoint)
			{
				for (j = 0; j < 6; j++)
				{
					float e = pow(2, in->light[j].e);
					lightpoint->sides[j][0] = e * in->light[j].rgb[0];
					lightpoint->sides[j][1] = e * in->light[j].rgb[1];
					lightpoint->sides[j][2] = e * in->light[j].rgb[2];
				}
				prv->leaflight[i].count = 1;
				prv->leaflight[i].point = lightpoint++;
			}
		}

		if (out->cluster < -1 || out->cluster >= clusterbound)
		{	//FTESurf Patch 277(b): see the essay above the loop.  Counted here, reported once below.
			if (!badclusters++)
			{
				badleaf = i;
				badvalue = out->cluster;
			}
			out->cluster = -1;
		}

		if (out->cluster >= mod->numclusters)
			mod->numclusters = out->cluster + 1;
	}
	mod->pvsbytes = ((mod->numclusters + 31)>>3)&~3;

	/*FTESurf Patch 2179: A MAP WHOSE EVERY LEAF IS IN AREA 0 HAS NO AREAS, AND AREA 0 IS WHERE YOU PLAY.

	  vbsp puts solid and outside leaves in area 0 and playable space in areas 1+, so VBSP_EdictInFatPVS reads an
	  entity in area 0 seen from area 0 as "fully outside the world, invisible to all". A map compiled without its
	  areas flooded (bhop_anomalous, an HL1 conversion with no vis: all 7559 leaves in area 0) then sends NO
	  area-tested entity to anyone: its func_walls had to be forced by QC (P2118), and its ladders -- func_brush
	  entities, the only brushes on the map with the ladder contents -- never reached client prediction, so every
	  climb mispredicted every tick (at 300 ms the corrections forced a full replay each frame: 4-5 ms of prediction,
	  under 180 fps). Source never culls area 0 when it draws either (Patch 1271 here). With no second
	  area there is nothing for an area test to separate, so such a map skips it; the PVS test stays.*/
	{
		int k;
		prv->area0only = true;
		for (k = 0; k < count; k++)
			if (mod->leafs[k].area != 0)
			{
				prv->area0only = false;
				break;
			}
	}
	if (badclusters)	//FTESurf Patch 277(b): one line per map, never per leaf
		Con_Printf(CON_WARNING "%s: %i of %i leafs have a cluster outside 0..%i (first: leaf %i = %i) -- treated as -1 (no cluster)\n",
			mod->name, badclusters, count, clusterbound - 1, badleaf, badvalue);

	/*
	FTESurf Patch 273 -- BUCKET THE LEAVES BY CLUSTER.

	IT HAS TO BE HERE AND NOWHERE EARLIER, and that is not a style preference.
	VBSP_LoadVisibility runs FIRST (see the load order in VBSP_LoadMap) and sets
	mod->numclusters from the vis lump's own header; the loop directly above then
	OVERWRITES it with max(leaf->cluster)+1.  Building the index against the
	earlier value gives an array of the wrong length, and the failure mode is a
	rare out-of-bounds write on some other map -- not a crash on load here.  The
	line above this comment is the first point at which numclusters is final.

	`out` has been walked off the end of the array by the loop, so re-derive from
	mod->leafs rather than reusing it.

	GMalloc is calloc-backed, so first[] starts zeroed and the histogram is a
	straight ++.  Both arrays hang off mod->memgroup and die with the model.
	*/
	if (mod->numclusters > 0 && count > 0)
	{
		unsigned int *first;
		unsigned int n = 0, k;
		mleaf_t *lv = mod->leafs;
		int c;

		first = plugfuncs->GMalloc(&mod->memgroup, sizeof(*first) * (mod->numclusters + 1));

		for (i = 0; i < count; i++)			//pass 1: histogram into first[c+1]
		{
			c = lv[i].cluster;
			if (c >= 0 && c < mod->numclusters)
			{	first[c+1]++;	n++;	}
		}
		for (i = 0; i < mod->numclusters; i++)	//pass 2: prefix sum
			first[i+1] += first[i];

		prv->clusterleafs = plugfuncs->GMalloc(&mod->memgroup, sizeof(*prv->clusterleafs) * (n?n:1));

		for (i = 0; i < count; i++)			//pass 3: scatter, first[] as cursor
		{
			c = lv[i].cluster;
			if (c >= 0 && c < mod->numclusters)
				prv->clusterleafs[first[c]++] = (unsigned int)i;
		}
		//pass 3 left first[c] == end-of-cluster-c, i.e. shifted one left.
		//slide it back so first[c]..first[c+1] brackets cluster c again.
		for (k = mod->numclusters; k > 0; k--)
			first[k] = first[k-1];
		first[0] = 0;

		prv->clusterfirstleaf = first;
		prv->numclusteredleafs = n;

		Con_DPrintf("%s: %u of %i leafs bucketed into %i clusters (%u KB)\n",
			mod->name, n, count, mod->numclusters,
			(unsigned)((sizeof(*first)*(mod->numclusters+1) + sizeof(*prv->clusterleafs)*n) >> 10));
	}

	return true;
}

#define TERRAIN_NOBOX		0x4	//moving boxes pass: the player walks through

#define TERRAIN_MARKED		0x80000000u	//the word holds marks

typedef struct
{	//the main displacement lump
	vec3_t position;	//not really sure how to use this.
	int firstvert;		//((1<<power)+1) squared verts
	/*
	An index into VLUMP_DISP_TRIFLAGS, not flags.  UNREAD on purpose.  Across all
	1310 maps, 178459 displacements and 20.5M triangles, only the values 2 and 6 ever
	occur there, and 41.8% of the triangles carry one: so the lump is filled, and
	nothing in it says that a triangle is not drawn or not solid.  Reading it would
	cost a lookup per triangle on every displacement in the game for nothing.
	*/
	int firsttriflags;
	int power;
	int mintess;	//a tessellation number, OR the TERRAIN_* marks when TERRAIN_MARKED is set. See above.
	float smoothangle;
	unsigned int contents;
	unsigned short faceidx; //mod->surfaces index
	unsigned int lightmapalphaoffset;	//erk, rgba? that's going to restrict lightmap formats.
	unsigned int lightofs;	//extents? cabbage? oh noes we've gone mad again! or is this some special blend weights in addition to the surface's lighting?
	struct
	{	//erk
		unsigned short peer;
		unsigned char orientation;
		unsigned char span;
		unsigned char peerspan;
	} edgepeers[8];	//two per edge
	struct
	{	//no idea how this works
		unsigned short peer[4];
		unsigned char numpeers;
	} cornerpeers[4];
	unsigned int allowedverts[10];
} hl2ddisplacement_t;
typedef struct
{
	vec3_t norm;
	float dist;
	float alpha;	//vertex alpha.
} hl2displacementvert_t;
static qboolean VBSP_LoadDisplacements (model_t *mod, qbyte *mod_base, vlump_t *lumps)
{
	vbspinfo_t			*prv = (vbspinfo_t*)mod->meshinfo;
	vlump_t 			*l = &lumps[VLUMP_DISP_INFO];
	vlump_t 			*vl = &lumps[VLUMP_DISP_VERTS];
	dispinfo_t			*out;
	int					i, count, x, y;
	hl2displacementvert_t *inv;
	struct dispvert_s	*verts;
	vecV_t				*xyz;
	index_t 			*indexes;
	index_t 			*cindexes;	//FTESurf Patch 256
	size_t				maxverts, maxflipped;
	msurface_t 			*surf;
	float *sverts[4];
	signed int e, idx;
	float fx,fy;
	vec3_t p, base;
	size_t stride;

	int primary;
	float pdist,dist;

	//Strata v25 (LUMP_DISPINFO_VERSION 1): faceidx widened 16->32 bit and the neighbour
	//arrays grew, so the record STRIDE is 232 not 176.  Every field the loader reads (position, firstvert,
	//power, contents, faceidx) sits at the SAME offset in both layouts -- only faceidx's width and the
	//overall stride differ -- so read fields through the classic struct but stride/faceidx per version.
	qbyte  *dispbase = mod_base + l->fileofs;
	qboolean dispwide = (l->version >= 1);
	size_t  dispstride = dispwide ? 232 : sizeof(hl2ddisplacement_t);
	#define DISPAT(idx) ((hl2ddisplacement_t*)(dispbase + (size_t)(idx)*dispstride))
	#define DISPFACE(dp) (dispwide ? (unsigned int)LittleLong(*(unsigned int*)((qbyte*)(dp)+36)) : (dp)->faceidx)

	if (l->filelen % dispstride)
	{
		Con_Printf ("VBSP_LoadDisplacements: funny lump size in %s\n",mod->name);
		return false;
	}
	count = l->filelen / dispstride;
	if (!count)
		return true;	//nothing to worry about.
	out = plugfuncs->GMalloc(&mod->memgroup, count*sizeof(*out));

	for (maxverts = 0, i = 0; i < count; i++)
		maxverts += ((1<<DISPAT(i)->power)) * ((1<<DISPAT(i)->power));
	indexes = plugfuncs->GMalloc(&mod->memgroup, maxverts*sizeof(*indexes)*6);

	/*
	FTESurf Patch 256: THE COLLISION TRIANGLES ARE WOUND BACKWARDS ON A THIRD OF
	ALL DISPLACEMENTS, AND THE PLAYER STANDS FOUR UNITS ABOVE THE TERRAIN.

	com_bih.c:305 builds a collision triangle's face plane as
	cross(p1-p2, p3-p2), and com_bih.c:309 then gives it a hardcoded four units
	of solid BEHIND that plane:  planes[1].dist = -planes[0].dist + 4.  The prism
	is one-sided, so which way that plane points decides whether those four units
	are buried under the terrain (right) or stacked on top of it (wrong).

	Nothing here ever told it.  The winding of the index pattern below is fixed in
	(x,y) grid space, and whether that comes out clockwise or anticlockwise in the
	world depends on the order of the four base verts -- which comes from the face,
	which Source winds around its OUTWARD normal, which is (side ? -plane : +plane).
	So on a dface_t with side set -- SURF_PLANEBACK here, :2495 -- every triangle
	is handed to the BIH inside out.

	MEASURED, reimplementing this whole function over the map library (23 maps with
	displacements, 10288 displacements, 1.1M collision triangles):

		side==0   7183 displacements   741880 tris outward (99.66%)     2536 inverted
		side==1   3105 displacements     1287 tris outward  (0.36%)   354585 INVERTED

	That is not a tendency, it is the discriminator, and side==1 is 30.2% of every
	displacement in the library.  On all of them the player rests 4/|n_z| units up
	-- 4 flat, 5.7 on a 45 degree face -- on an invisible slab, with a perfectly
	standable up normal, so nothing about it reads as a collision bug.  Where such
	a displacement meets a correctly wound neighbour that is a 4-6 unit step with
	no visual cue at all: the seam snag.

	The fix is a separate index array rather than a flip in place, because idx is
	memcpy'd straight into the render mesh at :2761 and the renderer is not part of
	this bug.  Cost is one index_t per index on the flipped third of displacements.
	*/
	for (maxflipped = 0, i = 0; i < count; i++)
	{
		unsigned int fi = DISPFACE(DISPAT(i));
		if (fi < (unsigned int)mod->numsurfaces &&
			(mod->surfaces[fi].flags & SURF_PLANEBACK))
			maxflipped += ((1<<DISPAT(i)->power)) * ((1<<DISPAT(i)->power));
	}
	cindexes = maxflipped ? plugfuncs->GMalloc(&mod->memgroup, maxflipped*sizeof(*cindexes)*6) : NULL;

	for (maxverts = 0, i = 0; i < count; i++)
		maxverts += ((1<<DISPAT(i)->power)+1) * ((1<<DISPAT(i)->power)+1);
	verts = plugfuncs->GMalloc(&mod->memgroup, maxverts*sizeof(*verts));
	xyz = plugfuncs->GMalloc(&mod->memgroup, maxverts*sizeof(*xyz));

	prv->displacements = out;
	prv->numdisplacements = count;
	for (i = 0; i < count; i++, out++)
	{
		hl2ddisplacement_t *in = DISPAT(i);
		unsigned int faceidx = DISPFACE(in);
		surf = mod->surfaces + faceidx;
		if (surf->numedges != 4)
		{
			Con_Printf ("VBSP_LoadDisplacements: displacement surface doesn't have 4 edges in %s\n",mod->name);
			return false;
		}

		//find the 4 verts... messy.
		for (x = 0; x < 4; x++)
		{
			e = mod->surfedges[surf->firstedge+x];
			idx = e < 0;
			if (idx)
				e = -e;
			if (e < 0 || e >= mod->numedges)
				sverts[x] = mod->vertexes[0].position;
			else
				sverts[x] = mod->vertexes[mod->edges[e].v[idx]].position;
		}

		//this is just stupid and pointless.
		//the in->position point tells us which point is the primary one, instead of just rotating the edges.
		primary = 0;
		pdist = FLT_MAX;
		for (x = 0; x < 4; x++)
		{
			VectorSubtract(sverts[x], in->position, p);
			dist = DotProduct(p,p);
			if (dist < pdist)
			{
				pdist = dist;
				primary = x;
			}
		}

		out->surf = surf;
		prv->surfdisp[faceidx] = out;	//the surface needs to be able to get its proper info when building vbos
		surf->flags |= SURF_DISPLACEMENT;	//FTESurf Patch 2303: batched apart for r_wireframe_displacements (faces load first)
		ClearBounds(out->aamin, out->aamax);
		out->lightopaque = !!(in->contents & VBSP_MASK_LIGHTOPAQUE);
		out->contents = VBSP_TranslateContentBits(prv,in->contents);
		//FTESurf Patch 250: marks only when the top bit says so; without it the
		//word is a tessellation number and marks nothing.
		out->collflags = (in->mintess & TERRAIN_MARKED) ? (in->mintess & ~TERRAIN_MARKED) : 0;
		out->width = (1<<in->power);
		out->height = (1<<in->power);

		out->idx = indexes;
		stride = out->width+1;
		for (y=0 ; y<out->height ; y++)
		for (x=0 ; x<out->width ; x++)
		{
			if ((x+y)&1)
			{	//a diamond pattern - flipping alternately
				*indexes++ = (x+0)+(y+1)*stride;
				*indexes++ = (x+1)+(y+1)*stride;
				*indexes++ = (x+1)+(y+0)*stride;
				*indexes++ = (x+0)+(y+1)*stride;
				*indexes++ = (x+1)+(y+0)*stride;
				*indexes++ = (x+0)+(y+0)*stride;
			}
			else
			{
				*indexes++ = (x+0)+(y+0)*stride;
				*indexes++ = (x+0)+(y+1)*stride;
				*indexes++ = (x+1)+(y+1)*stride;
				*indexes++ = (x+0)+(y+0)*stride;
				*indexes++ = (x+1)+(y+1)*stride;
				*indexes++ = (x+1)+(y+0)*stride;
			}
		}
		out->numindexes = indexes - out->idx;

		//FTESurf Patch 256: the outward-wound copy the BIH gets.  Swapping the
		//last two indices of each triangle is the whole flip; the render mesh
		//keeps out->idx untouched.  hl2_dispwinding 0 aliases them again and
		//reproduces every build before this one exactly.
		if (cindexes && hl2_dispwinding->ival && (surf->flags & SURF_PLANEBACK))
		{
			out->cidx = cindexes;
			for (x = 0; x < (int)out->numindexes; x += 3)
			{
				*cindexes++ = out->idx[x+0];
				*cindexes++ = out->idx[x+2];
				*cindexes++ = out->idx[x+1];
			}
		}
		else
			out->cidx = out->idx;

		inv = (void *)(mod_base + vl->fileofs);
		inv += in->firstvert;
		out->verts = verts;
		out->xyz = xyz;
		for (y = 0; y <= out->height; y++)
			for (x = 0; x <= out->width; x++)
			{
				//I have no idea if this is right. probably not. oh well.
				fx = (float)x/out->width;
				fy = (float)y/out->height;
				VectorClear(base);
				VectorMA(base, (1-fx)*(1-fy), sverts[(primary+0)&3], base);
				VectorMA(base, (1-fx)*(  fy), sverts[(primary+1)&3], base);
				VectorMA(base, (  fx)*(  fy), sverts[(primary+2)&3], base);
				VectorMA(base, (  fx)*(1-fy), sverts[(primary+3)&3], base);
				verts->st[0] = DotProduct(base, surf->texinfo->vecs[0]) + surf->texinfo->vecs[0][3];
				verts->st[1] = DotProduct(base, surf->texinfo->vecs[1]) + surf->texinfo->vecs[1][3];

				VectorScale(inv->norm, inv->dist*hl2_displacement_scale->value, p);
				VectorNormalize2(p, verts->norm);
				VectorAdd(base, p, (*xyz));
				verts->alpha = inv->alpha;
				AddPointToBounds((*xyz), out->aamin, out->aamax);

				inv++;
				verts++;
				xyz++;
			}

		surf->mesh->numindexes = out->numindexes;
		surf->mesh->numvertexes = verts-out->verts;
	}
	return true;
}

typedef struct
{
	short		planenum;
	qbyte		side;
	qbyte		onnode;	//o.O

	int			firstedge;		// we must support > 64k edges
	unsigned short		numedges;
	unsigned short		texinfo;

	unsigned short		dispinfo;
	short		fogvolume;

// lighting info
	qbyte		styles[4];
	int			lightofs;		// start of [numstyles*surfsize] samples
	float		surfacearea;
	int			extents_min[2];
	int			extents_size[2];

	int			origface;
	unsigned short numprims;
	unsigned short firstprim;
	unsigned int smoothinggroup;
} hl2dface_t;

typedef struct
{
	unsigned short planenum;
	short texinfo;
	unsigned short dispinfo;
	short bevel;
} hl2dbrushside_t;
typedef struct
{	//Strata v25 (LUMP_BRUSHSIDES_VERSION 1): 32-bit planenum/texinfo + a `thin` byte
	unsigned int	planenum;
	int				texinfo;
	int				dispinfo;
	unsigned char	bevel;
	unsigned char	thin;
} strata_dbrushside_t;
static qboolean VBSP_LoadBrushSides (model_t *mod, qbyte *mod_base, vlump_t *l)
{
	vbspinfo_t	*prv = (vbspinfo_t*)mod->meshinfo;
	unsigned int			i, j;
	q2cbrushside_t	*out;
	int			count;
	unsigned int			num;
	//Strata v25 widened planenum (16->32) and texinfo (16->32) and added a `thin` byte.
	qboolean wide = (l->version >= 1);
	size_t elemsz = wide ? sizeof(strata_dbrushside_t) : sizeof(hl2dbrushside_t);
	hl2dbrushside_t     *ins = (void *)(mod_base + l->fileofs);
	strata_dbrushside_t *inl = (void *)(mod_base + l->fileofs);

	if (l->filelen % elemsz)
	{
		Con_Printf (CON_ERROR "VBSP_LoadBrushSides: funny lump size\n");
		return false;
	}
	count = l->filelen / elemsz;

	// need to save space for box planes
	if (count > SANITY_MAX_MAP_BRUSHSIDES)
	{
		Con_Printf (CON_ERROR "Map has too many brushsides (%i)\n", count);
		return false;
	}

	out = prv->brushsides = plugfuncs->GMalloc(&mod->memgroup, sizeof(*out) * count);
	prv->numbrushsides = count;

	for ( i=0 ; i<count ; i++, out++)
	{
		num = wide ? LittleLong(inl[i].planenum) : (unsigned short)LittleShort(ins[i].planenum);
		out->plane = &mod->planes[num];
		j = wide ? (unsigned int)LittleLong(inl[i].texinfo) : (unsigned short)LittleShort(ins[i].texinfo);
		if (j >= mod->numtexinfo)	//also catches texinfo == -1 (wraps huge)
			out->surface = &nullsurface;
		else
			out->surface = &prv->surfaces[j];
	}

	return true;
}

typedef struct {
	unsigned int count;
	struct {
		unsigned int id;
		unsigned short flags;
		unsigned short version;
		unsigned int ofs;
		unsigned int len;
	} sl[1];
} hlgamelumpheader_t;

/*
FTESurf Patch 228 -- THE STRIDE WAS NEVER A PROPERTY OF THE VERSION NUMBER.

VBSP_LoadStaticProps used to pick the per-prop record size from a switch on the
sprp lump version, walk `numprops*propsize` bytes, and bail at `if (size)` --
silently, with no message -- when the arithmetic did not land exactly on the end
of the lump.  A census of all 1310 maps in the Momentum library says that bail
was firing on 82 of them and discarding 32,127 static props:

    bspver sprp stride  code said   maps   props
        21   10     76         72     18    2374   <- bhop_ambience is one of these
        21   11     80         76     45   19994   <- `case 11: 19*4` matches NO map
        25   13     88         88     19    9759   <- right stride, wrong leaf-ref width

The premise was wrong.  CS:GO's "version 10" and Source 2013's "version 10" are
different records that share a version number, so no switch on the version can
ever be right.  What actually varies is a four-byte field VBSP inserts at offset
72 on every `bspver >= 21` lump, measured as zero in all 32,127 records:

     0..67  canonical, through DiffuseModulation   (v5-v8 genuinely differ here,
                                                    and the sequential parse below
                                                    is correct for them)
    68..71  uint  FlagsEx                (v10+)
    72..75  uint  <inserted>             bspver>=21 ONLY -- absent from the 502
                                         canonical v10@72 maps, which must not move
    76..79  float UniformScale           (v11)
    76..87  vec3  Scale                  (v12/v13)

So the stride is MEASURED -- `size / numprops` -- and the version supplies only a
BASE, meaning "canonical bytes through the scale".  `extra = stride - base` is
then the inserted field, and the scale is read at `72 + extra` rather than at a
hardcoded offset.  A record the lump does not divide evenly, or whose extra is
implausible, is now reported instead of dropped in silence.

This also fixes Strata (v13) twice over.  Its leaf-reference array is 32-bit, not
16-bit, which is the whole reason its correctly-sized 88-byte records failed the
old check; and with `base 84` its scale lands at 76..87, where the measurement
finds it (9,538 of 9,759 at exactly 1.0, the rest plausible: 2.0, 13.0, 5.0, and a
genuine non-uniform 0.868/0.672/0.463).  The OLD code read scale.X from offset 72
-- the inserted field -- so every Strata prop in the library loaded at scale ZERO.
*/
#define SPRP_MAXEXTRA	16		//generous: every lump measured inserts exactly 4.

typedef struct
{
	qbyte	*modelref;	size_t nummodels;
	qbyte	*leafref;	size_t numleafrefs;
	qbyte	*prop;		size_t numprops;
	size_t	stride;		//MEASURED, not assumed
} sprphdr_t;

//Walks the sprp header at an assumed leaf-reference width and reports whether the
//prop block then divides evenly into plausible records.  Every advance is bounds
//checked, because a wrong width guess would otherwise read off the end of the lump.
static qboolean VBSP_ParseSprpHeader(qbyte *lump, size_t lumpsize, size_t leafrefsize, size_t basestride, sprphdr_t *out)
{
	qbyte *o = lump;
	size_t avail = lumpsize, n;

	if (avail < 4) return false;
	n = (size_t)(unsigned int)LittleLong(*(int*)o);	o += 4; avail -= 4;
	if (n > avail/128) return false;
	out->nummodels = n;		out->modelref = o;
	o += n*128;				avail -= n*128;

	if (avail < 4) return false;
	n = (size_t)(unsigned int)LittleLong(*(int*)o);	o += 4; avail -= 4;
	if (n > avail/leafrefsize) return false;
	out->numleafrefs = n;	out->leafref = o;
	o += n*leafrefsize;		avail -= n*leafrefsize;

	if (avail < 4) return false;
	n = (size_t)(unsigned int)LittleLong(*(int*)o);	o += 4; avail -= 4;
	out->numprops = n;		out->prop = o;

	if (!n)
	{	//a lump that declares no props is legal, and has no stride to measure.
		out->stride = basestride;
		return !avail;
	}
	if (avail % n) return false;
	out->stride = avail / n;
	if (out->stride < basestride || out->stride - basestride > SPRP_MAXEXTRA)
		return false;
	return true;
}

static int VBSP_LeafContents (model_t *model, int leafnum)
{
	if (leafnum < 0 || leafnum >= model->numleafs)
		Host_Error ("CM_LeafContents: bad number");
	return model->leafs[leafnum].contents;
}

/*
==================
CM_PointLeafnum_r

==================
*/
static int VBSP_PointLeafnum_r (model_t *mod, const vec3_t p, int num)
{
	float		d;
	mnode_t		*node;
	mplane_t	*plane;

	while (num >= 0)
	{
		node = mod->nodes + num;
		plane = node->plane;

		if (plane->type < 3)
			d = p[plane->type] - plane->dist;
		else
			d = DotProduct (plane->normal, p) - plane->dist;
		if (d < 0)
			num = node->childnum[1];
		else
			num = node->childnum[0];
	}

	return -1 - num;
}

static unsigned int VBSP_PointContents (model_t *mod, const vec3_t axis[3], const vec3_t p)
{
	vec3_t np;
	if (mod->loadstate != MLS_LOADED)
		return 0;

	if (axis)
	{
		np[0] = DotProduct(p, axis[0]);
		np[1] = DotProduct(p, axis[1]);
		np[2] = DotProduct(p, axis[2]);
		p = np;
	}

	return VBSP_LeafContents(mod, VBSP_PointLeafnum_r (mod, p, 0));
}

/*
==================
VBSP_FindBevels, VBSP_GiveBevels		FTESurf Patch 318

The slanted helper sides ("bevels") that a brush needs and the map was compiled
without.  Based on the brush sides step of id Software's Quake 2 Tools, Copyright
(C) 1997-2006 Id Software, Inc., GPL version 2 or later.

WHY.  A box that moves against a brush is the same as a point that moves against
the brush grown by the box.  The faces of the grown shape are the brush's own
faces, the six faces of the box, and ONE FACE PER PAIR of a brush edge and a box
edge.  BIH_ClipBoxToBrush makes the first two kinds (the brush's sides, and the
axial block against absmins/absmaxs).  The third kind has to be in the brush as
extra sides, and many maps do not have them all.  What is left then is too big: it
bulges outward along every slanted edge.  Patch 258 did the same for triangles
(BIH_TriangleBevels).

WHAT IT COST, measured.  surf_boreas brush 170 is a PLAYERCLIP|DETAIL wedge at
the foot of the lock-11 ramp: 7 real faces plus 5 axial sides, twelve in all, and
NO slanted ones.  It has a 51-degree top face meeting two 45-degree vertical
faces, so the bulge is enormous.  Riding the ramp at 11494.4 -13173.5 2575.9 the
clipper reports the player 0.107 units INSIDE it and stops them dead on side
1509, whose normal is (-0.707 -0.707 0) -- z of zero, so not a surface you slide
along, a wall.  An exact separating-axis test over the brush's 38 hull vertices
puts the player 10.5 units CLEAR of it.  The wall is not there.  It is a phantom
that persists for about 24 units of travel, and the first REAL contact, further
in, is against the top face, whose normal z of 0.625 is a surface you surf.  The
missing sides are chiefly (0 0.870 0.492) and (-0.870 0 0.492), and with them the
clipper agrees with the exact test to within 0.004 units at every sample along the
approach.

WHY IT IS SAFE, which is the part that matters.  A side is kept only if EVERY
corner of the brush is behind it.  Such a side cannot cut anything off the brush,
so this can only ever SHRINK the grown shape toward the true one, never below it.
Falling through the world is the failure mode to fear, and this test rules it out
by construction rather than by sampling.

HOW.  Every side of the brush is walked, and every edge of its outline is paired
with the six axis directions.  Edges along an axis are left out: the faces they
would give are axial, and BIH_ClipBoxToBrush has those.

A brush that runs out of room is left exactly as it was -- correct-as-before
rather than half-done, since a partial set is still too big and the counters say
it happened.  The first caps tried here (512 winding points, 96 bevels) were hit
on five of the first six maps swept, which is a cap too tight and not a map being
strange; these are sized so the sweep reports zero.  The buffers are heap, not
stack: 4096 vecV_t is 64K and models can load on worker threads, which is the
crash com_mesh.c:3310 is about.
==================
*/
#define VBSP_MAXBRUSHSIDES	256		/*the existing planes[] cap in FinalizeBrush*/
#define VBSP_MAXWINDVERTS	4096	/*total winding points over one brush*/
#define VBSP_MAXBEVELS		512		/*extra sides one brush may gain*/

/*Is this side there already?  The 0.01 for the direction is not id's number (theirs is 0.00001).  It is the one Valve's
  map compiler uses here, which the first version of this step was written after.  It stays because recordings depend on
  it: with finer tolerances (direction 1/16384, distance 1/32) 102 of 156 recordings of movement 18 and up replayed
  differently.*/
static qboolean VBSP_PlaneKnown (const vec4_t *list, int count, const vec3_t normal, float dist)
{
	int i;
	for (i = 0; i < count; i++)
		if (fabs(list[i][0]-normal[0]) < 0.01 && fabs(list[i][1]-normal[1]) < 0.01 &&
		    fabs(list[i][2]-normal[2]) < 0.01 && fabs(list[i][3]-dist)   < 0.01)
			return true;
	return false;
}

/*FTESurf Patch 1748: planes may be given relative to ofs (the windings then come out relative to it too); the
  bevels are stored absolute. stats: count into Patch 318's figures (the origin-frame pass only).*/
/*FTESurf Patch 2778: finding them is most of a map's brush work and reads only the brush, so VBSP_LoadBrushes does it on
  several cores; VBSP_GiveBevels then allocates, on the loading thread and in the brushes' order.*/
typedef struct
{
	vec4_t *planes;		//malloc'd, NULL without any
	int num;
	qboolean full;		//ran out of room: none kept
} vbsp_bevels_t;
typedef struct
{
	vecV_t	wverts[VBSP_MAXWINDVERTS];
	vec4_t	bevels[VBSP_MAXBEVELS];
} vbsp_bevelwork_t;
static void VBSP_FindBevels (const q2cbrush_t *brush, vec4_t *planes, vbsp_bevels_t *out, vbsp_bevelwork_t *work)
{
	vecV_t		   *wverts = work->wverts;
	int				wfirst[VBSP_MAXBRUSHSIDES], wcount[VBSP_MAXBRUSHSIDES];
	vec4_t		   *bevels = work->bevels;
	int				numbevels = 0, nverts = 0;
	int				i, j, k, a, dir, v;
	vec3_t			edge, axis, normal;
	float			dist, len;

	out->planes = NULL;
	out->num = 0;
	out->full = false;

	/*windings first.  The edge walk needs each face's own ring and the support
	  test needs every point on the hull, and both come from the same pass. */
	for (i = 0; i < brush->numsides; i++)
	{
		wfirst[i] = nverts;
		wcount[i] = modfuncs->ClipPlaneToBrush(wverts+nverts, VBSP_MAXWINDVERTS-nverts,
		                                       planes, sizeof(planes[0]), brush->numsides, planes[i]);
		nverts += wcount[i];
		if (nverts >= VBSP_MAXWINDVERTS)
		{	/*no room to be sure the support test sees the whole hull, and a
			  support test that cannot see every point is not a support test. */
			out->full = true;
			return;
		}
	}

	for (i = 0; i < brush->numsides; i++)
	{
		for (j = 0; j < wcount[i]; j++)
		{
			k = (j+1) % wcount[i];
			VectorSubtract (wverts[wfirst[i]+j], wverts[wfirst[i]+k], edge);
			len = VectorLength (edge);
			if (len < 0.5)
				continue;
			VectorScale (edge, 1/len, edge);
			for (a = 0; a < 3; a++)
			{	/*snap, so a hair off axial still reads as axial*/
				if (fabs(edge[a] - 1) < 0.001)	edge[a] =  1;
				if (fabs(edge[a] + 1) < 0.001)	edge[a] = -1;
				if (fabs(edge[a])     < 0.001)	edge[a] =  0;
			}
			if (edge[0] == 1 || edge[0] == -1 ||
			    edge[1] == 1 || edge[1] == -1 ||
			    edge[2] == 1 || edge[2] == -1)
				continue;	/*axial edge -- the runtime axial block already has these*/

			for (a = 0; a < 3; a++)
			for (dir = -1; dir <= 1; dir += 2)
			{
				VectorClear (axis);
				axis[a] = dir;
				CrossProduct (edge, axis, normal);
				if (VectorNormalize (normal) < 0.5)
					continue;	/*edge along this axis: no such face (this file's VectorNormalize gives 1/length, 0 for no length)*/
				dist = DotProduct (wverts[wfirst[i]+j], normal);

				if (VBSP_PlaneKnown (planes, brush->numsides, normal, dist))
					continue;
				if (VBSP_PlaneKnown (bevels, numbevels, normal, dist))
					continue;

				/*THE SUPPORT TEST.  Every point on the hull must be behind it.*/
				for (v = 0; v < nverts; v++)
					if (DotProduct (wverts[v], normal) - dist > 0.1)
						break;
				if (v != nverts)
					continue;	/*it cuts the brush -- not part of the outer hull*/

				if (numbevels == VBSP_MAXBEVELS)
				{
					out->full = true;
					return;	/*all or nothing; a partial set is still a superset*/
				}
				VectorCopy (normal, bevels[numbevels]);
				bevels[numbevels][3] = dist;
				numbevels++;
			}
		}
	}

	if (!numbevels || !(out->planes = plugfuncs->Malloc(sizeof(*bevels)*numbevels)))
		return;
	memcpy(out->planes, bevels, sizeof(*bevels)*numbevels);
	out->num = numbevels;
}
static void VBSP_GiveBevels (model_t *mod, q2cbrush_t *brush, vbsp_bevels_t *found, const vec3_t ofs, qboolean stats)
{
	vec4_t		   *bevels = found->planes;
	int				numbevels = found->num, i;
	q2cbrushside_t *nside;
	mplane_t	   *nplane;

	if (stats && found->full)
		vbsp_stat_bevelfull++;
	if (!numbevels)
		return;

	/*brushside[] points into the shared lump array, so the brush cannot grow in
	  place -- give this one its own.  Planes likewise: the lump's are shared. */
	nside  = plugfuncs->GMalloc(&mod->memgroup, sizeof(*nside)  * (brush->numsides + numbevels));
	nplane = plugfuncs->GMalloc(&mod->memgroup, sizeof(*nplane) * numbevels);
	if (!nside || !nplane)
		goto done;
	memcpy (nside, brush->brushside, sizeof(*nside) * brush->numsides);

	for (i = 0; i < numbevels; i++)
	{
		VectorCopy (bevels[i], nplane[i].normal);
		nplane[i].dist = bevels[i][3] + DotProduct(bevels[i], ofs);	//Patch 1748: back from the brush's frame
		/*A bevel is non-axial by construction (an axial one would have been the
		  edge's own axis and was skipped), so PLANE_ANYX is right -- and giving
		  it a type < 3 it does not have would make PlaneDiff read one component
		  in place of the dot product.  signbits still has to be honest. */
		nplane[i].type = 3;
		nplane[i].signbits = (nplane[i].normal[0] < 0 ? 1 : 0) |
		                     (nplane[i].normal[1] < 0 ? 2 : 0) |
		                     (nplane[i].normal[2] < 0 ? 4 : 0);

		nside[brush->numsides+i].plane   = &nplane[i];
		/*BIH_ClipBoxToBrush dereferences leadside->surface->c for the trace's
		  surface, so this may not be NULL.  A bevel is not a real face and has
		  no texture of its own, so it borrows side 0's. */
		nside[brush->numsides+i].surface = brush->brushside[0].surface;
	}

	brush->brushside = nside;
	brush->numsides += numbevels;
	if (stats)
	{
		vbsp_stat_bevelbrushes++;
		vbsp_stat_bevelplanes += numbevels;
	}
done:
	plugfuncs->Free(bevels);
	found->planes = NULL;
}

/*FTESurf Patch 1748: Fragment_ClipPlaneToBrush starts each face from a quad 32767 either side of the plane's point
  nearest the ORIGIN. Strata maps reach 50000+ (bhop_canals), so a far brush's windings come out cut at that quad's
  edge: its hull is wrong, and Patch 318's support test then passes bevel planes that cut the real brush (bhop_canals
  brush 1903 traced as empty; players fell through the canal banks). A brush with all six axial planes
  is rebuilt with its planes taken about its own centre, so the quad covers it. Kept beside the
  original in a BIH_BRUSHPAIR leaf: a Source mover below 16 still traces the old sides, so recorded runs verify.*/
static qboolean VBSP_FarBrush(const q2cbrushside_t *sides, int numsides, vec4_t *sp, vec3_t mins, vec3_t maxs, vec3_t c, qboolean *bevels)
{	//FTESurf Patch 2778: whether it is one, its planes about its own centre, and whether that frame gives bevels
	vec3_t corner;
	int i, k, axes = 0;
	qboolean far = false;

	if (numsides > VBSP_MAXBRUSHSIDES || (hl2_brushbevels && !hl2_brushbevels->ival))
		return false;
	for (i = 0; i < numsides; i++)
	{
		const mplane_t *pl = sides[i].plane;
		for (k = 0; k < 3; k++)
		{
			if (pl->normal[k] == 1)		{ maxs[k] = pl->dist; axes |= 1<<(k*2); }
			else if (pl->normal[k] == -1)	{ mins[k] = -pl->dist; axes |= 2<<(k*2); }
		}
	}
	if (axes != 63)
		return false;
	for (i = 0; i < 8; i++)
	{	/*a corner within 32000 of the origin keeps every face inside every quad (the in-plane part of a point is no
		  longer than the point), so near brushes -- every brush on a classic Source map -- are left exactly as they were*/
		for (k = 0; k < 3; k++)
			corner[k] = (i & (1<<k)) ? maxs[k] : mins[k];
		if (DotProduct(corner, corner) > 32000.0f*32000.0f)
			far = true;
	}
	if (!far)
		return false;
	VectorAvg(mins, maxs, c);
	for (i = 0; i < numsides; i++)
	{
		VectorCopy(sides[i].plane->normal, sp[i]);
		sp[i][3] = sides[i].plane->dist - DotProduct(sides[i].plane->normal, c);
	}
	VectorSubtract(maxs, c, corner);
	*bevels = DotProduct(corner, corner) <= 32000.0f*32000.0f;	//else even its own frame cuts the windings: no bevels (pre-318)
	return true;
}
static q2cbrush_t *VBSP_FarBrushFix(model_t *mod, const q2cbrush_t *brush, q2cbrushside_t *sides, int numsides, vbsp_bevels_t *found)
{
	vec3_t mins, maxs, c;
	vec4_t sp[VBSP_MAXBRUSHSIDES];
	qboolean bevels;
	q2cbrush_t *fix;

	if (!VBSP_FarBrush(sides, numsides, sp, mins, maxs, c, &bevels))
		return NULL;
	fix = plugfuncs->GMalloc(&mod->memgroup, sizeof(*fix));
	if (!fix)
		return NULL;
	*fix = *brush;
	fix->brushside = sides;
	fix->numsides = numsides;
	VectorCopy(mins, fix->absmins);		/*exact: the axial planes bound a Source brush*/
	VectorCopy(maxs, fix->absmaxs);
	VBSP_GiveBevels(mod, fix, found, c, false);	//none if its own frame gives none
	return fix;
}

//FTESurf Patch 1748: the leaf for prv->brushes[idx], paired with its farfix if it has one
static void VBSP_BrushLeaf(vbspinfo_t *prv, struct bihleaf_s *l, size_t idx)
{
	if (prv->brushfarfix && prv->brushfarfix[idx])
	{
		l->type = BIH_BRUSHPAIR;
		l->data.brushpair.old = &prv->brushes[idx];
		l->data.brushpair.farfix = prv->brushfarfix[idx];
	}
	else
	{
		l->type = BIH_BRUSH;
		l->data.brush = &prv->brushes[idx];
	}
}

static void VBSP_FinalizeBrush(q2cbrush_t *brush, vbsp_bevels_t *found, vbsp_bevelwork_t *work)
{
	vecV_t verts[256];
	vec4_t planes[VBSP_MAXBRUSHSIDES];
	int i, j;
	ClearBounds(brush->absmins, brush->absmaxs);
	if (brush->numsides > VBSP_MAXBRUSHSIDES)
		return;
	for (i = 0; i < brush->numsides; i++)
	{
		VectorCopy(brush->brushside[i].plane->normal, planes[i]);
		planes[i][3] = brush->brushside[i].plane->dist;
	}
	for (i = 0; i < brush->numsides; i++)
	{
		//most brushes are axial, which can save some a little loadtime
		if (planes[i][0] == 1)
			brush->absmaxs[0] = planes[i][3];
		else if (planes[i][1] == 1)
			brush->absmaxs[1] = planes[i][3];
		else if (planes[i][2] == 1)
			brush->absmaxs[2] = planes[i][3];
		else if (planes[i][0] == -1)
			brush->absmins[0] = -planes[i][3];
		else if (planes[i][1] == -1)
			brush->absmins[1] = -planes[i][3];
		else if (planes[i][2] == -1)
			brush->absmins[2] = -planes[i][3];
		else
		{
			j = modfuncs->ClipPlaneToBrush(verts, countof(verts), planes, sizeof(planes[0]), brush->numsides, planes[i]);
			while (j-- > 0)
				AddPointToBounds(verts[j], brush->absmins, brush->absmaxs);
		}
	}

	/*Patch 318.  After the bounds, because the runtime axial block reads
	  absmins/absmaxs and those must describe the brush, not the beveled side
	  list -- the bevels support the same hull, so the bounds do not change. */
	if (work)
		VBSP_FindBevels(brush, planes, found, work);
}
static void QDECL VBSP_FinalizeBrushes(void *ctx, int worker, int idx)
{
	vbsp_brushjob_t *job = ctx;
	vbsp_bevels_t *found = job->found;
	vbsp_bevelwork_t *work = job->want ? plugfuncs->Malloc(sizeof(*work)) : NULL;
	int i = idx*BRUSHJOB_COUNT, end = min(i+BRUSHJOB_COUNT, job->count);
	for (; i < end; i++)
	{
		q2cbrush_t *brush = &job->brushes[i];
		vec4_t sp[VBSP_MAXBRUSHSIDES];
		vec3_t mins, maxs, c;
		qboolean bevels;
		VBSP_FinalizeBrush(brush, &found[i*2], work);
		if (job->far && work && VBSP_FarBrush(brush->brushside, brush->numsides, sp, mins, maxs, c, &bevels) && bevels)
			VBSP_FindBevels(brush, sp, &found[i*2+1], work);
	}
	plugfuncs->Free(work);
}
static void *VBSP_BevelSpace(int count)
{
	vbsp_bevels_t *found = plugfuncs->Malloc(sizeof(*found)*2*(count+1));
	if (found)
		memset(found, 0, sizeof(*found)*2*(count+1));
	return found;
}
static void VBSP_BevelsFound(model_t *mod, q2cbrush_t *brush, void *space, int idx)
{
	VBSP_GiveBevels(mod, brush, (vbsp_bevels_t*)space + idx*2, vec3_origin, true);
}
static q2cbrush_t *VBSP_FarBrushFixed(model_t *mod, const q2cbrush_t *brush, q2cbrushside_t *sides, int numsides, void *space, int idx)
{
	return VBSP_FarBrushFix(mod, brush, sides, numsides, (vbsp_bevels_t*)space + idx*2+1);
}

static void VBSP_BuildBIHSubmodel(model_t *mod, int submodel)
{
	vbspinfo_t	*prv = (vbspinfo_t*)mod->meshinfo;
	cmodel_t	*sub = &prv->cmodels[submodel];

	struct bihleaf_s *bihleaf, *l;
	size_t i;

	bihleaf = l = plugfuncs->Malloc(sizeof(*bihleaf)*sub->num_brushes);
	for (i = 0; i < sub->num_brushes; i++)
	{
		q2cbrush_t *b = &prv->brushes[sub->firstbrush+i];
		VBSP_BrushLeaf(prv, l, sub->firstbrush+i);

		l->data.contents = b->contents;
		VectorCopy(b->absmins, l->mins);
		VectorCopy(b->absmaxs, l->maxs);
		l++;
	}

	modfuncs->BIH_Build(mod, bihleaf, l-bihleaf);
	plugfuncs->Free(bihleaf);
}
