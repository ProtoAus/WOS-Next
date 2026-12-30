// SPDX-License-Identifier: GPL-2.0-or-later
// What SDL GPU doesn't tell: when a frame was really on the screen. SDL keeps
// its Vulkan device to itself, so this file stands between SDL and the Vulkan
// loader. SDL finds the vkGetInstanceProcAddr below inside the program itself;
// everything passes through unchanged, only the device gets the extensions
// VK_KHR_present_id and VK_KHR_present_wait and each frame gets a number.
// src/pace.rs uses that to start a frame just in time for the next refresh.
// Without the extensions nothing changes. For --profile-frames NVIDIA's driver
// also notes its own times (VK_NV_low_latency2). All calls come from the
// thread that owns the window.
#include <SDL3/SDL.h>
#include <stdint.h>
#include <string.h>
#ifdef __linux__
#include <sys/prctl.h>
#endif

// The few parts of the Vulkan interface used here, so that building needs no
// Vulkan headers. tests/vulkan_abi.py compares them with the official ones.
typedef struct VkInstance_T *VkInstance;
typedef struct VkPhysicalDevice_T *VkPhysicalDevice;
typedef struct VkDevice_T *VkDevice;
typedef struct VkQueue_T *VkQueue;
typedef uint64_t VkSwapchainKHR, VkSemaphore;
typedef uint32_t VkBool32;
typedef int32_t VkResult;
enum {
  VK_SUCCESS = 0,
  VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2 = 1000059000,
  VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRESENT_WAIT_FEATURES_KHR = 1000248000,
  VK_STRUCTURE_TYPE_PRESENT_ID_KHR = 1000294000,
  VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRESENT_ID_FEATURES_KHR = 1000294001,
  VK_STRUCTURE_TYPE_SET_LATENCY_MARKER_INFO_NV = 1000505002,
  VK_STRUCTURE_TYPE_GET_LATENCY_MARKER_INFO_NV = 1000505003,
  VK_STRUCTURE_TYPE_LATENCY_TIMINGS_FRAME_REPORT_NV = 1000505004,
  VK_STRUCTURE_TYPE_SWAPCHAIN_LATENCY_CREATE_INFO_NV = 1000505007,
  VK_LATENCY_MARKER_SIMULATION_START_NV = 0,
  VK_LATENCY_MARKER_SIMULATION_END_NV = 1,
  VK_LATENCY_MARKER_RENDERSUBMIT_START_NV = 2,
  VK_LATENCY_MARKER_RENDERSUBMIT_END_NV = 3,
  VK_LATENCY_MARKER_PRESENT_START_NV = 4,
  VK_LATENCY_MARKER_PRESENT_END_NV = 5,
  VK_LATENCY_MARKER_INPUT_SAMPLE_NV = 6
};
typedef struct {
  char extensionName[256];
  uint32_t specVersion;
} VkExtensionProperties;
typedef struct {
  int32_t sType;
  const void *pNext;
  uint32_t flags, queueCreateInfoCount;
  const void *pQueueCreateInfos;
  uint32_t enabledLayerCount;
  const char *const *ppEnabledLayerNames;
  uint32_t enabledExtensionCount;
  const char *const *ppEnabledExtensionNames;
  const void *pEnabledFeatures;
} VkDeviceCreateInfo;
// VkPhysicalDeviceFeatures is a plain list of 55 switches.
typedef struct {
  int32_t sType;
  void *pNext;
  VkBool32 features[55];
} VkPhysicalDeviceFeatures2;
// Both feature structures used here have one switch.
typedef struct {
  int32_t sType;
  void *pNext;
  VkBool32 on;
} Feature;
typedef struct {
  int32_t sType;
  const void *pNext;
} VkSwapchainCreateInfoKHR; // only its head
typedef struct {
  int32_t sType;
  const void *pNext;
  uint32_t waitSemaphoreCount;
  const VkSemaphore *pWaitSemaphores;
  uint32_t swapchainCount;
  const VkSwapchainKHR *pSwapchains;
  const uint32_t *pImageIndices;
  VkResult *pResults;
} VkPresentInfoKHR;
typedef struct {
  int32_t sType;
  const void *pNext;
  uint32_t swapchainCount;
  const uint64_t *pPresentIds;
} VkPresentIdKHR;
typedef struct {
  int32_t sType;
  const void *pNext;
  uint64_t presentID;
  int32_t marker;
} VkSetLatencyMarkerInfoNV;
typedef struct {
  int32_t sType;
  const void *pNext;
  VkBool32 latencyModeEnable;
} VkSwapchainLatencyCreateInfoNV;
typedef struct {
  int32_t sType;
  const void *pNext;
  uint64_t presentID, inputSampleTimeUs, simStartTimeUs, simEndTimeUs,
      renderSubmitStartTimeUs, renderSubmitEndTimeUs, presentStartTimeUs,
      presentEndTimeUs, driverStartTimeUs, driverEndTimeUs,
      osRenderQueueStartTimeUs, osRenderQueueEndTimeUs, gpuRenderStartTimeUs,
      gpuRenderEndTimeUs;
} VkLatencyTimingsFrameReportNV;
typedef struct {
  int32_t sType;
  const void *pNext;
  uint32_t timingCount;
  VkLatencyTimingsFrameReportNV *pTimings;
} VkGetLatencyMarkerInfoNV;
// End of the Vulkan definitions.

