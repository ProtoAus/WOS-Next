// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 1996-1997 Id Software, Inc. and the FTE contributors.
// Extracted 2026-12-31 from WOS-Next aba1268, motion/collision/com_bih.c.
// Upstream: ProtoAus/ftequakers engine/common/com_bih.c (see patch-3059).
// Modified for scalar and AArch64 NEON in addition to SSE2.
#pragma once
// Broad-phase bounds during a BIH walk. The caller can pass move == out.
// Use strict comparisons, selecting the second operand on ties (including
// opposite zeroes) or unordered inputs. Do not contract the multiply/add.
static inline void BIH_WalkClipScalar(const struct bihtrace_s *tr, const struct bihbox_s *move,
                                    float nearfrac, float farfrac, struct bihbox_s *out)
{
    for (int i = 0; i < 3; i++) {
        const float nearpt = tr->startpos[i] + nearfrac * tr->totalmove[i];
        const float farpt = tr->startpos[i] + farfrac * tr->totalmove[i];
        const float lo = (farpt < nearpt ? farpt : nearpt) - tr->expand[i];
        const float hi = (nearpt > farpt ? nearpt : farpt) + tr->expand[i];
        out->min[i] = move->min[i] > lo ? move->min[i] : lo;
        out->max[i] = move->max[i] < hi ? move->max[i] : hi;
    }
}

#if defined(__SSE2__) && !defined(BIH_SCALAR_CLIP)
#include <emmintrin.h>
static inline __m128 BIH_WalkLoad3(const vec3_t v)
{
    return _mm_setr_ps(v[0], v[1], v[2], v[0]);
}
static inline void BIH_WalkClip(const struct bihtrace_s *tr, const struct bihbox_s *move,
                               float nearfrac, float farfrac, struct bihbox_s *out)
{
    const __m128 start = BIH_WalkLoad3(tr->startpos), dir = BIH_WalkLoad3(tr->totalmove);
    const __m128 expand = BIH_WalkLoad3(tr->expand);
    const __m128 nearpt = _mm_add_ps(start, _mm_mul_ps(_mm_set1_ps(nearfrac), dir));
    const __m128 farpt = _mm_add_ps(start, _mm_mul_ps(_mm_set1_ps(farfrac), dir));
    const __m128 lo = _mm_max_ps(BIH_WalkLoad3(move->min), _mm_sub_ps(_mm_min_ps(farpt, nearpt), expand));
    const __m128 hi = _mm_min_ps(BIH_WalkLoad3(move->max), _mm_add_ps(_mm_max_ps(nearpt, farpt), expand));
    memcpy(out->min, &lo, sizeof(vec3_t));
    memcpy(out->max, &hi, sizeof(vec3_t));
}
#elif defined(__aarch64__) && defined(__ARM_NEON) && !defined(BIH_SCALAR_CLIP)
#include <arm_neon.h>
static inline float32x4_t BIH_WalkLoad3(const vec3_t v)
{
    // vec3_t is only 12 bytes, including when it is last in an allocation.
    return (float32x4_t){v[0], v[1], v[2], v[0]};
}
static inline void BIH_WalkClip(const struct bihtrace_s *tr, const struct bihbox_s *move,
                               float nearfrac, float farfrac, struct bihbox_s *out)
{
    const float32x4_t start = BIH_WalkLoad3(tr->startpos), dir = BIH_WalkLoad3(tr->totalmove);
    const float32x4_t expand = BIH_WalkLoad3(tr->expand);
    const float32x4_t nearpt = vaddq_f32(start, vmulq_n_f32(dir, nearfrac));
    const float32x4_t farpt = vaddq_f32(start, vmulq_n_f32(dir, farfrac));
    // Unlike vmin/vmax, this matches SSE MINPS/MAXPS even for signed zero.
    const uint32x4_t reverse = vcltq_f32(farpt, nearpt);
    const float32x4_t lo = vsubq_f32(vbslq_f32(reverse, farpt, nearpt), expand);
    const float32x4_t hi = vaddq_f32(vbslq_f32(reverse, nearpt, farpt), expand);
    const float32x4_t lower = BIH_WalkLoad3(move->min), upper = BIH_WalkLoad3(move->max);
    const float32x4_t a = vbslq_f32(vcgtq_f32(lower, lo), lower, lo);
    const float32x4_t b = vbslq_f32(vcltq_f32(upper, hi), upper, hi);
    memcpy(out->min, &a, sizeof(vec3_t));
    memcpy(out->max, &b, sizeof(vec3_t));
}
#else
#define BIH_WalkClip BIH_WalkClipScalar
#endif
