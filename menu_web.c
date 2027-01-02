// SPDX-License-Identifier: GPL-2.0-or-later
// Optional desktop reads. All buffers belong to the calling worker.
#include <curl/curl.h>
#include <jpeglib.h>
#include <json-c/json.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <zlib.h>

int menu_web_init(void) {
  // Called once, before creating any easy handles. With signals disabled,
  // synchronous DNS would not respect the connection timeout.
  return curl_global_init(CURL_GLOBAL_DEFAULT) == CURLE_OK &&
         (curl_version_info(CURLVERSION_NOW)->features &
          CURL_VERSION_ASYNCHDNS);
}

struct Buffer {
  uint8_t *data;
  size_t capacity, used;
};

static size_t receive(char *src, size_t size, size_t n, void *user) {
  struct Buffer *buf = user;
  if (size != 1 || n > buf->capacity - buf->used)
    return 0;
  memcpy(buf->data + buf->used, src, n);
  buf->used += n;
  return n;
}

int menu_web_get(CURL *c, const char *url, uint8_t *data, size_t capacity,
                 size_t *used, int64_t *retry_after) {
  if (!c)
    return 0;
  struct Buffer buf = {data, capacity, 0};
  long status = 0;
  curl_off_t retry = 0;
  if (!curl_easy_setopt(c, CURLOPT_URL, url) &&
      !curl_easy_setopt(c, CURLOPT_PROTOCOLS_STR, "https") &&
      !curl_easy_setopt(c, CURLOPT_FOLLOWLOCATION, 0L) &&
      !curl_easy_setopt(c, CURLOPT_PROXY, "") &&
      !curl_easy_setopt(c, CURLOPT_SSL_VERIFYPEER, 1L) &&
      !curl_easy_setopt(c, CURLOPT_SSL_VERIFYHOST, 2L) &&
      !curl_easy_setopt(c, CURLOPT_NOSIGNAL, 1L) &&
      !curl_easy_setopt(c, CURLOPT_CONNECTTIMEOUT_MS, 3000L) &&
      !curl_easy_setopt(c, CURLOPT_TIMEOUT_MS, 8000L) &&
      !curl_easy_setopt(c, CURLOPT_MAXFILESIZE_LARGE, (curl_off_t)capacity) &&
      !curl_easy_setopt(c, CURLOPT_WRITEFUNCTION, receive) &&
      !curl_easy_setopt(c, CURLOPT_WRITEDATA, &buf)) {
    CURLcode result = curl_easy_perform(c);
    curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &status);
    if (status == 429)
      curl_easy_getinfo(c, CURLINFO_RETRY_AFTER, &retry);
    else if (result != CURLE_OK)
      status = 0;
  }
  curl_easy_reset(c);
  *used = buf.used;
  *retry_after = retry;
  return (int)status;
}

