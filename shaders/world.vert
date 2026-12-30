// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(location=0) in vec3 position;
layout(location=1) in vec2 tex;
layout(location=2) in vec2 lux;
layout(location=3) in vec3 light;
layout(location=4) in vec4 normal;
layout(set=1,binding=0,std140) uniform View {vec4 eye;vec4 forward;vec4 right;vec4 up;};
layout(location=0) out vec2 uv;
layout(location=1) out vec2 lm;
layout(location=2) out vec3 vertexLight;
layout(location=3) out vec3 ray;
layout(location=4) out vec3 geometryNormal;
layout(location=5) out vec3 worldPos;
layout(location=6) flat out float directional;
void main(){
 bool sky=lux.x==-1.&&lux.y==-1.;
 ray=sky?position:position-eye.xyz;
 // Only billboards have a positive packed normal.w. The quad is stored
 // once, not rebuilt or streamed when the viewer turns.
 if(normal.w>0.){
   vec3 card=right.xyz*(tex.x-.5)*lux.x+up.xyz*(.5-tex.y)*lux.y;
   // env_lightglow is an angular overlay. Keep its real depth so walls
   // occlude the lamp; discard a directional glow seen from behind.
   if(normal.w<.75){
     if(dot(normal.xyz,ray)>0.){gl_Position=vec4(0,0,2,1);return;}
     card*=length(ray)*.01;
   }
   ray+=card;
 }
 float d=dot(ray,forward.xyz);
 bool decal=normal.w<-.4 && normal.w>-.6;
 float z=sky?d:d-1.;
 if(decal)z-=d*2e-7;
 gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,z,d);
 uv=tex; lm=normal.w>0.?vec2(length(position-eye.xyz),0.):lux; vertexLight=light;
 geometryNormal=normal.xyz; worldPos=position; directional=decal?0.:normal.w;
}
