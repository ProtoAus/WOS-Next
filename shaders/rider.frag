// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
layout(location=0) in vec3 normal;
layout(location=1) in vec3 viewDir;
layout(location=2) in vec3 local;
layout(location=3) flat in vec4 shell;
layout(location=4) flat in vec4 trim;
layout(location=5) flat in float aperture;
layout(location=0) out vec4 colour;
// Whole numbers in, and worked out in whole numbers: the same corner has to
// come out the same from every cell around it, or the noise has edges.
float hash(vec2 p){
    uvec2 q=uvec2(ivec2(p))*uvec2(1597334673u,3812015801u);
    uint n=(q.x^q.y)*1597334673u;
    return float(n>>8)/16777216.;
}
float noise(vec2 p){
    vec2 i=floor(p), f=fract(p);
    f*=f*(3.-2.*f);
    return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),
               mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);
}
// Added to the picture (rider_gpu.h), so black is nothing at all.
vec3 light(int id){
    if(id==26){
        // Foot at 0, tip at 1. Two sheets of noise rise through a teardrop;
        // what is hot is near the middle of the foot.
        float y=local.y, t=aperture;
        float n=.65*noise(vec2(local.x*2.1+3.*floor(t/7.3),y*2.6-t*4.3))
               +.35*noise(vec2(local.x*4.7-t*.9,y*5.8-t*8.1));
        float x=local.x+(n-.5)*(.25+1.3*y);
        float wide=sqrt(smoothstep(0.,.2,y))*pow(1.-y,.72)*.92;
        float body=1.-smoothstep(.15*wide,wide+.001,abs(x));
        float heat=body*(1.3-1.25*y+.9*(n-.5));
        vec3 c=shell.rgb*smoothstep(.02,.5,heat);
        c+=trim.rgb*smoothstep(.42,1.,heat)*.8;
        return c*(1.-smoothstep(.75,1.,y));
    }
    if(id==29){
        float y=local.y, r=abs(local.x)/max(1.-y,.03);
        float k=exp(-3.5*r*r)*(1.-y)*(1.-y)*smoothstep(0.,.14,y);
        return mix(shell.rgb,trim.rgb,exp(-9.*r*r))*k;
    }
    if(id==30){
        // A lamp shining up: wider and weaker to nothing at the top.
        float y=local.y, x=local.x/mix(aperture,1.,y);
        float k=max(1.-x*x,0.), far=1.-y;
        return mix(shell.rgb,trim.rgb,k*k*far)*k*k*far*sqrt(far)*smoothstep(0.,.03,y);
    }
    float d=length(local.xy);
    if(d>=1.) return vec3(0.);
    if(id==24 || id==25){
        // Nothing over the thing itself but a rim; then it falls off.
        float out_=(d-aperture)/(1.-aperture);
        float soft=(1.-out_)*(1.-out_)*(1.-out_);
        float k=out_>0. ? .72*soft+.55*exp(-60.*out_*out_)
                        : exp(-90.*out_*out_)+.10;
        return shell.rgb*k;
    }
    float k=1.-d*d;
    return shell.rgb*k*k*(id==27?1.:k);
}
void main(){
    // Depth-writing coverage avoids showing the far side through each link.
    if (trim.a<1. && fract(52.982*fract(dot(gl_FragCoord.xy,vec2(.06711,.005837))))>trim.a) discard;
    int id=int(shell.w);
    if(id>=24 && id<31){ colour=vec4(light(id),0.); return; }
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
    if(id==3 || id==8 || id==9 || id>=17) base=paint;
    if(id==5 || id==15) base=mix(ink,metal,.45);
    if(id==2) base=metal;
    if(id==11) base=abs(local.z+4.25)<.42 || abs(local.z+8.75)<.48 ? accent : metal;
    float edge=clamp(.5+.5*dot(n,vec3(.77,.56,.30)),0.,1.);
    float sheen=edge*edge*edge;
    vec3 lit=base*(.65+.18*n.z+.30*key+.12*nv)+vec3(.21,.25,.32)*(rim+.85*shine+.49*sheen);
    if(id==3) lit+=.048*n.z+.028*clamp(local.z*.25,-1.,1.);
    // Two round lights on the smoked visor. Helmet-local units keep the
    // eyes circular on both meshes; the blink closes them vertically.
    if(id==10){
        float z=local.z;
        vec2 p=vec2(abs(local.y)-1.66,z);
        float aa=clamp(.5*max(fwidth(local.y),fwidth(z)),.025,.85);
        p.y/=max(aperture,.01);
        float eye=1.-smoothstep(1.14-aa,1.14+aa,length(p));
        vec2 spot=vec2(-.39*sign(local.y),.49);
        float glint=1.-smoothstep(.32-aa,.32+aa,length(p-spot));
        lit=vec3(.027,.045,.069)+vec3(.10,.16,.22)*smoothstep(-1.,3.,z);
        lit+=aperture*eye*mix(accent+.1,vec3(1.),glint);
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
    if(id==18) lit=paint*(.92+.2*nv)+rim*.15;
    if(id==19 || id==20){
        // Two bowed seams around the spinning cover. Collapse the individual
        // stitch marks before they get small enough to shimmer.
        vec3 p=normalize(local);
        float seam=abs(p.x+.34*(p.y*p.y-p.z*p.z))-.42;
        float aa=clamp(fwidth(seam),.01,.25);
        if(id==20){
            // On fire: scorched in patches, embers along their edges.
            float burn=.5*noise(p.xy*2.3+7.)+.3*noise(p.yz*3.7+3.)+.2*noise(p.zx*7.1);
            float soot=smoothstep(.5,.72,burn);
            float ember=smoothstep(.44,.52,burn)*(1.-smoothstep(.52,.6,burn));
            lit=mix(lit,vec3(.16,.09,.06),.72*soot)+vec3(1.,.3,.03)*.55*ember;
        }
        float thread=sin(20.*atan(p.y,p.z+.00001)+seam*14.);
        float width=.036+.075*smoothstep(.25,.65,thread)*(1.-smoothstep(.025,.12,aa));
        lit=mix(lit,accent,(1.-smoothstep(width-aa,width+aa,abs(seam)))*(1.-smoothstep(.12,.24,aa)));
        // Lit by its own flames, from behind.
        if(id==20) lit=lit*vec3(.96,.91,.86)+vec3(1.,.34,.04)*pow(1.-nv,2.4)*.8;
    }
    if(id==21){
        float band=fract(7.*local.z+.28*local.y);
        lit*=.64+.36*smoothstep(.015,.13,band);
    }
    if(id==23) lit=mix(paint,accent,local.z);
    if(id==31){
        // A dizzy eye: one spiral on white, turned by what the colour holds.
        float turn=6.2831853*(shell.r*65280.+shell.g*255.)/65535.;
        float r=length(local.xy), wide=.46;
        float at=fract(r/wide-(atan(local.y,local.x)+turn)/6.2831853);
        float line=abs(at-.5)*wide, aa=clamp(fwidth(r),.01,.3);
        float ink=1.-smoothstep(.105-aa,.105+aa,line);
        vec3 eye=mix(vec3(.97),vec3(.26,.05,.36),ink*(1.-smoothstep(.86,.9,r)));
        lit=mix(eye,vec3(.05,.03,.08),smoothstep(.93-aa,.93+aa,r))*(.9+.1*nv);
    }
    if(id==32) lit=mix(paint,accent,local.z)*(.72+.2*n.z+.3*key)+.1*rim;
    if(id==22){
        float h=abs(local.z);
        if(h<.26) lit=h<.18 ? accent*(.91+.18*key) : ink;
        if(h>.67 && h<.73) lit=metal;
    }
    colour=vec4(lit,1.);
}
