// SPDX-License-Identifier: GPL-2.0-or-later
// From ProtoAus/ftequakers at 361f1464b: the parts of its shared headers that the timed maps' collision needs,
// in one file. Cut down on 2026-12-30.
/*
Copyright (C) 1996-1997 Id Software, Inc.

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
#pragma once

// From engine/common/bothdefs.h
//yup, C89 allows this (doesn't like C's token concat though).

// From engine/common/config_fteqw.h
#define RTLIGHTS

#define Q2BSPS					//Quake2
#define Q3BSPS					//Quake3, as well as a load of other games too...

#define TERRAIN					//FTE's terrain, as well as .map support

#define MD3MODELS				//Quake3's models, also often used for q1 etc too.

#define HALFLIFEMODELS			//horrible format that doesn't interact well with the rest of FTE's code. Unusable tools (due to license reasons).

//#undef BOTLIB_STATIC			//should normally be set only in the makefile, and only if AVAIL_BOTLIB is defined above.
#define HEXEN2					//runs hexen2 gamecode, supports hexen2 file formats.

#ifdef FTEPLUGIN

			#define HAVE_CLIENT
#endif

	#define NONSKELETALMODELS

	#define SKELETALMODELS	//defined if we have a skeletal model.

	#define SKELETALOBJECTS	//the skeletal objects API is only used if we actually have skeletal models, and gamecode that uses the builtins.

		#define LIKEPRINTF(x) __attribute__((format(printf,x,x+1)))

	#define NORETURN __attribute__((noreturn))

	#define FTE_UNREACHABLE __builtin_unreachable()

	#define fte_restrict restrict

	#define FTE_ALIGN(a) __attribute__((aligned(a)))

	#define safeswitch	\
		_Pragma("GCC diagnostic push")	\
		_Pragma("GCC diagnostic error \"-Wswitch-enum\"") \
		_Pragma("GCC diagnostic error \"-Wswitch-default\"") \
		switch
	#define safedefault _Pragma("GCC diagnostic pop") default

#define VARGS
#ifdef FTEPLUGIN

		//Posix
		#define Q_strcasecmp strcasecmp
		#define Q_strncasecmp strncasecmp
#endif

// up / down
#define	PITCH	0

// left / right
#define	YAW		1

// fall over
#define	ROLL	2

#define	MAX_QPATH		128			// max length of a quake game pathname

#define lightstyleindex_t unsigned short

#define	MAX_PRECACHE_MODELS		16384		// 14bit.

#include <float.h>
#include <stddef.h>
#include <math.h>
#include <string.h>

#include <time.h>

// From engine/common/common.h
#include <stdio.h>

		#define QDECL

	//C99 has a stdint header which hopefully contains an intptr_t
	//its optional... but if its not in there then its unlikely you'll actually be able to get the engine to a stage where it *can* load anything
	#include <stdint.h>

	typedef uintptr_t quintptr_t;

	#define quint32_t uint32_t
	#define qint64_t int64_t
	#define quint64_t uint64_t

typedef unsigned char 		qbyte;

// KJB Undefined true and false defined in SciTech's DEBUG.H header
#undef true
#undef false

typedef enum {qfalse, qtrue}	qboolean;
#define true qtrue
#define false qfalse

	#define LittleShort(x)	((short)(x))
	#define LittleLong(x)	((int)(x))

	#define LittleFloat(x)	((float)(x))

void QDECL Q_strncpyz(char*d, const char*s, int n);
#define Q_strncatz(dest, src, sizeofdest)	\
	do {	\
		strncat(dest, src, sizeofdest - strlen(dest) - 1);	\
		(dest)[sizeofdest - 1] = 0;	\
	} while (0)

typedef unsigned int conchar_t;

	//we should probably use off_t here, but then we have fun as to whether its actually 64bit or not, which results in warnings and problems with printf etc.
	typedef quint64_t qofs_t;	//type to use for a file offset

typedef struct searchpathfuncs_s searchpathfuncs_t;

#define FSLF_IFFOUND			0		//

typedef struct vfsfile_s
{
	int (QDECL *ReadBytes) (struct vfsfile_s *file, void *buffer, int bytestoread);
	int (QDECL *WriteBytes) (struct vfsfile_s *file, const void *buffer, int bytestowrite);
	qboolean (QDECL *Seek) (struct vfsfile_s *file, qofs_t pos);	//returns false for error
	qofs_t (QDECL *Tell) (struct vfsfile_s *file);
	qofs_t (QDECL *GetLen) (struct vfsfile_s *file);	//could give some lag
	qboolean (QDECL *Close) (struct vfsfile_s *file);	//returns false if there was some error.
	void (QDECL *Flush) (struct vfsfile_s *file);
	enum
	{
		SS_SEEKABLE,
		SS_SLOW,	//probably readonly, its fine for an occasional seek, its just really. really. slow.
		SS_PIPE,	//read can be seeked, write appends only.
		SS_UNSEEKABLE
	} seekstyle;

} vfsfile_t;

enum fs_relative{
	//note that many of theses paths can map to multiple system locations. FS_SystemPath/FS_DisplayPath can vary somewhat in terms of what it returns, generally favouring writable locations rather then the path that actually contains a file.
	FS_BINARYPATH,	//where the 'exe' is located. we'll check here for dlls too.
	FS_LIBRARYPATH,	//for system dlls and stuff
	FS_ROOT,		//./ (effectively -homedir if enabled, otherwise effectively -basedir arg)
	FS_SYSTEM,		//a system path. absolute paths are explicitly allowed and expected, but not required.
#define FS_RELATIVE_ISSPECIAL(r) ((r)<FS_GAME)
	//after this point, all types must be relative to a gamedir
	FS_GAME,		//standard search (not generally valid for writing/save/rename/delete/etc)
	FS_GAMEONLY,	//$gamedir/
	FS_BASEGAMEONLY,	//fte/
	FS_PUBGAMEONLY,		//$gamedir/ or qw/ but not fte/
	FS_PUBBASEGAMEONLY,	//qw/ (fixme: should be the last non-private basedir)
	FS_GAMEDOWNLOADS,	//nettest P38, ftesurf P330: $gamedir/downloads/ - inside the active gamedir; client downloads land here, in their own directory (was the <gamedir>_downloads sibling until P330 folded it in).
	FS_GAMECACHE		//ftesurf P186, P330: $gamedir/cache/ - the runtime asset cache writes here so a map that needed a big Steam pack can be replayed without mounting it (was the <gamedir>_cache sibling until P330).
};

#define countof(array) (sizeof(array)/sizeof((array)[0]))

// From engine/common/bspfile.h
#define	MAX_MAP_HULLSM		8

#define MAXCPULIGHTMAPS		16	//max lightmaps mixed by the cpu (vanilla q1bsp=4, fte extensions=no real cap, must be >=MAXRLIGHTMAPS)

//FIXME: make sure that any 16bit indexes are bounded properly
//FIXME: ensure that we don't get any count*size overflows
#define	SANITY_LIMIT(t)		((unsigned int)(0x7fffffffu/sizeof(t)))		//sanity limit for the array, to ensure a 32bit value cannot overflow us.

#define	SANITY_MAX_MAP_BRUSHSIDES	((~0u)/sizeof(q2cbrushside_t))

#define	LUMP_ENTITIES	0
#define	LUMP_PLANES		1
#define	LUMP_TEXTURES	2
#define	LUMP_VERTEXES	3
#define	LUMP_VISIBILITY	4
#define	LUMP_NODES		5
#define	LUMP_TEXINFO	6
#define	LUMP_FACES		7
#define	LUMP_LIGHTING	8

#define	LUMP_LEAFS		10

#define	LUMP_EDGES		12
#define	LUMP_SURFEDGES	13
#define	LUMP_MODELS		14

typedef struct
{
	float	point[3];
} dvertex_t;

typedef struct
{
	float	normal[3];
	float	dist;
	int		type;		// PLANE_X - PLANE_ANYZ ?remove? trivial to regenerate
} dplane_t;

enum q1contents_e
{	//q1 and halflife bsp contents values.
	//also used for .skin for content forcing.
	Q1CONTENTS_EMPTY		= -1,
	Q1CONTENTS_SOLID		= -2,
	Q1CONTENTS_WATER		= -3,
	Q1CONTENTS_SLIME		= -4,
	Q1CONTENTS_LAVA			= -5,
	Q1CONTENTS_SKY			= -6,
//#define HLCONTENTS_ORIGIN	  -7	/*not known to engine - origin or something*/
	HLCONTENTS_CLIP			= -8,	/*solid to players+monsters, but not tracelines*/
	HLCONTENTS_CURRENT_0	= -9,	/*moves player*/
	HLCONTENTS_CURRENT_90	= -10,	/*moves player*/
	HLCONTENTS_CURRENT_180	= -11,	/*moves player*/
	HLCONTENTS_CURRENT_270	= -12,	/*moves player*/
	HLCONTENTS_CURRENT_UP	= -13,	/*moves player*/
	HLCONTENTS_CURRENT_DOWN	= -14,	/*moves player*/
	HLCONTENTS_TRANS		= -15,	/*empty, but blocks pvs (for opaque non-solid windows, like vanilla-q1 water)*/
	Q1CONTENTS_LADDER		= -16,	/*player can climb up/down*/
	Q1CONTENTS_MONSTERCLIP	= -17,	/*solid to monster movement*/
	Q1CONTENTS_PLAYERCLIP	= -18,	/*solid to player movement*/
	Q1CONTENTS_CORPSE		= -19,	/*solid to tracelines but not boxes*/
};

typedef struct
{
	int			planenum;
	int			children[2];	// negative numbers are contents
} mclipnode_t;

// note that edge 0 is never used, because negative edge nums are used for
// counterclockwise use of the edge in a face
typedef struct
{
	unsigned short	v[2];		// vertex numbers
} dsedge_t;
typedef struct
{
	unsigned int	v[2];		// vertex numbers
} dledge_t;

#define	MAXRLIGHTMAPS	4	//max lightmaps mixed by the gpu (rbsp=4, otherwise 1)

#define	NUM_AMBIENTS			4		// automatic ambient sounds

// upper design bounds
// leaffaces, leafbrushes, planes, and verts are still bounded by
// 16 bit short limits
#define	SANITY_MAX_Q2MAP_MODELS		MAX_PRECACHE_MODELS

#define	MAX_Q2MAP_AREAS		(MAX_MAP_AREA_BYTES*8)
#define	MAX_Q2MAP_AREAPORTALS	1024

typedef struct
{
	float		mins[3], maxs[3];
	float		origin[3];		// for sounds or lights
	int			headnode;
	int			firstface, numfaces;	// submodels just draw faces
										// without walking the bsp tree
} q2dmodel_t;

#define	FTECONTENTS_EMPTY			0x00000000
#define	FTECONTENTS_SOLID			0x00000001
#define FTECONTENTS_WINDOW			0x00000002	//solid to bullets, but not sight/agro
//q2aux								0x00000004
#define	FTECONTENTS_LAVA			0x00000008
#define	FTECONTENTS_SLIME			0x00000010
#define	FTECONTENTS_WATER			0x00000020
#define FTECONTENTS_FLUID			(FTECONTENTS_WATER|FTECONTENTS_SLIME|FTECONTENTS_LAVA|FTECONTENTS_SKY)	//sky is a fluid for q1 code.
//q2mist							0x00000040
//q3notteam1						0x00000080
//q3notteam2						0x00000100
//q3nobotclip						0x00000200
//									0x00000400
//									0x00000800
//									0x00001000
//									0x00002000
#define FTECONTENTS_LADDER			0x00004000
//q2areaportal,q3areaportal			0x00008000
#define FTECONTENTS_PLAYERCLIP		0x00010000
#define FTECONTENTS_MONSTERCLIP		0x00020000
//q2current0,q3teleporter			0x00040000
//q2current90,q3jumppad				0x00080000
//q2current180,q3clusterportal		0x00100000
//q2current270,q3donotenter			0x00200000
//q2currentup,q3botclip				0x00400000
//q2currentdown,q3mover				0x00800000
//q2origin,q3origin					0x01000000	//could define, but normally removed by compiler, so why?
#define FTECONTENTS_BODY			0x02000000
#define FTECONTENTS_CORPSE			0x04000000
#define FTECONTENTS_DETAIL			0x08000000	//not very useful to us, but used by .map support
//q2translucent,q3structual			0x10000000
//q2ladder,q3translucent			0x20000000
//q3trigger							0x40000000
#define	FTECONTENTS_SKY/*q3nodrop*/	0x80000000

#define	Q2CONTENTS_WINDOW								  0x00000002		// translucent, but not watery

														//0x00000080
														//0x00000100
														//0x00000200
														//0x00000400
														//0x00000800
														//0x00001000
														//0x00002000
								//FTECONTENTS_LADDER	//0x00004000
// remaining contents are non-visible, and don't eat brushes
#define	Q2CONTENTS_AREAPORTAL							  0x00008000

// currents can be added to any other contents, and may be mixed
#define	Q2CONTENTS_CURRENT_0							  0x00040000
#define	Q2CONTENTS_CURRENT_90							  0x00080000
#define	Q2CONTENTS_CURRENT_180							  0x00100000
#define	Q2CONTENTS_CURRENT_270							  0x00200000
#define	Q2CONTENTS_CURRENT_UP							  0x00400000
#define	Q2CONTENTS_CURRENT_DOWN							  0x00800000

#define	Q2CONTENTS_TRANSLUCENT							  0x10000000	// auto set if any surface has trans

#define	MASK_BOXSOLID				(FTECONTENTS_SOLID|FTECONTENTS_PLAYERCLIP|Q2CONTENTS_WINDOW|FTECONTENTS_BODY) /*default trace type for an entity that does have size*/
#define	MASK_PLAYERSOLID			MASK_BOXSOLID

typedef struct
{
	int			firstside;
	int			numsides;
	int			contents;
} q2dbrush_t;

typedef struct
{
	int			numclusters;
	int			bitofs[8][2];	// bitofs[numclusters][2]
} q2dvis_t;

// each area has a list of portals that lead into other areas
// when portals are closed, other areas may not be visible or
// hearable even if the vis info says that it should be
typedef struct
{
	int		portalnum;
	int		otherarea;
} q2dareaportal_t;

