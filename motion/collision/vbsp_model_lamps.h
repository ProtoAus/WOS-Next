// SPDX-License-Identifier: GPL-2.0-or-later
// From ProtoAus/ftequakers at 361f1464b, plugins/hl2/vbsp_model_lamps.h: the parts that the timed maps' collision needs.
// Cut down on 2026-12-30.
/*
vbsp_model_lamps.h

How much light of the lamps of a map arrives at one point of a model, and the stored ambient light at that point.
This file is only the arithmetic: which lamps are asked and what stands in the way is up to the caller.
Which of the offered lamps are kept for the shader is chosen here, by ModelLamp_Offer.

Written from a description (clean room, 29 Dec 2026).

This program is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License
as published by the Free Software Foundation; either version 2 of the License, or (at your option) any later version.
This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty
of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details.

Units: distances in map units, colours in linear light with 1.0 = full white at exposure 1.
*/
#pragma once

struct modellamp
{
	float position[3];
	float colour[3];
	float facing[3];	/* unit vector, the way the lamp shines; means nothing for a point lamp */
	int kind;		/* enum modellampkind */
	float cone_inner;	/* cosine of the angle from the axis to the edge of the full light */
	float cone_outer;	/* cosine of the angle from the axis to the edge of the dark */
	float cone_power;
	float reach;		/* 0 = no limit */
	float falloff_const;
	float falloff_linear;
	float falloff_square;
	int lightbits;		/* for the caller, not read in this file */
};

struct modelambient
{
	float sides[6][3];	/* light that comes from +x, -x, +y, -y, +z, -z */
	unsigned char place[3];	/* place in the box of the leaf, 0 = lower bound, 255 = upper bound */
};
