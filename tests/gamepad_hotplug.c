// SPDX-License-Identifier: GPL-2.0-or-later
// Headless acceptance for the SDL -> engine event boundary (no GPU/window).
// cc -O2 tests/gamepad_hotplug.c -I/usr/include/freetype2 -lSDL3 -lfreetype -lm -o target/pad
// ./queue.sh nice -n19 unshare -cn env SDL_VIDEODRIVER=dummy target/pad
#include "../gpu.c"
#include <assert.h>

#ifdef NDEBUG
#error Must enable assertions
#endif

static SDL_Joystick *attach(void) {
  SDL_VirtualJoystickDesc d;
  SDL_INIT_INTERFACE(&d);
  d.type = SDL_JOYSTICK_TYPE_GAMEPAD;
  d.name = "Headless practice controller";
  d.naxes = SDL_GAMEPAD_AXIS_COUNT;
  d.nbuttons = SDL_GAMEPAD_BUTTON_COUNT;
  SDL_JoystickID id = SDL_AttachVirtualJoystick(&d);
  assert(id != 0 && SDL_IsGamepad(id));
  SDL_Joystick *stick = SDL_OpenJoystick(id);
  assert(stick);
  return stick;
}

// SDL can publish the initial axis value twice, once for synchronization and
// once for motion. Check one-for-one forwarding of actual events, not calls
// to SDL_SetJoystickVirtualAxis. Do not count events from the other device.
static SDL_JoystickID active;
static int axis_id, axis_value;
static SDL_AtomicInt axis_samples;
static bool SDLCALL watch(void *unused, SDL_Event *e) {
  (void)unused;
  if (e->type == SDL_EVENT_GAMEPAD_AXIS_MOTION && e->gaxis.which == active &&
      e->gaxis.axis == axis_id && e->gaxis.value == axis_value)
    SDL_AddAtomicInt(&axis_samples, 1);
  return true;
}

static int observe(int kind, int key, int value) {
  int seen = 0;
  Event e;
  SDL_UpdateJoysticks();
  while (gpu_event(&e)) {
    if (e.type == kind && (key < 0 || e.key == key) && (kind != 11 || e.dx == value)) {
      assert(e.timestamp && e.timestamp <= SDL_GetTicksNS());
      ++seen;
    }
  }
  return seen;
}

static void axis_sample(SDL_Joystick *stick, int axis, int value) {
  active = SDL_GetJoystickID(stick);
  axis_id = axis;
  axis_value = value;
  SDL_SetAtomicInt(&axis_samples, 0);
  assert(SDL_AddEventWatch(watch, NULL));
  assert(SDL_SetJoystickVirtualAxis(stick, axis, value));
  int forwarded = observe(11, axis, value);
  SDL_RemoveEventWatch(watch, NULL);
  assert(forwarded > 0 && forwarded == SDL_GetAtomicInt(&axis_samples));
}

static void detach(SDL_Joystick *stick) {
  SDL_JoystickID id = SDL_GetJoystickID(stick);
  SDL_CloseJoystick(stick);
  assert(SDL_DetachVirtualJoystick(id));
}

int main(void) {
  SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, "1");
  assert(SDL_Init(SDL_INIT_EVENTS));
  assert(gpu_gamepad_init());
  int count;
  SDL_free(SDL_GetGamepads(&count));
  if (count) {
    fprintf(stderr, "Skipped: disconnect physical controllers first\n");
    SDL_Quit();
    return 77;
  }
  SDL_Joystick *first = attach();
  observe(-1, -1, 0);
  SDL_Joystick *second = attach();
  observe(-1, -1, 0);
  assert(SDL_SetJoystickVirtualAxis(second, 0, 21000));
  assert(!observe(11, 0, 21000));
  for (int axis = 0; axis < 4; ++axis) {
    int test = axis % 2 ? -21234 : 16009;
    axis_sample(first, axis, test);
  }
  for (int button = 0; button < 2; ++button) {
    assert(SDL_SetJoystickVirtualButton(first, button, true));
    assert(observe(12, button, 0) == 1);
    assert(SDL_SetJoystickVirtualButton(first, button, false));
    assert(observe(13, button, 0) == 1);
  }
  assert(SDL_SetJoystickVirtualButton(first, 0, true));
  assert(observe(12, 0, 0) == 1);
  detach(first);
  assert(observe(14, -1, 0) == 1);
  axis_sample(second, 0, -20000);
  detach(second);
  assert(observe(14, -1, 0) == 1);
  assert(!observe(14, -1, 0));
  SDL_Quit();
  puts("PASS SDL virtual controller: axis signs, buttons, held disconnect, handover");
}
