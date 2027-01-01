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
// One full-screen quad, no scene copy or blur pass. Four bilinear taps on
// the tiny BC1 image approximate a tent filter. Never sample the padded rows.
vec3 preview(vec2 uv){
 return textureLod(tiles,vec3(uv.x,clamp(uv.y,.5/96.,89.5/96.),style.y),0.).rgb;
}
vec2 coverUV(vec2 pos,float aspect){
 float ratio=box.z/(box.w*aspect);
 return .5+(pos-.5)*min(vec2(ratio,1./ratio),vec2(1.));
}
// Low-frequency colour only. No time uniform or texture reads on the
// fallback backdrop. Keep the horizon clear of the active text column.
vec3 tide(vec2 uv){
 vec2 q=uv-vec2(.63,.30);
 float sky=max(0.,1.-dot(q*vec2(1.5,1.12),q*vec2(1.5,1.12)));
 float line=uv.y+.22*uv.x-.47-.42*q.x*q.x;
 float ridge=clamp(1.-abs(line)*3.8,0.,1.);
 vec3 blue=vec3(.065,.155,.225)+vec3(.02,.16,.13)*uv.x;
 return vec3(.032,.049,.087)+blue*sky*sky*(.61+.39*ridge)*mix(1.,.32,smoothstep(-.02,.29,line));
}
void main(){
 if(style.x==7.){pixel=vec4(tide(ts),1.);return;}
 if(style.x==9.){
   // A soft backlight makes dark armour readable against the preview.
   vec2 v=(ts-vec2(.50,.43))*vec2(1.72,1.43);
   float halo=max(0.,1.-dot(v,v));
   pixel=vec4(.22,.57,.72,.29*halo*halo);return;
 }
 if(style.x==8.){
   // A single cached field of lines on the empty lobby page. Vary their
   // spacing with the slope; use the pixel footprint to soften the crests.
   vec2 p=ts;
   float x=p.x+.23*p.y;
   float crest=.63-.53*smoothstep(.48,1.05,x);
   float v=(p.y-crest)*mix(64.,23.,p.x);
   float edge=abs(fract(v)-.5);
   float ink=clamp((.008+fwidth(v)*.78-edge)/max(.001,fwidth(v)),0.,1.);
   float mask=smoothstep(.18,.65,p.x)*(1.-smoothstep(.81,1.,p.x));
   mask*=1.-smoothstep(.01,.30,abs(p.y-crest));
   pixel=vec4(mix(vec3(.31,.64,1.),tint.rgb,p.x),ink*mask*.66);return;
 }
 if(style.x==6.){
   float sharp=style.z;
   vec3 base=tint.rgb, low=base, high=base;
   if(sharp<1. && style.y>=0.){
     vec2 uv=coverUV(ts,16./9.)*vec2(1.,90./96.);
     vec2 d=vec2(.62/160.,.62/96.);
     vec3 sum=preview(uv-d)+preview(uv+d)+preview(uv+vec2(d.x,-d.y))+preview(uv+vec2(-d.x,d.y));
     low=mix(base,.25*sum*vec3(.84,.88,1.),.44);
   }
   if(sharp>0.){
     vec3 rgb=textureLod(photo,coverUV(ts,style.w),0.).rgb;
     high=mix(base,rgb*vec3(.84,.88,1.),.59);
   }
   // Preserve the photograph through the centre. Drop the edges into
   // ink so the footer remains legible on a bright sky or sand.
   vec2 v=ts-vec2(.5,.38);
   pixel=vec4(mix(mix(low,high,sharp),base,clamp(dot(v,v)*1.14,0.,.65)),1.);
   return;
 }
 if(style.x==0.){pixel=vec4(tint.rgb,tint.a*texture(font,ts).r);return;}
 // Square, untextured quads (including the dimmer) need no distance field.
 if(style.x==1. && style.y==0.){pixel=tint;return;}
 if(style.x==3.){
   vec2 local=gl_FragCoord.xy-box.xy;
   if(any(lessThan(local,vec2(0)))||any(greaterThanEqual(local,box.zw)))discard;
   pixel=vec4(tint.rgb,tint.a*clamp(ts.y-abs(ts.x),0.,1.));return;
 }
 if(style.x==5.){
   // Same analytic falloff as the soft world effects; no texture fetch.
   float f=max(0.,1.-dot(ts,ts));
   pixel=vec4(tint.rgb,tint.a*f*f);return;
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
   if(style.w>0.){
     // The selected map's own tile, not a second HD request.
     float y=p.y/box.w;
     float shade=clamp(.18+.86*y+.19*(1.-p.x/box.z),.18,.96);
     pixel.rgb=mix(pixel.rgb,vec3(.025,.045,.079),shade);
   }
   pixel.a*=cover;
   return;
 }
 vec3 bg=tint.rgb;
 // Panel quads carry the layout's physical title height as a constant UV.
 if(ts.y>0.){
   float t=clamp(p.y/box.w,0.,1.);
   bg+=vec3(.025,.042,.065)*(1.-t);
   if(p.y<ts.x)bg+=vec3(.014,.029,.043)*(1.-.65*p.x/box.z);
   if(abs(p.y-ts.x)<.51)bg+=vec3(.049,.060,.070);
 } else if(p.y<ts.x)bg=vec3(.141,.153,.208);
 float a=tint.a;
 if(style.w>0. && cover>0.){
   vec3 sum=vec3(0.);vec2 dim=vec2(textureSize(scene,0));
   for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++)sum+=texture(scene,clamp((gl_FragCoord.xy+3.*vec2(x,y))/dim,0.,1.)).rgb;
   bg=mix(sum/25.,bg,a);a=1.;
 }
 int mask=int(style.z);
 bool hit=((mask&1)!=0&&p.x<12.)||((mask&2)!=0&&p.x>box.z-12.)||((mask&4)!=0&&p.y<12.)||((mask&8)!=0&&p.y>box.w-12.);
 vec3 edge=hit?vec3(.549,.769,.973):vec3(.314,.337,.435);
 if(ts.y>0.)edge=mix(vec3(.15,.20,.265),vec3(.25,.36,.46),clamp(1.-p.y/box.w,0.,1.));
 // One physical pixel on every straight edge; only the corners need
 // partial coverage. Highlight on hover without making the border grow.
 float border=clamp(d+1.5,0.,1.);
 float shadow=.53*exp(-max(0.,d)*.14);
 pixel=vec4(mix(vec3(.018,.019,.032),mix(bg,edge,border),cover),mix(shadow,mix(a,1.,border),cover));
}
