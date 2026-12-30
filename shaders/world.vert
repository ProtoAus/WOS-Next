// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(location=0) in vec3 position;
layout(location=1) in vec2 tex;
layout(location=2) in vec2 lux;
layout(location=3) in vec3 light;
layout(location=4) in vec4 normal;
layout(set=1,binding=0,std140) uniform View {vec4 eye;vec4 forward;vec4 right;vec4 up;vec4 near;};
layout(location=0) out vec2 uv;
layout(location=1) out vec2 lm;
layout(location=2) out vec3 vertexLight;
layout(location=3) out vec3 ray;
layout(location=4) out vec3 geometryNormal;
layout(location=5) out vec3 worldPos;
layout(location=6) flat out float directional;
#ifdef LAMP
// A lamp card is far wider than its lamp. A depth test per pixel would cut it
// open along the wall behind it, so the card is drawn over the world and
// dimmed as a whole by how much of the lamp's middle can be seen.
layout(set=0,binding=0) uniform sampler2D opaqueRange;
const int LAMP_POINTS=24;
const float LAMP_SPREAD=.009; // least radius of the tested spot, in screen heights
const float LAMP_SPOT=.015;   // and in card widths: a large glow fades more slowly
const float LAMP_EDGE=.05;    // fade out before the middle leaves the screen
float lampSeen(vec3 middle,float width){
 float d=dot(middle,forward.xyz);
 if(d<=1.)return 0.;
 vec2 st=.5+vec2(.5,-.5)*vec2(dot(middle,right.xyz)*right.w,dot(middle,up.xyz)*up.w)/d;
 vec2 border=min(st,1.-st);
 float inside=smoothstep(0.,LAMP_EDGE,min(border.x,border.y));
 if(inside==0.)return 0.;
 vec2 spread=max(LAMP_SPREAD,.5*up.w*LAMP_SPOT*width/d)*vec2(right.w/up.w,1.);
 // The lamp sits on or just inside its fixture, and the range is a half float.
 float slack=8.+d*.002;
 float seen=0.;
 for(int i=0;i<LAMP_POINTS;i++){
   float turn=2.3999632*float(i), r=sqrt((float(i)+.5)/float(LAMP_POINTS));
   float range=textureLod(opaqueRange,st+spread*r*vec2(cos(turn),sin(turn)),0.).r;
   seen+=smoothstep(d-2.*slack,d-slack,range);
 }
 // Its own wall can hide at most half of the spot, however flat the view.
 return inside*min(1.,2.*seen/float(LAMP_POINTS));
}
#endif
#ifdef CROWD
// Many copies of one model, see scene::crowd: which one, and where each is.
layout(location=5) in uint copyId;
layout(std430,set=0,binding=0) readonly buffer Places { mat3x4 places[]; };
// Drawn twice, and has to end up in the same place.
invariant gl_Position;
void main(){
 mat3x4 at=places[copyId];
 vec3 p=vec4(position,1.)*at;
 ray=p-eye.xyz;
 float d=dot(ray,forward.xyz);
 gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,dot(ray,near.xyz)+near.w,d);
 // A stretched model keeps the light of its own shape, as in Source: its
 // normals are only turned. Pictures of bhop_naissancee_act1ab show it.
 mat3 turn=mat3(at);
 vec3 size2=turn[0]*turn[0]+turn[1]*turn[1]+turn[2]*turn[2];
 uv=tex; lm=lux; vertexLight=light;
 geometryNormal=(normal.xyz*inversesqrt(size2))*turn; worldPos=p; directional=normal.w;
}
#else
void main(){
 bool sky=lux.x==-1.&&lux.y==-1.;
 ray=sky?position:position-eye.xyz;
 // Only billboards have a positive packed normal.w. The quad is stored
 // once, not rebuilt or streamed when the viewer turns.
 if(normal.w>0.){
   vec3 card=right.xyz*(tex.x-.5)*lux.x+up.xyz*(.5-tex.y)*lux.y;
   // env_lightglow is an angular overlay. Discard a directional glow
   // seen from behind.
   if(normal.w<.75){
     if(dot(normal.xyz,ray)>0.){gl_Position=vec4(0,0,2,1);return;}
     card*=length(ray)*.01;
   }
   ray+=card;
 }
 float d=dot(ray,forward.xyz);
 bool decal=normal.w<-.4 && normal.w>-.6;
 // The near plane: one unit ahead, or the water of a mirrored view.
 float z=sky?d:dot(ray,near.xyz)+near.w;
 if(decal)z-=d*2e-7;
 gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,z,d);
 float seen=1.;
#ifdef LAMP
 // A halo keeps its size on screen, so its spot is the least one.
 seen=lampSeen(position-eye.xyz,normal.w<.75?0.:lux.x);
 if(seen==0.){gl_Position=vec4(0,0,2,1);return;}
#endif
 uv=tex; lm=normal.w>0.?vec2(length(position-eye.xyz),seen):lux; vertexLight=light;
 geometryNormal=normal.xyz; worldPos=position; directional=decal?0.:normal.w;
}
#endif