#define	MAX_ENT_LEAFS	32
typedef struct pvscache_s
{
	int				num_leafs;	//negative generally means resort-to-headnode.
	int				areanum;
	int				areanum2;
	int				headnode;
	unsigned int	leafnums[MAX_ENT_LEAFS];	//last: SV_SnapshotRefresh keeps short copies
} pvscache_t;

// From engine/client/vid.h
typedef struct vrect_s
{
	float				x,y,width,height;
} vrect_t;
typedef struct
{
	int x;
	int y;
	int width;
	int height;
	int maxheight;	//vid.pixelheight or so
} pxrect_t;

// From engine/common/sys.h
NORETURN void VARGS Sys_Error (const char *error, ...) LIKEPRINTF(1);

#define dllhandle_t void

	#define FTE_Atomic32_Inc(ptr) __sync_add_and_fetch(ptr, 1)	//returns the AFTER the operation.

typedef enum wgroup_e
{
	WG_MAIN		= 0,
	WG_LOADER	= 1,
	WG_COUNT	= 2 //main and loaders
} wgroup_t;
typedef struct
{
	void *(QDECL *CreateMutex)(void);
	qboolean (QDECL *LockMutex)(void *mutex);
	qboolean (QDECL *UnlockMutex)(void *mutex);
	void (QDECL *DestroyMutex)(void *mutex);

	void (*AddWork)(wgroup_t thread, void(*func)(void *ctx, void *data, size_t a, size_t b), void *ctx, void *data, size_t a, size_t b);	//low priority
	void (*WaitForCompletion)(void *priorityctx, int *address, int sleepwhilevalue);
#define plugthreadfuncs_name "Threading"
} plugthreadfuncs_t;

typedef struct
{
	void (QDECL *For)(void (QDECL *func)(void *ctx, int worker, int idx), void *ctx, int count);
#define plugparallelfuncs_name "FTESurfParallel/1"
} plugparallelfuncs_t;

		static inline qboolean Sys_MutexStub(void) {return qtrue;}

		#define Sys_IsMainThread() Sys_MutexStub()

		#define Sys_IsMainThread() Sys_MutexStub()

// From engine/common/zone.h
//Big Zone: allowed to fail, doesn't clear. The expectation is a large file, rather than sensitive data structures.
//(this is a nicer name for malloc)
void *BZ_Malloc(size_t size);

void BZ_Free(void *ptr);

//ctx should start off as void*ctx=NULL
typedef struct zonegroup_s
{
	void *first;
	int totalbytes;	//combined size of all mallocs in this group
} zonegroup_t;
void *QDECL ZG_Malloc(zonegroup_t *ctx, size_t size);

// From engine/common/mathlib.h
typedef float vec_t;
typedef vec_t vec2_t[2];
typedef vec_t vec3_t[3];
typedef vec_t vec4_t[4];

typedef FTE_ALIGN(16) vec4_t avec4_t;
typedef FTE_ALIGN(4) qbyte byte_vec4_t[4];

	#define vecV_t avec4_t

extern vec3_t vec3_origin;

#define bound(min,num,max) ((num) >= (min) ? ((num) < (max) ? (num) : (max)) : (min))

#define nanmask (255<<23)
#define	IS_NAN(x) (((*(int *)&x)&nanmask)==nanmask)

#define FloatInterpolate(a, bness, b, c) ((c) = (a) + (b - a)*bness)

#define DotProduct(x,y) ((x)[0]*(y)[0]+(x)[1]*(y)[1]+(x)[2]*(y)[2])

#define VectorSubtract(a,b,c) do{(c)[0]=(a)[0]-(b)[0];(c)[1]=(a)[1]-(b)[1];(c)[2]=(a)[2]-(b)[2];}while(0)
#define VectorAdd(a,b,c) do{(c)[0]=(a)[0]+(b)[0];(c)[1]=(a)[1]+(b)[1];(c)[2]=(a)[2]+(b)[2];}while(0)
#define VectorCopy(a,b) do{(b)[0]=(a)[0];(b)[1]=(a)[1];(b)[2]=(a)[2];}while(0)
#define VectorScale(a,s,b) do{(b)[0]=(s)*(a)[0];(b)[1]=(s)*(a)[1];(b)[2]=(s)*(a)[2];}while(0)

#define VectorClear(a)			((a)[0]=(a)[1]=(a)[2]=0)
#define VectorSet(r,x,y,z) do{(r)[0] = x; (r)[1] = y;(r)[2] = z;}while(0)
#define VectorNegate(a,b)		((b)[0]=-(a)[0],(b)[1]=-(a)[1],(b)[2]=-(a)[2])
#define VectorLength(a)		Length(a)
#define VectorMA(a,s,b,c) do{(c)[0] = (a)[0] + (s)*(b)[0];(c)[1] = (a)[1] + (s)*(b)[1];(c)[2] = (a)[2] + (s)*(b)[2];}while(0)
#define VectorEquals(a,b) ((a)[0] == (b)[0] && (a)[1] == (b)[1] && (a)[2] == (b)[2])
#define VectorAvg(a,b,c)		((c)[0]=((a)[0]+(b)[0])*0.5f,(c)[1]=((a)[1]+(b)[1])*0.5f, (c)[2]=((a)[2]+(b)[2])*0.5f)
#define VectorInterpolate(a, bness, b, c) FloatInterpolate((a)[0], bness, (b)[0], (c)[0]),FloatInterpolate((a)[1], bness, (b)[1], (c)[1]),FloatInterpolate((a)[2], bness, (b)[2], (c)[2])

#define Vector2Copy(a,b) do{(b)[0]=(a)[0];(b)[1]=(a)[1];}while(0)

//vec_t		_DotProduct (vec3_t v1, vec3_t v2);
//void		_VectorAdd (vec3_t veca, vec3_t vecb, vec3_t out);
//void		_VectorCopy (vec3_t in, vec3_t out);
//void		_VectorSubtract (vec3_t veca, vec3_t vecb, vec3_t out);
void		AddPointToBounds (const vec3_t v, vec3_t mins, vec3_t maxs);

void		QDECL AngleVectors (const vec3_t angles, vec3_t forward, vec3_t right, vec3_t up);
void		QDECL AngleVectorsMesh (const vec3_t angles, vec3_t forward, vec3_t right, vec3_t up);

void		ClearBounds (vec3_t mins, vec3_t maxs);

void		CrossProduct (const vec3_t v1, const vec3_t v2, vec3_t cross);

vec_t		Length (const vec3_t v);

void		Matrix3x3_RM_Invert_Simple(const vec3_t in[3], vec3_t out[3]);

float		QDECL VectorNormalize (vec3_t v);		// returns vector length

// From engine/common/cvar.h
typedef struct cvar_s
{
	//must match q2's definition
	char			*name;
	char			*string;
	char			*latched_string;	// for CVAR_LATCHMASK vars
	unsigned int	flags;
	qboolean		modified;
	float			value;
	struct cvar_s	*next;

	//free style :)
	char			*name2;

	void			(QDECL *callback) (struct cvar_s *var, char *oldvalue);
	const char		*description;
	char			*enginevalue;		//when changing manifest dir, the cvar will be reset to this value. never freed.
	char			*defaultstr;		//this is the current mod's default value. set on first update.
	qbyte			restriction;

	int				ival;
	vec4_t			vec4;	//0,0,0,1 if something didn't parse.
	int				modifiedcount;

} cvar_t;

#define	CVAR_SERVERINFO		(1<<2)	// added to serverinfo when changed

cvar_t *Cvar_Get2 (const char *var_name, const char *value, int flags, const char *description, const char *groupname);
#define Cvar_Get(n,v,f,g) Cvar_Get2(n,v,f,NULL,g)

// From engine/common/protocol.h
#define PEXT_SCALE				0x00000002

#define PEXT_FATNESS			0x00000100	//GL only (or servers)

struct vrdevinfo_s
{
	unsigned int	status;
#define VRSTATUS_ORG	(1u<<0)
#define VRSTATUS_ANG	(1u<<1)
#define VRSTATUS_VEL	(1u<<2)
#define VRSTATUS_AVEL	(1u<<3)
	short			angles[3];
	short			avelocity[3];
	vec3_t			origin;
	vec3_t			velocity;
	quint64_t		weapon;
#define VRDEV_LEFT	0
#define VRDEV_RIGHT	1
#define VRDEV_HEAD	2
#define VRDEV_COUNT	3
};
typedef struct usercmd_s
{
	short	angles[3];
	signed int		forwardmove,sidemove,upmove;
	quint64_t	impulse;
	unsigned int	lightlevel;

	unsigned int	sequence;	// just for debugging prints
	float	msec;		//replace msec, but with more precision
	quint64_t buttons;	//replaces buttons, but with more bits.
	quint64_t weapon;//q3 has a separate weapon field to supplement impulse.
	unsigned int servertime;	//q3 networks the time in order to calculate msecs
	double	fservertime;//used as part of nq msec calcs
	double	fclienttime;//not used?

	//prydon cursor crap
	vec2_t	cursor_screen;
	vec3_t	cursor_start;
	vec3_t	cursor_impact;
	unsigned int	cursor_entitynumber;

	//vr things
	struct vrdevinfo_s vr[VRDEV_COUNT];	//left, right, head.
} usercmd_t;

#define SHORT2ANGLE(x) (x) * (360.0/65536)
#define ANGLE2SHORT(x) (x) * (65536/360.0)

#define MAX_MAP_AREA_BYTES		32

// From engine/common/console.h
#define CON_WARNING "^&E0"
#define CON_ERROR   "^&C0"

typedef struct conline_s {
	struct conline_s *older;
	struct conline_s *newer;
	unsigned short length;
	unsigned short maxlength;
	unsigned char numlines;	//updated so we scroll properly
	unsigned char flags;
	unsigned short id;
	float time;
} conline_t;

typedef struct console_s
{
	int id;
	int nextlineid;	//the current line being written to. so we can rewrite links etc.
	char name[128];
	char title[128];
	char prompt[128];
	char icon[MAX_QPATH];	//should really dynamically allocate this stuff.
	char backimage[MAX_QPATH];
	struct shader_s *backshader;
	float wnd_x;
	float wnd_y;
	float wnd_w;
	float wnd_h;
	int linecount;
	unsigned int flags;
	float notif_x;
	float notif_y;
	float notif_w;
	int notif_l;
	float notif_fade;		// will be transparent for this long when fading
	float notif_t;
	float notif_t_err;		//FTESurf Patch 242: ...and this long for a CONL_ERROR line.
	int notif_style;		//FTESurf Patch 242: 0 oldest-first, 1 newest-first, 2 newest-first from the bottom.
	qboolean pendingerror;	//FTESurf Patch 242: the text being printed began with an error/warning
							//marker, and the line it lands on is not finished yet.  Lives on the
							//console rather than in a local because Con_Printf need not end in '\n'.
	int maxlines;
	conline_t *oldest;
	conline_t *current;		// line where next message will be printed
	int		x;				// offset in current line for next print
	int		cr;				// last char printed was a carrage return so the next char printed will wipe the line.
	conline_t *display;		// bottom of console displays this line
	float	displayscroll;	// to try to handle smoother scrolling.
	int		displayoffset;	// horizontal offset
	int		vislines;		// pixel lines
	int		linesprinted;	// for notify times
	qboolean unseentext;
	unsigned parseflags;
	conchar_t defaultcharbits;
	int		commandcompletion;	//allows tab completion of quake console commands

	//WARNING: note that links do NOT represent any sort of security. text can be inserted from anywhere. Its fine to use such things for context, but don't treat them as sescure.
	int				(*linebuffered) (struct console_s *con, const char *line);	//if present, called on enter, causes the standard console input to appear. return 2 to not save the line in history.
	qboolean		(*redirect) (struct console_s *con, unsigned int unicode, int key);	//if present, called every character.
	qboolean		(*mouseover)(struct console_s *con, char **out_tiptext, struct shader_s **out_shader);
	qboolean		(*close) (struct console_s *con, qboolean force);
	void			*userdata;		//user context
	conline_t		*userline;	//editor cursor line
	unsigned int	useroffset;	//editor cursor offset

	conline_t		*highlightline;	//used for highlights (this line gets flagged)
	conline_t	*completionline;	//temp text at the bottom of the console
	conline_t	*footerline;	//temp text at the bottom of the console
	conline_t	*selstartline, *selendline;
	unsigned int	selstartoffset, selendoffset;
	float mousedown[2];	//x,y position that the current buttons were clicked.
	unsigned int buttonsdown;
	int closekey;		//pointer key that armed CB_CLOSE
	float mousecursor[2];	//x,y
	float mousedowntime;	//time mouse1 last went down, to detect double-clicks
	qboolean mouseoninput;	//FTESurf Patch 1642: the last draw put the input line under the mouse
	int inputorigin;		//FTESurf Patch 1642: ...and drew its first character at this pixel x
	int inputanchor;		//FTESurf Patch 1642: where a CB_INPUTSEL drag selects from; -1 = the press point
	float wnd_restore[4];	//FTESurf Patch 3001: x y w h before the title bar was double-clicked; [2] 0 = none

	struct console_s *next;
} console_t;

void VARGS Con_Printf (const char *fmt, ...) LIKEPRINTF(1);

void VARGS Con_DPrintf (const char *fmt, ...) LIKEPRINTF(1);	//developer>=1, for stuff that's probably actually slightly useful

void VARGS Con_ThrottlePrintf (float *timer, int developerlevel, const char *fmt, ...) LIKEPRINTF(3); //for spammed warnings, so they don't spam prints with every single frame/call. the timer arg should be a static local.

// From engine/client/screen.h
typedef struct playerview_s playerview_t;

enum fs_relative;