typedef void (*Proc)(void);
typedef Proc (*InstanceProc)(VkInstance, const char *);
typedef Proc (*DeviceProc)(VkDevice, const char *);
typedef VkResult (*CreateDevice)(VkPhysicalDevice, const VkDeviceCreateInfo *,
                                 const void *, VkDevice *);
typedef void (*DestroyDevice)(VkDevice, const void *);
typedef VkResult (*Extensions)(VkPhysicalDevice, const char *, uint32_t *,
                               VkExtensionProperties *);
typedef void (*Features)(VkPhysicalDevice, VkPhysicalDeviceFeatures2 *);
typedef VkResult (*CreateSwapchain)(VkDevice, const VkSwapchainCreateInfoKHR *,
                                    const void *, VkSwapchainKHR *);
typedef void (*DestroySwapchain)(VkDevice, VkSwapchainKHR, const void *);
typedef VkResult (*Present)(VkQueue, const VkPresentInfoKHR *);
typedef VkResult (*WaitPresent)(VkDevice, VkSwapchainKHR, uint64_t, uint64_t);
typedef void (*Marker)(VkDevice, VkSwapchainKHR,
                       const VkSetLatencyMarkerInfoNV *);
typedef void (*Times)(VkDevice, VkSwapchainKHR, VkGetLatencyMarkerInfoNV *);

static struct {
  SDL_SharedObject *library;
  InstanceProc instance_proc;
  DeviceProc device_proc;
  VkInstance instance;
  VkDevice device;
  VkSwapchainKHR swapchain;
  CreateDevice create_device;
  DestroyDevice destroy_device;
  CreateSwapchain create_swapchain;
  DestroySwapchain destroy_swapchain;
  Present present;
  WaitPresent wait_present; // NULL where the driver can't
  Marker marker;            // NULL unless measuring on an NVIDIA card
  Times times;
  bool measure;
  uint64_t next;  // the number of the next frame handed over
  uint64_t first; // the first one of this swapchain
} vk = {.next = 1};

static bool listed(const VkExtensionProperties *list, uint32_t count,
                   const char *name) {
  for (uint32_t i = 0; i < count; i++)
    if (!strcmp(list[i].extensionName, name))
      return true;
  return false;
}
static VkResult create_device(VkPhysicalDevice card,
                              const VkDeviceCreateInfo *info, const void *alloc,
                              VkDevice *out) {
  Extensions extensions = (Extensions)vk.instance_proc(
      vk.instance, "vkEnumerateDeviceExtensionProperties");
  Features query = (Features)vk.instance_proc(
      vk.instance, "vkGetPhysicalDeviceFeatures2KHR");
  VkExtensionProperties *have = NULL;
  uint32_t count = 0;
  if (extensions && query &&
      extensions(card, NULL, &count, NULL) == VK_SUCCESS && count &&
      (have = SDL_calloc(count, sizeof *have)))
    extensions(card, NULL, &count, have);
  bool numbers = have && listed(have, count, "VK_KHR_present_id") &&
                 listed(have, count, "VK_KHR_present_wait");
  bool times = numbers && vk.measure &&
               listed(have, count, "VK_KHR_timeline_semaphore") &&
               listed(have, count, "VK_NV_low_latency2");
  SDL_free(have);
  Feature wait = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRESENT_WAIT_FEATURES_KHR};
  Feature id = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRESENT_ID_FEATURES_KHR,
      .pNext = &wait};
  if (numbers) {
    VkPhysicalDeviceFeatures2 all = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, .pNext = &id};
    query(card, &all);
    numbers = id.on && wait.on;
  }
  VkResult result = -1;
  const char **names =
      SDL_calloc(info->enabledExtensionCount + 4, sizeof *names);
  if (names && numbers) {
    VkDeviceCreateInfo more = *info;
    uint32_t n = 0;
    for (; n < info->enabledExtensionCount; n++)
      names[n] = info->ppEnabledExtensionNames[n];
    names[n++] = "VK_KHR_present_id";
    names[n++] = "VK_KHR_present_wait";
    if (times) {
      names[n++] = "VK_KHR_timeline_semaphore";
      names[n++] = "VK_NV_low_latency2";
    }
    wait.pNext = (void *)(uintptr_t)info->pNext;
    more.pNext = &id;
    more.ppEnabledExtensionNames = names;
    more.enabledExtensionCount = n;
    result = vk.create_device(card, &more, alloc, out);
  }
  SDL_free(names);
  if (result != VK_SUCCESS) {
    numbers = times = false;
    result = vk.create_device(card, info, alloc, out);
  }
  if (result != VK_SUCCESS)
    return result;
  vk.device = *out;
  vk.swapchain = 0;
