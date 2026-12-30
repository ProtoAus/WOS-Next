// SPDX-License-Identifier: GPL-2.0-or-later
#include <stddef.h>
#include <stdint.h>
#include "kernels.h"

_Static_assert(sizeof(Point_g) == 44 && offsetof(Point_g, normal_g) == 40,
               "unexpected vertex layout");
_Static_assert(sizeof(Span_g) == 8 && sizeof(Box3_g) == 24,
               "unexpected range or bounds layout");

// The generated ABI uses non-const data pointers for both kinds of slice.
// The Goose declarations mark all borrowed input slices const.
uint8_t accel_visibility(const uint8_t *src, size_t len, uint8_t *dst,
                         size_t size, size_t n) {
  goose_init(0, NULL);
  uint8_t ok = wos_visibility((sl_u8){(uint8_t *)src, len}, (sl_u8){dst, size}, n);
  goose_exit();
  return ok;
}

void accel_bounds(const void *points, size_t np, const uint32_t *indices,
                  size_t ni, const void *ranges, void *boxes, size_t count) {
  goose_init(0, NULL);
  wos_bounds((sl_Point_g){(Point_g *)points, np},
             (sl_u32){(uint32_t *)indices, ni},
             (sl_Span_g){(Span_g *)ranges, count},
             (sl_Box3_g){boxes, count});
  goose_exit();
}
