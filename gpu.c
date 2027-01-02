// SPDX-License-Identifier: GPL-2.0-or-later
// SDL GPU (Vulkan only). No SDL renderer, shader generation or streaming work
// on first sight.
#include <SDL3/SDL.h>
#include <ft2build.h>
#include <png.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include FT_FREETYPE_H
// Window points and swapchain pixels can differ, especially on HiDPI.
static Uint32 W = 1920, H = 1200;
#define RGBA SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM
#define BGRA SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM
#define DEPTH SDL_GPU_TEXTUREFORMAT_D32_FLOAT
#define RANGE SDL_GPU_TEXTUREFORMAT_R16_FLOAT
#define REQUIRE(x)                                                             \
  do {                                                                         \
    if (!(x)) {                                                                \
      fprintf(stderr, "%s:%d: %s (%s)\n", __FILE__, __LINE__, #x,              \
              SDL_GetError());                                                 \
      return 0;                                                                \
    }                                                                          \
  } while (0)
#define COUNT(a) (sizeof(a) / sizeof((a)[0]))
enum { STATIC, INDICES, BLENDED, MIRRORED, PARTICLES, OVERLAY, BUFFERS };
enum {
  OPAQUE,
  ALPHA,
  WIRE,
  UI,
  SKY_MASK,
  ADDITIVE,
  CUTOUT,
  WEATHER,
  GLOW,
  MODULATE,
  FRONT_OPAQUE,
  FRONT_ALPHA,
  FRONT_ADDITIVE,
  FRONT_CUTOUT,
  GLASS,
  FRONT_GLASS,
  LAMP,
  LAMP_ADDITIVE,
  LINE,
  DEPTHS,
  FRONT_DEPTHS,
  PIPELINES
};
enum { SCENE_STRIDE = 44, WORLD_SAMPLERS = 11, UI_SAMPLERS = 5 };
typedef struct {
  const Uint8 *code;
  size_t len;
} Shader;
typedef struct {
  Uint32 first, count, base, normal, frames, mode, point, alpha, second,
      sky_layer;
  float tint[4], cutoff, scroll[2];
  Uint32 normal2, blend, probe, mask, detail, sequence;
  float fps, surface[24];
} Draw;
_Static_assert(sizeof(Draw) == 192, "scene::Draw layout");
// scene::crowd::Herd: copies of one mesh, numbered in the list of picks.
typedef struct {
  Draw draw;
  Sint32 vertex;
  Uint32 from, copies, near;
} Herd;
_Static_assert(sizeof(Herd) == 208, "scene::crowd::Herd layout");
// What a map with real-time lamps keeps on the card, see scene::lights and
// scene::crowd. Sizes are in bytes.
typedef struct {
  const void *places, *indices, *grid, *lists, *lamps;
  Uint32 places_size, indices_size, grid_size, lists_size, lamps_size;
  Uint32 picks_size;
} Level;
// scene::Mirror: the level once more, seen from below the water.
typedef struct {
  float view[20], look[24];
  const Draw *draw;
  const Uint32 *index;
  Uint32 count, indices;
  int redraw, upload;
} Mirror;
_Static_assert(sizeof(Mirror) == 208, "scene::Mirror layout");
// scene::trails::Path: a line that stays on the card.
typedef struct {
  // New ones, and how many are there already. With none, it is another line.
  const float (*points)[4];
  Uint32 first, count;
  // The segments in view: each the point it starts from.
  const Uint32 *picks;
  Uint32 picked, fresh;
  float colour[4], look[4], width, spare;
} Path;
_Static_assert(sizeof(Path) == 72, "scene::trails::Path layout");
enum { PATHS = 3 };
typedef struct {
  float view[20], time;
  int wire, bright, specular, vsync;
  float atmosphere[24];
  const Draw *draw;
  Uint32 count, atlas, font;
  int blur, queue, ldr_page;
  Uint32 opaque_count, opaque_dirty;
  Mirror mirror;
  // scene::rooms::Room for each texture, cubemaps without one are all zero.
  const float (*rooms)[12];
  Uint32 room_count;
  const Path *paths;
  const Herd *herds;
  const Uint32 *picks; // NULL if unchanged
  // Lamps, copies and corners that changed: from which byte on, and how many.
  const void *lamps, *places, *moved;
  Uint32 herd_count, picks_size, lamps_at, lamps_size, places_at, places_size,
      moved_at, moved_size;
  // scene::mirror::Behind: what this view's water, glass and glows need.
  struct {
    float part[4];
    int picture, glow;
  } behind;
  const void *riders, *palettes;
  Uint32 rider_count, detailed, equipped, marks;
  int fitting;
  Uint32 light_tiles[64]; // 256 bytes, scene::lights::Tiles
} Frame;
typedef struct {
  SDL_GPUBuffer *buf;
  SDL_GPUTransferBuffer *upload;
  Uint32 size;
} Stream;
static SDL_Window *win;
static SDL_GPUDevice *dev;
static SDL_GPUTexture *ms, *depth, *opaque, *resolved, *images[8192];
static SDL_GPUTexture *range_ms, *range_map, *range_depth;
// Half-size picture of the mirrored view and its depth. Made on first use.
static struct {
  SDL_GPUTexture *colour, *range, *depth, *ms, *range_ms;
  Uint32 w, h;
  bool failed;
} mirror;
static SDL_GPUSampler *samplers[4];
// The usual pipelines, and those that write the range as well. Maps with
// real-time lamps have their own, and more for copies of one model.
enum { CAPTURE = 1, LIT = 2, CROWD = 4, SETS = CROWD + LIT + CAPTURE + 1 };
static SDL_GPUGraphicsPipeline *sets[SETS][PIPELINES];
static SDL_GPUGraphicsPipeline **const pipelines = sets[0];
// For draw_range. Those for one-sided faces follow each of the last two.
enum { FAR_SKY, FAR_SOLID, FAR_HOLES = FAR_SOLID + 2, FARS = FAR_HOLES + 2 };
static SDL_GPUGraphicsPipeline *fars[FARS];
static SDL_GPUCommandBuffer *loading;
static SDL_GPUCopyPass *copies;
static Stream streams[BUFFERS];
typedef struct {
  SDL_GPUBuffer *buf;
  Uint32 size;
} Kept;
static struct {
  Kept points, picks;
} paths[PATHS];
static SDL_GPUTransferBuffer *courier;
enum { COURIER = 256u << 10 };
static Stream staged[MIRRORED + 1];
enum { PLACES, SHAPES, GRID, LISTS, LAMPS, FIXED };
typedef struct {
  SDL_GPUBuffer *fixed[FIXED];
  Stream picks;
} Live;
static Live live, live_staged;
static Shader shaders[23];
static SDL_GPUSampleCount samples;
static bool cutout_aa;
static SDL_GPUTextureFormat colour_format, swap_format;
static int current_vsync = -1;
static SDL_GPUPresentMode current_mode;
// The overlay stream survives map changes. Cache only the last submitted
// instance data, not font or framebuffer contents. Allow 8192 quads for
// the full-screen picker; larger consoles still stream as usual.
static Uint8 overlay_shadow[8192 * 64];
static Uint32 overlay_bytes;
static SDL_GPUTexture *texture(SDL_GPUTextureFormat format, Uint32 w, Uint32 h,
                               Uint32 levels, SDL_GPUTextureUsageFlags usage,
                               SDL_GPUSampleCount n) {
  return SDL_CreateGPUTexture(
      dev, &(SDL_GPUTextureCreateInfo){.type = SDL_GPU_TEXTURETYPE_2D,
                                       .format = format,
                                       .usage = usage,
                                       .width = w,
                                       .height = h,
                                       .layer_count_or_depth = 1,
                                       .num_levels = levels,
                                       .sample_count = n});
}
static SDL_GPUTransferBuffer *transfer(Uint32 bytes, bool readback) {
  return SDL_CreateGPUTransferBuffer(
      dev, &(SDL_GPUTransferBufferCreateInfo){
               .usage = readback ? SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD
                                 : SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD,
               .size = bytes});
}
// Picker slots belong to the device, not to the scene in images[]. The two
// arrays and the single photo share the regular instanced overlay draw.
enum { TILES, AVATARS, PHOTO, MENU_PAGES, MENU_LAYERS = 128 };
typedef struct {
  SDL_GPUTexture *image;
  int w, h;
} MenuPage;
static struct {
  MenuPage pages[MENU_PAGES];
  SDL_GPUTexture *empty;
  SDL_GPUTransferBuffer *queued[PHOTO * MENU_LAYERS + 1];
  bool dirty;
} menu;
static SDL_GPUTexture *menu_array(SDL_GPUTextureFormat format, Uint32 w,
                                  Uint32 h, Uint32 layers) {
  return SDL_CreateGPUTexture(
      dev, &(SDL_GPUTextureCreateInfo){.type = SDL_GPU_TEXTURETYPE_2D_ARRAY,
                                       .format = format,
                                       .usage = SDL_GPU_TEXTUREUSAGE_SAMPLER,
                                       .width = w,
                                       .height = h,
                                       .layer_count_or_depth = layers,
                                       .num_levels = 1,
                                       .sample_count = SDL_GPU_SAMPLECOUNT_1});
}
// Local Steam portrait, decoded on the login worker. No SDL/GPU access here.
int decode_avatar_png(const unsigned char *data, size_t len, unsigned char *out) {
  png_image image = {.version = PNG_IMAGE_VERSION};
  if (!png_image_begin_read_from_memory(&image, data, len))
    return 0;
  image.format = PNG_FORMAT_RGBA;
  if (!image.width || image.width != image.height || image.width > 512) {
    png_image_free(&image);
    return 0;
  }
  int size = (int)image.width;
  return png_image_finish_read(&image, NULL, out, 0, NULL) ? size : 0;
}

