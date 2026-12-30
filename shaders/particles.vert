// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
// Fixed particle seeds are uploaded once with the level. A shared clock
// advances the entire batch, independent of frame rate or camera movement.
layout(location=0) in vec3 origin;
layout(location=1) in vec2 corner;
layout(location=2) in vec2 cycle;
layout(location=3) in vec3 velocity;
layout(location=4) in vec4 seed;
layout(set=1,binding=0,std140) uniform View {vec4 eye;vec4 forward;vec4 right;vec4 up;};
layout(set=1,binding=1,std140) uniform System {
 vec4 motion, opacity, size, colour, variation, timing;
 vec4 growth; // relative start, middle, end radius, normalized knot time
};
layout(location=0) out vec2 uv;
layout(location=1) out vec4 rgba;
layout(location=2) flat out float style;
layout(location=3) out vec2 flow;
void main(){
 // PCF: phase.yzw = fade-in end, fade-out start/end. motion.x
 // selects flat (-1), stationary rope (-2), or authored trail length.
 bool pcf=timing.w>0.;
 bool ribbon=pcf && motion.x==-2.;
 float age=fract(timing.x/cycle.y+cycle.x);
 if(ribbon)age=cycle.x;
 else if(opacity.w!=0.)age=pcf?timing.x/cycle.y:.5;
 float t=age*cycle.y;
 vec3 ray=origin-eye.xyz+velocity*t;
 ray.z-=motion.y*.5*t*t;
 uv=corner;
 style=motion.z;
 flow=vec2(0.);
 float radius=max(0.,mix(size.x,size.y,seed.x)+size.z*t);
 float d=dot(ray,forward.xyz);
 float fade=1.;
 if(style>=3. && style<=5.){
   float distanceFade=max(0.,1.-length(ray)/motion.w);
   fade=sin(age*3.14159265)*distanceFade;
   if(style==3.){
     // Source dustmotes use a fraction of depth as their half width.
     float px=radius*.0002*960.*right.w;
     fade*=min(1.,px*px/.36);
     radius=max(.6,px)*max(0.,d)/(960.*right.w);
   }else if(style==4.)radius*=2.;
 }
 if(pcf){
   radius*=age<growth.w ? mix(growth.x,growth.y,age/growth.w)
                        : mix(growth.y,growth.z,(age-growth.w)/max(1.-growth.w,.0001));
   if(timing.y>0.)fade=mix(opacity.z,fade,min(age/timing.y,1.));
   if(age>timing.z)fade*=clamp((timing.w-age)/max(.0001,timing.w-timing.z),0.,1.);
 }
 if((!ribbon && age>=seed.z) || d<-radius || dot(ray,ray)>motion.w*motion.w){
   gl_Position=vec4(0,0,2,1);rgba=vec4(0);return;
 }
 vec2 local=(corner-.5)*vec2(1,-1);
 vec3 offset;
 if(style==7.||style==8.){
   // BSP emitters: size.xy are the starting and final diameters. The
   // swept bounds include velocity and twice the larger diameter.
   radius=mix(size.x,size.y,age);
   flow=corner*vec2(.85,.62)+seed.xy+vec2(0.,age*.62);
   fade=smoothstep(0.,.08,age)*(1.-smoothstep(.45,1.,age));
   fade*=smoothstep(1.,max(2.,size.x*.6),d);
   if(style==7.){
     float roll=seed.x*6.2831853+size.w*t;
     float c=cos(roll),s=sin(roll);
     local=mat2(c,s,-s,c)*local;
     // Twist the rising plume separately from each puff's roll.
     float a=seed.y*6.2831853;
     ray.xy+=radius*.35*(vec2(cos(a+variation.x*t),sin(a+variation.x*t))-vec2(cos(a),sin(a)));
     if(opacity.z!=0.){
       // Keep jets discrete: turbulent drift, a shrinking bright centre
       // and occasional trailing puffs rather than a continuous beam.
       radius*=.52+.31*seed.x;
       ray.xy+=size.x*age*.36*vec2(cos(a),sin(a));
       rgba=vec4(colour.rgb,opacity.x*fade*(1.-.65*age)*(.28+.47*seed.y));
     }else rgba=vec4(colour.rgb,opacity.x*fade*(1.-.6*age));
   }else{
     bool ember=seed.w<0.;
     float flicker=sin(seed.x*6.2831853+timing.x*11.);
     ray.xy+=size.x*age*.18*vec2(flicker,cos(seed.y*6.2831853+timing.x*8.));
     if(ember){
       style=9.;
       radius=.034*size.x;
       local.y*=2.4;
       rgba=vec4(colour.rgb,fade*(.85+.15*flicker));
     }else{
       // A spreading bed with independently rising, twisting tongues.
       radius*=.74+.34*seed.y;
       local.y*=1.32;
       ray.z+=.06*size.x;
       vec3 heat=mix(colour.rgb,colour.rgb*colour.rgb,age);
       rgba=vec4(heat,fade*(.21+.045*flicker));
     }
   }
   offset=radius*(right.xyz*local.x+up.xyz*local.y);
 }else if(style==1.||style==6.){
   vec3 dir=velocity-vec3(0,0,motion.y*t);
   // Rain is a projected streak, not a vertically stretched camera sprite.
   vec3 side=cross(dir,forward.xyz);
   side*=inversesqrt(max(dot(side,side),.0001));
   float stretch=pcf ? min(.1,motion.x*inversesqrt(max(dot(dir,dir),.0001))):.025;
   offset=side*(local.x*radius*(pcf?.5:1.))-dir*(local.y*stretch);
 }else if(ribbon){
   vec2 side=vec2(-ray.y,ray.x);
   offset=(dot(side,side)>.0001?vec3(normalize(side),0.):right.xyz)*(local.x*radius);
 }else {
   float roll=size.w;
   if(pcf)roll+=colour.w*fract(17.1*seed.x+23.7*seed.y)+variation.w*t;
   if(roll!=0.){
     float s=sin(roll),c=cos(roll);local=mat2(c,s,-s,c)*local;
   }
   offset=radius*(pcf && motion.x==-1.?vec3(local,0.):right.xyz*local.x+up.xyz*local.y);
 }
 ray+=offset;
 d=dot(ray,forward.xyz);
 gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,d-1.,d);
 // PCFs use opacity.z for the fade-in start, not the legacy alpha slope.
 float alpha=opacity.x+seed.y*opacity.y+(pcf?0.:t*opacity.z);
 if(style<7.)rgba=vec4(clamp(colour.rgb+variation.rgb*seed.w,0.,1.),clamp(alpha*fade,0.,1.));
}
