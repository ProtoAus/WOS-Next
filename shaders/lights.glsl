// SPDX-License-Identifier: GPL-2.0-or-later
// Real-time lamps, see scene::lights. Written for this renderer.
// The including shader says at which binding the three buffers start.
struct Lamp {
 vec4 place;  // and how far it reaches
 vec4 colour; // and what it does: 1 lights matt surfaces, 2 shines on them
 vec4 axis;   // and the cosine of the cone's edge, -2 without one
 vec4 fall;   // strength is 1/(x + y d + z d d); w: 1 over the soft edge
};
layout(std430,set=2,binding=LAMPS) readonly buffer Grid {
 vec4 gridLow;    // and 1 over the edge of a block
 uvec4 gridSize;  // and the first lamp that is in no cell
 uvec4 gridLoose; // how many of those
 uint grid[];
};
layout(std430,set=2,binding=LAMPS+1) readonly buffer Lists { uint listed[]; };
layout(std430,set=2,binding=LAMPS+2) readonly buffer Lamps { Lamp lamps[]; };
// Per-view masks, see scene::lights::Tiles. Pack four strips per std140 slot.
layout(std140,set=3,binding=1) uniform LightTiles {
 vec2 tileScale;
 uint excluded, spare;
 uvec4 columns[4], rows[3], depths[8];
};
const uint BLOCK_CELLS=16u;
struct Lit { vec3 matt, shine; };
void lampAdd(uint id,vec3 p,vec3 N,vec3 V,inout Lit sum){
 vec4 place=lamps[id].place;
 vec3 d=place.xyz-p;
 float r2=dot(d,d);
 float nl=dot(N,d);
 if(nl<=0.||r2>=place.w*place.w)return;
 float r=sqrt(r2);
 vec3 L=d/r;
 vec4 colour=lamps[id].colour, axis=lamps[id].axis, fall=lamps[id].fall;
 // Full strength for most of the way, then nothing at its end.
 float x=r2/(place.w*place.w);
 x*=x;
 float power=nl/r*(1.-x*x)/(fall.x+r*(fall.y+r*fall.z));
 if(axis.w>-1.5)power*=clamp((-dot(L,axis.xyz)-axis.w)*fall.w,0.,1.);
 int kind=int(colour.w);
 if((kind&1)!=0)sum.matt+=colour.rgb*power;
 if((kind&2)!=0){
   // The shine of a fully rough surface that is no metal. Its highlight is as
   // broad as can be; with the shadowing of such a surface only the angle
   // between eye and half vector is left. Fitted to pictures of the game.
   float vh=.5*length(L+V);
   float f=1.-min(vh,1.);
   float g=f*f;
   sum.shine+=colour.rgb*(power*(.0374+.9626*g*g*f)*.0795775/max(vh,1e-3));
 }
}
void lampList(uint at,vec3 p,vec3 N,vec3 V,inout Lit sum){
 uint first=at>>8, end=first+(at&255u);
 for(uint i=first;i<end;i++)lampAdd(listed[i],p,N,V,sum);
}
// V points to the eye.
Lit lampLight(vec3 p,vec3 N,vec3 V){
 Lit sum=Lit(vec3(0.),vec3(0.));
 vec3 q=(p-gridLow.xyz)*gridLow.w;
 if(all(greaterThanEqual(q,vec3(0.)))&&all(lessThan(q,vec3(gridSize.xyz)))){
   uvec3 b=uvec3(q);
   uint at=2u*((b.z*gridSize.y+b.y)*gridSize.x+b.x);
   lampList(grid[at],p,N,V,sum);
   uint cells=grid[at+1u];
   if(cells!=0u){
     uvec3 c=min(uvec3(fract(q)*float(BLOCK_CELLS)),uvec3(BLOCK_CELLS-1u));
     lampList(grid[cells-12u+(c.z*BLOCK_CELLS+c.y)*BLOCK_CELLS+c.x],p,N,V,sum);
   }
 }
 // Visit survivors in the original order so the sum rounds identically.
 if(tileScale.x==0.&&excluded==0u){
   for(uint i=0u;i<gridLoose.x;i++)lampAdd(gridSize.w+i,p,N,V,sum);
 }else{
   uint activeLamps;
   if(tileScale.x!=0.){
     uvec2 t=min(uvec2(gl_FragCoord.xy*tileScale),uvec2(15,11));
     // Reciprocal depth: four bins per octave, starting at 2^-14.
     int z=clamp(int(floatBitsToUint(gl_FragCoord.w)>>21)-113*4,0,31);
     activeLamps=columns[t.x>>2][t.x&3u] & rows[t.y>>2][t.y&3u] & depths[z>>2][z&3];
   }else{
     activeLamps=~excluded & ((gridLoose.x==32u)?~0u:((1u<<gridLoose.x)-1u));
   }
   while(activeLamps!=0u){
     lampAdd(gridSize.w+uint(findLSB(activeLamps)),p,N,V,sum);
     activeLamps&=activeLamps-1u;
   }
 }
 return sum;
}
