// SPDX-License-Identifier: GPL-2.0-or-later
// From ProtoAus/ftequakers at 361f1464b, plugins/hl2/prop_screen_fade.h: the parts that the timed maps' collision needs.
// Cut down on 2026-12-30.
/* Independent projected-sphere approximation for STATIC_PROP_SCREEN_SPACE_FADE.
 * This is not a copy of Source's renderer. Thresholds are pixel diameters;
 * larger objects are opaque. Keep geometry in the active view's world units
 * (including a 3D sky view), not the main camera's coordinate system.
 */
#pragma once

/* STATIC_PROP_SCREEN_SPACE_FADE = 0x20 in the map file. The fade flag (0x1) is
 * a runtime-computed Source flag, not an additional enable gate here. */
typedef struct
{
	float start, end;
	int screen;
} vbsp_prop_fade_t;
