// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(set=2,binding=0) uniform sampler2D image;
layout(location=0) in vec2 uv;
layout(location=1) in vec4 rgba;
layout(location=2) flat in float style;
layout(location=3) in vec2 flow;
layout(location=0) out vec4 outColour;
void main(){
 vec2 q=2.*uv-1.;
 if(style==7.||style==8.){
   vec2 noise=texture(image,flow).rg-.5;
   float edge=max(0.,1.-dot(q,q));
   if(style==7.){
     // Soft, broken lobes with a guaranteed transparent card boundary.
     float density=smoothstep(.15,1.,edge+1.8*noise.x+.85*noise.y);
     outColour=vec4(rgba.rgb,rgba.a*edge*density);
   }else{
     // Break up each rising tongue using a second advected noise octave.
     // Thin, irregular edges stay visible instead of a smooth glowing ball.
     vec2 fine=texture(image,flow.yx*3.15+noise.xy*.32).rg-.5;
     float rise=1.-uv.y;
     float x=(q.x+noise.y*(.2+rise))*(1.+rise*rise*.6);
     float flame=.68-x*x-q.y*q.y+noise.x*2.15+fine.x*1.65;
     vec3 hot=mix(rgba.rgb,vec3(1.,.93,.74),smoothstep(.08,1.12,flame)*.86);
     float density=smoothstep(.04,.34,flame)*smoothstep(0.,.3,edge);
     outColour=vec4(hot,rgba.a*density*clamp(.95+fine.y*1.8,0.,1.45));
   }
 }
 else if(style==9.)outColour=vec4(rgba.rgb,rgba.a*max(0.,1.-dot(q,q)));
 else if(style==2.||style==6.)outColour=texture(image,uv)*rgba;
 else if(style==3.){
   vec2 dx=dFdx(q)*.25, dy=dFdy(q)*.25;
   vec4 d=vec4(length(q+dx+dy),length(q+dx-dy),length(q-dx+dy),length(q-dx-dy));
   outColour=vec4(rgba.rgb,rgba.a*dot(clamp((1.17-d)/.92,0.,1.),vec4(.25)));
 }
 else if(style==4.)outColour=vec4(rgba.rgb,rgba.a*exp2(-5.*dot(q,q))*max(0.,1.-dot(q,q)));
 else if(style==1.)outColour=vec4(rgba.rgb,rgba.a*exp2(-10.*q.x*q.x)*max(0.,1.-abs(q.y)));
 else outColour=vec4(rgba.rgb,rgba.a*exp2(-7.*dot(q,q))*max(0.,1.-dot(q,q)));
}
