// SPDX-License-Identifier: GPL-2.0-or-later
// From ProtoAus/ftequakers at 361f1464b, engine/common/com_mesh.h: the parts that the timed maps' collision needs.
// Cut down on 2026-12-30.
#pragma once
#include "quakedef.h"

#include "shader.h"

struct galiasinfo_s; //per-surface info.

//a single pose within an animation (note: always refered to via a framegroup, even if there's only one frame in that group).
typedef struct
{
	vecV_t *ofsverts;
#ifdef FTEPLUGIN
	vec3_t *ofsnormals;
	vec3_t *ofstvector;
	vec3_t *ofssvector;

	vboarray_t vboverts;
	vboarray_t vbonormals;
	vboarray_t vbosvector;
	vboarray_t vbotvector;
#endif

	vec3_t		scale;
	vec3_t		scale_origin;
} galiaspose_t;

typedef struct galiasevent_s
{
	struct galiasevent_s *next;
	float timestamp;
	int code;
	char *data;
} galiasevent_t;

//a frame group (aka: animation)
typedef struct galiasanimation_s
{
	skeltype_t skeltype;	//for models with transforms, states that bones need to be transformed from their parent.
							//this is actually bad, and can result in bones shortening as they interpolate.
	float *(QDECL *GetRawBones)(const struct galiasinfo_s *mesh, const struct galiasanimation_s *a, float time, float *bonematrixstorage, const struct galiasbone_s *boneinf, int numbones);
	void *boneofs;	//numposes*12*numbones
	qboolean loop;
	int numposes;
	//float *poseendtime;	//first starts at 0, anim duration is poseendtime[numposes-1]
	float rate;				//average framerate of animation.
	int action;				//-1 for none.
	float actionweight;
	galiaspose_t *poseofs;
	galiasevent_t *events;
	char name[64];
} galiasanimation_t;

typedef struct galiasbone_s galiasbone_t;
#ifdef FTEPLUGIN

typedef struct
{
	shader_t *shader;
	qbyte *texels;	//this is 8bit for frame 0 only. only valid in q1 models without replacement textures, used for colourising player skins.
	const char *defaultshader;
	char shadername[MAX_QPATH];
	texnums_t texnums;
} skinframe_t;
struct galiasskin_s
{
	int skinwidth;
	int skinheight;
	float skinspeed;
	int numframes;
	skinframe_t *frame;
	char name[MAX_QPATH];
};
#endif

typedef struct galiasskin_s galiasskin_t;

typedef struct
{
	char name[64];
	vec3_t org;
	float ang[3][3];
} md3tag_t;

//nettest Patch 36 Part B: per-bone hitbox for native IQM player hit detection.
//Mirrors hlmdl_hitbox_t (gl/gl_hlmdl.c). IQM has no native hitbox chunk, so these
//are registered at runtime from QC via the addmodelhitbox() builtin (which resolves
//the bone name to an index against this surface's ofsbones).
#define MAX_ALIASHITBOXES 32
typedef struct
{
	int bone;			//0-based index into ofsbones
	int hitgroup;		//1=head,2=chest,3=stomach,4=Larm,5=Rarm,6=Lleg,7=Rleg; returned via trace->surface_id
	vec3_t mins, maxs;	//AABB in the bone's local frame
} aliashitbox_t;