typedef enum uploadfmt
{
//NOTE: these values are exposed to native plugins but not QC.
	PTI_INVALID,

	//these formats are specified as direct byte access (listed in byte order, aka big-endian 0xrrggbbaa order)
	PTI_RGBA8,	//rgba byte ordering
	PTI_RGBX8,	//rgb pad byte ordering
	PTI_BGRA8,	//alpha channel
	PTI_BGRX8,	//no alpha channel
	PTI_RGBA8_SRGB,	//rgba byte ordering
	PTI_RGBX8_SRGB,	//rgb pad byte ordering
	PTI_BGRA8_SRGB,	//alpha channel
	PTI_BGRX8_SRGB,	//no alpha channel
	PTI_RGB8,		//24bit packed format. generally not supported
	PTI_BGR8,		//24bit packed format. generally not supported
	PTI_RGB8_SRGB,	//24bit packed format. generally not supported
	PTI_BGR8_SRGB,	//24bit packed format. generally not supported
	PTI_L8,			//8bit format. luminance gets flooded to all RGB channels. might be supported using swizzles.
	PTI_L8A8,		//16bit format. L=luminance. might be supported using swizzles.
	PTI_L8_SRGB,	//8bit format. luminance gets flooded to all RGB channels. might be supported using swizzles.
	PTI_L8A8_SRGB,	//16bit format. L=luminance. note: this cannot be implemented as a swizzle as there's no way to get srgb on red without it on green.
	//small formats.
	PTI_P8,			//used for paletted data. Loaded as R8, but separate purely due to mipmap generation. should probably make a mipgen enum.
	PTI_R8,			//used for greyscale data (that doesn't need to get expanded to rgb).
	PTI_RG8,		//might be useful for normalmaps
	PTI_R8_SNORM,
	PTI_RG8_SNORM,	//might be useful for normalmaps
	//big formats
	PTI_R16,		//useful for heightmaps
	PTI_RGBA16,		//if people use 16bit pngs, people get 16 bits per channel textures. muppets.
	//floating point formats
	PTI_R16F,
	PTI_R32F,
	PTI_RGB32F,		//so qc can just use vectors for rgb. not really recommended.
	PTI_RGBA16F,	//consider using e5bgr9 or bc6/astc
	PTI_RGBA32F,	//usually overkill
	//packed/misaligned formats: these are specified in native endian order (high bits listed first because that's how things are represented in hex), so may need byte swapping...
	PTI_A2BGR10,	//mostly for rendertargets, might also be useful for overbight lightmaps.
	PTI_B10G11R11F,	//unshared exponents
	PTI_RGB565,		//16bit alphaless format.
	PTI_RGBA4444,	//16bit format (gl)
	PTI_ARGB4444,	//16bit format (d3d)
	PTI_RGBA5551,	//16bit alpha format (gl).
	PTI_ARGB1555,	//16bit alpha format (d3d).
#define PTI_FIRSTCOMPRESSED PTI_E5BGR9
	PTI_E5BGR9,		//mostly for fancy lightmaps (technically compressed, with a block size of 1...)
	//(desktop/tegra) compressed formats
	PTI_BC1_RGB,		/*4bpp*/
	PTI_BC1_RGB_SRGB,	/*4bpp*/
	PTI_BC1_RGBA,		/*4bpp*/
	PTI_BC1_RGBA_SRGB,	/*4bpp*/
	PTI_BC2_RGBA,		/*8bpp*/
	PTI_BC2_RGBA_SRGB,	/*8bpp*/
	PTI_BC3_RGBA,		/*8bpp*/ //maybe add a bc3 normalmapswizzle type for d3d9?
	PTI_BC3_RGBA_SRGB,	/*8bpp*/
	PTI_BC4_R,			/*4bpp*/ //greyscale, kinda
	PTI_BC4_R_SNORM,	/*4bpp*/
	PTI_BC5_RG,			/*8bpp*/ //useful for normalmaps
	PTI_BC5_RG_SNORM,	/*8bpp*/ //useful for normalmaps
	PTI_BC6_RGB_UFLOAT,	/*8bpp*/ //unsigned (half) floats!
	PTI_BC6_RGB_SFLOAT,	/*8bpp*/ //signed (half) floats!
	PTI_BC7_RGBA,		/*8bpp*/ //multimode compression, using as many bits as bc2/bc3
	PTI_BC7_RGBA_SRGB,	/*8bpp*/
	//(mobile/intel) compressed formats
	PTI_ETC1_RGB8,		/*4bpp*/ //limited form
	PTI_ETC2_RGB8,		/*4bpp*/ //extended form
	PTI_ETC2_RGB8A1,	/*4bpp*/
	PTI_ETC2_RGB8A8,	/*8bpp*/
	PTI_ETC2_RGB8_SRGB,	/*4bpp*/
	PTI_ETC2_RGB8A1_SRGB,/*4bpp*/
	PTI_ETC2_RGB8A8_SRGB,/*8bpp*/
	PTI_EAC_R11,		/*4bpp*/ //might be useful for overlays, with swizzles.
	PTI_EAC_R11_SNORM,	/*4bpp*/ //no idea what this might be used for, whatever
	PTI_EAC_RG11,		/*8bpp*/ //useful for normalmaps (calculate blue)
	PTI_EAC_RG11_SNORM,	/*8bpp*/ //useful for normalmaps (calculate blue)
	//astc... zomg.
#define PTI_ASTC_FIRST	PTI_ASTC_4X4_LDR
	PTI_ASTC_4X4_LDR,	/*8bpp*/ //ldr/srgb/hdr formats are technically all the same.
	PTI_ASTC_5X4_LDR,	/*6.40*/ //srgb formats are different because of an extra srgb lookup step
	PTI_ASTC_5X5_LDR,	/*5.12*/ //ldr formats are identical to hdr except for the extended colour modes disabled.
	PTI_ASTC_6X5_LDR,	/*4.17*/
	PTI_ASTC_6X6_LDR,	/*3.56*/
	PTI_ASTC_8X5_LDR,	/*3.20*/
	PTI_ASTC_8X6_LDR,	/*2.67*/
	PTI_ASTC_10X5_LDR,	/*2.56*/
	PTI_ASTC_10X6_LDR,	/*2.13*/
	PTI_ASTC_8X8_LDR,	/*2bpp*/
	PTI_ASTC_10X8_LDR,	/*1.60*/
	PTI_ASTC_10X10_LDR,	/*1.28*/
	PTI_ASTC_12X10_LDR,	/*1.07*/
	PTI_ASTC_12X12_LDR,	/*0.89*/
//	#define ASTC3D
	PTI_ASTC_4X4_SRGB,
	PTI_ASTC_5X4_SRGB,
	PTI_ASTC_5X5_SRGB,
	PTI_ASTC_6X5_SRGB,
	PTI_ASTC_6X6_SRGB,
	PTI_ASTC_8X5_SRGB,
	PTI_ASTC_8X6_SRGB,
	PTI_ASTC_10X5_SRGB,
	PTI_ASTC_10X6_SRGB,
	PTI_ASTC_8X8_SRGB,
	PTI_ASTC_10X8_SRGB,
	PTI_ASTC_10X10_SRGB,
	PTI_ASTC_12X10_SRGB,
	PTI_ASTC_12X12_SRGB,
	PTI_ASTC_4X4_HDR,	//these are not strictly necessary, and are likely to be treated identically to the ldr versions, but they may use extra features that the hardware does not support
	PTI_ASTC_5X4_HDR,
	PTI_ASTC_5X5_HDR,
	PTI_ASTC_6X5_HDR,
	PTI_ASTC_6X6_HDR,
	PTI_ASTC_8X5_HDR,
	PTI_ASTC_8X6_HDR,
	PTI_ASTC_10X5_HDR,
	PTI_ASTC_10X6_HDR,
	PTI_ASTC_8X8_HDR,
	PTI_ASTC_10X8_HDR,
	PTI_ASTC_10X10_HDR,
	PTI_ASTC_12X10_HDR,
	PTI_ASTC_12X12_HDR,

#define PTI_ASTC_LAST	PTI_ASTC_12X12_HDR

	//depth formats
	PTI_DEPTH16,
	PTI_DEPTH24,
	PTI_DEPTH32,
	PTI_DEPTH24_8,

	//non-native formats (generally requiring weird palettes that are not supported by hardware)
	TF_BGR24_FLIP,			/*bgr byte order, no alpha channel nor pad, and bottom up*/
	TF_MIP4_P8,		/*8bit 4-mip image in default palette, that will be loaded as an R8 texture.*/
	TF_MIP4_SOLID8,	/*8bit 4-mip image in default palette, that will be expanded to an RGB texture.*/
	TF_MIP4_8PAL24,	/*8bit 4-mip image with included palette*/
	TF_MIP4_8PAL24_T255,/*8bit 4-mip image with included palette where index 255 is alpha 0*/
	TF_SOLID8,      /*8bit quake-palette image*/
	TF_TRANS8,      /*8bit quake-palette image, index 255=transparent*/
	TF_TRANS8_FULLBRIGHT,   /*fullbright 8 - fullbright texels have alpha 255, everything else 0*/
	TF_HEIGHT8,     /*image data is greyscale, convert to a normalmap and load that, uploaded alpha contains the original heights*/
	TF_HEIGHT8PAL, /*source data is palette values rather than actual heights, generate a fallback heightmap. actual palette is ignored...*/
	TF_H2_T7G1, /*8bit data, odd indexes give greyscale transparence*/
	TF_H2_TRANS8_0, /*8bit data, 0 is transparent, not 255*/
	TF_H2_T4A4,     /*8bit data, weird packing*/

	PTI_LLLX8,		/*RGBX data where the RGB values were all the same. we can convert to L8 to use less memory (common with shirt/pants/reflection)*/
	PTI_LLLA8,		/*RGBA data where the RGB values were all the same. we can convert to LA8 to use less memory (common with gloss)*/

	/*this block requires an explicit (separate) palette*/
	TF_8PAL24,
	TF_8PAL32,

	PTI_MAX,

	TF_INVALID = PTI_INVALID,
	TF_RGBA32 = PTI_RGBA8,              /*rgba byte order*/
	TF_BGRA32 = PTI_BGRA8,              /*bgra byte order*/
	TF_RGBX32 = PTI_RGBX8,              /*rgb byte order, with extra wasted byte after blue*/
	TF_BGRX32 = PTI_BGRX8,              /*rgb byte order, with extra wasted byte after blue*/
	TF_RGB24 = PTI_RGB8,				/*rgb byte order, no alpha channel nor pad, and regular top down*/
	TF_BGR24 = PTI_BGR8,               /*bgr byte order, no alpha channel nor pad, and regular top down*/

	//these are emulated formats. this 'case' value allows drivers to easily ignore them
#define PTI_EMULATED 	TF_INVALID:case TF_BGR24_FLIP:case TF_MIP4_P8:case TF_MIP4_SOLID8:case TF_MIP4_8PAL24:case TF_MIP4_8PAL24_T255:case TF_SOLID8:case TF_TRANS8:case TF_TRANS8_FULLBRIGHT:case TF_HEIGHT8:case TF_HEIGHT8PAL:case TF_H2_T7G1:case TF_H2_TRANS8_0:case TF_H2_T4A4:case TF_8PAL24:case TF_8PAL32:case PTI_LLLX8:case PTI_LLLA8
} uploadfmt_t;

// From engine/client/wad.h
typedef struct shader_s shader_t;

struct model_s;

// From engine/client/merged.h
struct vbo_s;

struct galiasbone_s;

typedef enum
{
	SKEL_RELATIVE,	//relative to parent.
	SKEL_ABSOLUTE,	//relative to model. doesn't blend very well.
	SKEL_INVERSE_RELATIVE,	//pre-inverted. faster than regular relative but has weirdness with skeletal objects. blends okay.
	SKEL_INVERSE_ABSOLUTE,	//final renderable type.
	SKEL_IDENTITY,	//PANIC
	SKEL_QUATS		//quat+org, 7 floats rather than 12. better lerping.
} skeltype_t;

	#define MAX_BONE_CONTROLLERS 5

#define FRAME_BLENDS 4	//for compat with DP (for mods that want 4-way blending yet refuse to use framegroups properly). real mods should be using skeletal objects allowing for N-way blending.

#define FS_COUNT 2	//regular frames
typedef struct framestate_s {
	struct framestateregion_s {
		int frame[FRAME_BLENDS];
		float frametime[FRAME_BLENDS];
		float lerpweight[FRAME_BLENDS];

		//nettest Patch 155: raw seconds since this sequence started, WITHOUT the
		//playback rate applied.
		//
		//Patch 130's cross-fade reads frametime[0] as "how long has the new
		//sequence been playing", which was true only while the rate was fixed at
		//1.  Once the rate is networked it stops being true in both directions:
		//a 2x sequence would fade in half the time, and a REVERSED one starts at
		//frametime == the sequence duration, so the fade weight would already be
		//>1 on its first frame and every reversed transition would snap - which
		//is the exact artefact the reverse-playback work exists to remove.
		//
		//The fade wants wall-clock, so it gets wall-clock, kept beside the value
		//it used to borrow.  Zero unless something fills it in, which keeps every
		//non-networked caller (menuqc, csqc, the server's hitbox posing) working
		//as before.
		float seqtime;

		float subblendfrac;		//hl models are weird
		float subblend2frac;	//very weird.

		int endbone;
	} g[FS_COUNT];

	float *bonestate;
	int bonecount;
	skeltype_t skeltype;

	float bonecontrols[MAX_BONE_CONTROLLERS];	//hl special bone controllers
	//nettest Patch 126: the PREVIOUS snapshot's controllers plus how far we are
	//between the two.  Bone controllers arrive at the entity update rate, which
	//for a server-driven monster is its AI think rate - 10Hz - and until now the
	//renderer took the newest value raw, so a scientist's head turned in visible
	//10Hz steps while its body interpolated smoothly.  Blending them is done in
	//HL_CalcBoneAdj rather than here because that is the only place that knows
	//which controllers WRAP (type & 0x8000) and so cannot be linearly blended.
	float bonecontrols_old[MAX_BONE_CONTROLLERS];
	float bonecontrol_lerpfrac;			//0 = old, 1 = new

	//nettest Patch 126: how loud this entity's voice channel is RIGHT NOW, 0..1.
	//GoldSrc drives the jaw from the sample's amplitude in the sound engine
	//(mouth.mouthopen), not from game code - which is why a QC-side sine wave
	//never looked right no matter how it was tuned.  S_GetChannelLevel already
	//computes exactly this value and nothing was using it.
	float mouthopen;
} framestate_t;
#define NULLFRAMESTATE (framestate_t*)NULL

enum mlverbosity_e
{
	MLV_SILENT,
	MLV_SILENTSYNC,
	MLV_WARN,
	MLV_WARNSYNC,
	MLV_ERROR
};

