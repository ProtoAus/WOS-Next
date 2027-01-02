// SPDX-License-Identifier: GPL-2.0-or-later
// SDL owns the mixer thread. No simulation pointers, locks, file reads or
// allocation in our mixer. A pending effect is one bit, never a backlog.
#include <SDL3/SDL.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>

#define RATE 48000
#define CHUNK 512
#define CRASH 64u
#define BREAK 128u
// Same bit positions as audio.rs. Continuous levels change on every submit;
// only one-shots survive a subsequent submit before SDL drains them.
enum { TAKEOFF, LAND, IMPACT, STEP = 8, CUES };
#define RIDING (1u << CUES)
#define OUTSIDE (RIDING << 1)
// Immutable mono buffers, ordered as in mounts/sounds.rs. Empty = synthesize.
enum { CONCRETE, METAL, METALGRATE, DUCT, CHAINLINK, WOOD, WOODPANEL,
       LADDER = 16, FAMILIES, SILENT = 31 };
enum { FOOT = 0, HIT = 4 * FAMILIES, SCRAPE = HIT + 3,
       STRAFE = SCRAPE + 3, AIR, CLIPS };
enum { MS = RATE / 1000, CRASH_FRAMES = 380 * MS };

// One snapshot: gain (8), speed (12), cues (11), five families (5 each),
// and strafe level or ramp side (8).
// Input bytes are in Movement::surfaces order, including a separate ride.
typedef unsigned long long Controls;
_Static_assert(ATOMIC_LLONG_LOCK_FREE == 2,
               "audio requires lock-free 64-bit state");
static const struct {
  unsigned byte_shift, state_shift;
} contact[CUES + 1] = {
    [TAKEOFF] = {0, 31}, [LAND] = {8, 36}, [STEP] = {16, 41},
    [IMPACT] = {24, 46}, [CUES] = {32, 51}, // RIDING
};
#define LEVELS (0xfffffull | ((RIDING | OUTSIDE) << 20) | \
                (31ull << contact[CUES].state_shift) | (255ull << 56))

static unsigned family(Controls controls, int cue) {
  unsigned shift = contact[cue].state_shift;
  return shift ? (controls >> shift) & 31u : CONCRETE;
}

typedef struct {
  const float *samples;
  size_t frames;
} Clip;
typedef struct {
  float level, decay, filter, low;
  Clip playing;
} Voice;
typedef struct {
  double frame;
  float level, pitch, low;
} Loop;
typedef struct {
  float x, v;
} Mode;
typedef struct {
  int remaining, strike, next;
  bool broken;
  Mode body, plate, rim, bolt, drop;
  float bend, pitch, grit, low, arc, gate, bubble;
} Crash;
typedef struct Sound Sound;
#include "arena_sound.h"
struct Sound {
  SDL_AudioStream *stream;
  atomic_ullong state;
  Arena arena;
  uint32_t noise;
  Clip clips[CLIPS];
  unsigned step[FAMILIES], ramp_slot;
  Loop air, ramp, strafe;
  Voice voice[CUES];
  Crash crash;
  float pan;
};

static float noise(Sound *s) {
  uint32_t x = s->noise;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  s->noise = x;
  return (float)(x >> 8) / 8388608.f - 1.f;
}

// Damped spring, step = 2 sin(pi * Hz / RATE). A strike adds velocity;
// subsequent hits rattle the same metal rather than cutting off its ring.
static float ring(Mode *m, float step, float decay) {
  m->v -= step * m->x;
  m->x += step * m->v;
  m->v *= decay;
  m->x *= decay;
  return m->x;
}