// One form or recording for World of Surf, or with no body a question about it.
// The answer is a few short lines. 0 without an answer.
int menu_post(const char *url, const char *const *headers, size_t count,
              const void *body, size_t size, uint8_t *data, size_t capacity,
              size_t *used) {
  CURL *c = curl_easy_init();
  if (!c)
    return 0;
  struct Buffer buf = {data, capacity, 0};
  struct curl_slist *list = NULL;
  long status = 0;
  int ok = 1;
  for (size_t i = 0; i < count && ok; i++) {
    struct curl_slist *more = curl_slist_append(list, headers[i]);
    ok = more != NULL;
    if (more)
      list = more;
  }
  if (ok && !curl_easy_setopt(c, CURLOPT_URL, url) &&
      !curl_easy_setopt(c, CURLOPT_PROTOCOLS_STR, "https") &&
      !curl_easy_setopt(c, CURLOPT_FOLLOWLOCATION, 0L) &&
      !curl_easy_setopt(c, CURLOPT_PROXY, "") &&
      !curl_easy_setopt(c, CURLOPT_SSL_VERIFYPEER, 1L) &&
      !curl_easy_setopt(c, CURLOPT_SSL_VERIFYHOST, 2L) &&
      !curl_easy_setopt(c, CURLOPT_NOSIGNAL, 1L) &&
      !curl_easy_setopt(c, CURLOPT_CONNECTTIMEOUT_MS, 6000L) &&
      !curl_easy_setopt(c, CURLOPT_LOW_SPEED_LIMIT, 256L) &&
      !curl_easy_setopt(c, CURLOPT_LOW_SPEED_TIME, 20L) &&
      !curl_easy_setopt(c, CURLOPT_TIMEOUT, 180L) &&
      !curl_easy_setopt(c, CURLOPT_USERAGENT, "WOS-Next/1") &&
      !curl_easy_setopt(c, CURLOPT_HTTPHEADER, list) &&
      !curl_easy_setopt(c, CURLOPT_WRITEFUNCTION, receive) &&
      !curl_easy_setopt(c, CURLOPT_WRITEDATA, &buf) &&
      (!body || (!curl_easy_setopt(c, CURLOPT_POST, 1L) &&
                 !curl_easy_setopt(c, CURLOPT_POSTFIELDSIZE_LARGE, (curl_off_t)size) &&
                 !curl_easy_setopt(c, CURLOPT_POSTFIELDS, body))) &&
      curl_easy_perform(c) == CURLE_OK)
    curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &status);
  curl_easy_cleanup(c);
  curl_slist_free_all(list);
  *used = buf.used;
  return (int)status;
}

// A whole .gz in memory. 0 if damaged, or if it needs more room than given.
size_t gunzip(const uint8_t *data, size_t size, uint8_t *dest, size_t room) {
  if (size > UINT32_MAX || room > UINT32_MAX)
    return 0;
  z_stream z = {.next_in = (Bytef *)data,
                .avail_in = (uInt)size,
                .next_out = dest,
                .avail_out = (uInt)room};
  if (inflateInit2(&z, 16 + MAX_WBITS) != Z_OK)
    return 0;
  int ok = inflate(&z, Z_FINISH) == Z_STREAM_END && !z.avail_in;
  size_t n = z.total_out;
  inflateEnd(&z);
  return ok ? n : 0;
}

// Stream one map-service hop. Never let curl follow a Location: Rust checks
// the content-addressed object name before making a second, independent GET.
int menu_map_get(const char *url, size_t limit, void *ctx,
                 curl_write_callback write_chunk, curl_xferinfo_callback progress,
                 char *redirect, size_t capacity) {
  CURL *c = curl_easy_init();
  if (!c)
    return 0;
  long status = 0;
  if (!curl_easy_setopt(c, CURLOPT_URL, url) &&
      !curl_easy_setopt(c, CURLOPT_PROTOCOLS_STR, "https") &&
      !curl_easy_setopt(c, CURLOPT_FOLLOWLOCATION, 0L) &&
      !curl_easy_setopt(c, CURLOPT_PROXY, "") &&
      !curl_easy_setopt(c, CURLOPT_SSL_VERIFYPEER, 1L) &&
      !curl_easy_setopt(c, CURLOPT_SSL_VERIFYHOST, 2L) &&
      !curl_easy_setopt(c, CURLOPT_NOSIGNAL, 1L) &&
      !curl_easy_setopt(c, CURLOPT_CONNECTTIMEOUT_MS, 6000L) &&
      !curl_easy_setopt(c, CURLOPT_LOW_SPEED_LIMIT, 1024L) &&
      !curl_easy_setopt(c, CURLOPT_LOW_SPEED_TIME, 30L) &&
      !curl_easy_setopt(c, CURLOPT_TIMEOUT, 900L) &&
      !curl_easy_setopt(c, CURLOPT_MAXFILESIZE_LARGE, (curl_off_t)limit) &&
      !curl_easy_setopt(c, CURLOPT_USERAGENT, "WOS-Next/1") &&
      !curl_easy_setopt(c, CURLOPT_WRITEFUNCTION, write_chunk) &&
      !curl_easy_setopt(c, CURLOPT_WRITEDATA, ctx) &&
      !curl_easy_setopt(c, CURLOPT_NOPROGRESS, 0L) &&
      !curl_easy_setopt(c, CURLOPT_XFERINFOFUNCTION, progress) &&
      !curl_easy_setopt(c, CURLOPT_XFERINFODATA, ctx) &&
      curl_easy_perform(c) == CURLE_OK) {
    curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &status);
    if (status == 302) {
      char *location = NULL;
      if (curl_easy_getinfo(c, CURLINFO_REDIRECT_URL, &location) == CURLE_OK &&
          location && strlen(location) < capacity)
        memcpy(redirect, location, strlen(location) + 1);
      else
        status = 0;
    }
  }
  curl_easy_cleanup(c);
  return (int)status;
}