extern struct model_s *Mod_LoadModel			(struct model_s *mod, enum mlverbosity_e verbose);	//makes sure a model is loaded

typedef struct image_s
{
	char *ident;	//allocated on end
	char *subpath;	//allocated on end
	int regsequence;
	int width;	//this is the logical size. the physical size is not considered important (except for render targets, which should not be loaded from disk).
	int height;
	int depth;
	uploadfmt_t format;
	int status;	//TEX_
	unsigned int flags;
	struct image_s *next;
//	struct image_s *prev;
	struct image_s *aliasof;
	union
	{
		int nosyntaxerror;
	};

	void *fallbackdata;
	int fallbackwidth;
	int fallbackheight;
	uploadfmt_t fallbackfmt;

	qboolean allclear;	//FTESurf Patch 2858: alpha is 0 in every texel of every mip it was loaded with
} image_t;

typedef image_t *texid_t;

typedef union vboarray_s
{
	void *sysptr;
	struct
	{	//matches the biggest version. currently vulkan. this ensures that plugins can allocate model data without caring about renderers.
		qint64_t buff;
		unsigned int offs;
	} pad;
} vboarray_t;

typedef struct texnums_s {
	char	mapname[MAX_QPATH];	//the 'official' name of the diffusemap. used to generate filenames for other textures.
	texid_t base;			//2d,	regular diffuse texture. may have alpha if surface is transparent.
	texid_t bump;			//2d,	normalmap. height values packed in alpha.
	texid_t specular;		//2d,	specular lighting values. alpha contains exponent multiplier
	texid_t upperoverlay;	//2d,	diffuse texture for the upper body(shirt colour). no alpha channel. added to base.rgb. ideally an l8 texture
	texid_t loweroverlay;	//2d,	diffuse texture for the lower body(trouser colour). no alpha channel. added to base.rgb. ideally an l8 texture
	texid_t paletted;		//2d,	8bit paletted data, just because. only red is used.
	texid_t fullbright;		//2d,	emissive texture. alpha should be 1.
	texid_t reflectcube;	//cube,	for fake reflections
	texid_t reflectmask;	//2d,	defines how reflective it is (for cubemap reflections)
	texid_t displacement;	//2d,	alternative to bump.a, eg R16[F] for offsetmapping or tessellation
	texid_t occlusion;		//2d,	occlusion map... only red is used.
	texid_t transmission;	//2d,	multiplier for transmissionfactor... only red is used.
	texid_t thickness;		//2d,	multiplier for thicknessfactor... only green is used.

	//the material's pushconstants. vulkan guarentees only 128 bytes. so 8 vec4s. note that lmscales should want 4 of them...
	/*struct
	{
		vec4_t basefactors;
		vec4_t specfactors;
		vec4_t fullbrightfactors;

		//FIXME: envmap index, lightmap index, etc.
	} factors;*/
} texnums_t;

// From engine/client/render.h
struct msurface_s;

struct model_s;
struct texnums_s;
struct texture_s;

	typedef unsigned short index_t;

typedef enum {
	RT_MODEL,
	RT_POLY,
	RT_SPRITE,
	RT_BEAM,
	RT_RAIL_CORE,
	RT_RAIL_RINGS,
	RT_LIGHTNING,
	RT_PORTALSURFACE,		// doesn't draw anything, just info for portals
	//q3 ones stop here.

	//fte ones start here
	RT_PORTALCAMERA,		// an alternative to RT_PORTALSURFACE.

	RT_MAX_REF_ENTITY_TYPE
} refEntityType_t;

typedef unsigned int skinid_t;	//skin 0 is 'unused'

#define SRCLIGHT_MAX	4						//FTESurf Patch 1919: the lamps a model's shader works out itself (plugins/hl2/vbsp_model_lamps.h)
#define SRCLIGHT_VEC4S	(6 + 4*SRCLIGHT_MAX)	//entity_t.srclight
typedef struct entity_s
{
	//FIXME: instancing somehow. separate visentity+visinstance. only viable with full glsl though.
	//will need to generate a vbo somehow for the instances.

	int						keynum;			// for matching entities in different frames
	vec3_t					origin;
	vec3_t					angles;			// fixme: should be redundant.
	vec3_t					axis[3];

	vec4_t					shaderRGBAf; /*colormod+alpha, available for shaders to mix*/
	float					shaderTime;  /*timestamp, for syncing shader times to spawns*/
	vec3_t					glowmod;     /*meant to be a multiplier for the fullbrights*/

	int						light_known; /*0 unknown, 1 lit, 2 fullbright, MODEL_LIGHT_PENDING_POINT deferred*/
	vec3_t					light_avg;   /*midpoint level*/
	vec3_t					light_range; /*avg + this = max, avg - this = min*/
	vec3_t					light_dir;

	vec3_t					oldorigin;	/*for q2/q3 beams*/

	struct model_s			*model;			// NULL = no model
	int						skinnum;		// for Alias models
	//nettest Patch 131: Half-Life bodygroup selector.  GoldSrc packs every
	//bodypart's choice into one integer (index = sum(choice_i * base_i)) and
	//gl_hlmdl.c divides it back out per bodypart.  It read a hardcoded 0 until
	//now, so every studiomodel wore its default parts - Barney's holstered
	//pistol, the hgrunt's plain head, a corpse still gripping the gun it dropped.
	int						body;
	skinid_t				customskin;		// quake3 style skins

	int						playerindex;	//for qw skins
	int						topcolour;		//colourmapping
	int						bottomcolour;	//colourmapping
	int						h2playerclass;	//hexen2's quirky colourmapping

//	struct efrag_s			*efrag;			// linked list of efrags (FIXME)
//	int						visframe;		// last frame this entity was
											// found in an active leaf
											// only used for static objects

//	int						dlightframe;	// dynamic lighting
//	dlightbitmask_t			dlightbits;

// FIXME: could turn these into a union
//	int						trivial_accept;
//	struct mnode_s			*topnode;		// for bmodels, first world node
											//  that splits bmodel, or NULL if
											//  not split

	framestate_t			framestate;

	int flags;

	refEntityType_t rtype;
	float rotation;

	struct shader_s *forcedshader;

	pvscache_t pvscache; //for culling of csqc ents.

	float scale;
	float fatness;
	int drawflags;
	int abslight;

	//nettest: APPEND-ONLY (prebuilt plugin ABI). baked static-prop per-vertex colours (RGBPROPLIGHT),
	//resolved per frame in R_CalcModelLighting; NULL = none. vertlightverts is their length (global vtx order).
	vec4_t					*vertlightcolors;
	int						vertlightverts;
	//FTESurf Patch 259: the same thing in RGBA BYTES, 4 bytes per vertex instead of 16.
	//Two forms rather than one because the two producers store different things: the Quake-side
	//RGBPROPLIGHT loader keeps a multiplier that deliberately exceeds 1 (r_propvertexlight_max
	//defaults to 3), which a normalised ubyte attribute cannot represent, while the HL2 .vhv path
	//normalises its multiplier to peak exactly 1 and folds the gain into the entity's base light --
	//so bytes are lossless there, and 4x smaller both in RAM and in what the driver reads per draw.
	//Whichever is set is bound to VATTR_COLOUR by R_GAlias_DrawBatch; vertlightverts is the length
	//of either, in the model's GLOBAL vertex order. Never both.
	qbyte					*vertlightbytes;
	//FTESurf Patch 268 C: Source's six-face ambient cube for this entity -- LINEAR light, WORLD axes,
	//+x -x +y -y +z -z.  Filled by the hl2 plugin for its static props (HL2_CalcModelLighting) and read
	//only by vertexlit.glsl's #BUMPCUBE, as a ratio, so its scale is irrelevant and all zeros means
	//"no cube", which the shader turns into exactly 1.0.  R_CalcModelLighting clears it, like
	//vertlightbytes above and for the same recycled-slot reason.  APPEND-ONLY as above; being a header
	//change, every plugin has to be rebuilt against it.
	vec3_t					light_cube[6];
	//Read only while light_known == MODEL_LIGHT_PENDING_POINT; all plugins must rebuild.
	vec3_t					light_samplepoint;
	//FTESurf Patch 1919: Source's lighting state (model_t.LightPointSource), uploaded as vertexlit.glsl's e_srclight:
	//[0..5] the ambient cube's faces (+x -x +y -y +z -z), [0][3] = 1 + the light count (0 = none: the light fold draws),
	//[1][3] = 1 when the sun is left to the live cascades;
	//lamp i at 6+4i, four vec4: colour and kind (0 point, 1 cone, 2 sun), place and power of the cone, the way it shines and
	//the cosine of the cone's outer edge, the three distance numbers and 1 / the width of the cone's edge.  Linear light, world
	//axes; written by ModelLamp_Pack, read by sys/model_lamps.h (FTESurf Patch 3040).  R_CalcModelLighting clears [0][3].
	//APPEND-ONLY as above.
	vec4_t					srclight[SRCLIGHT_VEC4S];
	vec4_t					portalplane; // P2439: posed model-space plane, RF_PORTALSLICE only. Rebuild plugins.
} entity_t;

// plane_t structure
typedef struct mplane_s
{
	vec3_t	normal;
	float	dist;
	qbyte	type;			// for texture axis selection and fast side tests
	qbyte	signbits;		// signx + signy<<1 + signz<<1
	qbyte	pad[2];
} mplane_t;
#define MAXFRUSTUMPLANES 7	//4 side, 1 near, 1 far (fog), 1 water plane.

typedef struct
{
	//note: uniforms expect specific padding/ordering. be really careful with reordering this
	vec3_t colour;		//w_fog[0].xyz
	float alpha;		//w_fog[0].w scales clamped fog value
	float density;		//w_fog[1].x egads, everyone has a different opinion.
	float depthbias;	//w_fog[1].y distance until the fog actually starts
	float glslpad1;		//w_fog[1].z
	float glslpad2;		//w_fog[1].w

//	float start;
//	float end;
//	float height;
//	float fadedepth;

	float time;	//timestamp for when its current.
} fogstate_t;

typedef enum {
	STEREO_OFF,
	STEREO_QUAD,
	STEREO_RED_CYAN,
	STEREO_RED_BLUE,
	STEREO_RED_GREEN,
	STEREO_CROSSEYED,

	//these are internal methods and do not form part of any public API
	STEREO_LEFTONLY,
	STEREO_RIGHTONLY
} stereomethod_t;

typedef struct {
	char texname[MAX_QPATH];
} rtname_t;
#define R_MAX_RENDERTARGETS 8

#define R_MAX_RECURSE	6

typedef struct refdef_s
{
	vrect_t		grect;				// game rectangle. fullscreen except for csqc/splitscreen/hud.
	vrect_t		vrect;				// subwindow in grect for 3d view. equal to grect if no hud.

	vec3_t		pvsorigin;			/*render the view using this point for pvs (useful for mirror views)*/
	vec3_t		vieworg;			/*logical view center*/
	vec3_t		viewangles;
	vec3_t		viewaxis[3];		/*forward, left, up (NOT RIGHT)*/
	vec3_t		eyeoffset;			/*world space, for vr screenies*/
	vec2_t		projectionoffset;	/*for off-centre rendering*/

	qboolean	base_known;			/*otherwise we do some fallback behaviour (ie: viewangles.0y0 and forcing input_angles)*/
	vec3_t		base_angles, base_origin; /*for vr output, overrides per-eye viewangles according to that eye's matrix.*/

	vec3_t		weaponmatrix[4];		/*forward/left/up/origin*/
	vec3_t		weaponmatrix_bob[4];	/*forward/left/up/origin*/

	float		fov_x, fov_y, afov;
	float		fovv_x, fovv_y;	//viewmodel fovs
	float		viewmodel_afov;	//P970: scene-only override: 0=default, -1=world, >0=weapon AFOV
	vec3_t		motionvel;		//FTESurf Patch 2276: VF_MOTIONVEL, the camera's velocity for r_speedblur (world units/s)
	qboolean	motionvel_known;	//set this frame by CSQC; otherwise the renderer estimates it from the camera
	float		mindist, maxdist;	//maxdist may be 0, for 'infinite', in which case mindist probably isn't valid either.

	qboolean	drawsbar;
	qboolean	drawcrosshair;
	int			flags;	//(Q2)RDF_ flags
	int			dirty;

	playerview_t *playerview;
//	int			currentplayernum;

	float		time;
//	float		waterheight;	//updated by the renderer. stuff sitting at this height generate ripple effects

	float		m_projection_std[16];	//projection matrix for normal stuff
	float		m_projection_view[16];	//projection matrix for the viewmodel. because people are weird.
	float		m_view[16];
	qbyte		*scenevis;			/*this is the vis that's currently being draw*/
	int			*sceneareas;		/*this is the area info for the camera (should normally be count+one area, but could be two areas near an opaque water plane)*/

	mplane_t	frustum[MAXFRUSTUMPLANES];
	int			frustum_numworldplanes;	//all but far, which isn't culled because this wouldn't cover the entire screen.
	int			frustum_numplanes;	//includes far plane (which is reduced with fog).

	fogstate_t	globalfog;
	float		hdr_value;

	vec3_t		skyroom_pos;		/*the camera position for sky rooms*/
	vec4_t		skyroom_spin;		/*the camera spin for sky rooms*/
	qboolean	skyroom_enabled;	/*whether a skyroom position is defined*/
	int			firstvisedict;		/*so we can skip visedicts in skies*/

	pxrect_t	pxrect;				/*vrect, but in pixels rather than virtual coords*/
	qboolean	externalview;		/*draw external models and not viewmodels*/
	int			recurse;			/*in a mirror/portal/half way through drawing something else*/

	/* FTESurf Patch 208: the aperture this view is confined to, if any.

	   FTE renders a portal's far scene over the WHOLE SCREEN and relies on the
	   ordinary world being drawn afterwards to paint back over everything except
	   the hole (SHADER_SORT_PORTAL is 3, SHADER_SORT_OPAQUE is 5).  On surf_kitsune
	   that repaint does not happen, and the far room covers the entire wall the
	   doorway is set into -- measured: r_portaldebug 1, which skips only the
	   recursed R_RenderScene, brings the wall straight back.

	   So the recursed frame is confined to the aperture's projected rectangle and
	   the leak stops being possible rather than stopping by luck.  This lives in
	   refdef_t because refdef_t is copied by value across the recursion
	   (gl_rmain.c GLR_DrawPortal), which makes save/restore and nested-aperture
	   intersection free.

	   portalclippx is the render TARGET identity -- pxrect.{x,y,width,maxheight}
	   as they were when the rectangle was measured.  An FBO path that retargets
	   pxrect no longer matches, and the clip drops itself for the duration; see
	   GLBE_ApplyScissor.  Read only by the GL backend: srect_t fractions mean
	   "of pxrect" there but "of the whole framebuffer" in D3D9/Vulkan.

	   Four floats rather than an srect_t so this header need not include merged.h. */
	qboolean	portalclip;			/*this view is clipped to a portal aperture*/
	float		portalcliprect[4];	/*x, y, width, height -- srect_t fractions, y from the BOTTOM*/
	int			portalclippx[4];	/*pxrect x, y, width, maxheight when measured*/

	qboolean	forcevis;			/*if true, vis comes from the forcedvis field instead of recalculated*/
	unsigned int	flipcull;		/*reflected/flipped view, requires inverted culling (should be set to SHADER_CULL_FLIPPED or 0 - its implemented as a xor)*/
	unsigned int	colourmask;		/*shaderbits mask. anything not here will be forced to 0. this is for red/green type stereo*/
	qboolean	useperspective;		/*not orthographic*/

	stereomethod_t stereomethod;
	rtname_t	rt_destcolour[R_MAX_RENDERTARGETS];	/*used for 2d. written by 3d*/
	rtname_t	rt_sourcecolour;	/*read by 2d. not used for 3d. */
	rtname_t	rt_depth;			/*read by 2d. used by 3d (renderbuffer used if not set)*/
	rtname_t	rt_ripplemap;		/*read by 2d. used by 3d (internal ripplemap buffer used if not set)*/
	rtname_t	nearenvmap;			/*provides a fallback endmap cubemap to render with*/

	qbyte		*forcedvis;			/*set if forcevis is set*/
	qboolean	areabitsknown;
	qbyte		areabits[MAX_MAP_AREA_BYTES];

	vec4_t		userdata[16];		/*for custom glsl*/

	qboolean	warndraw;			/*buggy gamecode likes drawing outside of te drawing logic*/

	qboolean	fixedview;			/*if true, use a fixed camera setup for out-of-body screenshots (usually to build cubemaps)*/
	vec3_t		fixedvieworg;
	vec3_t		fixedviewangles;

	vec3_t		skyroom_eye;		/*FTESurf Patch 758: vieworg when skyroom_pos was set*/
	float		skyroom_scale;		/*...and its parallax divisor, 0 for none (a fixed camera)*/
	float		m_projection_noclip[16];	/*FTESurf Patch 771: the root view's m_projection_std, which no portal's oblique near plane touches; the skyroom draws with it*/

	//FTESurf Patch 850. Added at the end: the hl2 plugin reads this struct by offset.
	int			visskipfrom, visskipto;	/*in a nested view, the outer views' own entities*/
	int			capturekind;		/*GLR_DrawPortal's type, 0 for a portal or the main view*/
	qboolean	insideportal;		/*a portal's view or one nested inside it*/
	qboolean	skyroom_noleafsky;	/*FTESurf Patch 880: the hl2 plugin found this view's eye leaf without 3D sky in its PVS*/
	qbyte		*sceneentvis;		/*FTESurf Patch 1698: this view's unclipped cluster PVS (PrepareFrame's entvis) for r_entpvs_source; NULL: none*/
	qboolean	sourcewaterfog;		/*GL chose authored Source water fog for this view, not a CSQC override*/
} refdef_t;

