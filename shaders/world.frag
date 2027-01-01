// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
#extension GL_GOOGLE_include_directive : require
#ifdef SOLID
layout(early_fragment_tests) in;
#endif
layout(set=2,binding=0) uniform sampler2D albedo;
layout(set=2,binding=1) uniform sampler2D normalMap;
layout(set=2,binding=2) uniform sampler2D lightmap;
layout(set=2,binding=3) uniform sampler2D opaque;
layout(set=2,binding=4) uniform sampler2D directionPage;
layout(set=2,binding=5) uniform sampler2D secondLayer;
layout(set=2,binding=6) uniform sampler2D secondNormal;
layout(set=2,binding=7) uniform sampler2D modulation;
layout(set=2,binding=8) uniform samplerCube probe;
layout(set=2,binding=9) uniform sampler2D reflectMask;
layout(set=2,binding=10) uniform sampler2D detail;
layout(set=3,binding=0,std140) uniform Material {
 vec4 params, flags, tint, scrollRate;
 vec4 surface, reflection, emission, detailParams, phong, phase;
 vec4 sun, skyToLocal, fog, fogRange;
 // Water only, see scene::mirror::Look: the camera of the mirrored picture,
 // its water plane, and the part of the picture that was drawn.
 // Cubemaps with a room (scrollRate.w) have its corners and centre there.
 // mirrorEye.w is 2 if water that only asks for a cubemap uses it as well.
 vec4 mirrorEye, mirrorForward, mirrorRight, mirrorUp, mirrorPlane, mirrorPart;
};
layout(location=0) in vec2 uv;
layout(location=1) in vec2 lm;
layout(location=2) in vec3 vertexLight;
layout(location=3) in vec3 ray;
layout(location=4) in vec3 geometryNormal;
layout(location=5) in vec3 worldPos;
layout(location=6) flat in float directional;
#ifdef HOLES
vec4 outColour;
layout(location=0) out float opaqueRange;
#else
layout(location=0) out vec4 outColour;
#ifdef WATER_DEPTH
layout(location=1) out float opaqueRange;
#endif
#endif
#ifdef LAMPS
#include "lights.glsl"
#endif
#include "surfaces.glsl"
#include "layers.glsl"
vec3 linearize(vec3 a){return mix(a/12.92,pow((a+.055)/1.055,vec3(2.4)),greaterThan(a,vec3(.04045)));}
vec3 display(vec3 a){return mix(a*12.92,1.055*pow(max(a,vec3(0)),vec3(1./2.4))-.055,greaterThan(a,vec3(.0031308)));}
bool has(int bit){return (int(surface.x)&bit)!=0;}
vec3 unit(vec3 a){return a*inversesqrt(max(dot(a,a),1e-15));}
// The reference renderer uses a cubic B-spline on padded lightmap pages
// (P1275). Combine adjacent pairs with the hardware bilinear sampler.
vec3 baked(vec2 uvLight) {
 vec2 dim=vec2(textureSize(lightmap,0));
 vec2 p=uvLight*dim-.5, f=fract(p), a=1.-f;
 vec2 m=a*a*a/6., n=f*f*f/6.;
 vec2 lo=m+(4.-6.*f*f+3.*f*f*f)/6., hi=1.-lo;
 vec2 base=floor(p)+.5;
 vec2 left=(base-m/lo)/dim, right=(base+1.+n/hi)/dim;
 return mix(mix(texture(lightmap,left).rgb,texture(lightmap,vec2(right.x,left.y)).rgb,hi.x),
            mix(texture(lightmap,vec2(left.x,right.y)).rgb,texture(lightmap,right).rgb,hi.x),hi.y);
}
float grain(){return fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(.06711056,.00583715))))-.5;}
float murk(float depth){
 if(fog.w==0.||has(128))return 0.;
 return clamp((depth-fogRange.x)*fogRange.y,0.,fog.w);
}
vec3 haze(vec3 rgb,float depth){return mix(rgb,has(1024)?vec3(0):fog.rgb,murk(depth));}
vec4 layer(sampler2D image,vec2 st,vec3 p,vec3 n){
 return surface.y==0.?texture(image,st):surf_three_sides(image,p,n);
}
// Derive a tangent frame only on draws that need world-space speculars.
// Preserve reversed UV orientation without storing additional tangents.
vec3 mappedNormal(vec3 N,vec3 bump){
 vec3 a=cross(dFdy(ray),N),b=cross(N,dFdx(ray));
 vec3 T=a*dFdx(uv.x)+b*dFdy(uv.x), B=a*dFdx(uv.y)+b*dFdy(uv.y);
 float k=inversesqrt(max(1e-16,max(dot(T,T),dot(B,B))));
 return unit(N*bump.z+k*(bump.x*T+bump.y*B));
}
// A cubemap is right only where it was taken. Follow the ray to the wall of
// its room, and look from there. See scene::rooms.
vec3 roomward(vec3 R){
 if(scrollRate.w==0.)return R;
 vec3 low=mirrorEye.xyz, high=mirrorForward.xyz;
 vec3 p=clamp(worldPos,low,high);
 vec3 d=mix(R,vec3(1e-6),lessThan(abs(R),vec3(1e-6)));
 vec3 t=max((low-p)/d,(high-p)/d);
 vec3 at=p-mirrorRight.xyz+d*min(t.x,min(t.y,t.z));
 // Surfaces outside the room share the cubemap, but not its walls.
 return mix(unit(at),R,smoothstep(16.,96.,distance(p,worldPos)));
}
vec3 environment(vec3 I,vec3 N,float mask){
 vec3 colour=linearize(texture(probe,roomward(reflect(I,N))).rgb)*(has(131072)?.22:1.);
 return surf_cube_colour(colour,reflection.rgb*mask,surface.w,surface.z);
}
// Approximate linear compositing on a display-coded swapchain: find the
// straight colour and opacity that match the two endpoint backgrounds.
vec3 encodeSRGB(vec3 x){
 return mix(12.92*x,1.055*pow(x,vec3(1./2.4))-.055,greaterThan(x,vec3(.0031308)));
}
vec4 glassBlend(vec3 source,float alpha){
 // Exact endpoints avoid the 0.001 slope guard darkening fully clear
 // texels when many transparent layers overlap.
 if(alpha<=0.)return vec4(0.);
 if(alpha>=1.)return vec4(source,1.);
 vec3 c=max(source,vec3(0.));
 vec3 light=alpha*mix(c/12.92,pow((c+.055)/1.055,vec3(2.4)),greaterThan(c,vec3(.04045)));
 vec3 onBlack=encodeSRGB(light), onWhite=encodeSRGB(light+(1.-alpha));
 float a=clamp(1.-dot(onWhite-onBlack,vec3(.2126,.7152,.0722)),.001,1.);
 return vec4(onBlack/a,a);
}
// The resolved colour and eye-distance maps share a clamped screen UV.
// Both are read-only during the transparent pass, also with MSAA enabled.
vec3 behind(vec2 st){
 return detailParams.z==0.?texture(opaque,st).rgb:surf_screen_soft(opaque,st);
}
// Trace only the visible part of a reflection. Stop on the first opaque
// depth crossing; reject silhouettes and fade to the authored probe at edges.
vec4 reflectedScene(vec2 screen,float eye,vec3 rayDir){
 vec3 forward=sun.xyz, right=skyToLocal.xyz;
 vec3 dir=vec3(dot(rayDir,right),dot(rayDir,cross(right,forward)),dot(rayDir,forward));
 vec2 slope=vec2(.5,-.8)*skyToLocal.w;
 float t=0.,stepSize=max(2.,eye*.0125);
 for(int j=0;j<10;j++){
   t+=stepSize;
   float z=eye+t*dir.z;
   if(z<=1.)break;
   vec2 st=((screen-.5)*eye+slope*dir.xy*t)/z+.5;
   vec2 edge=min(st,1.-st);
   float border=min(edge.x,edge.y);
   if(border<=0.)break;
   float hit=textureLod(directionPage,st,0.).r;
   if(z>=hit){
     if(z-hit<stepSize+2.)return vec4(textureLod(opaque,st,0.).rgb,smoothstep(0.,.035,border));
     break;
   }
   stepSize*=1.52;
 }
 return vec4(0.);
}
// The scene mirrored in the water, along the reflected ray. The picture may be
// a few frames old, and ripples bend the ray: follow it to the depth that the
// picture shows, so that near and far things both stay where they belong.
vec2 mirrorPlace(vec3 v){
 vec2 st=.5+vec2(.5,-.5)*vec2(dot(v,mirrorRight.xyz)*mirrorRight.w,dot(v,mirrorUp.xyz)*mirrorUp.w)
         /max(dot(v,mirrorForward.xyz),1.);
 return clamp(st,mirrorPart.xy,mirrorPart.zw);
}
vec3 mirroredScene(vec3 rayDir){
 vec3 from=worldPos-mirrorEye.xyz;
 float start=dot(from,mirrorForward.xyz), slope=max(dot(rayDir,mirrorForward.xyz),.05);
 vec2 st=mirrorPlace(from);
 for(int i=0;i<2;i++){
   // Water reuses these two bindings, it has no second layer.
   float depth=textureLod(secondNormal,st,0.).r;
   st=mirrorPlace(from+rayDir*(max(depth-start,0.)/slope));
 }
 return textureLod(secondLayer,st,0.).rgb;
}
bool hasMirror(vec3 N){
 return mirrorEye.w>(has(262144)?0.:1.) && abs(dot(N,mirrorPlane.xyz))>.99
     && abs(dot(worldPos,mirrorPlane.xyz)-mirrorForward.w)<mirrorPlane.w;
}
void main(){
 int kind=int(params.x);
#ifdef WATER_DEPTH
 opaqueRange=kind==6||kind==8?65504.:min(65504.,1./gl_FragCoord.w);
#endif
 if(kind==5){
   float fade=max(0.,1.-dot(uv,uv));
   outColour=vec4(vertexLight,fade*fade*lm.x*(lm.y>.5?.95:.78));return;
 }
 if(kind==6){outColour=vec4(haze(texture(albedo,uv).rgb*tint.rgb,1e7),1.);return;}
 if(kind==8){outColour=vec4(0);return;}
 if(kind==13){
   // The place that is read moves with the scroll setting, so the light
   // itself drifts the other way.
   vec3 glow=surf_sign_glow(albedo,secondLayer,detail,uv,-scrollRate.xy,params.y,tint.rgb);
   outColour=vec4(haze(glow,length(ray)),1.);return;
 }
 if(kind==10||kind==11||kind==15){
   float fade=1.;
   vec4 texel=texture(albedo,uv);
   if(flags.w==0.){
     vec2 q=2.*uv-1.;
     float r2=dot(q,q);
     texel.a=exp2(-6.*r2)*clamp(1.-r2,0.,1.);
   }
   // Fade the whole card from its centre, not its four corners.
   float d=lm.x;
   if(kind==11)fade=surf_halo_dim(d,phase.x,phase.y,phase.z);
   else if(phase.w>0.)fade=surf_sprite_dim(d);
   outColour=vec4(texel.rgb*vertexLight,texel.a*fade*lm.y*tint.a);return;
 }
 float time=params.y;
 vec3 I=unit(ray);
 vec3 N=unit(geometryNormal);
#ifndef SOLID
 // Where the pipeline shows one side only, smooth normals have no say in it.
 if(has(1048576)&&!has(4194304)&&!has(8388608)&&dot(N,I)>0.)discard;
#endif
 if(dot(N,I)>0.)N=-N;
 if(kind==9 && has(4)){
   // WindowImposter is a view through the wall, not a mirror.
   outColour=vec4(haze(texture(probe,I).rgb*tint.rgb,length(ray)),tint.a);return;
 }
 if(kind==3||kind==4){
   bool water=kind==3;
   vec4 ripple=texture(normalMap,uv*(water?surface.y:1.)+scrollRate.xy*time);
   vec3 bump=ripple.xyz*2.-1.;
   vec2 screen=gl_FragCoord.xy/vec2(textureSize(opaque,0));
   float eye=1./gl_FragCoord.w;
   float range=length(ray);
   vec3 worldN=mappedNormal(N,bump*vec3(1.,water?1.:-1.,1.));
   if(!water){
     // Half the light: a pane without a tint picture changes nothing.
     vec3 image=flags.w!=0.?texture(albedo,uv).rgb:vec3(.7353569);
     vec3 rgb=surf_glass_tint(behind(screen+bump.xy*ripple.a*reflection.w),emission.rgb,image);
     if(flags.x!=0. && has(4))rgb+=display(environment(I,worldN,ripple.a));
     outColour=vec4(haze(rgb,range),tint.a*ripple.a);return;
   }
   bool below=phase.w>0.;
   float murky=phase.z>0.?1./phase.z:0.;
   // Match the material's distortion falloff and stop foreground geometry
   // leaking into the water silhouette when a perturbed ray misses the pool.
   float fade=detailParams.y>detailParams.x?smoothstep(detailParams.x,detailParams.y,range):0.;
   float back=phase.z<0.?eye:texelFetch(directionPage,ivec2(gl_FragCoord.xy),0).r;
   // Strong ripples send neighbouring pixels far apart. Take calmer ones then,
   // but only to look through: reflections keep the fine ones.
   vec2 size=vec2(textureSize(opaque,0));
   float calm=clamp(log2(max(reflection.w*size.x/768.,1.)),0.,2.);
   vec4 bent=calm>0.?texture(normalMap,uv*surface.y+scrollRate.xy*time,calm):ripple;
   float distort=(1.-fade)*min(1.,512./eye);
   if(!below && flags.w==0.)distort*=surf_water_shore(back-eye,murky);
   vec2 delta=unit(bent.xyz*2.-1.).xy*vec2(1.,-1.)*reflection.w*bent.a*distort;
   // What one pixel covers behind the water. If that is more than a pixel of
   // the picture, look at two places of it, or fine sand turns into noise.
   vec2 across=dFdx(delta), down=dFdy(delta);
   float wide=length(across*size), high=length(down*size);
   vec2 apart=wide>high?across:down;
   int looks=detailParams.z==0. && max(wide,high)>1.?2:1;
   apart*=min(1.,16./max(max(wide,high),1.))*float(looks-1);
   // On a plane, reciprocal depth varies linearly across screen pixels.
   // Test the perturbed ray against that plane rather than this pixel's Z.
   float wd=gl_FragCoord.w;
   vec2 slope=vec2(dFdx(wd),dFdy(wd))*size;
   vec3 rgb=vec3(0.);
   for(int i=0;i<looks;i++){
     vec2 at=delta+(i==0?.25:-.25)*apart;
     vec2 st=screen+at;
     float shifted=wd+dot(slope,at);
     float z=phase.z<0.?eye:textureLod(directionPage,st,0.).r;
     float path=back-eye;
     if(phase.z>=0. && (shifted<=0. || z*shifted<=1. || any(greaterThan(abs(st-.5),vec2(.5)))))
       st=screen;
     else if(phase.z>=0.)path=z-1./shifted;
     if(below)path=eye;
     vec3 seen=behind(st);
     if(detailParams.z>0.)seen*=emission.rgb;
     rgb+=mix(seen,phong.rgb,phase.z<-1.5?1.:surf_water_murk(path,murky));
   }
   rgb/=float(looks);
   if(flags.w!=0.){
     vec4 base=texture(albedo,uv);
     rgb=mix(rgb,base.rgb,base.a);
   }
   bool mirror=hasMirror(N);
   if(flags.x!=0. && !below && (has(4)||has(262144)||mirror)){
     float fresnel=has(524288)?phong.w:surf_water_mirror(I,worldN);
     vec3 refl=has(4)?display(environment(I,worldN,1.)):phong.rgb;
     vec3 wave=unit(mix(N,worldN,clamp(phase.y*ripple.a*distort,0.,1.)));
     if(mirror){
       vec3 bounced=reflect(I,wave);
       // A steep ripple must not send the ray into the water.
       bounced=unit(bounced+N*max(0.,.02-dot(bounced,N)));
       refl=mirroredScene(bounced)*reflection.rgb;
     }else if(has(262144) && phase.z>=0. && fresnel*(1.-fade)>.01){
       vec4 hit=reflectedScene(screen,eye,reflect(I,wave));
       refl=mix(refl,hit.rgb*reflection.rgb,hit.a*(1.-fade));
     }
     rgb=mix(rgb,refl,fresnel);
   }
   outColour=vec4(haze(rgb,range),tint.a);return;
 }
 if(kind==14){
   // UnlitTwoTexture: only the VMT-selected layer scrolls.
   vec2 shift=scrollRate.xy*time;
   vec4 texel=texture(albedo,uv+(1.-phase.w)*shift)*texture(secondLayer,uv+phase.w*shift);
   float fade=phase.y>0.?clamp(phase.x-phase.y*length(ray),0.,1.):1.;
   if(phase.z>0.)fade*=1.+.05*sin(time*6.2831853/phase.z);
   float a=has(1024)?1.:texel.a;
   outColour=vec4(haze(texel.rgb*tint.rgb,length(ray)),clamp(tint.a*a*fade,0.,1.));return;
 }
 vec2 st=uv+scrollRate.xy*time;
 vec3 p=(worldPos*skyToLocal.w+skyToLocal.xyz)*surface.y;
 vec4 base=layer(albedo,st,p,N);
 if(has(2097152)){
   outColour=vec4(mix(vec3(.5),base.rgb*tint.rgb,base.a*tint.a),1.);return;
 }
 float a=vertexLight.x;
 if(kind==7 && has(4096)){
   if(has(2))a=surf_layer_edge(a,texture(modulation,uv).rg);
   base=mix(base,layer(secondLayer,st,p,N),a);
 }
#ifdef HOLES
 if(base.a<flags.z)discard;
 return;
#endif
 float opacity=params.w==0.?1.:base.a;
#ifndef SOLID
 if(flags.z<0.){
   // Hardware alpha-to-coverage. Keep the material's threshold at half
   // coverage and the edge about one pixel wide, even in a close-up.
   float ref=-flags.z;
   float width=min(max(fwidth(base.a),.25),2.*min(ref,1.-ref));
   opacity=clamp(.5+(base.a-ref)/width,0.,1.);
   if(opacity==0.)discard;
 }else if(base.a<flags.z)discard;
#endif
 if(has(256)){
   base.rgb=surf_detail(base.rgb,texture(detail,st*detailParams.x),detailParams.y,int(detailParams.z));
 }
 if(has(16384)&&kind!=2 && vertexLight.y==0.)opacity*=vertexLight.x;
 base.rgb*=tint.rgb;
 vec3 light=vec3(1.);
 bool lit=(kind==0||kind==7)&&lm.x>=0.&&params.z==0.;
 bool ldr=scrollRate.z!=0.;
 if(lit){
   vec3 page=baked(lm);
   if(ldr){
     // Undo the UNORM conversion and overbright *after* filtering. P2883
     // lights LDR surfaces through a half-range, gamma-2.2 light sample.
     vec3 value=linearize(page*(2.*1023./1024.));
     page=min(vec3(1.),.5*pow(value,vec3(1./2.2)));
   }
   light=linearize(page)*4.5947934;
 }
 if(kind==2&&params.z==0.)light=lm.x < -2.5 ? linearize(vertexLight) : vertexLight;
 bool spec=flags.x!=0.&&params.z==0.&&(has(4)||has(512));
 vec4 normal=vec4(0.,0.,1.,1.);
 bool directed=lit&&directional<0.;
 if(has(1)&&(directed||spec)){
   normal=layer(normalMap,uv,p,N);
   if(has(8192))normal=mix(normal,layer(secondNormal,uv,p,N),a);
   // Self-shadowed bump pictures hold the three parts, not a normal.
   bool ssbump=has(32768)&&kind!=7;
   vec3 parts=normal.rgb;
   normal.xyz=ssbump?surf_three_normal(parts):unit(normal.xyz*2.-1.);
   if(directed){
     if(!ssbump)parts=surf_three_parts(normal.xyz);
     light*=surf_three_light(parts,texture(directionPage,lm).rgb,!(ssbump&&ldr));
   }
 }
#ifdef LAMPS
 vec3 shine=vec3(0.);
 float fogged=murk(length(ray));
 // Nothing is left of the light where the fog is complete.
 if((kind==0||kind==2||kind==7)&&params.z==0.&&fogged<1.){
   Lit lamps=lampLight(worldPos*skyToLocal.w+skyToLocal.xyz,has(1)?mappedNormal(N,normal.xyz):N,-I);
   light+=lamps.matt;
   shine=lamps.shine;
 }
#endif
 // VertexLitGeneric modulates the display colour before adding reflections.
 bool model=kind==2&&ldr&&params.z==0.;
 vec3 rgb=model?linearize(base.rgb*display(light)):linearize(base.rgb)*light;
 if(has(64))rgb=mix(rgb,linearize(base.rgb)*emission.rgb,base.a);
#ifdef LAMPS
 rgb+=shine;
#endif
 if(spec){
   vec3 worldN=has(1)?mappedNormal(N,normal.xyz):N;
   if(has(4)){
     float mask=has(8)?texture(reflectMask,st).r:has(16)?1.-base.a:has(32)?normal.a:1.;
     rgb+=environment(I,worldN,mask)*(has(131072)?clamp(light,vec3(.06),vec3(1.)):vec3(1.));
   }
   if(has(512)&&sun.w>0.){
     float shine=pow(max(0.,dot(worldN,unit(sun.xyz-I))),emission.w);
     rgb+=phong.rgb*phong.w*shine*max(0.,dot(worldN,sun.xyz))*(has(2048)?base.a:normal.a)*min(light,vec3(1.));
   }
 }
 float gain=kind==0&&!ldr&&params.z==0.?1.025:1.;
#ifndef SOLID
 if(has(1048576)){
   vec4 glass=glassBlend(gain*display(rgb),clamp(opacity*tint.a,0.,1.));
   outColour=vec4(haze(glass.rgb,length(ray)),glass.a);return;
 }
#endif
#ifdef LAMPS
 // Lamps fade over long walls in the dark, where steps would show. And fog
 // is light too: it adds up before the picture gets its display curve.
 vec3 shaded=display(mix(rgb,linearize(has(1024)?vec3(0):fog.rgb),fogged));
 if(params.w==0.)shaded+=grain()/255.;
#else
 vec3 shaded=haze(gain*display(rgb),length(ray));
 // Match the old Vulkan display transfer's zero-mean interleaved gradient
 // noise while the colour is still floating point, before UNORM rounding.
 if(ldr&&params.z==0.&&params.w==0.) {
   // The LDR path resolves an RGB10 scene before adding display noise.
   // Reproduce its 10-bit quantization without a separate full-screen pass.
   // Never inject dither into a translucent source before computing alpha.
   shaded=round(clamp(shaded,0.,1.)*1023.)*(1./1023.);
   float lum=dot(shaded, vec3(.2126,.7152,.0722));
   shaded+=grain()*smoothstep(2./255.,.04,lum)/255.;
 }
#endif
 outColour=vec4(shaded,opacity*tint.a);
}