// Main thread, before gpu_render. Copy now; the caller only emits image quads
// for accepted slots. A rejected replacement leaves the old slot intact.
int gpu_menu_image(int slot, int width, int height, const unsigned char *data,
                   unsigned int size) {
  if (!dev || !data || slot < 0 || (unsigned)slot >= COUNT(menu.queued) ||
      width <= 0 || width > 1920 || height <= 0 || height > 1080)
    return 0;
  int kind = slot / MENU_LAYERS;
  if ((kind == TILES && (width != 160 || height != 96)) ||
      (kind == AVATARS && (width != 64 || height != 64)) ||
      size != (kind == TILES ? 7680u : 4u * width * height))
    return 0;
  MenuPage *page = &menu.pages[kind];
  bool resize = width != page->w || height != page->h;
  SDL_GPUTextureFormat format =
      kind == TILES ? SDL_GPU_TEXTUREFORMAT_BC1_RGBA_UNORM : RGBA;
  if (resize &&
      !SDL_GPUTextureSupportsFormat(
          dev, format,
          kind == PHOTO ? SDL_GPU_TEXTURETYPE_2D : SDL_GPU_TEXTURETYPE_2D_ARRAY,
          SDL_GPU_TEXTUREUSAGE_SAMPLER))
    return 0;
  SDL_GPUTransferBuffer *buf = transfer(size, false);
  if (!buf)
    return 0;
  void *ptr = SDL_MapGPUTransferBuffer(dev, buf, false);
  if (!ptr) {
    SDL_ReleaseGPUTransferBuffer(dev, buf);
    return 0;
  }
  memcpy(ptr, data, size);
  SDL_UnmapGPUTransferBuffer(dev, buf);
  if (resize) {
    SDL_GPUTexture *image =
        kind == PHOTO
            ? texture(format, width, height, 1, SDL_GPU_TEXTUREUSAGE_SAMPLER,
                      SDL_GPU_SAMPLECOUNT_1)
            : menu_array(format, width, height, MENU_LAYERS);
    if (!image) {
      SDL_ReleaseGPUTransferBuffer(dev, buf);
      return 0;
    }
    if (page->image)
      SDL_ReleaseGPUTexture(dev, page->image);
    *page = (MenuPage){image, width, height};
  }
  if (menu.queued[slot])
    SDL_ReleaseGPUTransferBuffer(dev, menu.queued[slot]);
  menu.queued[slot] = buf;
  menu.dirty = true;
  return 1;
}
static void upload_menu(SDL_GPUCopyPass *pass) {
  for (unsigned i = 0; i < COUNT(menu.queued); i++) {
    SDL_GPUTransferBuffer *buf = menu.queued[i];
    if (!buf)
      continue;
    MenuPage *page = &menu.pages[i / MENU_LAYERS];
    // Keep the other layers. Cycling would discard the entire array.
    SDL_UploadToGPUTexture(
        pass, &(SDL_GPUTextureTransferInfo){.transfer_buffer = buf},
        &(SDL_GPUTextureRegion){.texture = page->image,
                                .layer = i % MENU_LAYERS,
                                .w = page->w,
                                .h = page->h,
                                .d = 1},
        false);
    SDL_ReleaseGPUTransferBuffer(dev, buf);
    menu.queued[i] = NULL;
  }
  menu.dirty = false;
}
static void release_menu(void) {
  for (unsigned i = 0; i < COUNT(menu.queued); i++)
    if (menu.queued[i])
      SDL_ReleaseGPUTransferBuffer(dev, menu.queued[i]);
  for (unsigned i = 0; i < MENU_PAGES; i++)
    if (menu.pages[i].image)
      SDL_ReleaseGPUTexture(dev, menu.pages[i].image);
  if (menu.empty)
    SDL_ReleaseGPUTexture(dev, menu.empty);
  memset(&menu, 0, sizeof(menu));
}
static void release_stream(Stream *s) {
  if (s->upload)
    SDL_ReleaseGPUTransferBuffer(dev, s->upload);
  if (s->buf)
    SDL_ReleaseGPUBuffer(dev, s->buf);
  *s = (Stream){0};
}
static void release_live(Live *l) {
  for (int i = 0; i < FIXED; i++)
    if (l->fixed[i])
      SDL_ReleaseGPUBuffer(dev, l->fixed[i]);
  release_stream(&l->picks);
  *l = (Live){0};
}
static int stream_for(Stream *s, SDL_GPUBufferUsageFlags usage, Uint32 size) {
  s->size = size;
  s->buf = SDL_CreateGPUBuffer(
      dev, &(SDL_GPUBufferCreateInfo){.usage = usage, .size = size});
  s->upload = transfer(size, false);
  REQUIRE(s->buf && s->upload);
  return 1;
}
static int stream(Stream *s, int id, Uint32 size) {
  return stream_for(s,
                    id == INDICES || id == BLENDED || id == MIRRORED
                        ? SDL_GPU_BUFFERUSAGE_INDEX
                        : SDL_GPU_BUFFERUSAGE_VERTEX,
                    size);
}
static int send(SDL_GPUCopyPass *pass, Stream *s, const void *data,
                Uint32 bytes) {
  REQUIRE(bytes <= s->size);
  if (!bytes)
    return 1;
  void *ptr = SDL_MapGPUTransferBuffer(dev, s->upload, true);
  REQUIRE(ptr);
  memcpy(ptr, data, bytes);
  SDL_UnmapGPUTransferBuffer(dev, s->upload);
  SDL_UploadToGPUBuffer(
      pass, &(SDL_GPUTransferBufferLocation){.transfer_buffer = s->upload},
      &(SDL_GPUBufferRegion){.buffer = s->buf, .size = bytes}, true);
  return 1;
}
static int upload(SDL_GPUCopyPass *pass, int id, const void *data,
                  Uint32 bytes) {
  return send(pass, id == STATIC ? &staged[STATIC] : &streams[id], data, bytes);
}
// Write a part of a buffer. Pictures still being drawn come first in the queue
// of the card, so they do not see it.
static int patch(SDL_GPUCopyPass *pass, SDL_GPUBuffer *buf, const void *data,
                 Uint32 at, Uint32 bytes) {
  if (!courier)
    REQUIRE(courier = transfer(COURIER, false));
  for (Uint32 done = 0, n; done < bytes; done += n) {
    n = SDL_min(bytes - done, COURIER);
    void *ptr = SDL_MapGPUTransferBuffer(dev, courier, true);
    REQUIRE(ptr);
    memcpy(ptr, (const Uint8 *)data + done, n);
    SDL_UnmapGPUTransferBuffer(dev, courier);
    SDL_UploadToGPUBuffer(
        pass, &(SDL_GPUTransferBufferLocation){.transfer_buffer = courier},
        &(SDL_GPUBufferRegion){buf, at + done, n}, false);
  }
  return 1;
}
// Write from `at` on, and keep what is before it. At 0 all of it is new, and a
// picture still being drawn goes on using the old contents.
static int keep(SDL_GPUCopyPass *pass, Kept *k, SDL_GPUBufferUsageFlags usage,
                const void *data, Uint32 at, Uint32 bytes) {
  if (at + bytes > k->size) {
    Uint32 size = SDL_max(at + bytes, SDL_max(2 * k->size, COURIER));
    SDL_GPUBuffer *next = SDL_CreateGPUBuffer(
        dev, &(SDL_GPUBufferCreateInfo){.usage = usage, .size = size});
    REQUIRE(next);
    if (at)
      SDL_CopyGPUBufferToBuffer(pass, &(SDL_GPUBufferLocation){k->buf, 0},
                                &(SDL_GPUBufferLocation){next, 0}, at, false);
    if (k->buf)
      SDL_ReleaseGPUBuffer(dev, k->buf);
    *k = (Kept){next, size};
  }
  if (!courier)
    REQUIRE(courier = transfer(COURIER, false));
  for (Uint32 done = 0, n; done < bytes; done += n) {
    n = SDL_min(bytes - done, COURIER);
    void *ptr = SDL_MapGPUTransferBuffer(dev, courier, true);
    REQUIRE(ptr);
    memcpy(ptr, (const Uint8 *)data + done, n);
    SDL_UnmapGPUTransferBuffer(dev, courier);
    SDL_UploadToGPUBuffer(
        pass, &(SDL_GPUTransferBufferLocation){.transfer_buffer = courier},
        &(SDL_GPUBufferRegion){k->buf, at + done, n}, !(at + done));
  }
  return 1;
}
static int keep_paths(SDL_GPUCopyPass *pass, const Path *list, Uint32 *bytes) {
  for (int i = 0; i < PATHS; i++) {
    const Path *p = list + i;
    const Uint32 points = p->count * sizeof(*p->points);
    const Uint32 picks = p->fresh ? p->picked * sizeof(*p->picks) : 0;
    if (points)
      REQUIRE(keep(pass, &paths[i].points,
                   SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ, p->points,
                   p->first * sizeof(*p->points), points));
    if (picks)
      REQUIRE(keep(pass, &paths[i].picks, SDL_GPU_BUFFERUSAGE_VERTEX, p->picks,
                   0, picks));
    *bytes += points + picks;
  }
  return 1;
}
static void draw_paths(SDL_GPUCommandBuffer *cmd, SDL_GPURenderPass *pass,
                       const Path *list) {
  bool bound = false;
  for (int i = 0; i < PATHS; i++) {
    const Path *p = list + i;
    if (!p->picked)
      continue;
    if (!bound)
      SDL_BindGPUGraphicsPipeline(pass, pipelines[LINE]);
    bound = true;
    float look[12] = {[8] = W, H, p->width};
    memcpy(look, p->colour, sizeof(p->colour));
    memcpy(look + 4, p->look, sizeof(p->look));
    SDL_PushGPUVertexUniformData(cmd, 1, look, sizeof(look));
    SDL_BindGPUVertexStorageBuffers(pass, 0, &paths[i].points.buf, 1);
    SDL_BindGPUVertexBuffers(
        pass, 0, &(SDL_GPUBufferBinding){paths[i].picks.buf, 0}, 1);
    SDL_DrawGPUPrimitives(pass, 4, p->picked, 0, 0);
  }
}
static void remember_overlay(const void *ui, Uint32 size) {
  if (size <= sizeof(overlay_shadow)) {
    memcpy(overlay_shadow, ui, size);
    overlay_bytes = size;
  }
}
static int pipeline(int id, SDL_GPUShader *vert, SDL_GPUShader *frag, int set) {
  const bool write_range = set & CAPTURE, copies = set & CROWD;
  bool ui = id == UI, line = id == LINE;
  bool cull = (id >= FRONT_OPAQUE && id <= FRONT_CUTOUT) || id == FRONT_GLASS ||
              id == FRONT_DEPTHS;
  bool lamp = id == LAMP || id == LAMP_ADDITIVE;
  bool glass = id == GLASS || id == FRONT_GLASS;
  bool depths = id == DEPTHS || id == FRONT_DEPTHS;
  int slot = id;
  id = id == FRONT_ALPHA || id == LAMP || glass || line ? ALPHA
       : id == FRONT_ADDITIVE || id == LAMP_ADDITIVE ? ADDITIVE
       : id == FRONT_CUTOUT                          ? CUTOUT
       : id == FRONT_OPAQUE                          ? OPAQUE
                                                   : id;
  bool blend = id == ALPHA || id == ADDITIVE || id == WEATHER || id == GLOW ||
               id == MODULATE || ui;
  SDL_GPUVertexBufferDescription bd[] = {
      {.slot = 0,
       .pitch = line ? 4
                : ui ? 64
                     : SCENE_STRIDE,
       .input_rate = ui || line ? SDL_GPU_VERTEXINPUTRATE_INSTANCE
                                : SDL_GPU_VERTEXINPUTRATE_VERTEX},
      {.slot = 1, .pitch = 4, .input_rate = SDL_GPU_VERTEXINPUTRATE_INSTANCE}};
#define ATTR(n, t, o)                                                          \
  {.location = n, .format = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT##t, .offset = o}
  SDL_GPUVertexAttribute scene_attribs[] = {
      ATTR(0, 3, 0),
      ATTR(1, 2, 12),
      ATTR(2, 2, 20),
      ATTR(3, 3, 28),
      {.location = 4,
       .format = SDL_GPU_VERTEXELEMENTFORMAT_BYTE4_NORM,
       .offset = 40},
      {.location = 5,
       .buffer_slot = 1,
       .format = SDL_GPU_VERTEXELEMENTFORMAT_UINT}};
  SDL_GPUVertexAttribute ui_attribs[] = {ATTR(0, 4, 0), ATTR(1, 4, 16),
                                         ATTR(2, 4, 32), ATTR(3, 4, 48)};
  SDL_GPUVertexAttribute line_attribs[] = {
      {.location = 0, .format = SDL_GPU_VERTEXELEMENTFORMAT_UINT}};
  SDL_GPUColorTargetDescription target = {
      .format = colour_format,
      .blend_state = {.enable_blend = blend,
                      .enable_color_write_mask = id == SKY_MASK || depths,
                      .color_write_mask = 0,
                      .src_color_blendfactor = SDL_GPU_BLENDFACTOR_SRC_ALPHA,
                      .dst_color_blendfactor =
                          id == ADDITIVE || id == GLOW
                              ? SDL_GPU_BLENDFACTOR_ONE
                              : SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA,
                      .color_blend_op = SDL_GPU_BLENDOP_ADD,
                      .src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE,
                      .dst_alpha_blendfactor =
                          SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA,
                      .alpha_blend_op = SDL_GPU_BLENDOP_ADD}};
  if (id == MODULATE) {
    // Source DecalModulate: mid-grey is neutral, result = 2 * src * dst.
    target.blend_state.src_color_blendfactor = SDL_GPU_BLENDFACTOR_DST_COLOR;
    target.blend_state.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_SRC_COLOR;
  }
  // Coverage is a sample mask, not transparency in the resolved picture.
  // Leave the target alpha opaque (including screenshots).
  const bool coverage = cutout_aa && id == CUTOUT;
  if (coverage) {
    target.blend_state.enable_color_write_mask = true;
    target.blend_state.color_write_mask = SDL_GPU_COLORCOMPONENT_R |
                                          SDL_GPU_COLORCOMPONENT_G |
                                          SDL_GPU_COLORCOMPONENT_B;
  }
  SDL_GPUColorTargetDescription targets[] = {
      target, {.format = RANGE, .blend_state.enable_color_write_mask = depths}};
  SDL_GPUGraphicsPipelineCreateInfo ci = {
      .vertex_shader = vert,
      .fragment_shader = frag,
      .vertex_input_state = {.vertex_buffer_descriptions = bd,
                             .num_vertex_buffers = 1 + copies,
                             .vertex_attributes = line ? line_attribs
                                                  : ui ? ui_attribs
                                                       : scene_attribs,
                             .num_vertex_attributes =
                                 line ? COUNT(line_attribs)
                                 : ui ? COUNT(ui_attribs)
                                      : COUNT(scene_attribs) - !copies},
      .primitive_type = ui || line ? SDL_GPU_PRIMITIVETYPE_TRIANGLESTRIP
                                   : SDL_GPU_PRIMITIVETYPE_TRIANGLELIST,
      .rasterizer_state = {.fill_mode = id == WIRE ? SDL_GPU_FILLMODE_LINE
                                                   : SDL_GPU_FILLMODE_FILL,
                           .cull_mode = cull ? SDL_GPU_CULLMODE_BACK
                                             : SDL_GPU_CULLMODE_NONE,
                           .front_face = SDL_GPU_FRONTFACE_CLOCKWISE,
                           .enable_depth_clip = true},
      .multisample_state = {.sample_count = samples},
      .depth_stencil_state = {.compare_op = SDL_GPU_COMPAREOP_LESS_OR_EQUAL,
                              .enable_depth_test = !ui && !lamp,
                              .enable_depth_write = !blend || glass},
      .target_info = {.color_target_descriptions = targets,
                      .num_color_targets = write_range ? 2 : 1,
                      .depth_stencil_format = DEPTH,
                      .has_depth_stencil_target = true}};
#if SDL_VERSION_ATLEAST(3, 4, 0)
  // FRONT_CUTOUT was folded into CUTOUT above. Use the same sample mask for
  // colour and depth, including mirrored, lit and instanced foliage.
  ci.multisample_state.enable_alpha_to_coverage = coverage;
#endif
  sets[set][slot] = SDL_CreateGPUGraphicsPipeline(dev, &ci);
  REQUIRE(sets[set][slot]);
  return 1;
}
static SDL_GPUShader *shader(int i, bool vertex, int samplers, int uniforms,
                             int buffers) {
  return SDL_CreateGPUShader(
      dev,
      &(SDL_GPUShaderCreateInfo){.code_size = shaders[i].len,
                                 .code = shaders[i].code,
                                 .entrypoint = "main",
                                 .format = SDL_GPU_SHADERFORMAT_SPIRV,
                                 .stage = vertex ? SDL_GPU_SHADERSTAGE_VERTEX
                                                 : SDL_GPU_SHADERSTAGE_FRAGMENT,
                                 .num_samplers = samplers,
                                 .num_uniform_buffers = uniforms,
                                 .num_storage_buffers = buffers});
}
#include "rider_gpu.h"
static int far_pipelines(SDL_GPUShader *world) {
  static const Uint32 at[] = {0, 12, 20, 28, 40};
  SDL_GPUVertexAttribute attributes[COUNT(at)];
  for (Uint32 i = 0; i < COUNT(at); i++)
    attributes[i] = (SDL_GPUVertexAttribute){
        .location = i,
        .format = i == 4   ? SDL_GPU_VERTEXELEMENTFORMAT_BYTE4_NORM
                  : i % 3 ? SDL_GPU_VERTEXELEMENTFORMAT_FLOAT2
                           : SDL_GPU_VERTEXELEMENTFORMAT_FLOAT3,
        .offset = at[i]};
  SDL_GPUShader *bare = shader(18, true, 0, 1, 0),
                *range = shader(19, false, 0, 0, 0),
                *holes = shader(20, false, WORLD_SAMPLERS, 1, 0);
  bool ok = bare && range && holes;
  for (int i = 0; ok && i < FARS; i++) {
    const bool cut = i >= FAR_HOLES;
    fars[i] = SDL_CreateGPUGraphicsPipeline(
        dev,
        &(SDL_GPUGraphicsPipelineCreateInfo){
            .vertex_shader = cut ? world : bare,
            .fragment_shader = cut ? holes : range,
            .vertex_input_state = {.vertex_buffer_descriptions =
                                       &(SDL_GPUVertexBufferDescription){
                                           .pitch = SCENE_STRIDE},
                                   .num_vertex_buffers = 1,
                                   .vertex_attributes = attributes,
                                   .num_vertex_attributes =
                                       cut ? COUNT(attributes) : 1},
            .rasterizer_state = {.cull_mode =
                                     i == FAR_SOLID + 1 || i == FAR_HOLES + 1
                                         ? SDL_GPU_CULLMODE_BACK
                                         : SDL_GPU_CULLMODE_NONE,
                                 .front_face = SDL_GPU_FRONTFACE_CLOCKWISE,
                                 .enable_depth_clip = true},
            .depth_stencil_state = {.compare_op =
                                        SDL_GPU_COMPAREOP_LESS_OR_EQUAL,
                                    .enable_depth_test = true,
                                    .enable_depth_write = true},
            // The sky hides what is behind it and stays infinitely far.
            .target_info = {.color_target_descriptions =
                                &(SDL_GPUColorTargetDescription){
                                    .format = RANGE,
                                    .blend_state.enable_color_write_mask =
                                        i == FAR_SKY},
                            .num_color_targets = 1,
                            .depth_stencil_format = DEPTH,
                            .has_depth_stencil_target = true}});
    ok = fars[i] != NULL;
  }
  SDL_GPUShader *all[] = {bare, range, holes};
  for (size_t i = 0; i < COUNT(all); i++)
    if (all[i])
      SDL_ReleaseGPUShader(dev, all[i]);
  return ok;
}
// Few maps have real-time lamps. Make their pipelines with the first of them.
static int lit_pipelines(void) {
  if (sets[LIT][OPAQUE])
    return 1;
  static const int world[] = {
      OPAQUE,   CUTOUT, WIRE,        FRONT_OPAQUE,   FRONT_CUTOUT, ALPHA,
      ADDITIVE, GLASS,  FRONT_ALPHA, FRONT_ADDITIVE, FRONT_GLASS};
  enum { SOLID_ONES = 5 };
  SDL_GPUShader *vert[] = {shader(0, true, 0, 1, 0), shader(12, true, 0, 1, 1)};
  SDL_GPUShader *frag[4], *none = shader(17, false, 0, 0, 0);
  for (int i = 0; i < 4; i++)
    frag[i] = shader(13 + i, false, WORLD_SAMPLERS, 2, 3);
  bool ok =
      vert[0] && vert[1] && none && frag[0] && frag[1] && frag[2] && frag[3];
  for (int range = 0; range <= (range_map != NULL); range++) {
    // Whatever takes no light is the same as everywhere.
    memcpy(sets[LIT + range], sets[range], sizeof(sets[0]));
    for (size_t i = 0; ok && i < COUNT(world); i++) {
      const int id = world[i];
      SDL_GPUShader *f = frag[2 * range + (id == OPAQUE || id == FRONT_OPAQUE)];
      if (i < SOLID_ONES || !range)
        ok = pipeline(id, vert[0], f, LIT + range);
      if (ok && i < SOLID_ONES)
        ok = pipeline(id, vert[1], f, CROWD + LIT + range);
    }
    for (int id = DEPTHS; ok && id <= FRONT_DEPTHS; id++)
      ok = pipeline(id, vert[1], none, CROWD + LIT + range);
  }
  for (int i = 0; i < 7; i++) {
    SDL_GPUShader *s = i < 2 ? vert[i] : i < 6 ? frag[i - 2] : none;
    if (s)
      SDL_ReleaseGPUShader(dev, s);
  }
  return ok;
}
static void release_pipelines(void) {
  for (int s = SETS - 1; s >= 0; s--)
    for (int i = 0; i < PIPELINES; i++)
      if (sets[s][i] &&
          (!(s & LIT) || s & CROWD || sets[s][i] != sets[s - LIT][i]))
        SDL_ReleaseGPUGraphicsPipeline(dev, sets[s][i]);
  memset(sets, 0, sizeof(sets));
  for (int i = 0; i < FARS; i++)
    if (fars[i])
      SDL_ReleaseGPUGraphicsPipeline(dev, fars[i]);
  memset(fars, 0, sizeof(fars));
}
static int present_mode(int vsync) {
  if (current_vsync == vsync)
    return 1;
  SDL_GPUPresentMode mode =
      vsync ? SDL_GPU_PRESENTMODE_VSYNC : SDL_GPU_PRESENTMODE_IMMEDIATE;
  if (!SDL_WindowSupportsGPUPresentMode(dev, win, mode))
    mode = SDL_GPU_PRESENTMODE_MAILBOX;
  REQUIRE(SDL_SetGPUSwapchainParameters(
      dev, win, SDL_GPU_SWAPCHAINCOMPOSITION_SDR, mode));
  swap_format = SDL_GetGPUSwapchainTextureFormat(dev, win);
  current_vsync = vsync;
  current_mode = mode;
  return 1;
}
// Stage a complete replacement instead of stretching the old frame. SDL defers
// reclamation of textures still referenced by earlier command buffers.
static bool targets(Uint32 w, Uint32 h, bool ranges) {
  const SDL_GPUTextureUsageFlags color = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET;
  const SDL_GPUTextureUsageFlags usage = color | SDL_GPU_TEXTUREUSAGE_SAMPLER;
  const bool multi = samples != SDL_GPU_SAMPLECOUNT_1;
  const bool wants_range =
      ranges && SDL_GPUTextureSupportsSampleCount(dev, RANGE, samples) &&
      SDL_GPUTextureSupportsFormat(dev, RANGE, SDL_GPU_TEXTURETYPE_2D, usage);
  SDL_GPUTexture **slots[] = {&depth,     &opaque,   &resolved,   &ms,
                              &range_map, &range_ms, &range_depth};
  SDL_GPUTexture *next[] = {
      texture(DEPTH, w, h, 1, SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET,
              samples),
      texture(colour_format, w, h, 1, usage, SDL_GPU_SAMPLECOUNT_1),
      texture(colour_format, w, h, 1, usage, SDL_GPU_SAMPLECOUNT_1),
      multi ? texture(colour_format, w, h, 1, color, samples) : NULL,
      wants_range ? texture(RANGE, w, h, 1, usage, SDL_GPU_SAMPLECOUNT_1)
                  : NULL,
      wants_range && multi ? texture(RANGE, w, h, 1, color, samples) : NULL,
      wants_range && multi
          ? texture(DEPTH, w, h, 1, SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET,
                    SDL_GPU_SAMPLECOUNT_1)
          : NULL,
  };
  bool ok = next[0] && next[1] && next[2] && (!multi || next[3]) &&
            (!wants_range || (next[4] && (!multi || (next[5] && next[6]))));
  for (size_t i = 0; i < COUNT(slots); ++i) {
    SDL_GPUTexture *release = ok ? *slots[i] : next[i];
    if (release)
      SDL_ReleaseGPUTexture(dev, release);
    if (ok)
      *slots[i] = next[i];
  }
  if (ok) {
    W = w;
    H = h;
  }
  return ok;
}
// Until the card has taken the frame before the last. Only the window thread
// calls this.
int gpu_wait_before_input(void) {
  if (SDL_GetWindowFlags(win) & (SDL_WINDOW_HIDDEN | SDL_WINDOW_MINIMIZED))
    return 1;
  REQUIRE(SDL_WaitForGPUSwapchain(dev, win));
  return 1;
}
// Milliseconds between two refreshes of the window's screen, 0 if unknown.
float gpu_refresh_time(void) {
  const SDL_DisplayMode *mode =
      win ? SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(win)) : NULL;
  return mode && mode->refresh_rate > 1.f ? 1000.f / mode->refresh_rate : 0.f;
}
// Keep a fence of the frame handed over last, for gpu_wait_done.
static SDL_GPUFence *last_frame;
static bool follow;
static void forget_last(void) {
  if (last_frame)
    SDL_ReleaseGPUFence(dev, last_frame);
  last_frame = NULL;
}
void gpu_follow_frames(int on) {
  follow = on;
  if (!on)
    forget_last();
}
// Until the card has finished the frame handed over last.
int gpu_wait_done(void) {
  if (last_frame)
    REQUIRE(SDL_WaitForGPUFences(dev, true, &last_frame, 1));
  forget_last();
  return 1;
}
// Photo mode renders a 16:9 preview and temporarily allocates native UHD
// targets for the shutter. Neither the compositor nor the monitor sets PNG size.
static bool photo_mode;
// In-game photography borrows the device. Park only the map-specific buffers
// and the menu background; the font binding remains usable for the checklist.
// Rust retains the corresponding texture owners until the game is back.
static struct {
  Stream world[MIRRORED + 1];
  Live lamps;
  SDL_GPUTexture *bindings[COUNT(images)];
  MenuPage background;
  SDL_GPUTransferBuffer *queued;
} parked;
void gpu_photo_enter(void) {
  photo_mode = true;
  memcpy(parked.world, streams, sizeof parked.world);
  memset(streams, 0, sizeof parked.world);
  parked.lamps = live;
  live = (Live){0};
  memcpy(parked.bindings, images, sizeof images);
  parked.background = menu.pages[PHOTO];
  parked.queued = menu.queued[PHOTO * MENU_LAYERS];
  menu.pages[PHOTO] = (MenuPage){0};
  menu.queued[PHOTO * MENU_LAYERS] = NULL;
}
void gpu_photo_leave(void) {
  for (int i = STATIC; i <= MIRRORED; i++)
    release_stream(&streams[i]);
  release_live(&live);
  memcpy(streams, parked.world, sizeof parked.world);
  live = parked.lamps;
  memcpy(images, parked.bindings, sizeof images);
  if (menu.pages[PHOTO].image)
    SDL_ReleaseGPUTexture(dev, menu.pages[PHOTO].image);
  if (menu.queued[PHOTO * MENU_LAYERS])
    SDL_ReleaseGPUTransferBuffer(dev, menu.queued[PHOTO * MENU_LAYERS]);
  menu.pages[PHOTO] = parked.background;
  menu.queued[PHOTO * MENU_LAYERS] = parked.queued;
  menu.dirty |= parked.queued != NULL;
  memset(&parked, 0, sizeof parked);
  photo_mode = false;
}
int gpu_photo_canvas(void) {
  photo_mode = true;
  return (W == 3840 && H == 2160) || targets(3840, 2160, range_map != NULL);
}
void gpu_photo_begin(void) {
  photo_mode = true;
  SDL_SetWindowTitle(win, "World of Surf   /   Map photography");
  SDL_SetWindowSize(win, 1600, 900);
}
void gpu_canvas(Uint32 *size) {
  int w = 0, h = 0;
  if (SDL_GetWindowSizeInPixels(win, &w, &h) && photo_mode && w > 0 && h > 0) {
    int unit = SDL_clamp(SDL_min(w / 16, h / 9), 45, 240);
    w = unit * 16;
    h = unit * 9;
  }
  if (w >= 720 && h >= (photo_mode ? 405 : 480) &&
      w <= 8192 && h <= 8192 && ((Uint32)w != W || (Uint32)h != H)) {
    // Avoid repeated allocation attempts and log spam while an oversized
    // window can't be backed. A size change or restored display can retry.
    static Uint64 retry;
    static int failed_w, failed_h;
    Uint64 now = SDL_GetTicks();
    if (w != failed_w || h != failed_h || now >= retry) {
      if (targets(w, h, range_map != NULL)) {
        retry = 0;
      } else {
        failed_w = w;
        failed_h = h;
        retry = now + 2000;
        fprintf(stderr, "Keeping previous framebuffer: %s\n", SDL_GetError());
      }
    }
  }
  size[0] = W;
  size[1] = H;
}
static bool environment(const char *name) {
  const char *value = SDL_getenv(name);
  return value && *value && SDL_strcmp(value, "0");
}
static bool steam_deck(void) { return environment("SteamDeck"); }
// Steam's controller interface: the Deck, or Big Picture on a television.
static bool steam_screen(void) {
  return steam_deck() || environment("SteamGamepadUI") ||
         environment("SteamTenfoot");
}
int gpu_open(const Shader *codes, int validation, int aa, int vsync, int raw,
             const Uint8 *asset, Uint32 asset_size, int warm_riders,
             const void *equipment, Uint32 equipment_bytes) {
  rider.equipment = equipment;
  rider.equipment_bytes = equipment_bytes;
  rider.asset = asset;
  rider.size = asset_size;
  // SDL would put Steam's keyboard over every menu, not only over text fields.
  if (steam_screen())
    SDL_SetHint(SDL_HINT_ENABLE_SCREEN_KEYBOARD, "0");
  REQUIRE(SDL_Init(SDL_INIT_VIDEO));
  photo_mode = false;
  W = 1920;
  H = 1200;
  SDL_WindowFlags shape = SDL_WINDOW_RESIZABLE;
  if (steam_screen()) {
    // No desktop to put a window on. The screen's own pixels, never a bigger
    // picture that Steam then shrinks.
    const SDL_DisplayMode *screen = SDL_GetDesktopDisplayMode(SDL_GetPrimaryDisplay());
    if (screen && screen->w >= 720 && screen->h >= 480) {
      W = screen->w;
      H = screen->h;
    }
    shape |= SDL_WINDOW_FULLSCREEN;
  }
  win = SDL_CreateWindow("World of Surf     •     WOS Next", W, H,
                         shape | SDL_WINDOW_HIDDEN |
                             SDL_WINDOW_HIGH_PIXEL_DENSITY);
  REQUIRE(win);
  REQUIRE(SDL_SetWindowMinimumSize(win, 720, 480));
  dev = SDL_CreateGPUDevice(SDL_GPU_SHADERFORMAT_SPIRV, validation, "vulkan");
  REQUIRE(dev);
  REQUIRE(SDL_ClaimWindowForGPUDevice(dev, win));
  REQUIRE(present_mode(vsync));
  SDL_SetHint(SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE, raw ? "0" : "1");
  samples = aa == 4   ? SDL_GPU_SAMPLECOUNT_4
            : aa == 2 ? SDL_GPU_SAMPLECOUNT_2
                      : SDL_GPU_SAMPLECOUNT_1;
#if SDL_VERSION_ATLEAST(3, 4, 0)
  cutout_aa = samples != SDL_GPU_SAMPLECOUNT_1 &&
              SDL_GetVersion() >= SDL_VERSIONNUM(3, 4, 0);
#endif
  // Use a matching linear UNORM target where possible. Never ask the
  // swapchain to convert the shader's already display-encoded output.
  colour_format = RGBA;
  if (swap_format == BGRA &&
      SDL_GPUTextureSupportsSampleCount(dev, BGRA, samples) &&
      SDL_GPUTextureSupportsFormat(dev, BGRA, SDL_GPU_TEXTURETYPE_2D,
                                   SDL_GPU_TEXTUREUSAGE_COLOR_TARGET |
                                       SDL_GPU_TEXTUREUSAGE_SAMPLER))
    colour_format = BGRA;
  REQUIRE(SDL_GPUTextureSupportsSampleCount(dev, colour_format, samples));
  REQUIRE(SDL_GPUTextureSupportsSampleCount(dev, DEPTH, samples));
  REQUIRE(targets(W, H, true) || targets(W, H, false));
  if (!range_map)
    fprintf(stderr, "R16F unavailable; no water depth fog, lamps use the depth "
                    "buffer\n");
  memcpy(shaders, codes, sizeof(shaders));
  // Compile on admission/startup, not when the first peer appears mid-run.
  if (warm_riders)
    REQUIRE(rider_pipeline(&rider.pipe, false) &&
            rider_pipeline(&rider.light, true));
  // 10 and 11 are the lines. The rest is for maps with real-time lamps.
  SDL_GPUShader *sh[12];
  for (size_t i = 0; i < COUNT(sh); i++) {
    const bool vertex = i == 0 || i == 2 || i == 5 || i == 9 || i == 10;
    sh[i] = shader(i, vertex,
                   i >= 10                      ? 0
                   : i == 9                     ? 1
                   : i == 1 || i == 4 || i >= 7 ? WORLD_SAMPLERS
                   : i == 3                     ? UI_SAMPLERS
                   : i == 6                     ? 1
                                                : 0,
                   i == 3 || i == 6 || i == 11 ? 0
                   : i == 5 || i == 10         ? 2
                                               : 1,
                   i == 10);
    REQUIRE(sh[i]);
  }
  int pipeline_count = PIPELINES;
  for (int i = 0; i < PIPELINES; i++) {
    int j = i == UI ? 2 : i == WEATHER || i == GLOW ? 5 : i == LINE ? 10 : 0;
    const int frag =
        (i == OPAQUE || i == FRONT_OPAQUE || i == SKY_MASK) ? 4 : j + 1;
    const bool lamp = i == LAMP || i == LAMP_ADDITIVE;
    REQUIRE(pipeline(i, sh[lamp ? 9 : j], sh[frag], 0));
    if (range_map && (i == OPAQUE || i == SKY_MASK || i == WIRE ||
                      i == CUTOUT || i == FRONT_OPAQUE || i == FRONT_CUTOUT)) {
      REQUIRE(pipeline(i, sh[0], sh[frag == 4 ? 8 : 7], CAPTURE));
      pipeline_count++;
    }
  }
  if (range_depth) {
    REQUIRE(far_pipelines(sh[0]));
    pipeline_count += FARS;
  }
  for (size_t i = 0; i < COUNT(sh); i++)
    SDL_ReleaseGPUShader(dev, sh[i]);
  // The last one is for ribbons: it repeats along them, not across.
  for (int i = 0; i < 4; i++) {
    SDL_GPUSamplerAddressMode wrap =
        i >= 2 ? SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE
               : SDL_GPU_SAMPLERADDRESSMODE_REPEAT;
    samplers[i] = SDL_CreateGPUSampler(
        dev, &(SDL_GPUSamplerCreateInfo){
                 .min_filter = SDL_GPU_FILTER_LINEAR,
                 .mag_filter =
                     i == 1 ? SDL_GPU_FILTER_NEAREST : SDL_GPU_FILTER_LINEAR,
                 .mipmap_mode = SDL_GPU_SAMPLERMIPMAPMODE_LINEAR,
                 .address_mode_u = wrap,
                 .address_mode_v =
                     i == 3 ? SDL_GPU_SAMPLERADDRESSMODE_REPEAT : wrap,
                 .address_mode_w = wrap,
                 .max_lod = 16,
                 .enable_anisotropy = i == 0,
                 .max_anisotropy = 8});
    REQUIRE(samplers[i]);
  }
  // Unused sampler2DArray bindings still need an array view, not images[0].
  REQUIRE(menu.empty = menu_array(RGBA, 1, 1, 2));
  REQUIRE(stream(&streams[PARTICLES], PARTICLES, 3u << 20) &&
          stream(&streams[OVERLAY], OVERLAY, 4u << 20));
  fprintf(stderr, "SDL3 %s, %dx%d, %dx MSAA, %d pipelines\n",
          SDL_GetGPUDeviceDriver(dev), W, H, aa, pipeline_count);
  return 1;
}
// Staging never overwrites the live bindings. Rust retains texture owners
// until the upload commits or the pending copy command has been cancelled.
int gpu_stage(Uint32 vb, Uint32 ib, Uint32 blended, Uint32 mirrored) {
  REQUIRE(!loading && !staged[STATIC].buf && !staged[INDICES].buf &&
          !staged[BLENDED].buf);
  REQUIRE(stream(&staged[STATIC], STATIC, vb) &&
          stream(&staged[INDICES], INDICES, ib) &&
          stream(&staged[BLENDED], BLENDED, blended) &&
          (!mirrored || stream(&staged[MIRRORED], MIRRORED, mirrored)));
  loading = SDL_AcquireGPUCommandBuffer(dev);
  REQUIRE(loading);
  copies = SDL_BeginGPUCopyPass(loading);
  REQUIRE(copies);
  return 1;
}
static int fixed(int id, SDL_GPUBufferUsageFlags usage, const void *data,
                 Uint32 bytes) {
  if (!bytes)
    return 1;
  Stream s = {0};
  bool ok = stream_for(&s, usage, bytes) && send(copies, &s, data, bytes);
  live_staged.fixed[id] = s.buf;
  s.buf = NULL;
  release_stream(&s);
  return ok;
}
// Between gpu_stage and gpu_ready, for a map with real-time lamps.
int gpu_live(const Level *l) {
  const SDL_GPUBufferUsageFlags read =
      SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ;
  REQUIRE(copies);
  REQUIRE(lit_pipelines());
  REQUIRE(
      fixed(PLACES, read, l->places, l->places_size) &&
      fixed(SHAPES, SDL_GPU_BUFFERUSAGE_INDEX, l->indices, l->indices_size) &&
      fixed(GRID, read, l->grid, l->grid_size) &&
      fixed(LISTS, read, l->lists, l->lists_size) &&
      fixed(LAMPS, read, l->lamps, l->lamps_size));
  if (l->picks_size)
    REQUIRE(stream_for(&live_staged.picks, SDL_GPU_BUFFERUSAGE_VERTEX,
                       l->picks_size));
  return 1;
}
void gpu_abort(void) {
  if (copies)
    SDL_EndGPUCopyPass(copies);
  if (loading)
    SDL_CancelGPUCommandBuffer(loading);
  copies = NULL;
  loading = NULL;
  release_stream(&staged[STATIC]);
  release_stream(&staged[INDICES]);
  release_stream(&staged[BLENDED]);
  release_stream(&staged[MIRRORED]);
  release_live(&live_staged);
}
void gpu_release(SDL_GPUTexture *tex) { SDL_ReleaseGPUTexture(dev, tex); }
int gpu_texture(SDL_GPUTexture **out, Uint32 w, Uint32 h, Uint32 fmt, Uint32 n,
                const Shader *levels, Uint32 size) {
  REQUIRE(copies && n && w && h);
  bool cube = (fmt >> 31) != 0;
  fmt &= 0x7fffffffu;
  SDL_GPUTextureFormat format =
      fmt == 70    ? SDL_GPU_TEXTUREFORMAT_BC7_RGBA_UNORM
      : fmt == 14  ? SDL_GPU_TEXTUREFORMAT_BC2_RGBA_UNORM
      : fmt == 13  ? SDL_GPU_TEXTUREFORMAT_BC1_RGBA_UNORM
      : fmt == 15  ? SDL_GPU_TEXTUREFORMAT_BC3_RGBA_UNORM
      : fmt == 100 ? SDL_GPU_TEXTUREFORMAT_R10G10B10A2_UNORM // scene::LDR_PAGE
      : fmt == 1   ? SDL_GPU_TEXTUREFORMAT_R8_UNORM
                   : RGBA;
  *out = cube ? SDL_CreateGPUTexture(dev,
                                     &(SDL_GPUTextureCreateInfo){
                                         .type = SDL_GPU_TEXTURETYPE_CUBE,
                                         .format = format,
                                         .usage = SDL_GPU_TEXTUREUSAGE_SAMPLER,
                                         .width = w,
                                         .height = h,
                                         .layer_count_or_depth = 6,
                                         .num_levels = n,
                                         .sample_count = SDL_GPU_SAMPLECOUNT_1})
              : texture(format, w, h, n, SDL_GPU_TEXTUREUSAGE_SAMPLER,
                        SDL_GPU_SAMPLECOUNT_1);
  REQUIRE(*out);
  SDL_GPUTransferBuffer *buf = transfer(size, false);
  REQUIRE(buf);
  Uint8 *ptr = SDL_MapGPUTransferBuffer(dev, buf, false);
  if (!ptr) {
    SDL_ReleaseGPUTransferBuffer(dev, buf);
    return 0;
  }
  // Send individual mip slices straight to staging; no concatenation buffer.
  Uint32 count = cube ? n * 6 : n;
  Uint32 written = 0;
  for (Uint32 i = 0; i < count; i++) {
    if (levels[i].len > size - written) {
      SDL_UnmapGPUTransferBuffer(dev, buf);
      SDL_ReleaseGPUTransferBuffer(dev, buf);
      return 0;
    }
    memcpy(ptr + written, levels[i].code, levels[i].len);
    written += levels[i].len;
  }
  SDL_UnmapGPUTransferBuffer(dev, buf);
  Uint32 off = 0, width = w, height = h;
  for (Uint32 layer = 0; layer < (cube ? 6u : 1u); layer++) {
    w = width;
    h = height;
    for (Uint32 level = 0; level < n; level++) {
      Uint32 bytes = SDL_CalculateGPUTextureFormatSize(format, w, h, 1);
      if (!bytes || bytes > size - off ||
          bytes != levels[layer * n + level].len) {
        SDL_ReleaseGPUTransferBuffer(dev, buf);
        return 0;
      }
      SDL_UploadToGPUTexture(
          copies,
          &(SDL_GPUTextureTransferInfo){.transfer_buffer = buf, .offset = off},
          &(SDL_GPUTextureRegion){.texture = *out,
                                  .mip_level = level,
                                  .layer = layer,
                                  .w = w,
                                  .h = h,
                                  .d = 1},
          false);
      off += bytes;
      w = SDL_max(w / 2, 1u);
      h = SDL_max(h / 2, 1u);
    }
  }
  SDL_ReleaseGPUTransferBuffer(dev, buf);
  REQUIRE(off == size);
  return 1;
}
int gpu_ready(const void *v, SDL_GPUTexture *const *bindings, Uint32 count) {
  REQUIRE(count <= COUNT(images));
  REQUIRE(upload(copies, STATIC, v, staged[STATIC].size));
  if (rider.pipe && !rider.ready)
    REQUIRE(upload_rider_mesh(copies));
  SDL_EndGPUCopyPass(copies);
  copies = NULL;
  SDL_GPUCommandBuffer *cmd = loading;
  loading = NULL;
  REQUIRE(SDL_SubmitGPUCommandBuffer(cmd));
  REQUIRE(SDL_WaitForGPUIdle(dev));
  REQUIRE(SDL_ShowWindow(win));
  SDL_ReleaseGPUTransferBuffer(dev, staged[STATIC].upload);
  staged[STATIC].upload = NULL;
  for (int i = STATIC; i <= MIRRORED; i++) {
    release_stream(&streams[i]);
    streams[i] = staged[i];
    staged[i] = (Stream){0};
  }
  release_live(&live);
  live = live_staged;
  live_staged = (Live){0};
  memset(images, 0, sizeof images);
  memcpy(images, bindings, count * sizeof(*bindings));
  return 1;
}
// Lamp halos and glow sprites. Ordinary sprite cards (mode 15) stay in depth.
static bool is_lamp(const Draw *d) {
  return !d->sky_layer && d->alpha && (d->mode == 10 || d->mode == 11);
}
static void bind_world(SDL_GPUCommandBuffer *cmd, SDL_GPURenderPass *pass,
                       const Frame *f, const Draw *d, int pipeline_id) {
  if (d->mode == 12) {
    float system[28];
    memcpy(system, d->surface, sizeof(d->surface));
    system[20] = f->time;
    memcpy(system + 24, d->tint, sizeof(d->tint));
    SDL_PushGPUVertexUniformData(cmd, 1, system, sizeof(system));
    const int wrap = d->surface[2] >= 7.f ? 0 : d->surface[0] == -2.f ? 3 : 2;
    SDL_BindGPUFragmentSamplers(
        pass, 0,
        &(SDL_GPUTextureSamplerBinding){images[d->base], samplers[wrap]}, 1);
    return;
  }
  Uint32 tex = d->normal;
  if (d->frames > 1)
    tex += (Uint32)(f->time * d->surface[15]) % d->frames;
  Uint32 base = d->base;
  if (d->sequence > 1)
    base += (Uint32)(f->time * d->fps) % d->sequence;
  const bool water = d->mode == 3 && mirror.colour && f->mirror.look[3] > 0.f;
  SDL_GPUTextureSamplerBinding binding[] = {
      {images[base], samplers[d->mode == 6 ? 2 : d->point]},
      {images[tex], samplers[0]},
      {images[f->atlas], samplers[2]},
      {d->alpha && !d->sky_layer && (d->mode == 3 || d->mode == 4) ? opaque
                                                                   : images[0],
       samplers[2]},
      // Water never samples the directional lightmap. Reuse its binding.
      {range_map && d->mode == 3 && d->alpha && !d->sky_layer
           ? range_map
           : images[f->atlas + 1],
       samplers[2]},
      // Nor does it have a second layer. The mirrored picture goes there.
      {water ? mirror.colour : images[d->second], samplers[water ? 2 : 0]},
      {water ? mirror.range : images[d->normal2], samplers[water ? 2 : 0]},
      {images[d->blend], samplers[0]},
      {images[d->probe ? d->probe : 2], samplers[2]},
      {images[d->mask], samplers[0]},
      {images[d->detail], samplers[0]}};
  _Static_assert(COUNT(binding) == WORLD_SAMPLERS, "sampler count");
  SDL_BindGPUFragmentSamplers(pass, 0, binding, WORLD_SAMPLERS);
  float params[80] = {d->mode,      f->time,        f->bright,   d->alpha,
                      f->specular,  d->normal != 1, d->cutoff,   d->base != 0,
                      d->tint[0],   d->tint[1],     d->tint[2],  d->tint[3],
                      d->scroll[0], d->scroll[1],   f->ldr_page, 0};
  // Negative flags.z requests coverage instead of a binary test. Use the
  // actual pipeline, not the material: the same draw can be wireframe or
  // single-sample range-only. Endpoint thresholds stay binary.
  if (cutout_aa && (pipeline_id == CUTOUT || pipeline_id == FRONT_CUTOUT) &&
      d->cutoff > 0.f && d->cutoff < 1.f)
    params[6] = -d->cutoff;
  memcpy(params + 16, d->surface, sizeof(d->surface));
  // phase.z: -1 without scene depth, -2 in the 3D sky, which also has no
  // picture of what is behind the water.
  if (d->mode == 3 && (!range_map || d->sky_layer))
    params[38] = d->sky_layer ? -2.f : -1.f;
  memcpy(params + 40, f->atmosphere, 8 * sizeof(float));
  memcpy(params + 48, f->atmosphere + (d->sky_layer ? 16 : 8),
         8 * sizeof(float));
  if (!d->sky_layer) {
    params[44] = params[45] = params[46] = 0;
    params[47] = 1;
  }
  if (d->mode == 3) {
    // Water has neither Phong sun lighting nor a sky-space transform.
    memcpy(params + 40, f->view + 4, 4 * sizeof(float));
    memcpy(params + 44, f->view + 8, 4 * sizeof(float));
    if (water)
      memcpy(params + 56, f->mirror.look, sizeof(f->mirror.look));
  }
  // The last six vectors belong to water. A cubemap that knows its room uses
  // the first three of them instead; the rest do not read or send any.
  Uint32 sent = d->mode == 3 ? 80 : 56;
  if (d->mode != 3 && !d->sky_layer && d->probe < f->room_count &&
      f->rooms[d->probe][3] > 0.f) {
    memcpy(params + 56, f->rooms[d->probe], sizeof(f->rooms[0]));
    params[15] = 1.f;
    sent = 68;
  }
  SDL_PushGPUFragmentUniformData(cmd, 0, params, sent * sizeof(float));
}
// Draws below index `solid` read the first buffer, the others the second.
typedef struct {
  const Draw *draw;
  Uint32 count, solid;
  SDL_GPUBuffer *first, *second;
} List;
// blended: 1 only transparent draws, 0 only opaque ones, -1 both.
static void draw_list(SDL_GPUCommandBuffer *cmd, SDL_GPURenderPass *pass,
                      const Frame *f, SDL_GPUGraphicsPipeline **list,
                      const List *l, bool background, int blended, bool lamps) {
  // The in-game checklist can draw before the first photo map is loaded.
  // There is then no world vertex buffer to bind, even for an empty list.
  if (!l->count)
    return;
  const bool transparent = blended == 1;
  int current = transparent ? ALPHA : (f->wire ? WIRE : OPAQUE);
  SDL_BindGPUGraphicsPipeline(pass, list[current]);
  SDL_BindGPUVertexBuffers(
      pass, 0, &(SDL_GPUBufferBinding){streams[STATIC].buf, 0}, 1);
  SDL_GPUBuffer *bound = NULL;
  for (Uint32 j = 0; j < l->count; j++) {
    const Draw *d = l->draw + j;
    if (background != d->sky_layer ||
        (blended >= 0 && transparent != (d->alpha != 0)))
      continue;
    int pipeline_id = d->mode == 12  ? (d->alpha == 2 ? GLOW : WEATHER)
                      : d->mode == 8 ? SKY_MASK
                      : ((Uint32)d->surface[0] & (1u << 21)) ? MODULATE
                      : transparent && lamps && is_lamp(d)
                          ? (d->alpha == 2 ? LAMP_ADDITIVE : LAMP)
                      : d->alpha == 3 ? GLASS
                      : d->alpha == 2 ? ADDITIVE
                      : d->alpha      ? ALPHA
                      : f->wire       ? WIRE
                      : d->cutoff > 0 ? CUTOUT
                                      : OPAQUE;
    // scene::append_group reserves bit 23 for one-sided faces.
    if (d->mode != 12 && ((Uint32)d->surface[0] & (1u << 23))) {
      switch (pipeline_id) {
      case OPAQUE:
        pipeline_id = FRONT_OPAQUE;
        break;
      case ALPHA:
        pipeline_id = FRONT_ALPHA;
        break;
      case ADDITIVE:
        pipeline_id = FRONT_ADDITIVE;
        break;
      case CUTOUT:
        pipeline_id = FRONT_CUTOUT;
        break;
      case GLASS:
        pipeline_id = FRONT_GLASS;
        break;
      }
    }
    if (pipeline_id != current) {
      current = pipeline_id;
      SDL_BindGPUGraphicsPipeline(pass, list[current]);
      if (current == LAMP || current == LAMP_ADDITIVE)
        SDL_BindGPUVertexSamplers(
            pass, 0, &(SDL_GPUTextureSamplerBinding){range_map, samplers[2]},
            1);
    }
    bind_world(cmd, pass, f, d, current);
    const bool solid = d->first < l->solid;
    SDL_GPUBuffer *indices = solid ? l->first : l->second;
    if (bound != indices) {
      bound = indices;
      SDL_BindGPUIndexBuffer(pass, &(SDL_GPUBufferBinding){indices, 0},
                             SDL_GPU_INDEXELEMENTSIZE_32BIT);
    }
    SDL_DrawGPUIndexedPrimitives(pass, d->count, 1,
                                 d->first - (solid ? 0 : l->solid), 0, 0);
  }
}
static bool is_solid(const Draw *d) { return !d->sky_layer && !d->alpha; }
static bool is_sky(const Draw *d) { return d->mode == 6 || d->mode == 8; }
// Whether drawing the solid scene once more is quicker than a second target
// for all samples of the picture. That is so up to one triangle for about
// eight pixels, measured on ten maps.
static bool range_apart(const Frame *f) {
  if (!range_depth || f->wire || live.fixed[LAMPS])
    return false;
  Uint32 corners = 0;
  for (Uint32 i = 0; i < f->count; i++)
    corners += is_solid(f->draw + i) ? f->draw[i].count : 0;
  return corners / 3 < W * H / 8;
}
// How far away the solid scene is, one value a pixel, and only in the part of
// the screen that asks for it.
static int draw_range(SDL_GPUCommandBuffer *cmd, const Frame *f,
                      const float *part) {
  bool any = false;
  for (Uint32 i = 0; i < f->count && !any; i++)
    any = is_solid(f->draw + i);
  SDL_GPURenderPass *pass = SDL_BeginGPURenderPass(
      cmd,
      &(SDL_GPUColorTargetInfo){.texture = range_map,
                                .load_op = SDL_GPU_LOADOP_CLEAR,
                                .store_op = SDL_GPU_STOREOP_STORE,
                                .clear_color = {65504.f, 0, 0, 0}},
      1,
      // Clearing a depth buffer without drawing anything costs us the device
      // with NVIDIA's driver 620.85.
      any ? &(SDL_GPUDepthStencilTargetInfo){
                .texture = range_depth,
                .clear_depth = 1,
                .load_op = SDL_GPU_LOADOP_CLEAR,
                .store_op = SDL_GPU_STOREOP_DONT_CARE,
                .stencil_load_op = SDL_GPU_LOADOP_DONT_CARE,
                .stencil_store_op = SDL_GPU_STOREOP_DONT_CARE}
          : NULL);
  REQUIRE(pass);
  if (any) {
    SDL_Rect r = {(int)(part[0] * W), (int)(part[1] * H), 0, 0};
    r.w = SDL_min((int)SDL_ceilf(part[2] * W), (int)W) - r.x;
    r.h = SDL_min((int)SDL_ceilf(part[3] * H), (int)H) - r.y;
    SDL_SetGPUScissor(pass, &r);
    SDL_BindGPUVertexBuffers(
        pass, 0, &(SDL_GPUBufferBinding){streams[STATIC].buf, 0}, 1);
  }
  int current = -1, bound = -1;
  for (int step = FAR_SKY; any && step < FARS; step += step ? 2 : 1) {
    // Neighbours in the list that need nothing of their own go in one draw.
    Uint32 first = 0, count = 0;
    for (Uint32 i = 0; i <= f->count; i++) {
      const Draw *d = f->draw + i;
      const bool more = i < f->count;
      if (more && (!is_solid(d) || step != (is_sky(d)       ? FAR_SKY
                                            : d->cutoff > 0 ? FAR_HOLES
                                                            : FAR_SOLID)))
        continue;
      const int id =
          !more ? -1 : step + (step && (Uint32)d->surface[0] & (1u << 23));
      const int second = more && d->first >= f->opaque_count;
      if (count && (id != current || second != bound || step == FAR_HOLES ||
                    d->first != first + count)) {
        SDL_DrawGPUIndexedPrimitives(
            pass, count, 1, first - (bound ? f->opaque_count : 0), 0, 0);
        count = 0;
      }
      if (!more)
        break;
      if (id != current)
        SDL_BindGPUGraphicsPipeline(pass, fars[current = id]);
      if (second != bound) {
        bound = second;
        SDL_BindGPUIndexBuffer(
            pass,
            &(SDL_GPUBufferBinding){streams[second ? BLENDED : INDICES].buf, 0},
            SDL_GPU_INDEXELEMENTSIZE_32BIT);
      }
      if (step == FAR_HOLES)
        bind_world(cmd, pass, f, d, -1);
      if (!count)
        first = d->first;
      count += d->count;
    }
    current = -1;
  }
  SDL_EndGPURenderPass(pass);
  return 1;
}
static void bind_lamps(SDL_GPURenderPass *pass) {
  SDL_BindGPUFragmentStorageBuffers(pass, 0, live.fixed + GRID, 3);
}
static void draw_crowd(SDL_GPUCommandBuffer *cmd, SDL_GPURenderPass *pass,
                       const Frame *f, SDL_GPUGraphicsPipeline **list) {
  if (!f->herd_count)
    return;
  SDL_BindGPUVertexStorageBuffers(pass, 0, &live.fixed[PLACES], 1);
  SDL_BindGPUVertexBuffers(
      pass, 0,
      (SDL_GPUBufferBinding[]){{streams[STATIC].buf, 0}, {live.picks.buf, 0}},
      2);
  SDL_BindGPUIndexBuffer(pass, &(SDL_GPUBufferBinding){live.fixed[SHAPES], 0},
                         SDL_GPU_INDEXELEMENTSIZE_32BIT);
  int current = -1;
  // Lighting a pixel costs far more than finding out which copy it shows. The
  // nearest cover the most. The list has them first.
  for (Uint32 i = 0; i < f->herd_count && f->herds[i].near < 4096; i++) {
    const Herd *h = f->herds + i;
    const int id =
        (Uint32)h->draw.surface[0] & (1u << 23) ? FRONT_DEPTHS : DEPTHS;
    if (f->wire || h->draw.cutoff > 0)
      continue;
    if (id != current)
      SDL_BindGPUGraphicsPipeline(pass, list[current = id]);
    SDL_DrawGPUIndexedPrimitives(pass, h->draw.count, h->copies, h->draw.first,
                                 h->vertex, h->from);
  }
  const Draw *last = NULL;
  for (Uint32 i = 0; i < f->herd_count; i++) {
    const Herd *h = f->herds + i;
    const Draw *d = &h->draw;
    const bool front = (Uint32)d->surface[0] & (1u << 23);
    const int id = f->wire         ? WIRE
                   : d->cutoff > 0 ? (front ? FRONT_CUTOUT : CUTOUT)
                                   : (front ? FRONT_OPAQUE : OPAQUE);
    if (id != current)
      SDL_BindGPUGraphicsPipeline(pass, list[current = id]);
    // All but which triangles.
    if (!last ||
        memcmp(&last->base, &d->base, sizeof(*d) - offsetof(Draw, base)) != 0)
      bind_world(cmd, pass, f, last = d, id);
    SDL_DrawGPUIndexedPrimitives(pass, d->count, h->copies, d->first, h->vertex,
                                 h->from);
  }
}
static void release_mirror(void) {
  SDL_GPUTexture *all[] = {mirror.colour, mirror.range, mirror.depth, mirror.ms,
                           mirror.range_ms};
  for (size_t i = 0; i < COUNT(all); i++)
    if (all[i])
      SDL_ReleaseGPUTexture(dev, all[i]);
  memset(&mirror, 0, sizeof(mirror));
}
static bool mirror_targets(void) {
  const Uint32 w = (W + 1) / 2, h = (H + 1) / 2;
  if (mirror.failed || !range_map || (mirror.w == w && mirror.h == h))
    return !mirror.failed && range_map;
  release_mirror();
  const SDL_GPUTextureUsageFlags color = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET;
  const SDL_GPUTextureUsageFlags usage = color | SDL_GPU_TEXTUREUSAGE_SAMPLER;
  mirror.colour =
      texture(colour_format, w, h, 1, usage, SDL_GPU_SAMPLECOUNT_1);
  mirror.range = texture(RANGE, w, h, 1, usage, SDL_GPU_SAMPLECOUNT_1);
  mirror.depth = texture(DEPTH, w, h, 1,
                         SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET, samples);
  if (ms) {
    mirror.ms = texture(colour_format, w, h, 1, color, samples);
    mirror.range_ms = texture(RANGE, w, h, 1, color, samples);
  }
  if (!mirror.colour || !mirror.range || !mirror.depth ||
      (ms && (!mirror.ms || !mirror.range_ms))) {
    fprintf(stderr, "No memory for water reflections: %s\n", SDL_GetError());
    release_mirror();
    mirror.failed = true;
    return false;
  }
  mirror.w = w;
  mirror.h = h;
  return true;
}
// The level from below the water. Same shaders and pipelines as the main view:
// only the camera differs, and its near plane, which lies on the water.
static int draw_mirror(SDL_GPUCommandBuffer *cmd, const Frame *f,
                       Uint32 *passes) {
  const Mirror *m = &f->mirror;
  const float *rect = m->look + 20;
  // From the first to the last pixel it touches, but never past the picture.
  SDL_Rect part = {(int)(rect[0] * mirror.w), (int)(rect[1] * mirror.h), 0, 0};
  part.w = SDL_min((int)SDL_ceilf(rect[2] * mirror.w), (int)mirror.w) - part.x;
  part.h = SDL_min((int)SDL_ceilf(rect[3] * mirror.h), (int)mirror.h) - part.y;
  const List list = {m->draw, m->count, m->indices, streams[MIRRORED].buf,
                     streams[MIRRORED].buf};
  bool sky = false, glass = false;
  for (Uint32 i = 0; i < m->count; i++) {
    sky |= m->draw[i].sky_layer != 0;
    glass |= !m->draw[i].sky_layer && m->draw[i].alpha;
  }
  SDL_PushGPUVertexUniformData(cmd, 0, m->view, sizeof(m->view));
  for (int layer = sky ? -1 : 0; layer <= (int)glass; layer++) {
    const bool final = layer == (int)glass;
    SDL_GPUColorTargetInfo targets[] = {
        {.texture = ms ? mirror.ms : mirror.colour,
         .load_op = layer == 1 || (sky && !layer) ? SDL_GPU_LOADOP_LOAD
                                                  : SDL_GPU_LOADOP_CLEAR,
         .store_op = ms && final ? SDL_GPU_STOREOP_RESOLVE
                                 : SDL_GPU_STOREOP_STORE,
         .resolve_texture = ms && final ? mirror.colour : NULL,
         .clear_color = {.03f, .034f, .055f, 1}},
        {.texture = ms ? mirror.range_ms : mirror.range,
         .load_op = SDL_GPU_LOADOP_CLEAR,
         .store_op = ms ? SDL_GPU_STOREOP_RESOLVE : SDL_GPU_STOREOP_STORE,
         .resolve_texture = ms ? mirror.range : NULL,
         .clear_color = {65504.f, 0, 0, 0}}};
    SDL_GPUDepthStencilTargetInfo z = {
        .texture = mirror.depth,
        .clear_depth = 1,
        .load_op = layer == 1 ? SDL_GPU_LOADOP_LOAD : SDL_GPU_LOADOP_CLEAR,
        .store_op = !layer && glass ? SDL_GPU_STOREOP_STORE
                                    : SDL_GPU_STOREOP_DONT_CARE,
        .stencil_load_op = SDL_GPU_LOADOP_DONT_CARE,
        .stencil_store_op = SDL_GPU_STOREOP_DONT_CARE};
    SDL_GPURenderPass *pass =
        SDL_BeginGPURenderPass(cmd, targets, layer ? 1 : 2, &z);
    REQUIRE(pass);
    SDL_SetGPUScissor(pass, &part);
    if (live.fixed[LAMPS])
      bind_lamps(pass);
    draw_list(cmd, pass, f,
              sets[(layer ? 0 : CAPTURE) + (live.fixed[LAMPS] ? LIT : 0)],
              &list, layer < 0, layer < 0 ? -1 : layer, false);
    SDL_EndGPURenderPass(pass);
    ++*passes;
  }
  return 1;
}
static void blit(SDL_GPUCommandBuffer *cmd, SDL_GPUTexture *src,
                 SDL_GPUTexture *dst, Uint32 w, Uint32 h) {
  SDL_GPUBlitInfo info = {.source = {.texture = src, .w = W, .h = H},
                          .destination = {.texture = dst, .w = w, .h = h},
                          .load_op = SDL_GPU_LOADOP_DONT_CARE,
                          .filter = SDL_GPU_FILTER_LINEAR};
  if (photo_mode && (w != W || h != H)) {
    Uint32 unit = SDL_min(w / 16, h / 9);
    if (unit) {
      info.destination.w = unit * 16;
      info.destination.h = unit * 9;
      info.destination.x = (w - info.destination.w) / 2;
      info.destination.y = (h - info.destination.h) / 2;
      info.load_op = SDL_GPU_LOADOP_CLEAR;
      info.clear_color.a = 1;
    }
  }
  SDL_BlitGPUTexture(cmd, &info);
}
// Wall-clock costs on the render thread, not GPU timestamp queries.
// Fences are polled once at the next frame; never wait for diagnostics.
typedef struct {
  Uint64 acquire, upload, encode, submit, ui_record, oldest;
  Uint32 pending, passes;
  Uint64 command, swap, present, readback_wait;
  Uint32 ui_bytes, fx_bytes, present_mode, direct;
} Driver;
_Static_assert(sizeof(Driver) == 104, "telemetry::Driver");
static struct {
  SDL_GPUFence *fence;
  Uint64 sent;
} outstanding[4];
static unsigned pending;
static void retire(bool enabled, Driver *out) {
  while (pending &&
         (!enabled || SDL_QueryGPUFence(dev, outstanding[0].fence))) {
    SDL_ReleaseGPUFence(dev, outstanding[0].fence);
    --pending;
    memmove(outstanding, outstanding + 1, pending * sizeof(outstanding[0]));
  }
  if (out) {
    out->pending = pending;
    out->oldest = pending ? SDL_GetTicksNS() - outstanding[0].sent : 0;
  }
}
// With vsync: the next picture to draw on, taken before the controls are read.
// There may be only two of them. Then the next is free once the last has
// appeared, and that wait would otherwise come between controls and drawing.
typedef struct {
  SDL_GPUCommandBuffer *cmd;
  SDL_GPUTexture *swap;
  Uint32 w, h;
} Taken;
static Taken taken;
static bool give_back(void) {
  SDL_GPUCommandBuffer *cmd = taken.cmd;
  taken = (Taken){0};
  return !cmd || SDL_SubmitGPUCommandBuffer(cmd);
}
int gpu_take_picture(void) {
  if (taken.cmd ||
      SDL_GetWindowFlags(win) & (SDL_WINDOW_HIDDEN | SDL_WINDOW_MINIMIZED))
    return 1;
  REQUIRE(present_mode(1));
  REQUIRE(taken.cmd = SDL_AcquireGPUCommandBuffer(dev));
  REQUIRE(SDL_WaitAndAcquireGPUSwapchainTexture(taken.cmd, win, &taken.swap,
                                                &taken.w, &taken.h));
  // None right now, while the window changes. gpu_render tries again.
  if (!taken.swap)
    REQUIRE(give_back());
  return 1;
}
int gpu_render(const Frame *f, const void *indices, Uint32 isize,
               const void *fx, Uint32 fsize, const void *ui, Uint32 usize,
               const char *shot, Uint8 *rgb4k, Driver *out) {
  Uint64 start = out ? SDL_GetTicksNS() : 0;
  if (out)
    *out = (Driver){0};
  if (pending)
    retire(f->queue, out);
  // A picture taken before the controls were read keeps its mode.
  if (!taken.cmd)
    REQUIRE(present_mode(f->vsync));
  Uint64 ready = out ? SDL_GetTicksNS() : 0;
  SDL_GPUCommandBuffer *cmd =
      taken.cmd ? taken.cmd : SDL_AcquireGPUCommandBuffer(dev);
  REQUIRE(cmd);
  Uint64 command = out ? SDL_GetTicksNS() : 0;
  SDL_GPUTexture *swap = taken.swap;
  Uint32 w = taken.w, h = taken.h;
  if (!taken.cmd)
    REQUIRE(SDL_WaitAndAcquireGPUSwapchainTexture(cmd, win, &swap, &w, &h));
  taken = (Taken){0};
  if (!swap) {
    REQUIRE(SDL_SubmitGPUCommandBuffer(cmd));
    SDL_Delay(8);
    return 2;
  }
  Uint64 acquired = out ? SDL_GetTicksNS() : 0;
  if (out) {
    out->acquire = acquired - start;
    out->command = command - ready;
    out->swap = acquired - command;
  }
  Uint64 ui_start = out && usize ? SDL_GetTicksNS() : 0;
  bool changed = usize && (usize != overlay_bytes ||
                           memcmp(overlay_shadow, ui, usize) != 0);
  if (out && usize)
    out->ui_record = SDL_GetTicksNS() - ui_start;
  const bool reflect = f->mirror.redraw && mirror_targets();
  bool lines = false;
  Uint32 path_bytes = 0;
  for (int i = 0; i < PATHS; i++)
    lines |= f->paths[i].count || (f->paths[i].fresh && f->paths[i].picked);
  if ((indices && isize) || fsize || changed || lines || f->picks ||
      f->lamps_size || f->places_size || f->moved_size || menu.dirty ||
      f->rider_count || (reflect && f->mirror.upload)) {
    SDL_GPUCopyPass *cp = SDL_BeginGPUCopyPass(cmd);
    REQUIRE(cp);
    if (menu.dirty)
      upload_menu(cp);
    if (indices && isize) {
      // SDL cycles whole buffers. A subrange update on the same buffer
      // would discard the opaque prefix if an earlier frame still uses it.
      REQUIRE(f->opaque_count <= isize / sizeof(Uint32));
      Uint32 prefix = f->opaque_count * sizeof(Uint32);
      if (f->opaque_dirty)
        REQUIRE(upload(cp, INDICES, indices, prefix));
      REQUIRE(
          upload(cp, BLENDED, (const Uint8 *)indices + prefix, isize - prefix));
    }
    if (reflect && f->mirror.upload)
      REQUIRE(upload(cp, MIRRORED, f->mirror.index,
                     f->mirror.indices * sizeof(Uint32)));
    if (f->picks)
      REQUIRE(send(cp, &live.picks, f->picks, f->picks_size));
    if (f->lamps_size)
      REQUIRE(
          patch(cp, live.fixed[LAMPS], f->lamps, f->lamps_at, f->lamps_size));
    if (f->places_size)
      REQUIRE(patch(cp, live.fixed[PLACES], f->places, f->places_at,
                    f->places_size));
    if (f->moved_size)
      REQUIRE(
          patch(cp, streams[STATIC].buf, f->moved, f->moved_at, f->moved_size));
    REQUIRE(upload(cp, PARTICLES, fx, fsize));
    if (f->rider_count)
      REQUIRE(upload_riders(cp, f));
    REQUIRE(keep_paths(cp, f->paths, &path_bytes));
    if (changed) {
      // A failed submission must never turn a retry into a cache hit.
      overlay_bytes = 0;
      if (out)
        ui_start = SDL_GetTicksNS();
      REQUIRE(upload(cp, OVERLAY, ui, usize));
      if (out)
        out->ui_record += SDL_GetTicksNS() - ui_start;
    }
    SDL_EndGPUCopyPass(cp);
  }
  Uint64 copied = out ? SDL_GetTicksNS() : 0;
  if (out) {
    out->upload = copied - acquired;
    out->ui_bytes = changed ? usize : 0;
    out->fx_bytes = fsize + path_bytes + 48 * f->rider_count + RIDER_PALETTE * f->detailed;
  }
  // Slot 1 persists across draws. Neither the mirror nor the translated
  // miniature sky uses the play area's projection: test every loose lamp.
  const bool sky = f->count && f->draw[0].sky_layer;
  if (live.fixed[LAMPS] && (reflect || sky)) {
    static const Uint32 all[COUNT(f->light_tiles)];
    SDL_PushGPUFragmentUniformData(cmd, 1, all, sizeof(all));
  }
  Uint32 mirror_passes = 0;
  if (reflect)
    REQUIRE(draw_mirror(cmd, f, &mirror_passes));
  SDL_PushGPUVertexUniformData(cmd, 0, f->view, sizeof(f->view));
  // Don't store/reload depth and resolve colour twice unless a visible
  // refractive material or UI blur actually samples the opaque scene.
  const bool need_opaque = f->behind.picture || f->blur;
  const bool lamps = range_map && f->behind.glow;
  static const float everywhere[] = {0, 0, 1, 1};
  const float *part = lamps ? everywhere : f->behind.part;
  const bool ranges = range_map && part[0] < part[2] && part[1] < part[3];
  const bool apart = ranges && range_apart(f);
  if (apart)
    REQUIRE(draw_range(cmd, f, part));
  // Lamps read the depth of the finished opaque scene, but not its colour.
  const bool split = need_opaque || lamps;
  // Swapchain images are write-only. Resolve the last pass straight to
  // the acquired image, except for readback, scaling or an incompatible
  // format. Single-sample multipass scenes still need a readable target.
  bool direct = !shot && !rgb4k && w == W && h == H && colour_format == swap_format &&
                (ms || (!sky && !split));
  SDL_GPUTexture *target = direct ? swap : resolved;
  if (out) {
    out->passes = 1 + sky + split + apart + mirror_passes;
    out->direct = direct;
    // Record the selected mode, including the fallback, not just mat_vsync.
    out->present_mode = current_mode == SDL_GPU_PRESENTMODE_IMMEDIATE ? 0
                        : current_mode == SDL_GPU_PRESENTMODE_VSYNC   ? 1
                                                                      : 2;
  }
  // A 3D sky is an independent scene. Keep its colour samples but clear
  // depth before the play area, including when multisampling is disabled.
  for (int layer = sky ? -1 : 0; layer <= (int)split; layer++) {
    const bool background = layer < 0, transparent = layer == 1;
    const bool final = !background && (transparent || !split);
    const bool resolve = ms && !background && (final || need_opaque);
    // Complete fog hides what is behind it, so that is not even drawn.
    const float *fog = f->atmosphere + 8;
    const bool hidden = live.fixed[LAMPS] && fog[3] >= 1.f;
    const SDL_FColor back = hidden ? (SDL_FColor){fog[0], fog[1], fog[2], 1}
                                   : (SDL_FColor){.03f, .034f, .055f, 1};
    SDL_GPUColorTargetInfo col = {
        .texture = ms ? ms : target,
        .load_op = transparent || (sky && !background) ? SDL_GPU_LOADOP_LOAD
                                                       : SDL_GPU_LOADOP_CLEAR,
        .store_op = resolve ? (final ? SDL_GPU_STOREOP_RESOLVE
                                     : SDL_GPU_STOREOP_RESOLVE_AND_STORE)
                            : SDL_GPU_STOREOP_STORE,
        .resolve_texture = resolve ? (final ? target : opaque) : NULL,
        .clear_color = back};
    SDL_GPUDepthStencilTargetInfo z = {
        .texture = depth,
        .clear_depth = 1,
        .load_op = transparent ? SDL_GPU_LOADOP_LOAD : SDL_GPU_LOADOP_CLEAR,
        .store_op = layer == 0 && split ? SDL_GPU_STOREOP_STORE
                                        : SDL_GPU_STOREOP_DONT_CARE,
        .stencil_load_op = SDL_GPU_LOADOP_DONT_CARE,
        .stencil_store_op = SDL_GPU_STOREOP_DONT_CARE};
    const bool measure = layer == 0 && ranges && !apart;
    SDL_GPUColorTargetInfo targets[] = {
        col,
        {.texture = ms ? range_ms : range_map,
         .load_op = SDL_GPU_LOADOP_CLEAR,
         .store_op = ms ? SDL_GPU_STOREOP_RESOLVE : SDL_GPU_STOREOP_STORE,
         .resolve_texture = ms ? range_map : NULL,
         .clear_color = {65504.f, 0, 0, 0}}};
    SDL_GPURenderPass *pass =
        SDL_BeginGPURenderPass(cmd, targets, measure ? 2 : 1, &z);
    REQUIRE(pass);
    const int set = (measure ? CAPTURE : 0) + (live.fixed[LAMPS] ? LIT : 0);
    if (live.fixed[LAMPS]) {
      bind_lamps(pass);
      if (!layer) {
        SDL_PushGPUFragmentUniformData(cmd, 1, f->light_tiles,
                                       sizeof(f->light_tiles));
        draw_crowd(cmd, pass, f, sets[CROWD + set]);
      }
    }
    draw_list(cmd, pass, f, sets[set],
              &(List){f->draw, f->count, f->opaque_count, streams[INDICES].buf,
                      streams[BLENDED].buf},
              background, !background && split ? transparent : -1, lamps);
    if (final && fsize) {
      SDL_BindGPUGraphicsPipeline(pass, pipelines[ALPHA]);
      bind_world(cmd, pass, f,
                 &(Draw){.normal = 1, .frames = 1, .mode = 5, .alpha = 1},
                 ALPHA);
      SDL_BindGPUVertexBuffers(
          pass, 0, &(SDL_GPUBufferBinding){streams[PARTICLES].buf, 0}, 1);
      SDL_DrawGPUPrimitives(pass, fsize / SCENE_STRIDE, 1, 0, 0);
    }
    if (final)
      draw_paths(cmd, pass, f->paths);
    if (final && f->rider_count && !f->fitting)
      draw_riders(cmd, pass, f);
    // The rig inspector alone draws additional quads over the 3D preview.
    // Bind the same UI buffer by byte offset, not via first_instance.
    for (int top = 0; final && usize && top <= (f->marks != 0); top++) {
      if (top)
        draw_riders(cmd, pass, f);
      if (out)
        ui_start = SDL_GetTicksNS();
      float sz[] = {W, H, 0, 0};
      SDL_PushGPUVertexUniformData(cmd, 0, sz, sizeof(sz));
      SDL_BindGPUGraphicsPipeline(pass, pipelines[UI]);
      SDL_GPUTexture *tiles = menu.pages[TILES].image;
      SDL_GPUTexture *avatars = menu.pages[AVATARS].image;
      SDL_GPUTexture *photo = menu.pages[PHOTO].image;
      SDL_GPUTextureSamplerBinding bindings[] = {
          {images[f->font], samplers[2]},
          {need_opaque ? opaque : images[0], samplers[2]},
          {tiles ? tiles : menu.empty, samplers[2]},
          {avatars ? avatars : menu.empty, samplers[2]},
          {photo ? photo : images[0], samplers[2]}};
      _Static_assert(COUNT(bindings) == UI_SAMPLERS, "UI sampler count");
      SDL_BindGPUFragmentSamplers(pass, 0, bindings, COUNT(bindings));
      Uint32 base = usize / 64 - f->marks;
      SDL_BindGPUVertexBuffers(
          pass, 0, &(SDL_GPUBufferBinding){streams[OVERLAY].buf, top ? base*64 : 0}, 1);
      SDL_DrawGPUPrimitives(pass, 4, top ? f->marks : base, 0, 0);
      if (out)
        out->ui_record += SDL_GetTicksNS() - ui_start;
    }
    if (final && f->rider_count && f->fitting && !f->marks)
      draw_riders(cmd, pass, f);
    SDL_EndGPURenderPass(pass);
    if (!ms && !layer && need_opaque)
      blit(cmd, resolved, opaque, W, H);
  }
  if (!direct)
    blit(cmd, resolved, swap, w, h);
  Uint64 recorded = out ? SDL_GetTicksNS() : 0;
  if (out)
    out->encode = recorded - copied;
  if (!shot && !rgb4k) {
    if (out && f->queue && !follow && pending < COUNT(outstanding)) {
      SDL_GPUFence *fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
      REQUIRE(fence);
      outstanding[pending].fence = fence;
      outstanding[pending++].sent = SDL_GetTicksNS();
    } else if (follow) {
      forget_last();
      REQUIRE(last_frame = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd));
    } else {
      REQUIRE(SDL_SubmitGPUCommandBuffer(cmd));
    }
    if (out)
      out->present = SDL_GetTicksNS() - recorded;
    if (changed)
      remember_overlay(ui, usize);
    if (out)
      out->submit = SDL_GetTicksNS() - recorded;
    return 1;
  }
  SDL_GPUTransferBuffer *readback = transfer(W * H * 4, true);
  REQUIRE(readback);
  SDL_GPUCopyPass *cp = SDL_BeginGPUCopyPass(cmd);
  REQUIRE(cp);
  SDL_DownloadFromGPUTexture(
      cp, &(SDL_GPUTextureRegion){.texture = resolved, .w = W, .h = H, .d = 1},
      &(SDL_GPUTextureTransferInfo){.transfer_buffer = readback});
  SDL_EndGPUCopyPass(cp);
  Uint64 submitting = out ? SDL_GetTicksNS() : 0;
  SDL_GPUFence *fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
  REQUIRE(fence);
  Uint64 submitted = out ? SDL_GetTicksNS() : 0;
  REQUIRE(SDL_WaitForGPUFences(dev, true, &fence, 1));
  if (out) {
    out->present = submitted - submitting;
    out->readback_wait = SDL_GetTicksNS() - submitted;
  }
  if (changed)
    remember_overlay(ui, usize);
  SDL_ReleaseGPUFence(dev, fence);
  void *pixels = SDL_MapGPUTransferBuffer(dev, readback, false);
  REQUIRE(pixels);
  SDL_PixelFormat format = colour_format == BGRA ? SDL_PIXELFORMAT_BGRA32
                                                 : SDL_PIXELFORMAT_RGBA32;
  bool ok;
  if (rgb4k) {
    // Copy out of the transient GPU mapping, dropping the renderer's alpha.
    // The worker owns ordinary RGB bytes, never a GPU or SDL window handle.
    ok = photo_mode && W == 3840 && H == 2160 &&
         SDL_ConvertPixels(W, H, format, pixels, W * 4, SDL_PIXELFORMAT_RGB24,
                           rgb4k, W * 3);
  } else {
    SDL_Surface *surf = SDL_CreateSurfaceFrom(W, H, format, pixels, 4 * W);
    ok = surf && SDL_SavePNG(surf, shot);
    if (surf)
      SDL_DestroySurface(surf);
  }
  SDL_UnmapGPUTransferBuffer(dev, readback);
  SDL_ReleaseGPUTransferBuffer(dev, readback);
  if (out)
    out->submit = SDL_GetTicksNS() - recorded;
  REQUIRE(ok);
  return 1;
}
// Called only on the single photo writer. Verify the encoded master and
// make its contact sheet tile before the directory is published.
int photo_save(Uint8 *pixels, const char *path, const char *preview) {
  png_image master = {.version = PNG_IMAGE_VERSION, .width = 3840,
                      .height = 2160, .format = PNG_FORMAT_RGB,
                      .flags = PNG_IMAGE_FLAG_FAST};
  if (!png_image_write_to_file(&master, path, 0, pixels, 0, NULL))
    return 0;
  // Decode into the same allocation, not a second UHD buffer.
  png_image check = {.version = PNG_IMAGE_VERSION};
  if (!png_image_begin_read_from_file(&check, path))
    return 0;
  if (check.width != 3840 || check.height != 2160) {
    png_image_free(&check);
    return 0;
  }
  check.format = PNG_FORMAT_RGB;
  if (!png_image_finish_read(&check, NULL, pixels, 0, NULL))
    return 0;
  SDL_Surface *image = SDL_CreateSurfaceFrom(3840, 2160, SDL_PIXELFORMAT_RGB24,
                                            pixels, 3840 * 3);
  if (!image)
    return 0;
  SDL_Surface *tile = SDL_ScaleSurface(image, 384, 216, SDL_SCALEMODE_LINEAR);
  SDL_DestroySurface(image);
  if (!tile)
    return 0;
  png_image small = {.version = PNG_IMAGE_VERSION, .width = 384,
                     .height = 216, .format = PNG_FORMAT_RGB,
                     .flags = PNG_IMAGE_FLAG_FAST};
  int ok = png_image_write_to_file(&small, preview, 0, tile->pixels, tile->pitch, NULL);
  SDL_DestroySurface(tile);
  return ok;
}
// Photo mode uses the browser's otherwise idle single-photo texture.
int photo_thumbnail(const char *path) {
  png_image src = {.version = PNG_IMAGE_VERSION};
  if (!png_image_begin_read_from_file(&src, path))
    return 0;
  src.format = PNG_FORMAT_RGBA;
  Uint8 *pixels = src.width == 384 && src.height == 216
      ? SDL_malloc(384 * 216 * 4) : NULL;
  if (!pixels) {
    png_image_free(&src);
    return 0;
  }
  int ok = png_image_finish_read(&src, NULL, pixels, 0, NULL) &&
           gpu_menu_image(PHOTO * MENU_LAYERS, 384, 216, pixels, 384 * 216 * 4);
  SDL_free(pixels);
  return ok;
}
// Mouse coordinates are in window points, while the 16:9 preview can be
// letterboxed inside a high-DPI drawable. Use the same rectangle as blit().
void photo_pointer(float *x, float *y) {
  int pw, ph, ww, wh;
  if (!SDL_GetWindowSizeInPixels(win, &pw, &ph) ||
      !SDL_GetWindowSize(win, &ww, &wh) || ww <= 0 || wh <= 0) {
    *x = *y = -1;
    return;
  }
  int unit = SDL_max(1, SDL_min(pw / 16, ph / 9));
  *x = (*x * pw / ww - (pw - 16 * unit) / 2) * W / (16 * unit);
  *y = (*y * ph / wh - (ph - 9 * unit) / 2) * H / (9 * unit);
}
// A full-screen browser has its own opaque backdrop. Reuse the ordinary
// submission, upload and presentation path without any hidden scene draws.
int gpu_menu_frame(Uint32 font, int vsync, int queue, const void *ui,
                   Uint32 bytes, Driver *out, const void *preview,
                   const void *palettes, Uint32 equipped, Uint32 marks) {
  REQUIRE(!marks || (preview && marks <= bytes/64));
  static const Path empty[PATHS] = {0};
  const Frame f = {.font = font,
                   .vsync = vsync,
                   .queue = queue,
                   .paths = empty,
                   .riders = preview,
                   .palettes = palettes,
                   .equipped = equipped,
                   .marks = marks,
                   .rider_count = preview != NULL,
                   .detailed = preview != NULL,
                   .fitting = preview != NULL};
  return gpu_render(&f, NULL, 0, NULL, 0, ui, bytes, NULL, NULL, out);
}
// Every pad is open, one is played with: the one last touched. A docked Deck
// has its own controls beside the pad on the couch. Never poll live axes here:
// the event timestamp determines which simulation tick first sees a change.
static bool gamepads_enabled;
static SDL_Gamepad *gamepads[8];
static SDL_Gamepad *gamepad;
static SDL_JoystickID gamepad_id;
static bool gamepad_news; // tell the game which pad it is now
static SDL_Event gamepad_first; // what made another pad the active one
static bool gamepad_waiting;

