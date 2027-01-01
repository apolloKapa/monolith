#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the land (dunes-land.frag) with what the stars did to it just now: its height, its slopes, what glows in it (a)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    mat4 stA;
    mat4 stB;
    float asp;
    float tanf;
    float off;
};
layout(binding = 1) uniform sampler2D base;
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
vec2 waves(vec2 p){
 float h=0.,g=0.;
 for(int i=0;i<8;i++){vec4 r=i<4?stA[i]:stB[i-4];if(r.w<=0.||r.z<0.)continue;
  float l=length(p-r.xy),x=l-r.z*6.5,f=r.w*max(0.,1.-r.z/3.4)/(1.+r.z*1.1);
  float e=exp(-x*x*1.6);h+=sin(x*3.4)*e*f*.20;g+=exp(-x*x*(14.+40./(1.+r.z)))*f*1.3;
  float c=exp(-l*l*2.2/(r.w*r.w))*exp(-r.z*.9);
  // (a small one only dents the sand: what's written there can still be read)
  h+=clamp((r.w-.35)*1.1,0.,1.)*(-.34*c+.22*exp(-(l-.9*r.w)*(l-.9*r.w)*6.)*exp(-r.z*.9))*min(1.,r.z*12.);g+=c*1.1*exp(-r.z*1.8);}
 return vec2(h,g);}
void main(){
 vec4 b=textureLod(base,vec2(uv.x,1.-uv.y),0.);
 float kx=tanf*asp*(1.1+abs(off))+.3,d=2.*exp(uv.y*4.2485);vec2 p=vec2((uv.x-.5)*2.*kx*d,18.-d);
 // (only where one of them reaches)
 bool near=false;for(int i=0;i<8;i++){vec4 r=i<4?stA[i]:stB[i-4];if(r.w>0.&&r.z>=0.){vec2 q=p-r.xy;float m=r.z*6.5+3.+r.w*1.5;near=near||dot(q,q)<m*m;}}
 if(near){float e=.02+d*.0035;vec2 w=waves(p);b+=vec4(w.x,(w.x-waves(p+vec2(e,0.)).x)/e,(w.x-waves(p+vec2(0.,e)).x)/e,w.y);}
 o=b;}
