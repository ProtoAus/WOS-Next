// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(location=0) in vec3 normal;
layout(location=1) in vec3 viewDir;
layout(location=2) in vec3 local;
layout(location=3) flat in vec4 shell;
layout(location=4) flat in vec4 trim;
layout(location=5) flat in float aperture;
layout(location=0) out vec4 colour;
void main(){
    // Depth-writing coverage avoids showing the far side through each link.
    if (trim.a<1. && fract(52.982*fract(dot(gl_FragCoord.xy,vec2(.06711,.005837))))>trim.a) discard;
    int id=int(shell.w);
    vec3 n=normalize(normal), v=normalize(viewDir);
    float nv=clamp(dot(n,v),0.,1.);
    float rim=1.-nv; rim=rim*rim*rim;
    const vec3 l=vec3(-.447,-.358,.82);
    float key=max(0.,dot(n,l));
    float shine=max(0.,dot(reflect(-v,n),l));
    shine*=shine; shine*=shine; shine*=shine; shine*=shine;
    vec3 ink=vec3(.064,.081,.113), metal=vec3(.249,.288,.338);
    vec3 paint=shell.rgb, accent=trim.rgb;
    vec3 base=ink;
    if(id==1 || id==13) base=metal;
    if(id==3 || id==8 || id==9) base=paint;
    if(id==5 || id==15) base=mix(ink,metal,.45);
    if(id==2) base=metal;
    if(id==11) base=abs(local.z+4.25)<.42 || abs(local.z+8.75)<.48 ? accent : metal;
    float edge=clamp(.5+.5*dot(n,vec3(.77,.56,.30)),0.,1.);
    float sheen=edge*edge*edge;
    vec3 lit=base*(.65+.18*n.z+.30*key+.12*nv)+vec3(.21,.25,.32)*(rim+.85*shine+.49*sheen);
    if(id==3) lit+=.048*n.z+.028*clamp(local.z*.25,-1.,1.);
    // Smoked racing visor, inset signal blade and cut-off tips, no face sprites.
    if(id==10){
        float y=abs(local.y), z=local.z-.03-.22*max(0.,y-1.8);
        float blade=max(abs(z)-.40*aperture, y-3.98+z*.8);
        float aa=clamp(fwidth(z)*.55,.026,.6);
        float signal=1.-smoothstep(-aa,aa,blade);
        lit=vec3(.027,.045,.069)+vec3(.10,.16,.22)*smoothstep(-1.,3.,z);
        lit+=aperture*(accent*(.26*exp(-abs(z)*1.45)+signal*.88)+signal*.15);
        lit+=.09*smoothstep(.85,1.1,local.z)*(1.-smoothstep(1.3,3.,local.z));
    }
    if(id==8 || id==9){
        vec2 p=vec2(abs(local.y),local.z);
        // Two machined sections, inset spine and twin swept strips. An
        // analytic bevel keeps the panel readable with no normal map.
        float d=p.y-.44*p.x;
        float gap=abs(d-8.25);
        float bevel=smoothstep(.03,.29,gap);
        lit=mix(ink*.55,lit*(.94+.1*smoothstep(7.,13.,p.y)),bevel);
        if (p.y<6. || (id==9 && p.x<1.45)) lit=mix(lit,ink,.72);
        if (p.x>.45 && p.x<5.12 && abs(d-9.05)<.37) lit=accent*(.88+.19*key);
        if (id==9 && p.x<.43 && p.y>6.1 && p.y<12.8) lit=accent;
        if (id==8 && p.y>12.7 && p.y<13.3 && p.x<1.4) lit=metal;
    }
    if(id==14 || id==12){
        vec2 p=local.xz;
        if(id==14) p.x+=.32*p.y;
        float r=dot(p,p)*(id==14?.125:.37);
        lit=r<.11 ? accent : (r<.52 ? ink : (r<.8 ? metal : paint*.72));
    }
    if(id==16) lit=accent*1.06+.055;
    colour=vec4(lit,1.);
}