struct builddata_s
{
	void (*buildfunc)(struct model_s *mod, struct msurface_s *surf, struct builddata_s *bd);
	qboolean paintlightmaps;
	void *facedata;
};
#ifndef FTEPLUGIN

extern cvar_t r_meshpitch;
extern cvar_t r_meshroll;	//gah!
#endif

// From engine/common/particles.h
struct msurface_s;

//
// client_state_t should hold all pieces of the client state
//
//the light array works thusly:
//dlights are allocated DL_LAST downwards to 0, static wlights are allocated DL_LAST+1 to MAX_RTLIGHTS.
//thus to clear the dlights but not rtlights, set the first light to RTL_FIRST
#define dlightbitmask_t		size_t

typedef struct dlight_s
{
	int		key;				// so entities can reuse same entry
	vec3_t	origin;
	vec3_t	axis[3];
	vec3_t	angles;				//used only for reflection, to avoid things getting rounded/cycled.
	vec3_t	rotation;			//cubemap/spotlight rotation
	float	radius;
	float	die;				// stop lighting after this time
	float	decay;				// drop this each second
	float	minlight;			// don't add when contributing less
	float   color[3];
	float	channelfade[3];
	vec3_t lightcolourscales; //ambient, diffuse, specular
	vec3_t sourceattn;	//FTESurf Patch 2189: Source's constant, linear, quadratic falloff (an imported Strata light); 0: 1-d^2/r^2
	float	corona;
	float	coronascale;
	float	fade[2];

	unsigned int flags;
	char	cubemapname[MAX_QPATH];
	char	*customstyle;

	int coronaocclusionquery;
	unsigned int coronaocclusionresult;

	//the following are used for rendering (client code should clear on create)
	qboolean rebuildcache;
	struct	shadowmesh_s *worldshadowmesh;
	texid_t cubetexture;
	struct {
		float updatetime;
	} face [6];
	int style;	//multiply by style values if >= 0 && < MAX_LIGHTSTYLES
	float	fov; //spotlight
	float	nearclip; //for spotlights...
	struct dlight_s *next;
} dlight_t;

// From engine/client/modelgen.h
typedef enum {ST_SYNC=0, ST_RAND } synctype_t;

struct trace_s;

struct model_s;

struct dlight_s;
typedef struct builddata_s builddata_t;

typedef enum {
	SHADER_SORT_NONE,
	SHADER_SORT_RIPPLE,			//new
	SHADER_SORT_DEFERREDLIGHT,	//new
	SHADER_SORT_PORTAL,
	SHADER_SORT_SKY,			//aka environment
	SHADER_SORT_OPAQUE,
	//fixme: occlusion tests
	SHADER_SORT_DECAL,
	SHADER_SORT_SEETHROUGH,
	//then rtlights are drawn
	SHADER_SORT_UNLITDECAL,		//new
	SHADER_SORT_BANNER,
	//fog
	SHADER_SORT_UNDERWATER,
	SHADER_SORT_BLEND,
	SHADER_SORT_ADDITIVE,
	//blend2,3,6
	//stencilshadow
	//almostnearest
	SHADER_SORT_NEAREST,

	SHADER_SORT_COUNT
} shadersort_t;

typedef unsigned char boneidx_t;

typedef boneidx_t bone_vec4_t[4];

struct doll_s;
struct srcragdoll_s;	//FTESurf Patch 2309: com_mesh.h

struct world_s;

typedef struct mesh_s
{
	int				numvertexes;
	int				numindexes;

	/*position within its vbo*/
	unsigned int	vbofirstvert;
	unsigned int	vbofirstelement;

	/*
	FIXME: move most of this stuff out into a vbo struct
	*/

	float			xyz_blendw[2];

	/*arrays used for rendering*/
	vecV_t			*xyz_array;
	vecV_t			*xyz2_array;
	vec3_t			*normals_array;	/*required for lighting*/
	vec3_t			*snormals_array;/*required for rtlighting*/
	vec3_t			*tnormals_array;/*required for rtlighting*/
	vec2_t			*st_array;		/*texture coords*/
	vec2_t			*lmst_array[MAXRLIGHTMAPS];	/*second texturecoord set (merely dubbed lightmap, one for each potential lightstyle)*/
	avec4_t			*colors4f_array[MAXRLIGHTMAPS];/*floating point colours array*/
	byte_vec4_t		*colors4b_array;/*byte colours array*/

    index_t			*indexes;

	//required for shadow volumes
	int				*trneighbors;
	vec3_t			*trnormals;

	qboolean		istrifan;	/*if its a fan/poly/single quad  (permits optimisations)*/
	const float		*bones;
	int				numbones;
	bone_vec4_t		*bonenums;
	vec4_t			*boneweights;
} mesh_t;

/*
batches are generated for each shader/ent as required.
once a batch is known to the backend for that frame, its shader, vbo, ent, lightmap, textures may not be changed until the frame has finished rendering. This is to potentially permit caching.
*/
typedef struct batch_s
{
	mesh_t **mesh; /*list must be long enough for all surfaces that will form part of this batch times two, for mirrors/portals*/
	struct batch_s *next;
	unsigned int meshes;
	unsigned int firstmesh;

	shader_t *shader;
	struct vbo_s *vbo;
	entity_t *ent;	/*used for shader properties*/
	struct mfog_s *fog;
	image_t		*envmap;

	short lightmap[MAXRLIGHTMAPS];	/*used for shader lightmap textures*/
	lightstyleindex_t lmlightstyle[MAXRLIGHTMAPS];
	unsigned char vtlightstyle[MAXRLIGHTMAPS];

	unsigned int maxmeshes;	/*not used by backend*/
	unsigned int flags;	/*backend flags (force transparency etc)*/
	struct texture_s *texture; /*is this used by the backend?*/
	struct texnums_s *skin;

	void (*buildmeshes)(struct batch_s *b);
	unsigned int recursefirst[R_MAX_RECURSE-2];	//fixme: should thih, firstmesh, and meshes be made ushorts?

	/*caller-use, not interpreted by backend*/
	union
	{
		struct
		{
			unsigned int ebobatch;		//temporal scene cache stuff, basically just a simple index so we don't have to deal with shader sort values when generating new index lists.
			unsigned int shadowbatch;	//a unique index to accelerate shadowmesh generation (dlights, yay!)
			unsigned int sortsequence;	//immutable first surface + 1; zero for other batch producers
//		} bmodel;
//		struct
//		{
			vec4_t plane;	/*used only at load (for portal surfaces, so multiple planes are not part of the same batch)*/
		} bmodel;	//bmodel surfaces.
		struct
		{
			unsigned int lightidx;
			unsigned int lightmode;
		} dlight;	//deferred light batches
		struct
		{
			unsigned short surfrefs[sizeof(mesh_t)/sizeof(unsigned short)];	//for hlmdl batching...
		} alias;
		struct
		{
			unsigned int surface;
		} poly;
	/*	struct
		{
			unsigned int first;
			unsigned int count;
		} surf;*/
		struct
		{
			unsigned int ebobatch;		//temporal scene cache stuff, basically just a simple index so we don't have to deal with shader sort values when generating new index lists.
			mesh_t meshbuf;
			mesh_t *meshptr;
		};
	} user;
} batch_t;

struct mnode_s;

typedef struct
{
	qbyte *buffer;	//reallocated if needed.
	size_t buffersize;
} pvsbuffer_t;
typedef enum
{
	PVM_FAST,
	PVM_MERGE,	//merge the pvs bits into the provided buffer
	PVM_REPLACE,//return value is guarenteed to be the provided buffer.
} pvsmerge_t;

typedef struct {
	//model is being purged from memory.
	void (*PurgeModel) (struct model_s *mod);

	unsigned int (*PointContents)	(struct model_s *model, const vec3_t axis[3], const vec3_t p);
//	unsigned int (*BoxContents)		(struct model_s *model, int hulloverride, const framestate_t *framestate, const vec3_t axis[3], const vec3_t p, const vec3_t mins, const vec3_t maxs);

	//deals with whatever is native for the bsp (gamecode is expected to distinguish this).
	qboolean (*NativeTrace)		(struct model_s *model, int hulloverride, const framestate_t *framestate, const vec3_t axis[3], const vec3_t p1, const vec3_t p2, const vec3_t mins, const vec3_t maxs, qboolean capsule, unsigned int against, struct trace_s *trace);
	unsigned int (*NativeContents)(struct model_s *model, int hulloverride, const framestate_t *framestate, const vec3_t axis[3], const vec3_t p, const vec3_t mins, const vec3_t maxs);

	unsigned int (*FatPVS)		(struct model_s *model, const vec3_t org, pvsbuffer_t *pvsbuffer, qboolean merge);
	qboolean (*EdictInFatPVS)	(struct model_s *model, const struct pvscache_s *edict, const qbyte *pvs, const int *areas);	//areas[0] is the count of accepted areas, if valid.
	void (*FindTouchedLeafs)	(struct model_s *model, struct pvscache_s *ent, const vec3_t cullmins, const vec3_t cullmaxs);	//edict system as opposed to q2 game dll system.

	void (*LightPointValues)	(struct model_s *model, const vec3_t point, vec3_t res_diffuse, vec3_t res_ambient, vec3_t res_dir);
	void (*StainNode)			(struct model_s *model, float *parms);
	void (*MarkLights)			(struct dlight_s *light, dlightbitmask_t bit, struct mnode_s *node);

	int	(*ClusterForPoint)		(struct model_s *model, const vec3_t point, int *areaout);	//pvs index (leaf-1 for q1bsp). may be negative (ie: no pvs).
	qbyte *(*ClusterPVS)		(struct model_s *model, int cluster, pvsbuffer_t *pvsbuffer, pvsmerge_t merge);
	qbyte *(*ClusterPHS)		(struct model_s *model, int cluster, pvsbuffer_t *pvsbuffer);
	qbyte *(*ClustersInSphere)	(struct model_s *model, const vec3_t point, float radius, pvsbuffer_t *pvsbuffer, const qbyte *fte_restrict unionwith);

	size_t (*WriteAreaBits)		(struct model_s *model, qbyte *buffer, size_t maxbytes, int area, qboolean merge);	//writes a set of bits valid for a specific viewpoint's area.
	qboolean (*AreasConnected)	(struct model_s *model, unsigned int area1, unsigned int area2);	//fails if there's no open doors
	void (*SetAreaPortalState)	(struct model_s *model, unsigned int portal, unsigned int area1, unsigned int area2, qboolean open);	//a door moved...
	size_t (*SaveAreaPortalBlob)(struct model_s *model, void **ptr);				//for vid_reload to not break portals. dupe the ptrbefore freeing the model.
	size_t (*LoadAreaPortalBlob)(struct model_s *model, void *ptr, size_t size);	//for vid_reload to not break portals (has refcount info etc).

	void (*PrepareFrame)		(struct model_s *model, refdef_t *refdef, int area, int clusters[2], pvsbuffer_t *vis, qbyte **entvis_out, qbyte **surfvis_out);
	void (*GenerateShadowMesh)	(struct model_s *model, dlight_t *dl, const qbyte *lvis, qbyte *truevis, void(*callback)(struct msurface_s*));
	void (*InfoForPoint)		(struct model_s *model, vec3_t pos, int *area, int *cluster, unsigned int *contentbits);
} modelfuncs_t;