static float crash_sample(Sound *s) {
  Crash *c = &s->crash;
  int age = CRASH_FRAMES - c->remaining--;
  // The chassis buckles in quick succession, then loose pieces bounce.
  static const struct {
    int ms;
    float mass, metal;
  } hits[] = {
      {0, 1, 1}, {5, .35f, .57f}, {13, .51f, .82f}, {26, .25f, .58f},
      {40, .12f, .32f}, {83, .11f, .41f}, {111, .05f, .22f},
      {183, .04f, .24f}, {202, .02f, .12f}, {283, 0, .09f},
  };
  if (age == c->next) {
    float mass = hits[c->strike].mass;
    float metal = hits[c->strike].metal * (c->broken ? 1.2f : 1);
    c->pitch = 1 + noise(s) * .09f;
    c->body.v += .22f * mass;
    c->plate.v += .105f * mass;
    c->rim.v += .072f * metal;
    c->bolt.v -= .047f * metal;
    c->grit = .28f * metal;
    ++c->strike;
    if (c->strike < (int)SDL_arraysize(hits))
      c->next = hits[c->strike].ms * MS + (int)(noise(s) * (2 * MS));
  }
  float grain = noise(s);
  c->low += .44f * (grain - c->low);
  float out = c->grit * c->low;
  c->grit *= .994f;
  out += ring(&c->body, .010f + c->bend, .9991f);
  c->bend *= .998f;
  out += ring(&c->plate, .052f * c->pitch, .9987f);
  out += ring(&c->rim, .173f * c->pitch, .99905f);
  out += ring(&c->bolt, .443f * c->pitch, .9985f);

  if (c->broken) {
    // Bright, interrupted high-pass cracks on the same clock as the flashes.
    if (age == 50 * MS || age == 145 * MS || age == 245 * MS)
      c->arc = age == 145 * MS ? .15f : .23f;
    if (c->arc > .0001f) {
      if (age % MS == 0)
        c->gate = c->arc > .14f || noise(s) > -.2f ? 1 : .09f;
      out += (grain - c->low) * c->arc * c->gate;
      c->arc *= .9973f;
    }
    // Small wet pops rising in pitch as the oil spatters.
    if (age > 60 * MS && age < 300 * MS && age % (7 * MS) == 0 &&
        noise(s) > .54f) {
      c->drop.v += .023f;
      c->bubble = .065f + .034f * noise(s);
    }
    if (c->bubble > 0 && c->bubble < .24f) {
      out += ring(&c->drop, c->bubble, .994f);
      c->bubble += .00009f;
    }
  }
  return out;
}

static unsigned physics_slot(const Sound *s, unsigned base, unsigned surface) {
  unsigned slot = base;
  if ((surface >= METAL && surface <= CHAINLINK) || surface == LADDER)
    slot += 1;
  else if (surface == WOOD || surface == WOODPANEL)
    slot += 2;
  return s->clips[slot].frames ? slot : base;
}

static Clip footstep(Sound *s, unsigned surface) {
  for (int i = 0; i < 4; ++i) {
    unsigned slot = 4 * surface + s->step[surface]++ % 4;
    if (s->clips[slot].frames)
      return s->clips[slot];
  }
  return (Clip){0};
}

static Voice trigger(Sound *s, int cue, unsigned surface) {
  static const struct {
    float level, decay, filter;
    int clip;
    float gain;
  } shape[CUES] = {
      {.24f, .9983f, .65f, FOOT, .38f},    // takeoff
      {.45f, .9984f, .21f, FOOT, .95f},    // hard landing: a firm surface step
      {.71f, .9986f, .16f, HIT, .52f},     // wall or ceiling
      {.51f, .9995f, .13f, -1, 0},         // teleport
      {.35f, .9988f, .97f, -1, 0},         // split
      {.40f, .9998f, .46f, -1, 0},         // finish
      [STEP] = {.38f, .9984f, .21f, FOOT, .8f},
  };
  if (surface == SILENT)
    return (Voice){0};
  int slot = shape[cue].clip;
  Clip clip = {0};
  if (slot == FOOT) {
    clip = footstep(s, surface);
    if (!clip.frames && surface != CONCRETE)
      clip = footstep(s, CONCRETE);
  } else if (slot == HIT) {
    clip = s->clips[physics_slot(s, HIT, surface)];
  }
  if (clip.frames)
    return (Voice){.level = shape[cue].gain, .playing = clip};
  return (Voice){.level = shape[cue].level, .decay = shape[cue].decay,
                 .filter = shape[cue].filter};
}