typedef struct galiasinfo_s
{
	char surfacename[MAX_QPATH];
	unsigned short geomset;
	unsigned short geomid;
	index_t *ofs_indexes;
	int numindexes;

	//for hitmodel
	unsigned int contents;		//default CONTENTS_BODY
	q2csurface_t csurface;		//flags, and also collision name, if useful...
	unsigned int surfaceid;		//the body reported to qc via trace_surface

	float	mindist;
	float	maxdist;

	int *ofs_trineighbours;
	float lerpcutoff;	//hack. should probably be part of the entity structure, but I really don't want new models (and thus code) to have access to this ugly inefficient hack. make your models properly in the first place.

	int numskins;
//#ifndef SERVERONLY
	galiasskin_t *ofsskins;
//#endif

	int shares_verts;	//used with models with two shaders using the same vertex. set to the surface number to inherit from (or itself).
	int shares_bones;	//use last mesh's bones. set to the surface number to inherit from (or itself).

	int numverts;

//#ifndef SERVERONLY
	vec2_t *ofs_st_array;
	vec2_t *ofs_lmst_array;
	vec4_t *ofs_rgbaf;
	byte_vec4_t *ofs_rgbaub;
//#endif

	int numanimations;
	galiasanimation_t *ofsanimations;

	struct galiasinfo_s *nextsurf;

	boneidx_t *bonemap;		//filled in automatically if our mesh has more gpu bones than we can support
	unsigned int mappedbones;	//number of private per-mesh bones.
	unsigned int nummorphs;	//extra data after the xyz/norm/stvect arrays
	const float *(QDECL *AnimateMorphs)(const struct galiasinfo_s *surf, const framestate_t *framestate, float *resultmorphs);	//returns a float weight[nummorphs] array (base verts have an implicit weight of 1, so these are purely additive)
	int meshrootbone;		//unused by engine. for loader callbacks to (ab)use

	float *baseframeofs;	/*non-heirachical*/
	int numbones;
	galiasbone_t *ofsbones;

	//nettest Patch 36: cached resolution of the player spine bones used by the
	//engine-native view-pitch/twist bend (Alias_ApplySpineBend in com_mesh.c).
	//spinebend_checked latches after the first scan; spinebend_bone[] holds the
	//indices of Bip01 Spine/Spine1/Spine2/Spine3/Neck (-1 = absent).
	qboolean spinebend_checked;
	qboolean spinebend_any;
	short spinebend_bone[5];

	//nettest Patch 36 Part B: per-bone hitboxes (registered from QC via addmodelhitbox).
	//When numhitboxes>0 the trace uses these boxes instead of the mesh triangles, and
	//reports the struck box's hitgroup via trace->surface_id.
	int numhitboxes;
	aliashitbox_t hitbox[MAX_ALIASHITBOXES];

	vecV_t *ofs_skel_xyz;
	vec3_t *ofs_skel_norm;
	vec3_t *ofs_skel_svect;
	vec3_t *ofs_skel_tvect;
	bone_vec4_t *ofs_skel_idx;
	vec4_t *ofs_skel_weight;

	vboarray_t vbo_skel_verts;
	vboarray_t vbo_skel_normals;
	vboarray_t vbo_skel_svector;
	vboarray_t vbo_skel_tvector;
	vboarray_t vbo_skel_bonenum;
	vboarray_t vbo_skel_bweight;
	vboarray_t vboindicies;
	vboarray_t vbotexcoords;
	vboarray_t vbolmtexcoords;
	vboarray_t vborgba;	//yeah, just you try reading THAT as an actual word.
	void *vbomem;
	void *ebomem;
	vboarray_t vbosharedpad;	//FTESurf Patch 1810: with vbosharedverts, the 4-byte vertex buffer this surface owns
	qboolean vbosharedverts;	//its vertex vboarrays are an earlier surface's (identical arrays): only the indexes are its own

//these exist only in the root mesh.
	int numtagframes;
	int numtags;
	md3tag_t *ofstags;

	void *ctx;				//loader-specific stuff. must be ZG_Malloced if it lasts beyond the loader.
	unsigned int warned;	//passed around at load time, so we don't spam warnings
	int firstvert;			//nettest: APPEND-ONLY (prebuilt plugin ABI). this surface's base offset into the model's GLOBAL vertex arrays (IQM), for slicing baked RGBPROPLIGHT per-vertex colours (in global order). -1 = this surface cannot be addressed that way.
	/*
	FTESurf Patch 259: APPEND-ONLY (prebuilt plugin ABI).  Where VRAD's baked
	per-prop colours go.

	Source writes sp_N.vhv with one colour per LOD0 VTX STRIP-GROUP vertex, in
	strip order -- which is a cache-optimised order, not the model's vertex
	order.  vhvmap[k] is the global vertex index our arrays hold for VRAD's
	colour k, so scattering is out[vhvmap[k]] = colour[k].  Built by the hl2
	loader; set on the FIRST surface only, and NULL for every model that has no
	such table.  vhvmodelverts is the length the scattered array must have.
	*/
	int *vhvmap;
	int vhvmapcount;
	int vhvmodelverts;
	//FTESurf Patch 780: APPEND-ONLY.  From the model's file: the model-space point Source lights
	//a model from when the map names no lighting origin.  First surface only; hasillum 0 elsewhere.
	qboolean hasillum;
	vec3_t illumposition;
	//FTESurf Patch 1096: APPEND-ONLY.  The checksum in the model's file, which every sp_N.vhv baked
	//for this model carries too: a bake carrying another is not this model's.
	//First surface only, and only on models Mod_LoadHL2Model made (MDLF_SOURCEPITCH): an exe older
	//than this field allocates its own models without it.
	qboolean haschecksum;
	int mdlchecksum;
} galiasinfo_t;