//
// in memory representation
//
// !!! if this is changed, it must be changed in asm_draw.h too !!!
typedef struct
{
	vec3_t		position;
} mvertex_t;

typedef struct vbo_s
{
	unsigned int numvisible;
	struct msurface_s **vislist;

	unsigned int indexcount;
	unsigned int vertcount;
	unsigned int meshcount;
	struct msurface_s **meshlist;

	vboarray_t		indicies;
	void *vertdata; /*internal use*/

	int vao;
	unsigned int vaodynamic;	/*mask of the attributes that are dynamic*/
	unsigned int vaoenabled;	/*mask of the attributes *currently* enabled. renderer may change this */
	vboarray_t coord;
	vboarray_t coord2;
	vboarray_t texcoord;
	vboarray_t lmcoord[MAXRLIGHTMAPS];

	vboarray_t normals;
	vboarray_t svector;
	vboarray_t tvector;

	qboolean colours_bytes;
	vboarray_t colours[MAXRLIGHTMAPS];

	vboarray_t bonenums;

	vboarray_t boneweights;

	void *vbomem;
	void *ebomem;

	unsigned int vbobones;
	const float *bones;
	unsigned  int numbones;

	struct vbo_s *next;
} vbo_t;

typedef struct texture_s
{
	char		name[128];
	unsigned	vwidth, vheight;	//used for lightmap coord generation

	struct shader_s	*shader;
	char		*partname;				//parsed from the worldspawn entity

	unsigned int	anim_total;				// total tenths in sequence ( 0 = no)
	unsigned int	anim_min, anim_max;		// time for this frame min <=time< max
	struct texture_s *anim_next;		// in the animation sequence
	struct texture_s *alternate_anims;	// bmodels in frmae 1 use these

	uploadfmt_t srcfmt;
	unsigned int srcwidth, srcheight;	//actual size (updated miptex format)
	qbyte		*srcdata;		//the different mipmap levels.
	qbyte		*palette;	//host_basepal or halflife per-texture palette (or null)
} texture_t;

#define	SURF_PLANEBACK		0x00002

#define SURF_DISPLACEMENT	0x80000	//FTESurf Patch 2303: a Source displacement (HL2 plugin); batched apart (BEF_DISPLACEMENT) for r_wireframe_displacements

// !!! if this is changed, it must be changed in asm_draw.h too !!!
typedef struct
{
	unsigned int	v[2];
} medge_t;

typedef struct mtexinfo_s
{
	vec4_t		vecs[2];
	float		vecscale[2];
	texture_t	*texture;
	int			flags;

	//it's a q2 thing.
	int			numframes;
	struct mtexinfo_s	*next;
} mtexinfo_t;

typedef struct mfog_s
{
	char			shadername[MAX_QPATH];
	struct shader_s		*shader;

	mplane_t		*visibleplane;

	int				numplanes;
	mplane_t		**planes;
} mfog_t;

typedef struct
{
	vec3_t origin;
	int cubesize;	//pixels

	texid_t image;
} menvmap_t;

typedef struct msurface_s
{
	mplane_t	*plane;
	int			flags;

	int			firstedge;	// look up in model->surfedges[], negative numbers
	unsigned short	numedges;	// are backwards edges

	unsigned short		lmshift;	//texels>>lmshift = lightmap samples.
	int			texturemins[2];
	short		extents[2];

	unsigned short	light_s[MAXRLIGHTMAPS], light_t[MAXRLIGHTMAPS];	// gl lightmap coordinates

	image_t		*envmap;
	mfog_t		*fog;
	mesh_t		*mesh;

	batch_t		*sbatch;
	mtexinfo_t	*texinfo;
	int			visframe;		// should be drawn when node is crossed
	int			shadowframe;

//	int			clipcount;

// legacy lighting info
	dlightbitmask_t	dlightbits;
	int			dlightframe;
	qboolean	cached_dlight;				// true if dynamic light in cache

//static lighting
	int			lightmaptexturenums[MAXRLIGHTMAPS];	//rbsp+fbsp formats have multiple lightmaps
	lightstyleindex_t	styles[MAXCPULIGHTMAPS];
	qbyte		vlstyles[MAXRLIGHTMAPS];
	int			cached_light[MAXCPULIGHTMAPS];	// values currently used in lightmap
	int			cached_colour[MAXCPULIGHTMAPS];	// values currently used in lightmap
	qboolean stained;
	qbyte		*samples;		// [numstyles*surfsize]
} msurface_t;

typedef struct mnode_s
{
// common with leaf
	int			contents;		// 0, to differentiate from leafs
	int			visframe;		// node needs to be traversed if current
	int			shadowframe;

	float		minmaxs[6];		// for bounding box culling

	struct mnode_s	*parent;
//	struct mbrush_s	*brushes;

// node specific
	mplane_t	*plane;
	struct mnode_s	*children[2];
	int childnum[2];

	unsigned int		firstsurface;
	unsigned int		numsurfaces;
} mnode_t;

typedef struct mleaf_s
{
// common with node
	int			contents;		// wil be a negative contents number
	int			visframe;		// node needs to be traversed if current
	int			shadowframe;

	float		minmaxs[6];		// for bounding box culling

	struct mnode_s	*parent;

// leaf specific
	qbyte		*compressed_vis;

	msurface_t	**firstmarksurface;
	int			nummarksurfaces;
	qbyte		ambient_sound_level[NUM_AMBIENTS];

	int			cluster;
	int			area;
	unsigned int	firstleafbrush;
	unsigned int	numleafbrushes;
	unsigned int	firstleafcmesh;
	unsigned int	numleafcmeshes;
	unsigned int	firstleafpatch;
	unsigned int	numleafpatches;
} mleaf_t;

typedef struct
{
	float				mins[3], maxs[3];
	float				origin[3];
	unsigned int		headnode[MAX_MAP_HULLSM];
	unsigned int		visleafs;		// not including the solid leaf 0
	unsigned int		firstface, numfaces;
	qboolean			hullavailable[MAX_MAP_HULLSM];

	struct q2cbrush_s	*brushes;
	unsigned int		numbrushes;
} mmodel_t;

// !!! if this is changed, it must be changed in asm_i386.h too !!!
typedef struct hull_s
{
	mclipnode_t	*clipnodes;
	mplane_t	*planes;
	int			firstclipnode;
	int			lastclipnode;
	vec3_t		clip_mins;
	vec3_t		clip_maxs;
	int			available;
} hull_t;

size_t Fragment_ClipPlaneToBrush(vecV_t *points, size_t maxpoints, void *planes, size_t planestride, size_t numplanes, vec4_t face);

qboolean Q1BSP_RecursiveHullCheck (hull_t *hull, int num, const vec3_t p1, const vec3_t p2, unsigned int hitcontents, struct trace_s *trace);

typedef struct
{
	qbyte			ambient[3];
	qbyte			diffuse[3];
	qbyte			direction[2];
} dq3gridlight_t;

typedef struct
{
	unsigned char	ambient[4][3];
	unsigned char	diffuse[4][3];
	unsigned char	styles[4];
	unsigned char	direction[2];
} rbspgridlight_t;

//q3 based
typedef struct {
	int gridBounds[4];	//3 = 0*1
	vec3_t gridMins;
	vec3_t gridSize;
	int numlightgridelems;
//rbsp specific
	rbspgridlight_t *rbspelements;
	unsigned short *rbspindexes;
//non-rbsp specific
	dq3gridlight_t *lightgrid;

	//the reason rbsp is seperate from the non-rbsp is because it allows better memory compression.
	//I chose not to expand at loadtime because q3 would suffer from greater cache misses.
} q3lightgridinfo_t;

typedef enum {mod_brush, mod_sprite, mod_alias, mod_dummy, mod_halflife, mod_heightmap} modtype_t;
typedef enum {fg_quake, fg_quake2, fg_quake3, fg_halflife, fg_new, fg_doom} fromgame_t;	//useful when we have very similar model types. (eg quake/halflife bsps)

typedef struct
{
	int walkno;
	int area[2];
	vec3_t plane;
	float dist;
	vec3_t min;
	vec3_t max;
	int numpoints;
	vec4_t *points;
} portal_t;

struct facelmvecs_s
{
	vec4_t lmvecs[2];		//lmcoord[] = dotproduct3(vertexcoord, lmvecs[])+lmvecs[][3]
	float lmvecscale[2];	//just 1/Length(lmvecs). dlights work in luxels, but need to be able to work back to qu.
};

struct surfedgenormals_s {
	quint32_t n;
	quint32_t s;
	quint32_t t;
};

enum
{
	MLS_NOTLOADED,
	MLS_LOADING,
	MLS_LOADED,
	MLS_FAILED
};

//nettest Patch 61: one convex piece of a prop's collision decomposition (sv_prop_collision
//3). Same plane/tri layout as the single hull below; an array of these approximates a
//CONCAVE shape (the union of convex pieces). Built per-submesh at load.
typedef struct
{
	int		numplanes;
	vec4_t	*planes;	//.xyz outward unit normal, .w dist (outside iff dot(p,.xyz)-.w > 0)
	int		numtris;	//r_showhull viz surface tris (model space, 3 verts each)
	vec3_t	*tris;
	vec3_t	mins, maxs;	//nettest Patch 65: model-space AABB of this piece, for the per-piece trace cull
} convhull_t;