// Same layout as Page in src/menu_web.rs. Never expose the parser's pointers.
struct Entry {
  uint32_t rank, ms, replay, parent, ticks;
  char name[257], avatar[13];
};
struct Page {
  uint64_t routes[64]; // one bit per leg, per track
  uint32_t total, leader, count, pb_rank, pb_ms;
  struct Entry rows[50];
};

static json_object *field(json_object *obj, const char *key) {
  json_object *value = NULL;
  if (json_object_is_type(obj, json_type_object))
    json_object_object_get_ex(obj, key, &value);
  return value;
}

// Unlike the ordinary json-c getters, don't coerce booleans, floats or strings.
static int64_t number(json_object *obj, const char *key) {
  json_object *v = field(obj, key);
  return json_object_is_type(v, json_type_int) ? json_object_get_int64(v) : -1;
}

static const char *text(json_object *obj, const char *key) {
  json_object *v = field(obj, key);
  if (!json_object_is_type(v, json_type_string))
    return NULL;
  const char *s = json_object_get_string(v);
  return s && strlen(s) == (size_t)json_object_get_string_len(v) ? s : NULL;
}

static int matches(json_object *obj, const char *key, const char *wanted) {
  const char *s = text(obj, key);
  return s && strcmp(s, wanted) == 0;
}

