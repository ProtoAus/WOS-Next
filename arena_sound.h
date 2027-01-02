// SPDX-License-Identifier: GPL-2.0-or-later
// Internal to audio.c: the sampled arena cues and the place they ring in.
// The game thread alone posts into a small ring; when it is full the newest
// shot is dropped. Everything else here belongs to the SDL callback. Nothing is allocated, locked or read from disk in it.
enum { TAKES = 16, SHOTS = 64, VOICES = 40, LINES = 8, SMEARS = 4 };
// One sound: where it is heard, how much of it reaches the walls, and how
// dull distance has made it (a low-pass in Hz). take | 128 ends that take.
typedef struct {
  uint32_t take;
  float left, right, echo, pitch, cut;
} Shot;
typedef struct {
  const float *samples;
  size_t frames;
  float rate;
} Take;
typedef struct {
  Take take;
  double at;
  float step, side[2], echo, cut, low[2], fade, fall;
  uint32_t id;
} Player;

// A walled courtyard of some 60 by 90 metres: the floor and the near wall
// within 100 ms, then three separate far walls, then the sum of all of them.
enum { WALL = 1 << 16, TAIL = 1 << 13, SMEAR = 1 << 10 };
typedef struct {
  float wall[WALL], line[LINES][TAIL], smear[SMEARS][SMEAR], facade[3][SMEAR];
  float damp[LINES], dull[3], body[2], rumble[2];
  unsigned at, left;
} Echo;
typedef struct {
  Take takes[TAKES];
  Shot shots[SHOTS];
  atomic_uint posted, heard;
  Player voices[VOICES];
  unsigned voice_count;
  float duck, peak;
  Echo echo;
} Arena;

// Delay, allpass form: dense without colouring the sum.
static float smear(float *line, unsigned at, unsigned delay, float x) {
  float old = line[(at - delay) & (SMEAR - 1)];
  float in = x + .58f * old;
  line[at & (SMEAR - 1)] = in;
  return old - .58f * in;
}

static void echo_sample(Echo *e, float in, float out[2]) {
  // {frames, left, right}. Irregular on purpose, and never the same in both
  // ears, so that the place has a width and no pitch of its own.
  static const struct {
    unsigned at;
    float left, right;
  } near[] = {{547, .42f, .15f},  {911, .12f, .38f},  {1361, .31f, .22f},
              {1877, .13f, .30f}, {2351, .24f, .09f}, {2999, .08f, .22f},
              {3733, .16f, .12f}, {4639, .09f, .13f}};
  // The far walls: a crack comes back as a crack, one after the other.
  static const struct {
    unsigned at;
    float cut, left, right;
  } far[] = {{8270, .34f, .78f, .30f},
             {14390, .25f, .24f, .68f},
             {23710, .17f, .40f, .34f}};
  static const unsigned length[LINES] = {2539, 3049, 3467, 3911,
                                         4337, 4889, 5393, 5939};
  // 60 dB in 1.3 s, treble in about a third of that.
  static const float keep[LINES] = {.7550f, .7135f, .6813f, .6486f,
                                    .6187f, .5820f, .5505f, .5182f};
  unsigned at = e->at++;
  e->wall[at & (WALL - 1)] = in + 1e-20f;
  float left = 0, right = 0;
  for (size_t i = 0; i < SDL_arraysize(near); ++i) {
    float x = e->wall[(at - near[i].at) & (WALL - 1)];
    left += near[i].left * x;
    right += near[i].right * x;
  }
  float x = e->wall[(at - 1343) & (WALL - 1)];
  for (size_t i = 0; i < SDL_arraysize(far); ++i) {
    e->dull[i] += far[i].cut *
                  (e->wall[(at - far[i].at) & (WALL - 1)] - e->dull[i]);
    float back = smear(e->facade[i], at, 199 + 62 * (unsigned)i, e->dull[i]);
    left += far[i].left * back;
    right += far[i].right * back;
    x += .5f * back;
  }
  static const unsigned spread[SMEARS] = {229, 173, 613, 449};
  for (int i = 0; i < SMEARS; ++i)
    x = smear(e->smear[i], at, spread[i], x);
  float taken[LINES], sum = 0;
  for (int i = 0; i < LINES; ++i) {
    float old = e->line[i][(at - length[i]) & (TAIL - 1)];
    e->damp[i] += .42f * (old - e->damp[i]);
    taken[i] = (.35f * old + .65f * e->damp[i]) * keep[i];
    sum += taken[i];
  }
  sum *= 2.f / LINES;
  for (int i = 0; i < LINES; ++i)
    e->line[i][at & (TAIL - 1)] = taken[i] - sum + (i & 1 ? -x : x);
  left += .36f * (taken[0] - taken[2] + taken[5] - taken[7]);
  right += .36f * (taken[1] - taken[3] + taken[4] - taken[6]);
  // Walls return little of the deepest bass. What they do return must not
  // stand on top of the thump itself.
  e->rumble[0] += .0105f * (left - e->rumble[0]);
  e->rumble[1] += .0105f * (right - e->rumble[1]);
  out[0] += left - .55f * e->rumble[0];
  out[1] += right - .55f * e->rumble[1];
}

