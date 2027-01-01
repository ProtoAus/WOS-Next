// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(location=0) in vec2 ts;
layout(location=1) in vec4 tint;
layout(location=2) flat in vec4 box;
layout(location=3) flat in vec4 style;
layout(set=2,binding=0) uniform sampler2D font;
layout(set=2,binding=1) uniform sampler2D scene;
layout(set=2,binding=2) uniform sampler2DArray tiles;
layout(set=2,binding=3) uniform sampler2DArray avatars;
layout(set=2,binding=4) uniform sampler2D photo;
layout(location=0) out vec4 pixel;
void main(){
 if(style.x==0.){pixel=vec4(tint.rgb,tint.a*texture(font,ts).r);return;}
 // Square, untextured quads (including the dimmer) need no distance field.
 if(style.x==1. && style.y==0.){pixel=tint;return;}
 if(style.x==3.){
   vec2 local=gl_FragCoord.xy-box.xy;
   if(any(lessThan(local,vec2(0)))||any(greaterThanEqual(local,box.zw)))discard;
   pixel=vec4(tint.rgb,tint.a*clamp(ts.y-abs(ts.x),0.,1.));return;
 }
 vec2 p=gl_FragCoord.xy-box.xy;
 float radius=style.x==4.?style.z:style.y;
 vec2 q=abs(p-.5*box.zw)-.5*box.zw+radius;
 float d=length(max(q,0.))+min(max(q.x,q.y),0.)-radius;
 float cover=clamp(.5-d,0.,1.);
 if(style.x==1.){pixel=vec4(tint.rgb,tint.a*cover);return;}
 if(style.x==4.){
   float slot=style.y;
   if(slot<128.){
     // The visible 160x90 ends at v=90/96. Don't filter in the padding.
     pixel=textureLod(tiles,vec3(ts.x,min(ts.y,89.5/96.),slot),0.);
   }else if(slot<256.)pixel=textureLod(avatars,vec3(ts,slot-128.),0.);
   else pixel=textureLod(photo,ts,0.);
   pixel*=tint;
   pixel.a*=cover;
   return;
 }
 vec3 bg=tint.rgb;
 if(p.y<46.)bg=vec3(.141,.153,.208);
 float a=tint.a;
 if(style.w>0. && cover>0.){
   vec3 sum=vec3(0.);vec2 dim=vec2(textureSize(scene,0));
   for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++)sum+=texture(scene,clamp((gl_FragCoord.xy+3.*vec2(x,y))/dim,0.,1.)).rgb;
   bg=mix(sum/25.,bg,a);a=1.;
 }
 int mask=int(style.z);
 bool hit=((mask&1)!=0&&p.x<12.)||((mask&2)!=0&&p.x>box.z-12.)||((mask&4)!=0&&p.y<12.)||((mask&8)!=0&&p.y>box.w-12.);
 vec3 edge=hit?vec3(.549,.769,.973):vec3(.314,.337,.435);
 // One physical pixel on every straight edge; only the corners need
 // partial coverage. Highlight on hover without making the border grow.
 float border=clamp(d+1.5,0.,1.);
 float shadow=.53*exp(-max(0.,d)*.14);
 pixel=vec4(mix(vec3(.018,.019,.032),mix(bg,edge,border),cover),mix(shadow,mix(a,1.,border),cover));
}