static int read_page(json_object *obj, const char *map, const char *tier,
                     int track, int leg, int offset, struct Page *page) {
  if (number(obj, "v") != 1 || !matches(obj, "map", map) ||
      !matches(obj, "style", "clean") || !matches(obj, "tier", tier) ||
      number(obj, "track") != track || number(obj, "leg") != leg ||
      number(obj, "offset") != offset || number(obj, "limit") != 50)
    return 0;
  json_object *summary = field(obj, "summary");
  int64_t n = number(obj, "n"), leader = number(summary, "leader_ms");
  if (n < 0 || n > 1000000 || number(summary, "total") != n ||
      number(field(obj, "counts"), tier) != n || leader < 0 ||
      leader > UINT32_MAX || (n == 0) != (leader == 0))
    return 0;
  page->total = n;
  page->leader = leader;
  if (field(summary, "pb_rank") || field(summary, "pb_ms")) {
    int64_t rank = number(summary, "pb_rank"), ms = number(summary, "pb_ms");
    if (rank < 0 || rank > n || ms < 0 || ms > UINT32_MAX ||
        (rank == 0) != (ms == 0) || (rank && ms < leader) ||
        (rank == 1 && ms != leader))
      return 0;
    page->pb_rank = rank;
    page->pb_ms = ms;
  }

  // The web route list covers all styles and sources, including imported-only
  // legs. Repeated keys from different styles name the same route button.
  json_object *boards = field(obj, "boards");
  if (!json_object_is_type(boards, json_type_array) ||
      json_object_array_length(boards) > 4096)
    return 0;
  for (size_t i = 0; i < json_object_array_length(boards); ++i) {
    json_object *b = json_object_array_get_idx(boards, i);
    int64_t t = number(b, "track"), l = number(b, "leg");
    if (t < 0 || t > 63 || l < 0 || l > 63)
      return 0;
    page->routes[t] |= UINT64_C(1) << l;
  }

  json_object *rows = field(obj, "rows");
  if (!json_object_is_type(rows, json_type_array))
    return 0;
  size_t count = json_object_array_length(rows);
  size_t remaining = n > offset ? (size_t)(n - offset) : 0;
  if (count != (remaining < 50 ? remaining : 50))
    return 0;
  page->count = count;
  int64_t previous = leader;
  for (size_t i = 0; i < count; ++i) {
    json_object *row = json_object_array_get_idx(rows, i), *optional;
    int64_t rank = number(row, "r"), ms = number(row, "ms");
    const char *name = text(row, "name");
    struct Entry *out = &page->rows[i];
    if (rank != offset + (int)i + 1 || ms < previous || ms > UINT32_MAX ||
        (rank == 1 && ms != leader) || !name ||
        strlen(name) >= sizeof(out->name))
      return 0;
    previous = ms;
    out->rank = rank;
    out->ms = ms;
    // Optional public replay handles. Older boards have times only. Never
    // derive a handle from a player's name, rank or account identifier.
    int64_t rep = number(row, "rep"), run = number(row, "run"), ticks = number(row, "ticks");
    if (!strcmp(tier, "ranked") && ticks > 0 && ticks <= UINT32_MAX) {
      out->ticks = ticks;
      if (rep > 0 && rep <= UINT32_MAX)
        out->replay = rep;
      else if (leg && rep == 0 && run > 0 && run <= UINT32_MAX)
        out->parent = run;
    }
    memcpy(out->name, name, strlen(name) + 1);
    if (json_object_object_get_ex(row, "tr", &optional) &&
        !matches(row, "tr", tier))
      return 0;
    if (json_object_object_get_ex(row, "av", &optional)) {
      int64_t av = number(row, "av");
      if (av != 0 && av != 1)
        return 0;
      if (av) {
        const char *who = text(row, "who");
        if (!who || strlen(who) != sizeof(out->avatar) - 1)
          return 0;
        memcpy(out->avatar, who, sizeof(out->avatar));
      }
    }
  }
  return 1;
}

static json_object *document(const uint8_t *data, size_t size) {
  json_tokener *tok = json_tokener_new_ex(16);
  if (!tok)
    return 0;
  json_tokener_set_flags(tok, JSON_TOKENER_STRICT | JSON_TOKENER_VALIDATE_UTF8);
  json_object *obj = json_tokener_parse_ex(tok, (const char *)data, (int)size);
  int ok = json_tokener_get_error(tok) == json_tokener_success &&
           json_tokener_get_parse_end(tok) == size;
  json_tokener_free(tok);
  if (!ok) {
    json_object_put(obj);
    return NULL;
  }
  return obj;
}

int menu_web_page(const uint8_t *data, size_t size, const char *map,
                  const char *tier, int track, int leg, int offset,
                  struct Page *page) {
  json_object *obj = document(data, size);
  int ok = obj && read_page(obj, map, tier, track, leg, offset, page);
  json_object_put(obj);
  return ok;
}

