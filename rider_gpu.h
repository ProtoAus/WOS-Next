// SPDX-License-Identifier: GPL-2.0-or-later
// Internal to gpu.c. Resources survive level swaps; offline play without
// visiting the Rider page allocates no geometry or pipelines for this model.
enum { RIDER_PALETTE = 19 * 32, RIDER_LIMIT = 36 };
static struct {
  SDL_GPUGraphicsPipeline *pipe;
  Stream vertices, indices, rig, instances, palettes, gear;
  const void *equipment;
  Uint32 equipment_bytes;
  Uint32 near_count, total;
  const Uint8 *asset;
  Uint32 size;
  bool ready;
} rider;

static int rider_pipeline(void) {
  if (rider.pipe)
    return 1;
  SDL_GPUShader *v = shader(21, true, 0, 1, 1);
  SDL_GPUShader *f = shader(22, false, 0, 0, 0);
  const SDL_GPUVertexBufferDescription slots[] = {
      {.slot = 0, .pitch = 12},
      {.slot = 1, .pitch = 48, .input_rate = SDL_GPU_VERTEXINPUTRATE_INSTANCE}};
  const SDL_GPUVertexAttribute attrs[] = {
      {.location = 0, .format = SDL_GPU_VERTEXELEMENTFORMAT_SHORT4},
      {.location = 1, .format = SDL_GPU_VERTEXELEMENTFORMAT_BYTE4, .offset = 8},
      {.location = 2,
       .buffer_slot = 1,
       .format = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4},
      {.location = 3,
       .buffer_slot = 1,
       .format = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4,
       .offset = 16},
      {.location = 4,
       .buffer_slot = 1,
       .format = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4,
       .offset = 32}};
  const SDL_GPUColorTargetDescription target = {.format = colour_format};
  if (v && f)
    rider.pipe = SDL_CreateGPUGraphicsPipeline(
        dev, &(SDL_GPUGraphicsPipelineCreateInfo){
                 .vertex_shader = v,
                 .fragment_shader = f,
                 .vertex_input_state = {.vertex_buffer_descriptions = slots,
                                        .num_vertex_buffers = COUNT(slots),
                                        .vertex_attributes = attrs,
                                        .num_vertex_attributes = COUNT(attrs)},
                 .primitive_type = SDL_GPU_PRIMITIVETYPE_TRIANGLELIST,
                 .rasterizer_state = {.cull_mode = SDL_GPU_CULLMODE_BACK,
                                      .front_face = SDL_GPU_FRONTFACE_CLOCKWISE,
                                      .enable_depth_clip = true},
                 .multisample_state = {.sample_count = samples},
                 .depth_stencil_state = {.compare_op = SDL_GPU_COMPAREOP_LESS,
                                         .enable_depth_test = true,
                                         .enable_depth_write = true},
                 .target_info = {.color_target_descriptions = &target,
                                 .num_color_targets = 1,
                                 .depth_stencil_format = DEPTH,
                                 .has_depth_stencil_target = true}});
  if (v)
    SDL_ReleaseGPUShader(dev, v);
  if (f)
    SDL_ReleaseGPUShader(dev, f);
  REQUIRE(rider.pipe);
  return 1;
}