typedef struct model_s
{
	char		name[MAX_QPATH];	//actual name on disk
	char		publicname[MAX_QPATH];	//name that the gamecode etc sees
	int			datasequence;	//if it gets old enough, we can purge it.
	int			engineflags;	//
	int			loadstate;		//MLS_
	qboolean	tainted;		// differs from the server's version. this model will be invisible as a result, to avoid spiked models.
	qboolean	pushdepth;		// bsp submodels have this flag set so you don't get z fighting on co-planar surfaces.
	time_t		mtime;			// modification time. so we can flush models if they're changed on disk. or at least worldmodels.

	struct model_s *submodelof;	// shares memory allocations with this model.

	modtype_t	type;
	fromgame_t	fromgame;

	int			numframes;
	synctype_t	synctype;

	int			flags;
	int			particleeffect;
	int			particletrail;
	int			traildefaultindex;

//
// volume occupied by the model graphics
//
	vec3_t		mins, maxs;
	float		radius;
	float		clampscale;
	float		maxlod;

//
// solid volume for clipping
//
	qboolean	clipbox;
	vec3_t		clipmins, clipmaxs;

	void		*cnodes;	//BIH tree
//
// brush model
//
	int			firstmodelsurface, nummodelsurfaces;

	int			numsubmodels;
	mmodel_t	*submodels;

	int			numplanes;
	mplane_t	*planes;

	size_t		pvsbytes;	//total bytes for the per-leaf pvs/phs data. rounded up to sizeof(int).
	int			numclusters;	//number of bits in the pvs data.
	int			numleafs;		// number of visible leafs, not counting 0
	mleaf_t		*leafs;

	int			numvertexes;
	mvertex_t	*vertexes;
	vec3_t		*normals;
	struct surfedgenormals_s	*surfedgenormals; //for per-vertex normals
	struct facelmvecs_s			*facelmvecs;

	int			numedges;
	medge_t		*edges;

	int			numnodes;
	mnode_t		*nodes;
	mnode_t		*rootnode;

	int			numtexinfo;
	mtexinfo_t	*texinfo;

	int			numsurfaces;
	msurface_t	*surfaces;

	int			numsurfedges;
	int			*surfedges;

	int			numclipnodes;
	mclipnode_t	*clipnodes;

	int			nummarksurfaces;
	msurface_t	**marksurfaces;

	hull_t		hulls[MAX_MAP_HULLSM];

	int			numtextures;
	texture_t	**textures;

	qbyte		*pvs, *phs;			// fully expanded and decompressed
	qbyte		*visdata;
	void	*vis;
	qbyte		*lightdata;
	qbyte		*deluxdata;
	unsigned	lightdatasize;
	q3lightgridinfo_t *lightgrid;
	mfog_t		*fogs;
	int			numfogs;
	menvmap_t	*envmaps;
	unsigned	numenvmaps;

	struct skytris_s		*skytris;	//for surface emittance
	float					skytime;	//for surface emittance
	struct skytriblock_s	*skytrimem;

	struct {unsigned int id; char *keyvals;} *entityinfo;
	size_t		numentityinfo;
	const char	*entities_raw;
	int			entitiescrc;

	struct doll_s		*dollinfo;	//ragdoll info
	int camerabone;	//the 1-based bone index that the camera should be attached to (for gltf rather than anything else)

	shader_t	*simpleskin[4];		//simpleitems cache

	struct {
		texture_t *tex;
		vbo_t *vbo;
	} *shadowbatches;
	int numshadowbatches;
	vbo_t *vbos;
	void *terrain;
	batch_t *batches[SHADER_SORT_COUNT];
	unsigned int numbatches;
	struct
	{
		int first;				//once built...
		int count;				//num lightmaps
		int	mergew;				//merge this many source lightmaps together. woo.
		int	mergeh;				//merge this many source lightmaps together. woo.
		int width;				//x size of lightmaps
		int height;				//y size of lightmaps
		int surfstyles;			//numbers of style per surface.
		int maxstyle;			//highest (valid) style used (cl_max_lightstyles must be 1+ higher).
		enum {
			//vanilla used byte values, with 255 being a value of about 2.
			//float/hdr formats use 1 to mean 1, however.
			//internally, we still use integers for lighting, with .7 bits of extra precision.
			LM_L8,
			LM_RGB8,
			LM_E5BGR9,
		} fmt;
		enum uploadfmt prebaked;
		qboolean deluxemapping;	//lightmaps are interleaved with deluxemap data (lightmap indicies should only be even values)
		qboolean deluxemapping_modelspace; //deluxemaps are in modelspace - we need different glsl.
	} lightmaps;

	unsigned	checksum;	//the legacy checksum (excludes ent lump)
	unsigned	checksum2;	//the watervis checksum (excludes ent lump and vis stuff). this is the one that's sent over the network.

	portal_t *portal;
	unsigned int numportals;

	modelfuncs_t	funcs;
//
// additional model data
//
	void *meshinfo;	//data allocated within the memgroup allocations, will be nulled out when the model is flushed
	searchpathfuncs_t *archive;	//some bsp formats have an embedded zip...
	zonegroup_t memgroup;
	void		*proplights;	//nettest: APPEND-ONLY (prebuilt plugin ABI). baked static-prop per-vertex lighting (RGBPROPLIGHT lump), keyed by prop placement. See gl_rlight.c.
	qbyte		*sunvisdata;	//nettest: APPEND-ONLY (prebuilt plugin ABI). baked per-luxel sun visibility (SUNVIS lump), 1 byte per luxel, laid out parallel to lightdata at style 0. NULL = no lump; the shader then falls back to fully-lit and dynamic sun shadows behave as they always did.

//
// nettest Patch 56: TRUE convex-hull collision planes in MODEL space, built from the
// base verts at load (alias/IQM) by an incremental QuickHull. World_HullTrace clips a
// swept player box against these for smooth, watertight, mesh-shaped prop collision
// (sv_prop_collision 2). numhullplanes==0 unless built; each plane: .xyz = outward unit
// normal, .w = dist (a point is OUTSIDE iff dot(p,.xyz) - .w > 0). Allocated from the
// model memgroup (auto-freed with the model).
// APPEND-ONLY (prebuilt plugin ABI): these fields originally sat mid-struct (before
// clipbox) and shifted every later member by 48 bytes, which silently broke any plugin
// built before them (fteplug_hl2's VBSP loader wrote mod->surfaces/memgroup/etc at the
// old offsets = corrupt Source maps). Moved to the tail 2026-07: everything below the
// struct's classic layout must only ever be APPENDED, and any change here still means
// rebuilding ALL native plugins (append-only keeps offsets, not array strides).
//
	int			numhullplanes;
	vec4_t		*hullplanes;
	int			numhulltris;	//r_showhull debug viz: hull surface triangles (model space, 3 verts each)
	vec3_t		*hulltris;
	//nettest Patch 61: per-submesh CONVEX DECOMPOSITION (sv_prop_collision 3). numhulls==0 ->
	//use the single hull above. Each entry is one convex piece; their union = a concave shape.
	int			numhulls;
	convhull_t	*convhulls;
	//FTESurf Patch 888: the collision tree mover 9 traces instead of this model's, for a .phy
	//hull whose old 16-bit indices wrapped (BIH_Trace swaps).  In memgroup; NULL = this one.
	struct model_s *phyfixed;
	//FTESurf Patch 1440: a Source MDL's bodyparts (fteplug_hl2 fills them; zero for every other format). A surface
	//with geomset g < MAX_GEOMSETS and geomcount[g] set is drawn while (entity body / geombase[g]) % geomcount[g]
	//is its geomid: one number holds the choice for every bodypart. APPEND-ONLY like the fields above.
	unsigned int	geombase[32];	//MAX_GEOMSETS (client/render.h)
	unsigned short	geomcount[32];
	//FTESurf Patch 1713: a second shape of a brush submodel, which the hl2 plugin builds for some entities (func_brush, doors,
	//rotators...): boxes of movement numbers from 15 meet it instead of this model's brushes, lines keep the brushes.  A twin
	//in memgroup with its own tree in its own group, like phyfixed; NULL = none.  APPEND-ONLY like the fields above.
	struct model_s *vphysalt;
	//FTESurf Patch 1717: the world's light sample for a Source MDL (MDLF_SOURCEPITCH): the hl2 plugin's VMT shaders
	//ramp it by hl2_lt_fold's half-lambert, which LightPointValues' split does not fit.  NULL = LightPointValues for
	//every model.  APPEND-ONLY like the fields above.
	void (*LightPointFold)(struct model_s *model, const vec3_t point, vec3_t res_diffuse, vec3_t res_ambient, vec3_t res_dir);
	//FTESurf Patch 1748: brushes the hl2 plugin rebuilt for mover 16 (BIH_BRUSHPAIR); 0 = the map moves as mover 15,
	//and SV_PMSrcVer pins 15.  farfixknown: a plugin that saw pm_sourceversion >= 16 counted them (an older plugin
	//leaves both 0, and its far brushes keep mover 15's collision).  APPEND-ONLY likewise.
	unsigned int	farfixbrushes;
	qboolean		farfixknown;
	//FTESurf Patch 1911: the world batches given a mesh since the last top-level Surf_PopChains.  A loader that notes them
	//(the hl2 plugin's VBSP_EMIT_SURF, through Surf_ChainNote) sets chainnoted, and a view's push/pop then resets those
	//batches alone instead of walking every batch of the world (bhop_canals: 4-5% of the main thread, all cache misses).
	//The engine sizes the arrays in memgroup (Surf_PushChains); chainmark is indexed by a batch's ebobatch (Patch 2146, was
	//sortsequence-1; chainmarks, the old bound, is kept 0) and holds chaingen while it is listed; chainoverflow sends the
	//frame back to whole walks.  APPEND-ONLY like the fields above.
	struct batch_s	**chainbatches;
	unsigned int	*chainmark;
	unsigned int	numchainbatches, maxchainbatches, chainmarks, chaingen;
	qboolean		chainnoted, chainoverflow;
	//FTESurf Patch 1917: set by the engine around its LightPointFold call for a model the vmt shaders will light with the
	//live cascade sun (gl_alias.c R_ModelFoldNoSun): the hl2 plugin then leaves the sun out of the fold, so the fold's
	//directional term is the map's own lights and the shader keeps it.  APPEND-ONLY like the fields above.
	qboolean		lightfoldnosun;
	//FTESurf Patch 1919: Source's lighting state for a model at a point (hl2 plugin, VBSP_LightPointSource): fills out
	//with SRCLIGHT_VEC4S vec4s in vertexlit.glsl's e_srclight layout (client/render.h), linear light, world axes; nosun
	//leaves the sun to the live cascades.  false = no state there.  NULL = none.  APPEND-ONLY like the fields above;
	//the plugin sets it only on an exe answering plugmodeltail1919_name.
	qboolean		(*LightPointSource)(struct model_s *model, const vec3_t point, qboolean nosun, float *out);
	//FTESurf Patch 2150: static props the hl2 plugin gave a scaled hull for mover 19; 0 = the map moves as mover 18, and the
	//server records 18 there (SV_SourceVersion).  scaledknown: a plugin answering plugmodeltail2150_name counted them (an
	//older one leaves both 0, and its props keep colliding at scale 1).  scaledtree: those hulls, as a second tree (its
	//cnodes, bounded by its mins/maxs) that com_bih.c walks after this model's own whenever bih_oldscale is clear; the
	//props' scale-1 leaves stay in this model's tree, unmoved (BIH_MODELSCALED), so older pins replay on the same tree.
	//Its struct is in this model's memgroup, its nodes and twins in its own (Mod_PurgeModel frees both).  APPEND-ONLY.
	unsigned int	scaledprops;
	qboolean		scaledknown;
	struct model_s	*scaledtree;
	//FTESurf Patch 2293: the world lightmap of the first lit face on start..end (hl2 plugin, VBSP_LightPointLightmap),
	//0..255 like getlight; false = none there.  NULL = none.  APPEND-ONLY; set only on an exe answering
	//plugmodeltail2293_name.  CSQC getlight(org, 1) reads it.
	qboolean		(*LightPointLightmap)(struct model_s *model, const vec3_t start, const vec3_t end, vec3_t res);
	//FTESurf Patch 2309: a Source MDL's ragdoll from its .phy (hl2 plugin; com_mesh.h srcragdoll_t); false = none (no .phy,
	//one solid, unreadable).  NULL = none.  APPEND-ONLY; set only on an exe answering plugmodeltail2309_name.
	//skel_ragupdate "dollsource" reads it.
	qboolean		(*SourceRagdoll)(struct model_s *model, struct srcragdoll_s *out);
	//FTESurf Patch 2307: r_blendsort 1's order across materials (r_surf.c Surf_BlendRuns). blendmark[ebobatch] (0..blendmarks-1)
	//is set for a SHADER_SORT_BLEND world batch; the hl2 plugin's VBSP_EMIT_SURF then appends that batch to blendlog in walk
	//order, front to back (Surf_BlendNote). The engine owns both and each view's range; blendlogoverflow abandons the view's
	//log. APPEND-ONLY; the plugin writes them only on an exe answering plugmodeltail2307_name.
	unsigned char	*blendmark;
	struct batch_s	**blendlog;
	unsigned int	blendmarks, numblendlog, maxblendlog;
	qboolean		blendlogoverflow;
} model_t;

#define MDLF_SOURCEBSP      0x2000 // Patch 538: VBSP-only water appearance (fg_new also includes CoD/Doom).

qboolean Heightmap_Trace(model_t *model, int forcehullnum, const framestate_t *framestate, const vec3_t axis[3], const vec3_t start, const vec3_t end, const vec3_t mins, const vec3_t maxs, qboolean capsule, unsigned int contentmask, struct trace_s *trace);
unsigned int Heightmap_PointContents(model_t *model, const vec3_t axis[3], const vec3_t org);

// From engine/common/pmove.h
#define PM_PORTAL_CONTACT 2
#define PM_CONTACT_PLANE	0.125f	//how far in front of the surface the hull meets a contact portal
#define PM_CONTACT_WALL_LEAN	9.0f	//fallback for an axial wall linked to a non-axial surface
#define PM_CONTACT_WALL_TIP	0.125f	//wall-facing hull support left at a straight wall-to-wall opening
#define PM_CONTACT_WALL_AXIAL(f) (fabsf((f)[0]) > 0.99999f || fabsf((f)[1]) > 0.99999f)
#define PM_CONTACT_BAND		0.1875f	//and how far past that plane a hull resting on the surface (1/32 off it) may start
#define PM_CONTACT_APERTURE	0.65f	//the part of the drawn oval the hull's centre may enter by

#define PM_CONTACT_UPWARD	0.2f	//from this normal z a surface holds the body on it: entered from along it, and left by that speed
#define	MAX_PHYSENTS	2048
typedef struct
{
	vec3_t	origin;
	vec3_t	angles;
	model_t	*model;		// only for bsp models
	vec3_t	mins, maxs;	// only for non-bsp models
	unsigned int	info;		// for client or server to identify
	qbyte		nonsolid;		//contributes to contents, but does not block. FIXME: why not just use the contentsmask directly?
	qbyte		notouch;		//don't trigger touch events. FIXME: why are these entities even in the list?
	float		portalhalf[2]; // exact linked-door half-width/height
	float		portalexitwidth; // partner half-width, vertical after a quarter turn
	vec3_t		portaltransform[4]; // cached destination origin and forward/right/up
	qbyte		isportal;		//1: linked aperture; PM_PORTAL_CONTACT: hull contact, no CSG
	qbyte		slideflags;		//FTESurf Patch 280: PMSLIDE_* of a func_slide brush, 0 for everything else.
								//Occupies the padding byte after isportal (three qbytes then a 4-aligned
								//unsigned int), so sizeof(physent_t) and every later offset are unchanged.
	qbyte		portalshelf;	// practice gun only: walkable lower edge and solid sides
	unsigned int forcecontentsmask;
	float		scale;		//nettest Patch 57: prop scale for convex-hull collision (<=0 treated as 1)
//	framestate_t framestate;
#define PE_FRAMESTATE NULLFRAMESTATE	//remove this once we start wanting players to interact with ents in different frames.
} physent_t;