// Fixed, caller-owned result; see src/menu_web/story.rs. Use one atomic
// response for chapters, goals, standings and the selected player's medals.
struct Goal { uint32_t points, live; char label[321]; };
struct Level {
  uint64_t from, to;
  uint32_t number, chapter, track, timed, fog, earned, finished, goals;
  char map[129];
  struct Goal goal[4];
};
struct Chapter { uint32_t bar; char title[321]; };
struct Leader { uint32_t points; char who[13], name[321]; };
struct Ladder {
  uint64_t at;
  uint32_t pending, chapters, levels, leaders, trophies, opened, rank;
  char revision[13], player[321];
  struct Chapter chapter[40];
  struct Level level[200];
  struct Leader leader[100];
};
static int copy_text(json_object *obj, const char *key, char *dest, size_t cap) {
  const char *s = text(obj, key);
  if (!s || strlen(s) >= cap)
    return 0;
  memcpy(dest, s, strlen(s) + 1);
  return 1;
}
#define COPY(obj, key, dest) copy_text(obj, key, dest, sizeof(dest))
static int count(json_object *a, size_t max, uint32_t *n) {
  if (!json_object_is_type(a, json_type_array) || json_object_array_length(a) > max)
    return 0;
  *n = json_object_array_length(a);
  return 1;
}
static int flag(json_object *obj, const char *key, uint32_t *out) {
  json_object *v = field(obj, key);
  if (!json_object_is_type(v, json_type_boolean))
    return 0;
  *out = json_object_get_boolean(v);
  return 1;
}
static int bounded_number(json_object *obj, const char *key, uint32_t max, uint32_t *out) {
  int64_t n = number(obj, key);
  if (n < 0 || n > max)
    return 0;
  *out = n;
  return 1;
}
int menu_web_mark(const uint8_t *data, size_t size, char who[13]) {
  json_object *obj = document(data, size);
  int ok = number(obj, "v") == 1 && copy_text(obj, "who", who, 13);
  json_object_put(obj);
  return ok;
}
static int read_story(json_object *obj, const char *list, const char *who, struct Ladder *out) {
  json_object *chapters = field(obj, "chapters"), *levels = field(obj, "levels");
  json_object *leaders = field(obj, "leaders"), *player = NULL;
  int64_t at = number(obj, "at");
  if (number(obj, "v") != 1 || at <= 0 || !matches(obj, "list", list) ||
      !matches(obj, "requested_player", who) || !COPY(obj, "rev", out->revision) ||
      !flag(obj, "pending", &out->pending) || !count(chapters, 40, &out->chapters) ||
      !count(levels, 200, &out->levels) || !count(leaders, 100, &out->leaders) ||
      !json_object_object_get_ex(obj, "player", &player))
    return 0;
  out->at = at;
  if (player && (!*who || !matches(player, "who", who) || !COPY(player, "name", out->player) ||
                 !bounded_number(player, "trophies", 800, &out->trophies) ||
                 !bounded_number(player, "opened", out->chapters, &out->opened) || !out->opened))
    return 0;
  if (player && field(player, "rank") &&
      !bounded_number(player, "rank", 10000000, &out->rank))
    return 0;
  for (uint32_t i = 0; i < out->chapters; ++i) {
    json_object *c = json_object_array_get_idx(chapters, i);
    if (!COPY(c, "title", out->chapter[i].title) ||
        !bounded_number(c, "bar", 1000000, &out->chapter[i].bar))
      return 0;
  }
  for (uint32_t i = 0; i < out->levels; ++i) {
    json_object *lv = json_object_array_get_idx(levels, i);
    json_object *goals = field(lv, "goals"), *window = NULL;
    struct Level *m = &out->level[i];
    if (!COPY(lv, "map", m->map) || !flag(lv, "timed", &m->timed) ||
        !bounded_number(lv, "number", 200, &m->number) ||
        m->number <= (i ? out->level[i - 1].number : 0) ||
        !bounded_number(lv, "chapter", out->chapters, &m->chapter) || !m->chapter ||
        !bounded_number(lv, "track", 512, &m->track) ||
        (player && (!bounded_number(lv, "earned", 4, &m->earned) ||
                    !flag(lv, "finished", &m->finished))) ||
        !json_object_object_get_ex(lv, "window", &window) || !count(goals, 4, &m->goals))
      return 0;
    m->fog = matches(lv, "mode", "maxfog");
    if (window) {
      if (!json_object_is_type(window, json_type_array) || json_object_array_length(window) != 2)
        return 0;
      json_object *a = json_object_array_get_idx(window, 0), *b = json_object_array_get_idx(window, 1);
      if (!json_object_is_type(a, json_type_int) || !json_object_is_type(b, json_type_int) ||
          json_object_get_int64(a) < 0 || json_object_get_int64(b) <= json_object_get_int64(a))
        return 0;
      m->from = json_object_get_int64(a);
      m->to = json_object_get_int64(b);
    }
    for (uint32_t j = 0; j < m->goals; ++j) {
      json_object *g = json_object_array_get_idx(goals, j);
      struct Goal *goal = &m->goal[j];
      if (!bounded_number(g, "points", 4, &goal->points) ||
          goal->points <= (j ? m->goal[j - 1].points : 0) ||
          !COPY(g, "text", goal->label) || !flag(g, "live", &goal->live))
        return 0;
    }
  }
  for (uint32_t i = 0; i < out->leaders; ++i) {
    json_object *l = json_object_array_get_idx(leaders, i);
    struct Leader *r = &out->leader[i];
    if (!COPY(l, "who", r->who) || !COPY(l, "name", r->name) ||
        !bounded_number(l, "trophies", 800, &r->points))
      return 0;
  }
  return 1;
}
#undef COPY
int menu_web_story(const uint8_t *data, size_t size, const char *list, const char *who,
                   struct Ladder *out) {
  json_object *obj = document(data, size);
  int ok = obj && read_story(obj, list, who, out);
  json_object_put(obj);
  return ok;
}