#define LOAD(on, type, name)                                                   \
  ((on) ? (type)vk.device_proc(vk.device, name) : (type)NULL)
  vk.wait_present = LOAD(numbers, WaitPresent, "vkWaitForPresentKHR");
  vk.times = LOAD(times, Times, "vkGetLatencyTimingsNV");
  vk.marker = LOAD(vk.times, Marker, "vkSetLatencyMarkerNV");
#undef LOAD
  return result;
}
static void destroy_device(VkDevice device, const void *alloc) {
  if (device == vk.device) {
    vk.device = NULL;
    vk.swapchain = 0;
    vk.wait_present = NULL;
    vk.marker = NULL;
    vk.times = NULL;
  }
  vk.destroy_device(device, alloc);
}
static VkResult create_swapchain(VkDevice device,
                                 const VkSwapchainCreateInfoKHR *info,
                                 const void *alloc, VkSwapchainKHR *out) {
  // Only the head of SDL's structure changes, and only for this call.
  VkSwapchainCreateInfoKHR *head = (VkSwapchainCreateInfoKHR *)info;
  const void *next = head->pNext;
  VkSwapchainLatencyCreateInfoNV times = {
      .sType = VK_STRUCTURE_TYPE_SWAPCHAIN_LATENCY_CREATE_INFO_NV,
      .pNext = next,
      .latencyModeEnable = 1};
  if (vk.marker && device == vk.device)
    head->pNext = &times;
  VkResult result = vk.create_swapchain(device, info, alloc, out);
  head->pNext = next;
  if (result == VK_SUCCESS && device == vk.device) {
    vk.swapchain = *out;
    vk.first = vk.next;
  }
  return result;
}
static void destroy_swapchain(VkDevice device, VkSwapchainKHR swapchain,
                              const void *alloc) {
  if (swapchain == vk.swapchain)
    vk.swapchain = 0;
  vk.destroy_swapchain(device, swapchain, alloc);
}
static void mark(int marker) {
  if (!vk.marker || !vk.swapchain)
    return;
  VkSetLatencyMarkerInfoNV info = {
      .sType = VK_STRUCTURE_TYPE_SET_LATENCY_MARKER_INFO_NV,
      .presentID = vk.next,
      .marker = marker};
  vk.marker(vk.device, vk.swapchain, &info);
}
static VkResult present(VkQueue queue, const VkPresentInfoKHR *info) {
  if (!vk.wait_present || info->swapchainCount != 1 ||
      info->pSwapchains[0] != vk.swapchain)
    return vk.present(queue, info);
  VkPresentIdKHR id = {.sType = VK_STRUCTURE_TYPE_PRESENT_ID_KHR,
                       .pNext = info->pNext,
                       .swapchainCount = 1,
                       .pPresentIds = &vk.next};
  VkPresentInfoKHR more = *info;
  more.pNext = &id;
  mark(VK_LATENCY_MARKER_RENDERSUBMIT_END_NV);
  mark(VK_LATENCY_MARKER_PRESENT_START_NV);
  VkResult result = vk.present(queue, &more);
  mark(VK_LATENCY_MARKER_PRESENT_END_NV);
  vk.next++;
  return result;
}

#define TAKE(n, type, own)                                                     \
  if (real && !strcmp(name, n)) {                                              \
    vk.own = (type)real;                                                       \
    return (Proc)own;                                                          \
  }
