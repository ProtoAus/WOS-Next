// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
// One segment of a path for each instance, equally wide on the screen anywhere.
// The points stay on the card; only the list of segments in view is sent.
layout(location=0) in uint segment;
// Where, and when in ticks. Below zero: nothing leads on from this point.
layout(set=0,binding=0,std430) readonly buffer Points{vec4 points[];};
layout(set=1,binding=0,std140) uniform View{vec4 eye;vec4 forward;vec4 right;vec4 up;vec4 near;};
// look: the shown moment, how long it stays bright, one over the fade, and how
// much of the light the fade takes. size: the picture and the width, in pixels.
layout(set=1,binding=1,std140) uniform Path{vec4 colour;vec4 look;vec4 size;};
layout(location=0) flat out vec4 tint;
const float NEAR=1.01;
vec4 seen(vec3 p){
    vec3 ray=p-eye.xyz;
    return vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,dot(ray,near.xyz)+near.w,dot(ray,forward.xyz));
}
void main(){
    vec4 from=points[segment], to=points[segment+1];
    vec4 a=seen(from.xyz), b=seen(to.xyz);
    gl_Position=vec4(0.,0.,2.,1.);
    tint=vec4(0.);
    if(from.w<0.||max(a.w,b.w)<NEAR)return;
    // Cut it before the eye, or an end behind it would turn up in front.
    if(a.w<NEAR)a=mix(a,b,(NEAR-a.w)/(b.w-a.w));
    else if(b.w<NEAR)b=mix(b,a,(NEAR-b.w)/(a.w-b.w));
    vec2 way=(b.xy/b.w-a.xy/a.w)*size.xy;
    float len=length(way);
    if(len<1e-4)return;
    vec4 end=gl_VertexIndex<2?a:b;
    float side=(gl_VertexIndex&1)==0?1.:-1.;
    end.xy+=vec2(-way.y,way.x)/len*side*size.z/size.xy*end.w;
    gl_Position=end;
    float far=clamp((abs(from.w-look.x)-look.y)*look.z,0.,1.);
    tint=vec4(colour.rgb,colour.a*(1.-look.w*far));
}
