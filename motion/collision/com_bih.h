// SPDX-License-Identifier: GPL-2.0-or-later
// From ProtoAus/ftequakers at 361f1464b, engine/common/com_bih.h: the parts that the timed maps' collision needs.
// Cut down on 2026-12-30.
#pragma once
	#define BIH_USEBIH

typedef struct q2mapsurface_s  // used internally due to name len probs //ZOID
{
	q2csurface_t	c;
	char		rname[32];
} q2mapsurface_t;
typedef struct
{
	mplane_t	*plane;
	q2mapsurface_t	*surface;
} q2cbrushside_t;
typedef struct q2cbrush_s
{
	int			checkcount;		// to avoid repeated testings
	int			contents;
	vec3_t		absmins;
	vec3_t		absmaxs;
	int			numsides;
	q2cbrushside_t *brushside;
} q2cbrush_t;
typedef struct
{
	vec3_t		absmins, absmaxs;

	vecV_t		*xyz_array;
	size_t numverts;
	index_t		*indicies;
	size_t numincidies;

	q2mapsurface_t	*surface;
	int			checkcount;		// to avoid repeated testings
} q3cmesh_t;

enum bihtype_e
{
	//node types
	BIH_X,
	BIH_Y,
	BIH_Z,
	BIH_GROUP,

	//leaf types
	BIH_BRUSH,
	BIH_PATCHBRUSH,
	BIH_TRISOUP,
	BIH_TRIANGLE,
	BIH_MODEL,
	BIH_TRIANGLE_REWOUND,	//FTESurf Patch 1630: a displacement triangle Patch 256 re-wound; traced in its render winding
							//unless bih_oldwind (movement numbers below 13). Appended: the hl2 plugin bakes these values.
	BIH_BRUSHPAIR,			//FTESurf Patch 1748: data.brushpair; traced as its farfix brush unless bih_oldbevel
							//(movement numbers below 16). Appended likewise.
	BIH_MODELSCALED,		//FTESurf Patch 2150: data.mesh, a static prop the map places at a scale, in the shape and box it
							//always had (scale 1): traced as BIH_MODEL only while bih_oldscale (movement numbers below 19),
							//and skipped otherwise -- its scaled shape is in the world's scaledtree (gl_model.h), which
							//is walked only then.  Appended likewise; the plugin emits it only on an exe answering
							//plugmodeltail2150_name.
};
struct bihdata_s
{
	unsigned int contents;
	union {
		q2cbrush_t *brush;
		struct {	//FTESurf Patch 1748: BIH_BRUSHPAIR -- old aliases brush
			q2cbrush_t *old;
			q2cbrush_t *farfix;
		} brushpair;
		q2cbrush_t *patchbrush;
		q3cmesh_t *cmesh;
		struct {
//			vec3_t norm;
			index_t *indexes;	//might be better to just bake 3 indexes instead of using a pointer to them
			vecV_t *xyz;
		} tri;
		struct {
			model_t *model;
			struct bihtransform_s
			{
				vec3_t axis[3];
				vec3_t origin;
				//FTESurf Patch 764: the prop's .phy hull as world-space convex brushes,
				//traced instead of the model while bih_phybrushes is set.  0 = none.
				q2cbrush_t *phybrushes;
				unsigned int numphybrushes;
				//FTESurf Patch 888: phyfix set = the model's old .phy indices wrapped, so
				//mover 9 (bih_phyfix) traces phyfixbrushes, or the model's phyfixed tree if 0.
				q2cbrush_t *phyfixbrushes;
				unsigned int numphyfixbrushes;
				qboolean phyfix;
			} *tr;
		} mesh;
	};
};
struct bihleaf_s
{
	enum bihtype_e type;
	vec3_t mins;
	vec3_t maxs;
	struct bihdata_s data;
};

struct galiasinfo_s;

//generates a BIH tree and updates mod->funcs.NativeTrace|NativeContents funcs
void BIH_Build (model_t *mod, struct bihleaf_s *items, size_t numitems);

#include "com_bih_ts.h"

void BIH_BuildAlias (model_t *mod, struct galiasinfo_s *meshes);
