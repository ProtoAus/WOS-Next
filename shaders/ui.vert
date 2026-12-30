// SPDX-License-Identifier: GPL-2.0-or-later
#version 450
// One 64-byte instance per quad, shared by glyphs, panels and graph samples.
layout(set=1,binding=0,std140) uniform Canvas{vec4 size;};
layout(location=0) in vec4 rect;
layout(location=1) in vec4 colour;
layout(location=2) in vec4 tex;
layout(location=3) in vec4 opts;
layout(location=0) out vec2 ts;
layout(location=1) out vec4 tint;
layout(location=2) flat out vec4 box;
layout(location=3) flat out vec4 style;
void main(){
    vec2 corner=vec2(gl_VertexIndex & 1, gl_VertexIndex >> 1);
    tint=colour; style=opts;
    vec2 xy;
    if(opts.x==3.){
        // Mouse trail: endpoint, delta, clip rectangle, half width.
        vec2 side=vec2(-rect.w,rect.z)*opts.z;
        ts=vec2((2.*corner.y-1.)*opts.y,opts.y);
        xy=rect.xy-corner.x*rect.zw+ts.x*side;
        box=tex;
    }else{
        float pad=opts.x==2.?38.:0.;
        xy=rect.xy-pad+corner*(rect.zw+2.*pad);
        ts=tex.xy+corner*tex.zw;
        box=rect;
    }
    gl_Position=vec4(xy/size.xy*vec2(2.,-2.)+vec2(-1.,1.),0.,1.);
}