// SurfSfx_Fade: close 90% of the gap in ms. At 48 kHz the first-order
// coefficient ln(10)/frames is within 0.04% of 1 - pow(0.1, 1/frames).
#define EASE(ms) (2.3025851f / ((ms) * MS))
static float loop_sample(Sound *s, Loop *loop, unsigned slot, float target,
                         float pitch, float release, float pitch_release,
                         float filter) {
  if (target < 1.f / 255)
    target = 0;
  if (!target && loop->level < .0001f) {
    loop->level = 0;
    return 0;
  }
  if (!loop->level) {
    loop->frame = 0;
    loop->pitch = pitch;
  } else if (target) {
    loop->pitch += (pitch - loop->pitch) *
                   (pitch > loop->pitch ? EASE(65) : pitch_release);
  }
  loop->level += (target - loop->level) *
                 (target > loop->level ? EASE(65) : release);
  Clip clip = s->clips[slot];
  if (!clip.frames) {
    loop->low += (noise(s) - loop->low) * filter;
    return loop->low * loop->level;
  }
  size_t i = (size_t)loop->frame;
  float t = (float)(loop->frame - i);
  float a = clip.samples[i], b = clip.samples[i + 1 == clip.frames ? 0 : i + 1];
  loop->frame += loop->pitch;
  while (loop->frame >= clip.frames)
    loop->frame -= clip.frames;
  return (a + t * (b - a)) * loop->level;
}

void sound_arena(Sound *s, const Shot *shot) {
  Arena *a = &s->arena;
  unsigned next = atomic_load_explicit(&a->posted, memory_order_relaxed);
  if (next - atomic_load_explicit(&a->heard, memory_order_acquire) >= SHOTS)
    return;
  a->shots[next % SHOTS] = *shot;
  atomic_store_explicit(&a->posted, next + 1, memory_order_release);
}

// Once, before the first shot: no shot, no reader.
void sound_arena_takes(Sound *s, const Take *takes, size_t count) {
  for (size_t i = 0; i < SDL_min(count, (size_t)TAKES); ++i)
    s->arena.takes[i] = takes[i];
}

static void SDLCALL mix(void *context, SDL_AudioStream *stream, int needed,
                        int total) {
  (void)total;
  if (needed <= 0)
    return;
  Sound *s = context;
  Controls controls =
      atomic_fetch_and_explicit(&s->state, LEVELS, memory_order_relaxed);
  float gain = (controls & 255u) / 255.f;
  arena_begin(&s->arena, !gain);
  float speed = (float)((controls >> 8) & 4095);
  unsigned cues = (controls >> 20) & 2047;
  float surf = (float)(controls >> 56);
  float boost = cues & OUTSIDE ? 1.35f : 1;
  float strafe = cues & RIDING ? 0 : surf * (.35f / 255);
  float blend = SDL_clamp((speed - 1500) / 2500, 0.f, 1.f);
  float air = speed > 1500 ? boost * (.025f + .13f * blend) : 0;
  float ride = 0, side = s->pan;
  unsigned surface = family(controls, CUES);
  if ((cues & RIDING) && surface != SILENT) {
    // One smooth concrete slide across material seams. Without that sample,
    // pick a fallback only when quiet so a bank change never cuts a loop.
    side = (surf - 127) * (.35f / 127);
    if (!s->ramp.level) {
      s->pan = side;
      s->ramp_slot = s->clips[SCRAPE].frames
                         ? SCRAPE
                         : physics_slot(s, SCRAPE, surface);
    }
    ride = boost * .7f * (.10f * SDL_min(speed / 600, 1.f) +
                          .22f * SDL_clamp((speed - 600) / 3400, 0.f, 1.f));
    if (s->ramp_slot == SCRAPE && s->clips[SCRAPE].frames)
      ride *= 1.45f;
  }
  float pitch = 1 + .02f * SDL_min(speed / 1000, 1.f) +
                .03f * SDL_clamp((speed - 1000) / 1000, 0.f, 1.f);
  for (int i = 0; i < CUES; ++i) {
    if (!gain)
      s->voice[i].level = 0;
    else if (cues & (1u << i) & ~(CRASH | BREAK))
      s->voice[i] = trigger(s, i, family(controls, i));
  }
  if (cues & (CRASH | BREAK))
    s->voice[IMPACT].level *= .55f; // leave headroom for the mechanical layer
  if (!gain) {
    s->strafe = s->air = s->ramp = (Loop){0};
    s->crash.remaining = 0;
  } else if (cues & (CRASH | BREAK)) {
    s->crash = (Crash){.remaining = CRASH_FRAMES, .broken = (cues & BREAK) != 0,
                       .bend = .014f + noise(s) * .003f};
  }
  float out[CHUNK][2];
  while (needed > 0) {
    int count = SDL_min(CHUNK, 1 + (needed - 1) / (int)sizeof(out[0]));
    for (int j = 0; j < count; ++j) {
      float centre = s->crash.remaining ? crash_sample(s) : 0;
      float arena[2] = {0};
      if (s->arena.voice_count || s->arena.echo.left || s->arena.duck > .001f)
        arena_mix(&s->arena, arena);
      for (int k = 0; k < CUES; ++k) {
        Voice *v = &s->voice[k];
        if (v->level < .0001f)
          continue;
        float x;
        if (v->playing.frames) {
          x = *v->playing.samples++ * v->level;
          if (!--v->playing.frames)
            v->level = 0;
        } else {
          v->low += v->filter * (noise(s) - v->low);
          x = v->low * v->level;
          v->level *= v->decay;
        }
        centre += x;
      }
      float bed = loop_sample(s, &s->strafe, STRAFE, strafe, 1, EASE(120),
                            EASE(120), .16f);
      bed += loop_sample(s, &s->air, AIR, air, 1 + .05f * blend, EASE(220),
                            EASE(220), .095f);
      float slide = loop_sample(s, &s->ramp, s->ramp_slot, ride, pitch,
                                EASE(190), EASE(140), .27f);
      s->pan += (side - s->pan) * EASE(100);
      // A hit opens a gap in the wind for itself rather than adding to it.
      float room = 1 - .6f * s->arena.duck;
      centre += bed * room;
      slide *= room;
      out[j][0] = (centre + arena[0] + slide * (1 - s->pan)) * gain;
      out[j][1] = (centre + arena[1] + slide * (1 + s->pan)) * gain;
      limit(&s->arena.peak, out[j]);
    }
    int bytes = count * (int)sizeof(out[0]);
    if (!SDL_PutAudioStreamData(stream, out, bytes))
      break;
    needed -= bytes;
  }
}

