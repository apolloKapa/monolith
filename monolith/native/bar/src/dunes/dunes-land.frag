#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the lie of the land, seen from over the camera: how high (r), which way it slopes (g, b).
// It hardly changes: drawn now and then, not with every picture (dunes-wave.frag puts the stars' waves on it).
// Near the camera fine, far away coarse: along it the distance's logarithm, across it the view's own width
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float tm;
    float asp;
    float tanf;
    float off;
    float mono;
};
#define T tm
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
// (its crest a little rounded: a knife's edge shows the steps this picture is made of)
float ridge(vec2 p){float n=2.*vn(p)-1.;n=1.012-sqrt(n*n+.0009);return n*n;}
float high(vec2 p){
 vec2 w=p+vec2(vn(p*.07+3.),vn(p*.07+11.))*7.;
 float a=ridge(rot(.35)*w*vec2(.055,.10)+vec2(T*.004,0.)),b=ridge(rot(-.4)*w*vec2(.13,.20)+5.);
 float h=a*3.5+b*(.35+a)*.85+vn(p*.33)*.18;
 // open ground where the time stands and in front of the camera; great hills far behind
 float clear=smoothstep(5.,17.,length((p-vec2(0.,2.))*vec2(.72,1.)));
 h=mix(.16+.13*vn(p*.28+2.),h,clear)*mix(1.,.34,smoothstep(3.,11.,p.y));
 float far=smoothstep(26.,80.,-p.y);
 h+=far*(ridge(w*.023+2.)*7.5+ridge(w*.055+9.)*2.6+ridge(rot(.5)*w*.12)*.7-.6);
 h+=mono*.26*exp(-dot(p*vec2(.34,.85),p*vec2(.34,.85)));
 return h;}
void main(){
 float kx=tanf*asp*(1.1+abs(off))+.3,d=2.*exp(uv.y*4.2485);vec2 p=vec2((uv.x-.5)*2.*kx*d,18.-d);
 float e=.02+d*.0035,h=high(p);
 o=vec4(h,(h-high(p+vec2(e,0.)))/e,(h-high(p+vec2(0.,e)))/e,0.);}
