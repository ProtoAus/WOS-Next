// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
// Rigid links, not four influences per vertex. Both LODs share a palette.
struct Joint { vec4 q; vec4 origin; };
layout(set=0,binding=0,std430) readonly buffer Rig { Joint joints[]; };
layout(set=1,binding=0,std140) uniform View {
    vec4 eye; vec4 forward; vec4 right; vec4 up; vec4 nearPlane;
};
layout(location=0) in ivec4 link;
layout(location=1) in ivec4 surface;
layout(location=2) in vec4 feetYaw;
layout(location=3) in vec4 motion;
layout(location=4) in vec4 paint;
layout(location=0) out vec3 normal;
layout(location=1) out vec3 viewDir;
layout(location=2) out vec3 local;
layout(location=3) flat out vec4 shell;
layout(location=4) flat out vec4 trim;
layout(location=5) flat out float aperture;
vec3 rotate(vec4 q,vec3 v){return v+2.*cross(q.xyz,cross(q.xyz,v)+q.w*v);}
vec3 yaw(vec3 v,vec2 rot){return vec3(v.x*rot.x-v.y*rot.y,v.x*rot.y+v.y*rot.x,v.z);}
void main(){
    // Near: one already posed palette, including two optional sockets.
    // Far: retain the original two-key GPU interpolation, no palette upload.
    bool live=motion.x<0.;
    if (link.w>=17 && (int(motion.z)&(1<<(link.w-17)))==0) {
        gl_Position=vec4(2.,2.,2.,1.);
        return;
    }
    Joint a=joints[(live?int(motion.y)*19:int(motion.x)*17)+link.w];
    if (!live && motion.z>0.) {
        Joint b=joints[int(motion.y)*17+link.w];
        a.q=normalize(mix(a.q, dot(a.q,b.q)<0.?-b.q:b.q, motion.z));
        a.origin=mix(a.origin,b.origin,motion.z);
    }
    local=vec3(link.xyz)/512.;
    vec3 p=rotate(a.q,local)+a.origin.xyz;
    vec3 n=rotate(a.q,vec3(surface.xyz)/127.);
    vec2 rot=vec2(feetYaw.w, motion.w);
    p=yaw(p,rot); normal=yaw(n,rot);
    shell=vec4(unpackUnorm4x8(uint(paint.x)).rgb,float(surface.w));
    vec2 face=unpackUnorm4x8(uint(paint.z)).rg;
    trim=vec4(unpackUnorm4x8(uint(paint.y)).rgb,face.x);
    aperture=face.y;
    if (paint.w>0.) {
        // Dressing room: screen-relative centre and pixels/unit, small overhead angle.
        vec2 xy=feetYaw.xy+vec2(-p.y*feetYaw.z, (p.z-34.+p.x*.135)*paint.w);
        gl_Position=vec4(xy, .004+p.x*.00004, 1.);
        viewDir=vec3(-1.,0.,.135);
    } else {
        vec3 ray=feetYaw.xyz+p-eye.xyz;
        float d=dot(ray,forward.xyz);
        gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,dot(ray,nearPlane.xyz)+nearPlane.w,d);
        viewDir=-ray;
    }
}
