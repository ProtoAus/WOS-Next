// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(location=0) out float range;
void main(){range=min(65504.,1./gl_FragCoord.w);}