static SDL_Gamepad **gamepad_slot(SDL_JoystickID id) {
  for (unsigned i = 0; i < COUNT(gamepads); i++)
    if (id ? gamepads[i] && SDL_GetGamepadID(gamepads[i]) == id : !gamepads[i])
      return &gamepads[i];
  return NULL;
}
static void use_gamepad(SDL_Gamepad *pad) {
  gamepad = pad;
  gamepad_id = pad ? SDL_GetGamepadID(pad) : 0;
  gamepad_news = pad != NULL;
}
static void open_gamepad(SDL_JoystickID id) {
  SDL_Gamepad **slot = gamepad_slot(0);
  if (gamepad_slot(id) || !slot)
    return;
  *slot = SDL_OpenGamepad(id);
  if (!*slot)
    fprintf(stderr, "gamepad: %s\n", SDL_GetError());
  else if (!gamepad)
    use_gamepad(*slot);
}
static void drop_gamepad(SDL_Gamepad **slot) {
  const bool active = *slot == gamepad;
  SDL_CloseGamepad(*slot);
  *slot = NULL;
  if (!active)
    return;
  use_gamepad(NULL);
  for (unsigned i = 0; i < COUNT(gamepads) && !gamepad; i++)
    if (gamepads[i] && SDL_GamepadConnected(gamepads[i]))
      use_gamepad(gamepads[i]);
}
// A press or a firm push on another pad moves play to it.
static bool other_gamepad(const SDL_Event *e, SDL_JoystickID which, bool meant) {
  if (which == gamepad_id)
    return false;
  SDL_Gamepad **slot = meant ? gamepad_slot(which) : NULL;
  if (slot) {
    use_gamepad(*slot);
    gamepad_first = *e;
    gamepad_waiting = true;
  }
  return true;
}
// The names printed on it: 0 Xbox, 1 PlayStation, 2 Nintendo, 3 Steam Deck.
// Behind Steam Input SDL still reports the real controller's type.
static int gamepad_style(void) {
  switch (SDL_GetGamepadType(gamepad)) {
  case SDL_GAMEPAD_TYPE_PS3:
  case SDL_GAMEPAD_TYPE_PS4:
  case SDL_GAMEPAD_TYPE_PS5:
    return 1;
  case SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO:
  case SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_LEFT:
  case SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_RIGHT:
  case SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_PAIR:
    return 2;
  default:
    break;
  }
  const Uint16 product = SDL_GetGamepadProduct(gamepad);
  return SDL_GetGamepadVendor(gamepad) == 0x28de &&
                 (product == 0x1205 || steam_deck())
             ? 3
             : 0;
}
int gpu_gamepad_init(void) {
  // SDL also sends GAMEPAD_ADDED for devices present at initialization.
  REQUIRE(SDL_InitSubSystem(SDL_INIT_GAMEPAD));
  gamepads_enabled = true;
  return 1;
}
static void close_gamepads(void) {
  use_gamepad(NULL);
  for (unsigned i = 0; i < COUNT(gamepads); i++) {
    if (gamepads[i])
      SDL_CloseGamepad(gamepads[i]);
    gamepads[i] = NULL;
  }
  gamepad_waiting = false;
  gamepads_enabled = false;
}
// Steam's keyboard, for one line of text. It types like a real one. Returns 0
// where there is none; people there have a keyboard in front of them.
int gpu_keyboard(int show, float x, float y, float w, float h) {
  if (!steam_screen())
    return 0;
  if (!show)
    return SDL_OpenURL("steam://close/keyboard");
  int ww, wh;
  SDL_GetWindowSize(win, &ww, &wh);
  const float sx = ww / (float)SDL_max(W, 1), sy = wh / (float)SDL_max(H, 1);
  char url[128];
  SDL_snprintf(url, sizeof(url),
               "steam://open/keyboard?XPosition=%d&YPosition=%d&Width=%d&Height=%d&Mode=0",
               (int)(x * sx), (int)(y * sy), (int)(w * sx), (int)(h * sy));
  return SDL_OpenURL(url);
}
// The player's own browser, for World of Surf's pages and nothing else.
int gpu_browse(const char *url) {
  static const char ours[] = "https://proto.bar/";
  return !SDL_strncmp(url, ours, sizeof(ours) - 1) && SDL_OpenURL(url);
}
int gpu_steam(void) { return steam_screen(); }
void gpu_pointer(int show) {
  if (show)
    SDL_ShowCursor();
  else
    SDL_HideCursor();
}
void gpu_close(void) {
  close_gamepads();
  if (dev) {
    give_back();
    gpu_abort();
    SDL_WaitForGPUIdle(dev);
    forget_last();
    retire(false, NULL);
    for (unsigned i = 0; i < BUFFERS; i++)
      release_stream(&streams[i]);
    release_live(&live);
    for (int i = 0; i < PATHS; i++) {
      if (paths[i].points.buf)
        SDL_ReleaseGPUBuffer(dev, paths[i].points.buf);
      if (paths[i].picks.buf)
        SDL_ReleaseGPUBuffer(dev, paths[i].picks.buf);
    }
    memset(paths, 0, sizeof(paths));
    if (courier)
      SDL_ReleaseGPUTransferBuffer(dev, courier);
    courier = NULL;
    release_menu();
    // images[] contains borrowed references, owned and released by Video.
    SDL_GPUTexture *targets[] = {ms,       depth,     opaque,     resolved,
                                 range_ms, range_map, range_depth};
    for (unsigned i = 0; i < COUNT(targets); i++)
      if (targets[i])
        SDL_ReleaseGPUTexture(dev, targets[i]);
    release_mirror();
    for (unsigned i = 0; i < COUNT(samplers); i++)
      if (samplers[i])
        SDL_ReleaseGPUSampler(dev, samplers[i]);
    close_rider();
    release_pipelines();
    SDL_ReleaseWindowFromGPUDevice(dev, win);
    SDL_DestroyGPUDevice(dev);
  }
  SDL_DestroyWindow(win);
  SDL_Quit();
  dev = NULL;
  win = NULL;
  ms = depth = opaque = resolved = range_ms = range_map = range_depth = NULL;
  copies = NULL;
  loading = NULL;
  memset(images, 0, sizeof(images));
  memset(samplers, 0, sizeof(samplers));
  memset(streams, 0, sizeof(streams));
  overlay_bytes = 0;
  current_vsync = -1;
}
// Bake the three WOS faces once. Each cell has a gutter for filtering.
typedef struct {
  float u, v, w, h, x, y, advance;
} Glyph;
int gpu_fonts(Glyph *glyphs, Uint32 count, Uint8 *bitmap, Uint32 width,
              Uint32 height, const Shader *fonts) {
  FT_Library ft;
  REQUIRE(!FT_Init_FreeType(&ft));
  // Built-in WOS fonts, hinted once per physical pixel size. Pack only
  // meter symbols at large sizes, not a full ASCII alphabet per digit row.
  // The labels of lines in the world need letters at 16, 32 and 48 pixels.
  FT_Face faces[3] = {0};
  bool ok = false;
  for (int i = 0; i < 3; ++i)
    if (FT_New_Memory_Face(ft, fonts[i].code, fonts[i].len, 0, &faces[i]))
      goto done;
  Uint32 x = 1, y = 1, row_height = 0;
  for (Uint32 i = 0; i < count / 96; ++i) {
    int role = i < 27 ? 0 : i < 42 ? 1 : 2;
    int px = role == 0 ? 12 + i : role == 1 ? 14 + i - 27 : 16 + i - 42;
    FT_Face face = faces[role];
    if (FT_Set_Pixel_Sizes(face, 0, px))
      goto done;
    for (int ch = 32; ch <= 126; ++ch) {
      if (role == 2 && (px > 48 || px % 16) && !strchr(" +-0123456789", ch))
        continue;
      if (FT_Load_Char(face, ch, FT_LOAD_RENDER | FT_LOAD_TARGET_LIGHT))
        goto done;
      FT_GlyphSlot g = face->glyph;
      FT_Bitmap b = g->bitmap;
      Uint32 idx = i * 96 + ch - 32;
      if (x + b.width + 1 > width) {
        x = 1;
        y += row_height + 2;
        row_height = 0;
      }
      if (idx >= count || x + b.width >= width || y + b.rows >= height)
        goto done;
      glyphs[idx] = (Glyph){x,
                            y,
                            b.width,
                            b.rows,
                            g->bitmap_left,
                            -g->bitmap_top,
                            g->advance.x / 64.f};
      for (unsigned row = 0; row < b.rows; row++)
        memcpy(bitmap + (y + row) * width + x, b.buffer + row * b.pitch,
               b.width);
      x += b.width + 2;
      if (b.rows > row_height)
        row_height = b.rows;
    }
  }
  ok = true;
done:
  for (int i = 0; i < 3; ++i)
    if (faces[i])
      FT_Done_Face(faces[i]);
  FT_Done_FreeType(ft);
  return ok;
}
typedef struct {
  int type, key, ctrl, clicks;
  float x, y, dx, dy;
  char text[64];
  Uint64 timestamp;
  Uint32 device; // SDL's number for the mouse or keyboard, 0 if unknown
} Event;
// Model name only. SDL knows no serial numbers.
int gpu_device(int keyboard, Uint32 id, char *out, int size) {
  const char *name =
      keyboard ? SDL_GetKeyboardNameForID(id) : SDL_GetMouseNameForID(id);
  SDL_strlcpy(out, name ? name : "", size);
  return name != NULL;
}
_Static_assert(sizeof(Event) == 112, "video::Event");
Uint64 gpu_ticks_ns(void) { return SDL_GetTicksNS(); }
void gpu_focus(int console) {
  SDL_SetWindowRelativeMouseMode(win, !console);
  if (console)
    SDL_StartTextInput(win);
  else
    SDL_StopTextInput(win);
}
int gpu_copy(const char *text) { return SDL_SetClipboardText(text); }
int gpu_paste(char *dest, int n) {
  char *t = SDL_GetClipboardText();
  if (!t)
    return 0;
  SDL_strlcpy(dest, t, n);
  SDL_free(t);
  return 1;
}
void gpu_cursor(int edge) {
  if (!win)
    return;
  static SDL_Cursor *cursors[33];
  int id = SDL_SYSTEM_CURSOR_DEFAULT;
  switch (edge) {
  case 1:
  case 2:
    id = SDL_SYSTEM_CURSOR_EW_RESIZE;
    break;
  case 4:
  case 8:
    id = SDL_SYSTEM_CURSOR_NS_RESIZE;
    break;
  case 5:
  case 10:
    id = SDL_SYSTEM_CURSOR_NWSE_RESIZE;
    break;
  case 6:
  case 9:
    id = SDL_SYSTEM_CURSOR_NESW_RESIZE;
    break;
  case 16:
    id = SDL_SYSTEM_CURSOR_MOVE;
    break;
  case 32:
    id = SDL_SYSTEM_CURSOR_POINTER;
    break;
  }
  if (id >= 0 && id < 33) {
    if (!cursors[id])
      cursors[id] = SDL_CreateSystemCursor(id);
    if (cursors[id])
      SDL_SetCursor(cursors[id]);
  }
}
// Alt+Enter switches between borderless fullscreen and a window. The game gets
// neither the press nor its release, so Enter does nothing else.
static bool fullscreen_key(const SDL_KeyboardEvent *key) {
  static bool held[2];
  const bool pad = key->scancode == SDL_SCANCODE_KP_ENTER;
  if (!pad && key->scancode != SDL_SCANCODE_RETURN)
    return false;
  if (key->down && !key->repeat)
    held[pad] = (key->mod & SDL_KMOD_ALT) != 0;
  if (!held[pad])
    return false;
  if (!key->down)
    held[pad] = false;
  else if (!key->repeat &&
           !SDL_SetWindowFullscreen(
               win, !(SDL_GetWindowFlags(win) & SDL_WINDOW_FULLSCREEN)))
    fprintf(stderr, "Alt+Enter: %s\n", SDL_GetError());
  return true;
}
int gpu_event(Event *out) {
  SDL_Event e;
  for (;;) {
    if (gamepad_news) {
      gamepad_news = false;
      *out = (Event){.type = 15,
                     .key = gamepad_style(),
                     .timestamp = gamepad_waiting ? gamepad_first.common.timestamp
                                                  : SDL_GetTicksNS()};
      const char *name = SDL_GetGamepadName(gamepad);
      SDL_strlcpy(out->text, name ? name : "Controller", sizeof(out->text));
      return 1;
    }
    if (gamepad_waiting) {
      e = gamepad_first;
      gamepad_waiting = false;
    } else if (!SDL_PollEvent(&e))
      break;
    *out = (Event){.timestamp = e.common.timestamp};
    out->ctrl = ((SDL_GetModState() & SDL_KMOD_CTRL) != 0) |
                (((SDL_GetModState() & SDL_KMOD_SHIFT) != 0) << 1);
    switch (e.type) {
    case SDL_EVENT_QUIT:
    case SDL_EVENT_WINDOW_CLOSE_REQUESTED:
      out->type = 1;
      break;
    case SDL_EVENT_KEY_DOWN:
    case SDL_EVENT_KEY_UP:
      if (fullscreen_key(&e.key))
        continue;
      out->type = e.key.down ? 2 : 3;
      out->key = e.key.scancode;
      out->clicks = e.key.repeat;
      out->device = e.key.which;
      SDL_strlcpy(out->text, SDL_GetScancodeName(e.key.scancode),
                  sizeof(out->text));
      break;
    case SDL_EVENT_TEXT_INPUT:
      out->type = 4;
      SDL_strlcpy(out->text, e.text.text, sizeof(out->text));
      break;
    case SDL_EVENT_MOUSE_MOTION:
      out->type = 5;
      out->x = e.motion.x;
      out->y = e.motion.y;
      out->dx = e.motion.xrel;
      out->dy = e.motion.yrel;
      out->device = e.motion.which;
      break;
    case SDL_EVENT_MOUSE_BUTTON_DOWN:
    case SDL_EVENT_MOUSE_BUTTON_UP:
      out->type = e.button.down ? 6 : 7;
      out->key = e.button.button;
      out->clicks = e.button.clicks;
      out->device = e.button.which;
      out->x = e.button.x;
      out->y = e.button.y;
      break;
    case SDL_EVENT_MOUSE_WHEEL:
      out->type = 8;
      out->dy = e.wheel.y;
      out->device = e.wheel.which;
      break;
    case SDL_EVENT_WINDOW_FOCUS_LOST:
      out->type = 9;
      break;
    case SDL_EVENT_WINDOW_FOCUS_GAINED:
      out->type = 10;
      break;
    case SDL_EVENT_GAMEPAD_ADDED:
      if (gamepads_enabled)
        open_gamepad(e.gdevice.which);
      continue;
    case SDL_EVENT_GAMEPAD_AXIS_MOTION:
      if (e.gaxis.axis > SDL_GAMEPAD_AXIS_RIGHT_TRIGGER ||
          other_gamepad(&e, e.gaxis.which, SDL_abs(e.gaxis.value) > 16000))
        continue;
      out->type = 11;
      out->key = e.gaxis.axis; // left x/y, right x/y, triggers
      out->dx = e.gaxis.value;
      break;
    case SDL_EVENT_GAMEPAD_BUTTON_DOWN:
    case SDL_EVENT_GAMEPAD_BUTTON_UP:
      // The middle button belongs to Steam or the system.
      if (e.gbutton.button >= SDL_GAMEPAD_BUTTON_COUNT ||
          e.gbutton.button == SDL_GAMEPAD_BUTTON_GUIDE ||
          other_gamepad(&e, e.gbutton.which, e.gbutton.down))
        continue;
      out->type = e.gbutton.down ? 12 : 13;
      out->key = e.gbutton.button;
      break;
    case SDL_EVENT_GAMEPAD_REMOVED: {
      SDL_Gamepad **slot = gamepad_slot(e.gdevice.which);
      if (!slot)
        continue;
      const bool active = *slot == gamepad;
      drop_gamepad(slot);
      if (!active)
        continue;
      out->type = 14;
      break;
    }
    case SDL_EVENT_GAMEPAD_REMAPPED:
    case SDL_EVENT_GAMEPAD_STEAM_HANDLE_UPDATED:
      // Steam swapped the controller behind its virtual one, or its layout.
      gamepad_news |= gamepad && e.gdevice.which == gamepad_id;
      continue;
    default:
      continue;
    }
    if (out->type >= 5 && out->type <= 7) {
      int w, h;
      SDL_GetWindowSize(win, &w, &h);
      out->x *= W / (float)SDL_max(w, 1);
      out->y *= H / (float)SDL_max(h, 1);
    }
    return 1;
  }
  // Fall back only after draining the queue, so an unplug never cancels
  // earlier input when its removal event is available.
  if (gamepad && !SDL_GamepadConnected(gamepad)) {
    *out = (Event){.type = 14, .timestamp = SDL_GetTicksNS()};
    drop_gamepad(gamepad_slot(gamepad_id));
    return 1;
  }
  return 0;
}
