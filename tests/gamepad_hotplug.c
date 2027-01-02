// SPDX-License-Identifier: GPL-2.0-or-later
// Headless acceptance for the SDL -> engine event boundary (no GPU/window).
// cc -O2 tests/gamepad_hotplug.c -I/usr/include/freetype2 -lSDL3 -lfreetype -lpng -lm -o target/pad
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
    if (e.type == kind && (key < 0 || e.key == key) &&
        (kind != 11 || e.dx == value)) {
      assert(e.timestamp && e.timestamp <= SDL_GetTicksNS());
      assert(kind != 15 || e.text[0]); // it has a name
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
  assert(observe(15, 0, 0) == 1);
  SDL_Joystick *second = attach();
  assert(!observe(15, -1, 0)); // open, but not played with
  // A thumb resting on the other one changes nothing.
  assert(SDL_SetJoystickVirtualAxis(second, 0, 9000));
  assert(!observe(11, 0, 9000));
  for (int axis = 0; axis < SDL_GAMEPAD_AXIS_COUNT; ++axis) {
    // SDL maps the whole way of a trigger to 0..32767: only the end is equal.
    int test = axis > 3 ? SDL_JOYSTICK_AXIS_MAX : axis % 2 ? -21234 : 16009;
    axis_sample(first, axis, test);
  }
  for (int button = 0; button < SDL_GAMEPAD_BUTTON_COUNT; ++button) {
    // The middle one is Steam's.
    const int seen = button != SDL_GAMEPAD_BUTTON_GUIDE;
    assert(SDL_SetJoystickVirtualButton(first, button, true));
    assert(observe(12, button, 0) == seen);
    assert(SDL_SetJoystickVirtualButton(first, button, false));
    assert(observe(13, button, 0) == seen);
  }
  // Whoever is pressed is played with, and that press counts.
  assert(SDL_SetJoystickVirtualButton(second, 3, true));
  SDL_UpdateJoysticks();
  Event e;
  assert(gpu_event(&e) && e.type == 15);
  assert(gpu_event(&e) && e.type == 12 && e.key == 3);
  assert(!gpu_event(&e));
  assert(SDL_SetJoystickVirtualButton(second, 3, false));
  assert(observe(13, 3, 0) == 1);
  // The one put down may be unplugged without a word.
  SDL_Joystick *third = attach();
  detach(third);
  assert(!observe(14, -1, 0));
  assert(SDL_SetJoystickVirtualButton(first, 0, true));
  SDL_UpdateJoysticks();
  assert(gpu_event(&e) && e.type == 15);
  assert(gpu_event(&e) && e.type == 12 && e.key == 0);
  // Pulled out with a button down: gone, then the other one takes over.
  detach(first);
  SDL_UpdateJoysticks();
  int gone = 0, next = 0;
  while (gpu_event(&e)) {
    gone += e.type == 14;
    next += e.type == 15;
    assert(!next || gone); // in this order
  }
  assert(gone == 1 && next == 1);
  axis_sample(second, 0, -20000);
  detach(second);
  assert(observe(14, -1, 0) == 1);
  assert(!observe(14, -1, 0) && !observe(15, -1, 0));
  close_gamepads();
  SDL_Quit();
  puts("PASS SDL virtual controllers: axes, buttons, names, switching, held "
       "disconnect, handover");
}
