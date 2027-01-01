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
// Same bit positions as audio.rs. The ramp level is replaced on every submit;
// only one-shots survive a subsequent submit before SDL drains them.
enum { TAKEOFF, LAND, BOARD, STEP = 8, IMPACT, STRAFE_LEFT, STRAFE_RIGHT, CUES };
#define RIDING (1u << CUES)
// Immutable mono buffers, ordered as in mounts/sounds.rs. Empty = synthesize.
enum { CONCRETE, METAL, METALGRATE, DUCT, CHAINLINK, WOOD, WOODPANEL,
       LADDER = 16, FAMILIES, SILENT = 31 };
enum { FOOT = 0, HIT = 4 * FAMILIES, WHOOSH = HIT + 3, SCRAPE,
       AIR = SCRAPE + 3, CLIPS };
enum { MS = RATE / 1000, CRASH_FRAMES = 380 * MS };

// One snapshot: gain, speed, cue bits, then a five-bit family per contact.
// Input bytes are in Movement::surfaces order, including a separate ride.
typedef unsigned long long Controls;
_Static_assert(ATOMIC_LLONG_LOCK_FREE == 2,
               "audio requires lock-free 64-bit state");
static const struct {
  unsigned byte_shift, state_shift;
} contact[CUES + 1] = {
    [TAKEOFF] = {0, 32}, [LAND] = {8, 37}, [STEP] = {16, 42},
    [IMPACT] = {24, 47}, [BOARD] = {32, 52}, [CUES] = {40, 57}, // RIDING
};
#define LEVELS (0xffffull | (RIDING << 16) | (31ull << contact[CUES].state_shift))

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
  float x, v;
} Mode;
typedef struct {
  int remaining, strike, next;
  bool broken;
  Mode body, plate, rim, bolt, drop;
  float bend, pitch, grit, low, arc, gate, bubble;
} Crash;
typedef struct {
  SDL_AudioStream *stream;
  atomic_ullong state;
  uint32_t noise;
  Clip clips[CLIPS];
  unsigned step[FAMILIES], ramp_slot;
  size_t air_frame, ramp_frame;
  Voice voice[CUES];
  Crash crash;
  float wind, left, right, ramp, grit;
} Sound;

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
      {.38f, .9994f, .27f, HIT, .2f},      // ramp contact
      {.51f, .9995f, .13f, -1, 0},         // teleport
      {.35f, .9988f, .97f, -1, 0},         // split
      {.40f, .9998f, .46f, -1, 0},         // finish
      [STEP] = {.38f, .9984f, .21f, FOOT, .8f},
      [IMPACT] = {.71f, .9986f, .16f, HIT, .52f},
      [STRAFE_LEFT] = {.16f, .9993f, .35f, WHOOSH, .14f},
      [STRAFE_RIGHT] = {.16f, .9993f, .35f, WHOOSH, .14f},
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
  } else if (slot >= 0) {
    clip = s->clips[slot];
  }
  if (clip.frames)
    return (Voice){.level = shape[cue].gain, .playing = clip};
  return (Voice){.level = shape[cue].level, .decay = shape[cue].decay,
                 .filter = shape[cue].filter};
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
  float target = gain ? ((controls >> 8) & 255u) * (.26f / 255.f) : 0;
  uint16_t cues = (uint16_t)(controls >> 16);
  float ride = 0;
  if (cues & RIDING) {
    unsigned surface = family(controls, CUES);
    if (surface == SILENT) {
      s->ramp = 0;
    } else {
      ride = .09f + .5f * target;
      unsigned slot = physics_slot(s, SCRAPE, surface);
      if (slot != s->ramp_slot) {
        s->ramp_slot = slot;
        s->ramp_frame = 0; // the new loop may be shorter
        s->ramp = 0;
      }
    }
  }
  // Keep fading the last loop when contact ends.
  Clip air = s->clips[AIR], scrape = s->clips[s->ramp_slot];
  for (int i = 0; i < CUES; ++i) {
    if (!gain)
      s->voice[i].level = 0;
    else if (cues & (1u << i) & ~(CRASH | BREAK))
      s->voice[i] = trigger(s, i, family(controls, i));
  }
  if (cues & (CRASH | BREAK))
    s->voice[IMPACT].level *= .55f; // leave headroom for the mechanical layer
  if (!gain) {
    s->wind = s->ramp = 0;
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
      float pan = 0;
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
        if (k == STRAFE_LEFT || k == STRAFE_RIGHT)
          pan += k == STRAFE_LEFT ? x * .45f : -x * .45f;
      }
      if (ride || s->ramp > .0001f) {
        s->ramp += (ride - s->ramp) * .001f;
        if (scrape.frames) {
          centre += scrape.samples[s->ramp_frame++] * s->ramp;
          if (s->ramp_frame == scrape.frames)
            s->ramp_frame = 0;
        } else {
          s->grit += (noise(s) - s->grit) * .27f;
          centre += s->grit * s->ramp;
        }
      }
      s->wind += (target - s->wind) * .0005f;
      if (air.frames) {
        // Decorrelate the mono tunnel wind by a fraction of a millisecond.
        s->left = air.samples[s->air_frame];
        s->right = air.samples[(s->air_frame + 23) % air.frames];
        if (++s->air_frame == air.frames)
          s->air_frame = 0;
      } else {
        s->left += (noise(s) - s->left) * .095f;
        s->right += (noise(s) - s->right) * .095f;
      }
      out[j][0] = SDL_clamp((centre + pan + s->left * s->wind) * gain, -.95f, .95f);
      out[j][1] = SDL_clamp((centre - pan + s->right * s->wind) * gain, -.95f, .95f);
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

void sound_submit(Sound *s, uint8_t gain, uint8_t speed, uint16_t cues,
                  uint64_t surfaces) {
  Controls keep = 0, update = 0;
  if (gain) {
    keep = ~LEVELS;
    update = gain | ((unsigned)speed << 8) | ((unsigned)cues << 16);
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