// Keep libjpeg's longjmp entirely inside C. Truncation is normally a warning
// followed by a synthetic end marker; don't publish that partial picture.
struct JpegError {
  struct jpeg_error_mgr base;
  jmp_buf env;
};
static void jpeg_fail(j_common_ptr c) {
  longjmp(((struct JpegError *)c->err)->env, 1);
}
static void jpeg_message(j_common_ptr c, int level) {
  if (level < 0)
    jpeg_fail(c);
}
static void jpeg_progress(j_common_ptr c) {
  if (((j_decompress_ptr)c)->input_scan_number > 32)
    jpeg_fail(c);
}

static int decode(j_decompress_ptr c, struct JpegError *err,
                  const uint8_t *data, size_t size, uint8_t *rgba, uint32_t *w,
                  uint32_t *h) {
  c->err = jpeg_std_error(&err->base);
  err->base.error_exit = jpeg_fail;
  err->base.emit_message = jpeg_message;
  if (setjmp(err->env))
    return 0;
  jpeg_create_decompress(c);
  struct jpeg_progress_mgr progress = {.progress_monitor = jpeg_progress};
  c->progress = &progress;
  c->mem->max_memory_to_use = 24 << 20;
  jpeg_mem_src(c, data, size);
  if (jpeg_read_header(c, TRUE) != JPEG_HEADER_OK || c->data_precision != 8 ||
      !c->image_width || !c->image_height || c->image_width > *w ||
      c->image_height > *h ||
      (c->num_components != 1 && c->num_components != 3))
    return 0;
  c->out_color_space = JCS_RGB;
  if (!jpeg_start_decompress(c) || c->output_components != 3 ||
      c->output_width != c->image_width || c->output_height != c->image_height)
    return 0;
  *w = c->output_width;
  *h = c->output_height;
  while (c->output_scanline < *h) {
    JSAMPROW line = rgba + c->output_scanline * *w * 4;
    if (jpeg_read_scanlines(c, &line, 1) != 1)
      return 0;
    for (unsigned x = *w; x--;) {
      memmove(line + 4 * x, line + 3 * x, 3);
      line[4 * x + 3] = 255;
    }
  }
  return jpeg_finish_decompress(c) && !c->src->bytes_in_buffer;
}

int menu_web_jpeg(const uint8_t *data, size_t size, uint8_t *rgba, uint32_t *w,
                  uint32_t *h) {
  struct jpeg_decompress_struct c = {0};
  struct JpegError err;
  int ok = decode(&c, &err, data, size, rgba, w, h);
  jpeg_destroy_decompress(&c);
  return ok;
}