static void arena_begin(Arena *a, bool silent) {
  unsigned next = atomic_load_explicit(&a->heard, memory_order_relaxed);
  unsigned end = atomic_load_explicit(&a->posted, memory_order_acquire);
  for (; next != end; ++next) {
    Shot s = a->shots[next % SHOTS];
    if (s.take & 128u) {
      for (unsigned i = 0; i < a->voice_count; ++i)
        if (a->voices[i].id == (s.take & 127u))
          a->voices[i].fall = 1.f / (30 * MS);
      continue;
    }
    if (silent || s.take >= TAKES || !a->takes[s.take].frames)
      continue;
    unsigned i = a->voice_count;
    if (i == VOICES) { // the one nearest its end makes room
      double least = 1e18;
      for (unsigned k = 0; k < VOICES; ++k) {
        Player *p = &a->voices[k];
        double left = (p->take.frames - p->at) / p->step;
        if (left < least)
          least = left, i = k;
      }
    } else {
      ++a->voice_count;
    }
    Take take = a->takes[s.take];
    a->voices[i] = (Player){.take = take, .step = s.pitch * take.rate / RATE,
                            .side = {s.left, s.right}, .echo = s.echo,
                            .cut = 1 - SDL_expf(-6.2831853f * s.cut / RATE),
                            .fade = 1, .id = s.take};
    a->duck = SDL_max(a->duck, SDL_min(1.f, SDL_max(s.left, s.right)));
  }
  atomic_store_explicit(&a->heard, end, memory_order_release);
  if (silent) {
    a->voice_count = 0;
    if (a->echo.left)
      SDL_memset(&a->echo, 0, sizeof(a->echo));
  }
}

static void arena_mix(Arena *a, float out[2]) {
  float walls = 0;
  for (unsigned i = 0; i < a->voice_count;) {
    Player *p = &a->voices[i];
    size_t n = (size_t)p->at, last = p->take.frames - 1;
    if (n >= last || p->fade <= 0) {
      *p = a->voices[--a->voice_count];
      continue;
    }
    // Four-point Hermite: the cues play from a third to three times their
    // own pitch, where two points would dull one end and rasp at the other.
    const float *x = p->take.samples;
    float t = (float)(p->at - n);
    float b = x[n], c = x[n + 1], before = n ? x[n - 1] : 0,
          after = n + 2 <= last ? x[n + 2] : 0;
    float u = .5f * (c - before), v = before - 2.5f * b + 2 * c - .5f * after,
          w = .5f * (after - before) + 1.5f * (b - c);
    float y = (((w * t + v) * t + u) * t + b) * p->fade;
    p->fade -= p->fall;
    p->at += p->step;
    if (p->cut < .9f) {
      p->low[0] += p->cut * (y - p->low[0]) + 1e-20f;
      p->low[1] += p->cut * (p->low[0] - p->low[1]);
      y = p->low[1];
    }
    out[0] += y * p->side[0];
    out[1] += y * p->side[1];
    walls += y * p->echo;
    ++i;
  }
  Echo *e = &a->echo;
  if (walls != 0)
    e->left = 6 * RATE;
  if (e->left) {
    --e->left;
    echo_sample(e, walls, out);
  }
  a->duck *= .99988f; // about 170 ms
}

// Untouched below the ceiling. A louder sum turns everything down at once and
// lets go within a tenth of a second: no crackle, and no dulled attack.
static void limit(float *held, float out[2]) {
  enum { RELEASE = 80 * RATE / 1000 };
  float top = SDL_max(SDL_fabsf(out[0]), SDL_fabsf(out[1]));
  *held = SDL_max(top, *held * (1 - 1.f / RELEASE));
  if (*held > .93f) {
    out[0] *= .93f / *held;
    out[1] *= .93f / *held;
  }
}