void sound_close(Sound *s) {
  if (!s)
    return;
  // SDL synchronizes with any outstanding callback before returning.
  if (s->stream)
    SDL_DestroyAudioStream(s->stream);
  free(s);
  SDL_QuitSubSystem(SDL_INIT_AUDIO);
}

Sound *sound_open(const Clip *clips, size_t count) {
  if (count && (!clips || count != CLIPS))
    return NULL;
  for (size_t i = 0; i < count; ++i)
    if (clips[i].frames && !clips[i].samples)
      return NULL;
  if (!SDL_InitSubSystem(SDL_INIT_AUDIO))
    return NULL;
  Sound *s = calloc(1, sizeof(*s));
  if (!s) {
    SDL_QuitSubSystem(SDL_INIT_AUDIO);
    return NULL;
  }
  atomic_init(&s->state, 0);
  atomic_init(&s->arena.posted, 0);
  atomic_init(&s->arena.heard, 0);
  for (size_t i = 0; i < count; ++i)
    s->clips[i] = clips[i];
  s->noise = 0x7a3201u;
  s->ramp_slot = SCRAPE;
  SDL_AudioSpec spec = {.format = SDL_AUDIO_F32, .channels = 2, .freq = RATE};
  s->stream = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK,
                                        &spec, mix, s);
  if (!s->stream || !SDL_ResumeAudioStreamDevice(s->stream)) {
    sound_close(s);
    return NULL;
  }
  return s;
}

void sound_submit(Sound *s, uint8_t gain, uint16_t speed, uint16_t cues,
                  uint64_t surfaces, uint8_t surf) {
  Controls keep = 0, update = 0;
  if (gain) {
    keep = ~LEVELS;
    update = gain | ((unsigned)SDL_min(speed, 4000) << 8) |
             ((cues & 2047u) << 20) | ((Controls)surf << 56);
    for (int i = 0; i <= CUES; ++i) {
      unsigned shift = contact[i].state_shift;
      if (!shift || !(cues & (1u << i)))
        continue;
      unsigned code = (surfaces >> contact[i].byte_shift) & 255u;
      if (code >= FAMILIES)
        code = code == 255 ? SILENT : CONCRETE;
      keep &= ~(31ull << shift);
      update |= (Controls)code << shift;
    }
  }
  Controls prior = atomic_load_explicit(&s->state, memory_order_relaxed);
  Controls next;
  do {
    next = (prior & keep) | update;
    if (prior == next)
      return;
  } while (!atomic_compare_exchange_weak_explicit(
      &s->state, &prior, next, memory_order_relaxed, memory_order_relaxed));
}