struct bihleaf_s;
typedef struct modplugfuncs_s
{
	int version;

	//format handling
	int (QDECL *RegisterModelFormatText)(const char *formatname, char *magictext, qboolean (QDECL *load) (struct model_s *mod, void *buffer, size_t fsize));
	int (QDECL *RegisterModelFormatMagic)(const char *formatname, qbyte *magic,size_t magicsize, qboolean (QDECL *load) (struct model_s *mod, void *buffer, size_t fsize));
	void (QDECL *UnRegisterModelFormat)(int idx);
	void (QDECL *UnRegisterAllModelFormats)(void);

	//util
	void (QDECL *StripExtension) (const char *in, char *out, int outlen);

	//matrix maths
	void (QDECL *ConcatTransforms) (const float in1[3][4], const float in2[3][4], float out[3][4]);
	void (QDECL *M3x4_Invert) (const float *in1, float *out);
	void (QDECL *VectorAngles)(const float *forward, const float *up, float *result, qboolean meshpitch);
	void (QDECL *AngleVectors)(const vec3_t angles, vec3_t forward, vec3_t right, vec3_t up);
	void (QDECL *GenMatrixPosQuat4Scale)(const vec3_t pos, const vec4_t quat, const vec3_t scale, float result[12]);
	void (QDECL *QuaternionSlerp)(const vec4_t p, vec4_t q, float t, vec4_t qt);

	//bone stuff
	void (QDECL *ForceConvertBoneData)(skeltype_t sourcetype, const float *sourcedata, size_t bonecount, galiasbone_t *bones, skeltype_t desttype, float *destbuffer, size_t destbonecount);

	//texturing
	image_t *(QDECL *GetTexture)(const char *identifier, const char *subpath, unsigned int flags, void *fallbackdata, void *fallbackpalette, int fallbackwidth, int fallbackheight, uploadfmt_t fallbackfmt);
	void (QDECL *AccumulateTextureVectors)(vecV_t *const vc, vec2_t *const tc, vec3_t *nv, vec3_t *sv, vec3_t *tv, const index_t *idx, int numidx, qboolean calcnorms);
	void (QDECL *NormaliseTextureVectors)(vec3_t *n, vec3_t *s, vec3_t *t, int v, qboolean calcnorms);

	model_t *(QDECL *GetModel)(const char *identifier, enum mlverbosity_e verbosity);
	model_t *(QDECL *BeginSubmodelLoad)(const char *identifier);
	qboolean (*LoadEntities)(struct model_s *mod, const char *entdata, size_t entdatasize);
	void (*LoadMapArchive)(struct model_s *mod, void *archivedata, size_t archivesize);
	void (*BIH_Build) (struct model_s *mod, struct bihleaf_s *leafs, size_t numleafs);
	void (*BIH_BuildAlias) (struct model_s *mod, galiasinfo_t *meshes);
	size_t (*ClipPlaneToBrush)(vecV_t *points, size_t maxpoints, void *planes, size_t planestride, size_t numplanes, vec4_t face);
	shader_t *(*RegisterBasicShader)(struct model_s *mod, const char *texname, unsigned int usageflags, const char *shadertext, uploadfmt_t pixelfmt, unsigned int width, unsigned int height, void *pixeldata, void *palettedata);
	void (*Batches_Build)(struct model_s *mod, builddata_t *bd);
	void (*RenderDynamicLightmaps) (struct msurface_s *surf);
	entity_t *(*NewSceneEntity) (void);
	void (*EndSubmodelLoad)(struct model_s *submod, int modelloadstate);
	#define plugmodfuncs_name_idxpostfix "_IDX" STRINGIFY(sizeof_index_t)
#define plugmodfuncs_name "Models" plugmodfuncs_name_idxpostfix
//FTESurf Patch 1440: answered (an int) by an exe whose model_t ends in geombase/geomcount (gl_model.h); a plugin
//writes them only then -- on an older exe they would land past the struct, in the next model's slot.
#define plugmodeltail1440_name "FTESurfModelTail/1440"
//FTESurf Patch 1713: likewise for model_t.vphysalt; without it the hl2 plugin builds none.
#define plugmodeltail1713_name "FTESurfModelTail/1713"
//FTESurf Patch 1717: likewise for model_t.LightPointFold.
#define plugmodeltail1717_name "FTESurfModelTail/1717"
//FTESurf Patch 1748: likewise for model_t.farfixbrushes/farfixknown, and the exe traces BIH_BRUSHPAIR (com_bih.h).
#define plugmodeltail1748_name "FTESurfModelTail/1748"
//FTESurf Patch 1812: the exe traces a prop model's vphysalt only from movement number 17 (bih_vphysmdl); without it the hl2
//plugin builds none for models -- an older exe would sweep them at 15 and 16.
#define plugmodeltail1812_name "FTESurfModelTail/1812"
//FTESurf Patch 1919: likewise for model_t.LightPointSource and entity_t.srclight (client/render.h).
#define plugmodeltail1919_name "FTESurfModelTail/1919"
//FTESurf Patch 2150: likewise for model_t.scaledprops/scaledknown, and the exe traces BIH_MODELSCALED (com_bih.h).
#define plugmodeltail2150_name "FTESurfModelTail/2150"
//FTESurf Patch 2293: likewise for model_t.LightPointLightmap.
#define plugmodeltail2293_name "FTESurfModelTail/2293"
//FTESurf Patch 2309: likewise for model_t.SourceRagdoll.
#define plugmodeltail2309_name "FTESurfModelTail/2309"
//FTESurf Patch 2307: likewise for model_t.blendmark/blendlog (Surf_BlendNote, gl_model.h).
#define plugmodeltail2307_name "FTESurfModelTail/2307"
} plugmodfuncs_t;
