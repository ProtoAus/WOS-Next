// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
// The solid scene once more, only for how far away it is: draw_range in gpu.c.
layout(location=0) in vec3 position;
layout(set=1,binding=0,std140) uniform View {vec4 eye;vec4 forward;vec4 right;vec4 up;vec4 near;};
void main(){
 vec3 ray=position-eye.xyz;
 gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,dot(ray,near.xyz)+near.w,dot(ray,forward.xyz));
}
