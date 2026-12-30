// SPDX-License-Identifier: GPL-2.0-or-later
// SDL owns the mixer thread. No simulation pointers, locks, file reads or
// allocation in our mixer. A pending effect is one bit, never a backlog.
#include <SDL3/SDL.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>

#define RATE 48000
#define CHUNK 512
#define CUES 6
_Static_assert(ATOMIC_INT_LOCK_FREE == 2,
               "audio requires lock-free 32-bit state");

typedef struct {
  float level, decay, filter, low;
} Voice;
typedef struct {
  SDL_AudioStream *stream;
  atomic_uint state; // low byte: gain; next: airspeed; upper bits: pending cues
  uint32_t noise;
  Voice voice[CUES];
  float wind, left, right;
} Sound;

static float noise(Sound *s) {
  uint32_t x = s->noise;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  s->noise = x;
  return (float)(x >> 8) / 8388608.f - 1.f;
}

static void SDLCALL mix(void *context, SDL_AudioStream *stream, int needed,
                        int total) {
  (void)total;
  if (needed <= 0)
    return;
  Sound *s = context;
  // Each transient uses a different envelope and noise bandwidth. Regenerate
  // locally: no game assets, recordings or music are loaded by this path.
  static const Voice shape[CUES] = {
      {.24f, .9983f, .65f, 0}, // takeoff
      {.85f, .9988f, .08f, 0}, // hard landing
      {.38f, .9994f, .27f, 0}, // ramp contact
      {.51f, .9995f, .13f, 0}, // teleport
      {.35f, .9988f, .97f, 0}, // split
      {.40f, .9998f, .46f, 0}, // finish
  };
  unsigned controls =
      atomic_fetch_and_explicit(&s->state, 0xffffu, memory_order_relaxed);
  float gain = (controls & 255u) / 255.f;
  float target = gain ? ((controls >> 8) & 255u) * (.26f / 255.f) : 0;
  for (int i = 0; i < CUES; ++i) {
    if (!gain)
      s->voice[i].level = 0;
    else if (controls & (1u << (16 + i)))
      s->voice[i] = shape[i];
  }
  if (!gain)
    s->wind = 0;
  float out[CHUNK][2];
  while (needed > 0) {
    int count = SDL_min(CHUNK, 1 + (needed - 1) / (int)sizeof(out[0]));
    for (int j = 0; j < count; ++j) {
      float centre = 0;
      for (int k = 0; k < CUES; ++k) {
        Voice *v = &s->voice[k];
        if (v->level < .0001f)
          continue;
        v->low += v->filter * (noise(s) - v->low);
        centre += v->low * v->level;
        v->level *= v->decay;
      }
      s->wind += (target - s->wind) * .0005f;
      s->left += (noise(s) - s->left) * .095f;
      s->right += (noise(s) - s->right) * .095f;
      out[j][0] = SDL_clamp((centre + s->left * s->wind) * gain, -.95f, .95f);
      out[j][1] = SDL_clamp((centre + s->right * s->wind) * gain, -.95f, .95f);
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

Sound *sound_open(void) {
  if (!SDL_InitSubSystem(SDL_INIT_AUDIO))
    return NULL;
  Sound *s = calloc(1, sizeof(*s));
  if (!s) {
    SDL_QuitSubSystem(SDL_INIT_AUDIO);
    return NULL;
  }
  atomic_init(&s->state, 0);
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

void sound_submit(Sound *s, uint8_t gain, uint8_t speed, uint8_t cues) {
  unsigned prior = atomic_load_explicit(&s->state, memory_order_relaxed);
  unsigned next;
  do {
    next = gain ? (prior & 0xffff0000u) | gain | ((unsigned)speed << 8) |
                      ((unsigned)cues << 16)
                : 0;
    if (prior == next)
      return;
  } while (!atomic_compare_exchange_weak_explicit(
      &s->state, &prior, next, memory_order_relaxed, memory_order_relaxed));
}
