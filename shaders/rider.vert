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
// Your own hands and what is in them: forward, left, up. Reserve a shallow
// depth range so a wall can't cut the bat off; keep normal self-occlusion.
void held(vec3 p){
    gl_Position=vec4(-p.y*1.36*min(right.w/up.w,.82),p.z*1.36,.045*(p.x-1.),p.x);
    viewDir=-p;
}
// Arena instances share the vertex and instance strides, not the joint palette.
void prop(){
    local=vec3(link.xyz)/512.;
    vec3 p;
    float finish=floor(abs(paint.z));
    if(link.w==-3){
        // Light: a square that faces the eye, or lies on the floor, or hangs
        // on an axis (a flame, from a little before its foot to the tip).
        bool mine=paint.z<0.;
        vec3 x=mine?vec3(0,-1,0):right.xyz, y=mine?vec3(0,0,1):up.xyz;
        if(finish==27.){ x=vec3(1,0,0); y=vec3(0,1,0); }
        p=feetYaw.xyz;
        if(dot(motion.xyz,motion.xyz)>0.){
            vec3 sight=mine?p:p-eye.xyz;
            vec3 side=cross(motion.xyz,sight);
            // End on: nothing to hang it on, so it faces the eye after all.
            x=normalize(side+x*.02*length(motion.xyz)*length(sight));
            local.y=.5+.5*local.y;
            p+=motion.xyz*(finish==30.?local.y:1.18*local.y-.18);
            p+=x*local.x*feetYaw.w;
        }else p+=(x*local.x+y*local.y)*feetYaw.w;
        normal=vec3(0,0,1);
    }else if(link.w==-2){
        p=feetYaw.xyz+feetYaw.w*local;
        normal=local;
        local.xz=mat2(motion.y,motion.x,-motion.x,motion.y)*local.xz;
    }else{
        vec3 axis=normalize(motion.xyz);
        vec3 x=normalize(cross(abs(axis.z)<.95 ? vec3(0,0,1) : vec3(0,1,0),axis));
        vec3 radial=x*local.x+cross(axis,x)*local.y;
        p=feetYaw.xyz+motion.xyz*local.z+radial*mix(feetYaw.w,motion.w,local.z);
        normal=surface.z!=0 ? axis*sign(float(surface.z))
            : radial+axis*((feetYaw.w-motion.w)/length(motion.xyz));
    }
    shell=vec4(unpackUnorm4x8(uint(paint.x)).rgb,finish);
    trim=vec4(unpackUnorm4x8(uint(paint.y)).rgb,1.-2.*fract(abs(paint.z)));
    aperture=link.w==-3?motion.w:1.;
    if(paint.z<0.) held(p);
    else{
        vec3 ray=p-eye.xyz;
        gl_Position=vec4(dot(ray,right.xyz)*right.w,dot(ray,up.xyz)*up.w,
                         dot(ray,nearPlane.xyz)+nearPlane.w,dot(ray,forward.xyz));
        viewDir=-ray;
        if(finish==25.) gl_Position.z=.05*gl_Position.w; // through the walls
    }
}
void main(){
    if(link.w<0){prop();return;}
    // Near: one already posed palette, including two optional sockets.
    // Far: retain the original two-key GPU interpolation, no palette upload.
    bool live=motion.x<0.;
    // Beside the gear bits: 16 and 32 for a right and a left hand that is
    // drawn in full elsewhere, 64 for your own two arms and nothing else.
    int parts=live?int(motion.z):0;
    bool hands=(parts&64)!=0;
    if ((hands ? link.w<11 || link.w>16
               : link.w>=17 && (int(motion.z)&(1<<(link.w-17)))==0)
        || (link.w==13 && (parts&32)!=0) || (link.w==16 && (parts&16)!=0)) {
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
    vec3 p=rotate(a.q,local)*(hands?feetYaw.w:1.)+a.origin.xyz;
    vec3 n=rotate(a.q,vec3(surface.xyz)/127.);
    vec2 rot=vec2(feetYaw.w, motion.w);
    if(!hands){ p=yaw(p,rot); n=yaw(n,rot); }
    normal=n;
    shell=vec4(unpackUnorm4x8(uint(paint.x)).rgb,float(surface.w));
    vec2 face=unpackUnorm4x8(uint(paint.z)).rg;
    trim=vec4(unpackUnorm4x8(uint(paint.y)).rgb,face.x);
    aperture=face.y;
    if (hands) held(p);
    else if (paint.w>0.) {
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