static Proc device_proc(VkDevice device, const char *name) {
  Proc real = vk.device_proc(device, name);
  TAKE("vkDestroyDevice", DestroyDevice, destroy_device)
  TAKE("vkCreateSwapchainKHR", CreateSwapchain, create_swapchain)
  TAKE("vkDestroySwapchainKHR", DestroySwapchain, destroy_swapchain)
  TAKE("vkQueuePresentKHR", Present, present)
  return real;
}
__attribute__((visibility("default"))) Proc
vkGetInstanceProcAddr(VkInstance instance, const char *name) {
  if (!vk.instance_proc)
    return NULL;
  if (instance)
    vk.instance = instance;
  Proc real = vk.instance_proc(instance, name);
  if (real && !strcmp(name, "vkGetInstanceProcAddr"))
    return (Proc)vkGetInstanceProcAddr;
  TAKE("vkCreateDevice", CreateDevice, create_device)
  TAKE("vkGetDeviceProcAddr", DeviceProc, device_proc)
  return real;
}
#undef TAKE

// Before SDL loads Vulkan. An empty library name means this very program. If
// anything is missing here, SDL goes to the loader itself, as usual.
void latency_open(int measure) {
#ifdef __linux__
  vk.measure = measure;
  const char *asked = SDL_GetHint(SDL_HINT_VULKAN_LIBRARY);
  vk.library = SDL_LoadObject(asked && *asked ? asked : "libvulkan.so.1");
  if (vk.library)
    vk.instance_proc =
        (InstanceProc)SDL_LoadFunction(vk.library, "vkGetInstanceProcAddr");
  SDL_SharedObject *own = vk.instance_proc ? SDL_LoadObject("") : NULL;
  if (own && SDL_LoadFunction(own, "vkGetInstanceProcAddr") ==
                 (SDL_FunctionPointer)vkGetInstanceProcAddr)
    SDL_SetHintWithPriority(SDL_HINT_VULKAN_LIBRARY, "", SDL_HINT_OVERRIDE);
  if (own)
    SDL_UnloadObject(own);
  SDL_ClearError();
  // Linux otherwise ends every sleep up to 0.05 ms late to save power.
  prctl(PR_SET_TIMERSLACK, 1, 0, 0, 0);
#else
  (void)measure;
#endif
}
// Until the frame handed over last is on the screen. 0 if that can't be known.
int latency_shown(Uint64 ns) {
  return vk.wait_present && vk.swapchain && vk.next > vk.first &&
         vk.wait_present(vk.device, vk.swapchain, vk.next - 1, ns) ==
             VK_SUCCESS;
}
// For measuring. 0: a frame starts and reads the controls, 1: drawing starts.
void latency_mark(int drawing) {
  mark(drawing ? VK_LATENCY_MARKER_SIMULATION_END_NV
               : VK_LATENCY_MARKER_SIMULATION_START_NV);
  mark(drawing ? VK_LATENCY_MARKER_RENDERSUBMIT_START_NV
               : VK_LATENCY_MARKER_INPUT_SAMPLE_NV);
}
// The driver's times of up to 64 latest frames in microseconds: the frame's
// number, controls read, handed over, card starts, card is done.
int latency_times(Uint64 (*out)[5]) {
  VkLatencyTimingsFrameReportNV list[64];
  if (!vk.times || !vk.swapchain)
    return 0;
  for (int i = 0; i < 64; i++)
    list[i] = (VkLatencyTimingsFrameReportNV){
        .sType = VK_STRUCTURE_TYPE_LATENCY_TIMINGS_FRAME_REPORT_NV};
  VkGetLatencyMarkerInfoNV info = {
      .sType = VK_STRUCTURE_TYPE_GET_LATENCY_MARKER_INFO_NV,
      .timingCount = 64,
      .pTimings = list};
  vk.times(vk.device, vk.swapchain, &info);
  int n = 0;
  for (uint32_t i = 0; i < info.timingCount && i < 64; i++)
    if (list[i].presentID && list[i].inputSampleTimeUs &&
        list[i].gpuRenderEndTimeUs) {
      Uint64 row[5] = {list[i].presentID, list[i].inputSampleTimeUs,
                       list[i].presentEndTimeUs, list[i].gpuRenderStartTimeUs,
                       list[i].gpuRenderEndTimeUs};
      memcpy(out[n++], row, sizeof row);
    }
  return n;
}
