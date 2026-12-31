// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include <stddef.h>
#include <stdint.h>
// Linux C ABI, all positions at feet, angles degrees, tick in seconds.
typedef struct {
  float pos[3], vel[3], pitch, yaw;
  int32_t grounded, ducked;
  float eye, normal[3], incoming[3]; // view Z offset, ramp contact normal (zero
                                     // if none), velocity before contact
  int32_t boarding, teleports; // presently on ramp, cumulative teleport count
} Player;
typedef struct {
  float dt, forward, side, up; // desired movement units/s, side positive right
  int32_t jump, duck, walk, noclip,
      version; // collision profile (18 or 24), not a legacy movement solver
  float gravity, airaccelerate, accelerate, friction, stopspeed, maxspeed,
      maxvelocity, noclipspeed;
} Cmd;
// Single-threaded. Prepare independently checks the exact pinned BSP bytes;
// the caller can release them immediately. Consume each successful candidate
// exactly once: discard keeps the live map, activate replaces it and its slots.
typedef struct MotionMap MotionMap;
MotionMap *motion_prepare(uint8_t *bytes, size_t n);
// Require a particular existing map pin; never accept a new pin from input.
MotionMap *motion_prepare_pinned(uint8_t *bytes, size_t n, const char *sha256);
void motion_discard(MotionMap *candidate);
void motion_activate(MotionMap *candidate);
int motion_init(const char *file); // absolute path, for standalone checks
void motion_restart(Player *p);    // output at spawn, reset internal map state
// Unmodified origin and pitch/yaw of exactly one named teleport destination.
int motion_destination(const char *name, float pos[3], float angles[2]);
void motion_pose(const Player *p); // reset the same way, but keep p and its posture
// For recorded runs: what the mover carries from tick to tick besides p, in the
// order of motion_start(). 0 while a trigger still has something to pay out.
int motion_carried(float out[14]);
int motion_start(const Player *p, const float carried[14]); // 0 if they make no sense
void motion_step(
    Player *p,
    const Cmd *cmd); // in/out. pos,vel,pitch,yaw may have changed externally
// Same single step. Optional before output receives mover state just before
// trigger processing; if non-null it must be distinct from the live player.
// Returns nonzero only if the mover accepted a jump during this step.
int motion_step_observed(Player *p, const Cmd *cmd, Player *before);
void motion_defaults(Cmd *cmd); // fill including dt
void motion_ramp_normal(float normal[3]); // current clip, not the board event
int motion_contacts(int32_t *out, int32_t capacity);
// Free play provides bounded geometry queries, never BSP bytes or map handles.
// This state is independent of the single FTE world above. A step borrows its
// context and functions synchronously; none are stored in the body.
typedef struct MotionBody MotionBody;
typedef struct {
  float fraction, normal[3], distance;
  int32_t began_inside, stayed_inside, contents;
} MotionHit;
// Callbacks must not unwind. Contents: water 1, slime 2, lava 4, ladder 8, solid 16.
typedef void (*MotionSweep)(const void *ctx, const float from[3], const float to[3],
                            const float mins[3], const float maxs[3], int32_t ladder,
                            MotionHit *hit);
typedef int32_t (*MotionContents)(const void *ctx, const float at[3]);
MotionBody *motion_local_create(void);
void motion_local_copy(MotionBody *to, const MotionBody *from); // same process and build only
void motion_local_pose(MotionBody *body, const Player *p); // reset, then take over the posture
void motion_local_reset(MotionBody *body);
void motion_local_destroy(MotionBody *body);
int motion_local_step(MotionBody *body, Player *p, const Cmd *cmd, const float carry[3],
                      float ramp[3], const void *ctx, MotionSweep sweep, MotionContents contents);

// Opaque, in-process tick boundaries. A restart keeps slots valid, a map
// shutdown (even reloading the same bytes) invalidates them. The caller owns
// each slot until motion_forget. Recapture and restore never allocate.
typedef struct MotionSnapshot MotionSnapshot;
MotionSnapshot *motion_save(const Player *p);
int motion_capture(MotionSnapshot *slot, const Player *p);
int motion_load(Player *p, const MotionSnapshot *slot);
void motion_forget(MotionSnapshot *slot);
void motion_shutdown(void);
