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
enum { STEP = 8, IMPACT, STRAFE_LEFT, STRAFE_RIGHT, CUES };
#define RIDING (1u << CUES)
#define PENDING ((RIDING - 1u) << 16)
// Immutable mono buffers, ordered as in mounts/sounds.rs. Empty = synthesize.
enum { FOOT = 0, CONCRETE = 4, WHOOSH, SCRAPE, AIR, CLIPS };
enum { MS = RATE / 1000, CRASH_FRAMES = 380 * MS };
_Static_assert(ATOMIC_INT_LOCK_FREE == 2,
               "audio requires lock-free 32-bit state");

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
  atomic_uint state; // low byte: gain; next: airspeed; upper bits: cues and ramp
  uint32_t noise;
  Clip clips[CLIPS];
  unsigned step;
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

static Voice trigger(Sound *s, int cue) {
  static const struct {
    float level, decay, filter;
    int clip;
    float gain;
  } shape[CUES] = {
      {.24f, .9983f, .65f, FOOT, .38f},    // takeoff
      {.45f, .9984f, .21f, FOOT, .95f},    // hard landing: a firm surface step
      {.38f, .9994f, .27f, CONCRETE, .2f}, // ramp contact
      {.51f, .9995f, .13f, -1, 0},         // teleport
      {.35f, .9988f, .97f, -1, 0},         // split
      {.40f, .9998f, .46f, -1, 0},         // finish
      [STEP] = {.38f, .9984f, .21f, FOOT, .8f},
      [IMPACT] = {.71f, .9986f, .16f, CONCRETE, .52f},
      [STRAFE_LEFT] = {.16f, .9993f, .35f, WHOOSH, .14f},
      [STRAFE_RIGHT] = {.16f, .9993f, .35f, WHOOSH, .14f},
  };
  int slot = shape[cue].clip;
  if (slot == FOOT) {
    for (int i = 0; i < 4; ++i) {
      slot = s->step++ % 4;
      if (s->clips[slot].frames)
        break;
    }
  }
  if (slot >= 0 && s->clips[slot].frames)
    return (Voice){.level = shape[cue].gain, .playing = s->clips[slot]};
  return (Voice){.level = shape[cue].level, .decay = shape[cue].decay,
                 .filter = shape[cue].filter};
}

static void SDLCALL mix(void *context, SDL_AudioStream *stream, int needed,
                        int total) {
  (void)total;
  if (needed <= 0)
    return;
  Sound *s = context;
  unsigned controls =
      atomic_fetch_and_explicit(&s->state, ~PENDING, memory_order_relaxed);
  float gain = (controls & 255u) / 255.f;
  float target = gain ? ((controls >> 8) & 255u) * (.26f / 255.f) : 0;
  unsigned cues = controls >> 16;
  float ride = (cues & RIDING) ? .09f + .5f * target : 0;
  Clip air = s->clips[AIR], scrape = s->clips[SCRAPE];
  for (int i = 0; i < CUES; ++i) {
    if (!gain)
      s->voice[i].level = 0;
    else if (cues & (1u << i) & ~(CRASH | BREAK))
      s->voice[i] = trigger(s, i);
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
  SDL_AudioSpec spec = {.format = SDL_AUDIO_F32, .channels = 2, .freq = RATE};
  s->stream = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK,
                                        &spec, mix, s);
  if (!s->stream || !SDL_ResumeAudioStreamDevice(s->stream)) {
    sound_close(s);
    return NULL;
  }
  return s;
}

void sound_submit(Sound *s, uint8_t gain, uint8_t speed, uint16_t cues) {
  unsigned prior = atomic_load_explicit(&s->state, memory_order_relaxed);
  unsigned next;
  do {
    next = gain ? (prior & PENDING) | gain | ((unsigned)speed << 8) |
                      ((unsigned)cues << 16)
                : 0;
    if (prior == next)
      return;
  } while (!atomic_compare_exchange_weak_explicit(
      &s->state, &prior, next, memory_order_relaxed, memory_order_relaxed));
}