typedef struct
{
	// player state
	vec3_t		origin;
	vec3_t		safeorigin;	//valid when safeorigin_known. needed for extrasr4's ladders otherwise they bug out.
	vec3_t		angles;
	vec3_t		velocity;
	vec3_t		basevelocity;
	vec3_t		gravitydir;
	qboolean		jump_held;
	int			jump_msec;	// msec since last jump
	float		waterjumptime;
	int			pm_type;
	vec3_t		player_mins;
	vec3_t		player_maxs;
	qboolean	capsule;

	// world state
	int			numphysent;
	physent_t	physents[MAX_PHYSENTS];	// 0 should be the world

	// input
	usercmd_t	cmd;

	qboolean onladder;
	qboolean safeorigin_known;

	// results
	int			skipent;
	int			numtouch;
	int			touchindex[MAX_PHYSENTS];
	vec3_t		touchvel[MAX_PHYSENTS];
	qboolean		onground;
	int			groundent;		// index in physents array, only valid
								// when onground is true
	int			waterlevel;
	int			watertype;

	struct world_s		*world;

	//FTESurf: Counter-Strike: Source movement state (pm_source.c).
	//APPEND ONLY -- plugins bake struct strides, so inserting a field
	//mid-struct silently corrupts a stale plugin at map load.
	//All of these are part of the PREDICTED state: anything here that the
	//client cannot reproduce exactly will show up as rubber-banding.
	float		surfacefriction;	//grip of the surface. 1, or 0.25 airborne+rising.
	float		ducktime;			//MILLISECONDS, counts down from 1000
	qboolean	ducking;			//mid-transition
	qboolean	ducked;				//hull is the small one
	float		msec_carry;			//fixed-tick accumulator remainder, seconds
	int			oldbuttons;			//the last tick's keys, for the jump/duck edge tests
	vec3_t		groundnormal;		//plane underfoot, or the last one clipped against
	qboolean	surfing;			//this move clipped a too-steep-to-stand face
	float		stamina;			//milliseconds until the player is rested after a jump.
									//PREDICTED -- also lives in pmsourcestate_t.
	vec3_t		portaloffset; // eye continuity after a rotated crossing
	float		viewheight;			//OUTPUT ONLY: eye above the origin this tick, on
									//the way into or out of a crouch.  Derived from ducktime
									//every tick, so it is NOT part of the carried state.

	//FTESurf board telemetry (Patch 131).  The HUD grades the moment you land
	//on a ramp, and doing that honestly needs the plane we actually clipped
	//against and the velocity we actually had going in -- both of which exist
	//only inside PMSrc_TryPlayerMove's bump loop and are gone by the time any
	//QC runs.  These publish them.  OUTPUT ONLY: nothing here feeds back into
	//the movement, so a stale value can never change where the player goes.
	vec3_t		boardnormal;		//the ramp plane of the most recent board
	vec3_t		boardvelocity;		//velocity at that instant, BEFORE the clip
	float		boardcount;			//increments once per NEW ramp contact.
									//PREDICTED -- also in pmsourcestate_t, so a
									//counter can never be missed between frames.
	float		rampcontact;		//1 while clipping a ramp; the falling edge is
									//"left the ramp", which is what leaving-speed
									//is measured on.
	float		rampoff;			//seconds off a ramp, the arrival gate.
									//PREDICTED -- also in pmsourcestate_t.
	vec3_t		rampnormal;			//FTESurf Patch 137: the plane THIS tick clipped.
									//boardnormal above is latched on ENTRY, which it
									//has to be or the board grade would re-fire every
									//tick of a ride -- but the strafe bar wants the
									//opposite, the plane under you right now, updated
									//as a curved ramp turns.  Zeroed when not riding.
									//OUTPUT ONLY, like the rest of this block.

	/*FTESurf Patch 260: the Source mover's ladder state.  Deliberately NOT the
	  pmove.onladder field far above, and deliberately APPENDED here rather than
	  placed beside it -- this struct's stride is baked into already-built plugins,
	  so a field inserted mid-struct silently corrupts a stale one at map load.

	  onladder cannot carry this.  Four callers hard-zero it immediately before
	  PM_PlayerMove (cl_pred.c, pr_csqc.c, pr_cmds.c, svhl_game.c) and a fifth
	  rebuilds it from a trigger touch (sv_user.c), so a value stored there is
	  destroyed on every replayed command -- which, on the client, is every
	  command.  These two ride in pmsourcestate_t, which is saved and restored
	  around prediction by design.  PREDICTED, not output: the probe DISTANCE and
	  the probe DIRECTION both depend on srcladder, so losing it does not merely
	  drop you off the ladder, it changes where the next trace looks.
	  pmove.onladder is still WRITTEN every tick as an output so QC and CSQC keep
	  seeing PMF_LADDER. */
	qboolean	srcladder;
	vec3_t		srcladdernormal;

	/*FTESurf Patch 325: how many fixed mover ticks THIS command ran.

	  OUTPUT ONLY, and per-command rather than cumulative, for two reasons that
	  both come from `pmove` being a single global (pmove.c) shared by every
	  client's SV_RunCmd, by the demo-playback spectator, by the runplayerphysics
	  builtins and by SV_AntiKnockBack.  A cumulative counter here would be a
	  different player's total on the very next move -- the Patch 240 basevelocity
	  bug exactly.  So this module publishes the count and the CALLER, which is
	  the only side that knows whose move it just ran, does the accumulating.

	  NOT in pmsourcestate_t, and that is the interesting half.  It does not need
	  to be: msec_carry is already carried there, and the carry is what makes the
	  tick count invariant under command splitting -- SV_RunCmd chops a command
	  over 50ms into halves, and because `avail` is conserved across the pieces,
	  sum(ticksrun) over the halves equals the ticksrun of the whole.  So the
	  count needs no predicted state of its own.

	  Zeroed at the top of PM_PlayerMove, so the QuakeWorld path -- which never
	  writes it -- cannot leave a stale value for a reader to believe. */
	unsigned int ticksrun;

	/*FTESurf Patch 325: the tick length those ticks were, in seconds.

	  Published rather than re-derived because a tick count is NOT a duration
	  without its rate, and the rate has two definitions in this codebase: the
	  mover takes movevars.ticrate with a 0.015 fallback, QC takes
	  cvar("pm_ticrate") with a compile-time 0.015 fallback of its own.  While the
	  run clock was seconds a disagreement between them cost rounding.  Once the
	  stored quantity is TICKS it multiplies every recorded time by their ratio --
	  so the rate the mover actually used travels with the count, from the one
	  line that decided it. */
	float		tickused;

	/* FTESurf Patch 346: linked-portal crossings committed by this call, at both
	   sites that set pm_source.c's pms_portalcrossed.  That flag is per tick and
	   static; this survives the call so the caller can publish it.  Zeroed with
	   ticksrun. */
	int			portalcrossings;
	int			gunportalcrossings; // last move only; confirmed traversal, not prediction/probes
	// Optional server-side cosmetic observer, reset around a real move.
	qboolean qp_crash_track;
	float qp_crash_loss;
	vec3_t qp_crash_org, qp_crash_normal, qp_crash_vel;

	/* FTESurf Patch 882: Momentum's trigger_momentum_limitmovement and
	   trigger_momentum_slide, as the player stood after the last command's
	   touches.  INPUTS, pinned (momlimit/momcool/momslide); read only at
	   sourceversion >= 10.  Appended: plugins bake this struct's stride. */
	int			momlimit;			//PMLIM_* bits
	float		momcool;			//bhop cooldown, seconds (PMLIM_BHOP)
	int			momslide;			//PMSLIDE_* bits, ACTIVE set while inside
	int			landticks;			//ticks since the last landing; carried (pmsourcestate_t)
	float		waterjumpremaining;	//P916: Source assist, seconds; not Quake teleport_time
	vec2_t		waterjumpdir;		//fixed wall-normal XY push, carried across commands
	qboolean	agwaterjump;	//AG timer and flag have distinct zero-boundary semantics
	int			movekeys;		//Patch 3045: PMKEYS_* bits, what a jump did to the keys (the new ahop only); carried
	float		movelegs;		//and the milliseconds left with the legs drawn up after it; carried
} playermove_t;

typedef struct {
	//standard quakeworld
	float gravity;
	float stopspeed;
	float maxspeed;
	float spectatormaxspeed;
	float accelerate;
	float airaccelerate;
	float wateraccelerate;
	float friction;
	float waterfriction;
	float flyfriction;
	float entgravity;

	//extended stuff, sent via serverinfo
	float bunnyspeedcap;
	float watersinkspeed;
	float ktjump;
	float edgefriction; //default 2
	int	walljump;
	qboolean slidefix;
	qboolean airstep;
	qboolean pground;
	qboolean stepdown;
	qboolean slidyslopes;
	qboolean autobunny;
	qboolean bunnyfriction;	//force at least one frame of friction when bunnying.
	int stepheight;

	qbyte coordtype;	//FIXME: EZPEXT1_FLOATENTCOORDS should mean 4, but the result does not match ezquake/mvdsv's round-towards-origin which would result in inconsistencies. so player coords are rounded inconsistently.

	unsigned int	flags;

	//FTESurf: Counter-Strike: Source movement parameters (pm_source.c).
	//APPEND ONLY.  All are pushed through serverinfo like the other pm_*
	//extended movevars, so client prediction and the server agree.
	int		physicsmode;		//PHYSMODE_*. 0 keeps QuakeWorld's pmove.c untouched.
	int		agprofile;		//authoritative closed profile rate (100/250), zero is unbound
	float	ticrate;			//fixed physics step, seconds. 0.015 == 66.666.. Hz
	float	maxairspeed;		//30. The surf budget.
	float	jumpvelocity;		//301.9933774 == sqrt(2*800*57): Momentum's jump, 57 high at gravity 800
	float	standablenormal;	//0.7 -- normal.z below this is a surf ramp
	float	bounce;				//sv_bounce, for the airborne wall-clip overbounce
	float	maxvelocity;		//3500, clamped PER AXIS. Follows sv_maxvelocity unless pm_maxvelocity overrides.
	float	standheight;		//62 -- the height of Momentum's player, NOT CS:S's 72
	float	duckheight;			//45 -- the same, crouched. 62-45 = 17, but see viewscale below
	float	duckspeed;			//0.34 speed modifier while ducked
	float	viewheight;			//64 -- eye above the feet standing
	float	duckviewheight;		//47 -- eye above the feet ducked
	float	noclipspeed;		//4 -- noclip flies at this * maxspeed
	float	stamina;			//0/1: do jumps tire the player? The rules are in pm_stamina.h
	float	staminajumpcost;	//percent weaker right after a jump, 0 == a jump does not tire
	float	staminalandcost;	//does nothing (Patch 3034). Recordings, pins and tools know its name and place
	float	staminarecovery;	//percentage points that come back per second
	float	normalizejump;		//Momentum mom_mv_normalize_jump_height. 0 == stock Source's variable jump.
	float	jumpaddrise;		//FTESurf Patch 241. 0 == the jump discards upward speed it was handed. 1 == build-38, adds to it.
	float	jumpzoffset;		//Momentum sv_jump_z_offset, 1.5. Takeoff is PINNED this far above the ground, not raised by it.
	float	walkspeed;			//CS:S's slow walk. Scales maxspeed while the speed button is held.
	float	walkkeyspeed;		//Patch 3045: the same for the walk key, which only the new ahop has. 0: no such key
	float	groundtracedist;	//Momentum sv_considered_on_ground. How far down the floor is looked for. 2 == Source.
	float	bumpcount;			//Momentum sv_ramp_bumpcount, 8. The most traces one tick's move may take; Source ships 4.
	float	snaptoground;		//Momentum sv_snap_to_ground. 0: a walker is never put back down onto a floor that falls away.
	float	groundquadrants;	//Momentum mom_mv_check_ground_quadrants. The four sub-box ground retest.
	float	fixslopes;			//Momentum sv_slope_fix. Adopt a landing collision only when it GAINS 2d speed.
	float	fixedges;			//Momentum sv_edge_fix. Do not ground on a plane you would edgebug off next tick.
	float	fixrampbugs;		//Momentum sv_ramp_fix. Recover from a movement trace that starts solid instead of stopping dead.
	float	rampretrace;		//Momentum sv_ramp_initial_retrace_length, 0.2. How far to nudge out along a recovered plane.
	float	viewscale;			//0.5 for every CS-based mode, as in Momentum.
								//The mid-air duck moves the ORIGIN by viewscale*(standheight-duckheight),
								//not by the whole difference: the box shrinks from the top AND the bottom,
								//8.5 each at 62/45.
								//Patch 241 went by plain Source instead and concluded "the FULL delta, not
								//half", which is why a crouch-jump used to lift the feet by 18.
	float	ladders;			//FTESurf Patch 260. 0 disables the ladder mover entirely.
	float	ladderdampen;		//Momentum sv_ladder_dampen, 0.2 -- how much sideways motion is
								//damped when you approach the rungs at a glancing angle.
	float	ladderangle;		//Momentum sv_ladder_angle, -0.707 (cos 135). The incidence
								//cosine below which ladderdampen starts applying.
	float	slide;				//FTESurf Patch 280. pm_slide: honour func_slide. 0 leaves every slide
								//physent's flag byte unread, which is the pre-280 mover exactly.
	int		sourceversion;		//Patch 538: live serverinfo or replay pmsrcver. <3 retains the old water drift.
	int		profilekind;		//Patch 1589: PMPROFILE_* of *movementprofile, 0 for none
	qboolean noclipsmooth;	// WOS allows the per-command smooth noclip button.
	float	noclipsmoothtau;	//FTESurf Patch 2301: this player's smooth-noclip time constant, seconds; 0 = 0.055
} movevars_t;

#define PHYSMODE_SOURCE		1

extern	movevars_t		movevars;
extern	playermove_t	pmove;
//Patch 1467: the movement code reads pmove and movevars through these (pm_thread.h): the globals above unless
//a tas_rollout_batch worker bound its own
extern	FTE_TLS playermove_t	*pm_ctx;
extern	FTE_TLS movevars_t		*mv_ctx;
extern	FTE_TLS int				pm_threadabort;	//a worker met something only the main thread may do (a model load)
void PM_PrepareThreads(void);				//main thread, before workers move: lazy lookups done

void PM_InitBoxHull (void);

int PM_LadderEntPlane (vec3_t origin, vec3_t normal);	//FTESurf Patch 1655: a GoldSrc ladder brush's own plane
int PM_PointContents (vec3_t point);
qboolean PM_TestPlayerPosition (vec3_t point, qboolean ignoreportals);

struct trace_s PM_PlayerTrace (vec3_t start, vec3_t stop, unsigned int solidmask);

// From engine/qclib/progslib.h
#include <stdlib.h>

		#define LIKEPRINTF(x) __attribute__((format(printf,x,x+1)))

// From engine/common/world.h
typedef struct csurface_s
{
	char		name[16];
	int			flags;
	int			value;
} q2csurface_t;

typedef struct cplane_s
{
	vec3_t	normal;
	float	dist;
	qbyte	type;			// for fast side tests
	qbyte	signbits;		// signx + (signy<<1) + (signz<<1)
	qbyte	pad[2];
} cplane_t;

//these two structures must match (except for extra qw members)
typedef struct trace_s
{
//DON'T ADD ANYTHING BETWEEN THIS LINE
//q2 game dll code will memcpy the lot from trace_t to q2trace_t.
	qboolean			allsolid;	// if true, plane is not valid
	qboolean			startsolid;	// if true, the initial point was in a solid area
	float				fraction;	// time completed, 1.0 = didn't hit anything (nudged closer to the start point to cover precision issues)
	vec3_t				endpos;		// final position
	cplane_t			plane;		// surface normal at impact
	const q2csurface_t	*surface;	// q2-compat surface hit
	unsigned int		contents;	// contents on other side of surface hit
	void				*ent;		// not set by CM_*() functions
//AND THIS LINE
	int					entnum;

	qboolean			inopen, inwater;
	float				truefraction;	//can be negative, also has floating point precision issues, etc.
	int					brush_id;
	int					brush_face;
	int					surface_id;
	int					triangle_id;
	int					bone_id;
} trace_t;

// From engine/server/q2game.h
struct trace_s;

		#define max(a,b) ((a) > (b) ? (a) : (b))
		#define min(a,b) ((a) < (b) ? (a) : (b))

#ifndef FTEPLUGIN

#define COM_WorkerPartialSync(c,a,v)

#define COM_AssertMainThread(msg)
#endif