static int upload_rider_mesh(SDL_GPUCopyPass *pass) {
  const Uint8 *b = rider.asset;
  REQUIRE(rider.size >= 16 && !memcmp(b, "WOR1", 4));
  Uint32 head[3];
  memcpy(head, b + 4, sizeof(head));
  const Uint32 vb = head[0] * 12, ib = head[2] * 2, rig = 35 * 17 * 32;
  REQUIRE(head[0] == 2864 && head[1] == 3948 && head[2] == 4524 &&
          16 + vb + ib + rig == rider.size);
  rider.near_count = head[1];
  rider.total = head[2];
  REQUIRE(
      stream_for(&rider.vertices, SDL_GPU_BUFFERUSAGE_VERTEX, vb) &&
      stream_for(&rider.indices, SDL_GPU_BUFFERUSAGE_INDEX, ib) &&
      stream_for(&rider.rig, SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ, rig) &&
      stream_for(&rider.palettes, SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ,
                 RIDER_PALETTE * RIDER_LIMIT) &&
      stream_for(&rider.gear, SDL_GPU_BUFFERUSAGE_VERTEX,
                 rider.equipment_bytes) &&
      stream_for(&rider.instances, SDL_GPU_BUFFERUSAGE_VERTEX,
                 RIDER_LIMIT * 48));
  REQUIRE(send(pass, &rider.vertices, b + 16, vb) &&
          send(pass, &rider.indices, b + 16 + vb, ib) &&
          send(pass, &rider.rig, b + 16 + vb + ib, rig) &&
          send(pass, &rider.gear, rider.equipment, rider.equipment_bytes));
  Stream *immutable[] = {&rider.vertices, &rider.indices, &rider.rig,
                         &rider.gear};
  for (size_t i = 0; i < COUNT(immutable); i++) {
    SDL_ReleaseGPUTransferBuffer(dev, immutable[i]->upload);
    immutable[i]->upload = NULL;
  }
  rider.ready = true;
  return 1;
}

static int upload_riders(SDL_GPUCopyPass *pass, const Frame *frame) {
  REQUIRE(frame->rider_count <= RIDER_LIMIT &&
          frame->detailed <= frame->rider_count &&
          frame->equipped <= frame->detailed);
  if (!rider.ready)
    REQUIRE(rider_pipeline() && upload_rider_mesh(pass));
  return send(pass, &rider.instances, frame->riders, frame->rider_count * 48) &&
         send(pass, &rider.palettes, frame->palettes,
              frame->detailed * RIDER_PALETTE);
}

static void draw_riders(SDL_GPUCommandBuffer *cmd, SDL_GPURenderPass *pass,
                        const Frame *f) {
  SDL_BindGPUGraphicsPipeline(pass, rider.pipe);
  SDL_PushGPUVertexUniformData(cmd, 0, f->view, sizeof(f->view));
  SDL_BindGPUIndexBuffer(pass, &(SDL_GPUBufferBinding){rider.indices.buf, 0},
                         SDL_GPU_INDEXELEMENTSIZE_16BIT);
  SDL_GPUBufferBinding inputs[] = {{rider.vertices.buf, 0},
                                   {rider.instances.buf, 0}};
  SDL_BindGPUVertexBuffers(pass, 0, inputs, 2);
  if (f->detailed) {
    SDL_BindGPUVertexStorageBuffers(pass, 0, &rider.palettes.buf, 1);
    SDL_DrawGPUIndexedPrimitives(pass, rider.near_count, f->detailed, 0, 0, 0);
    if (f->equipped) {
      SDL_BindGPUVertexBuffers(pass, 0,
                               &(SDL_GPUBufferBinding){rider.gear.buf, 0}, 1);
      SDL_DrawGPUPrimitives(pass, rider.equipment_bytes / 12, f->equipped, 0,
                            0);
    }
  }
  if (f->detailed < f->rider_count) {
    SDL_BindGPUVertexStorageBuffers(pass, 0, &rider.rig.buf, 1);
    inputs[1].offset = f->detailed * 48;
    SDL_BindGPUVertexBuffers(pass, 0, inputs, 2);
    SDL_DrawGPUIndexedPrimitives(pass, rider.total - rider.near_count,
                                 f->rider_count - f->detailed, rider.near_count,
                                 0, 0);
  }
}

static void close_rider(void) {
  if (rider.pipe)
    SDL_ReleaseGPUGraphicsPipeline(dev, rider.pipe);
  release_stream(&rider.vertices);
  release_stream(&rider.indices);
  release_stream(&rider.rig);
  release_stream(&rider.instances);
  release_stream(&rider.palettes);
  release_stream(&rider.gear);
  memset(&rider, 0, sizeof rider);
}
