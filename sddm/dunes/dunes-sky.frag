#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the night over the dunes, drawn small once a frame: the last of an odd sunset, the milky way, veils of light
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float tm;
    float uLit;
    float uRed;
    float turnS;
    vec3 c1;
    vec3 c2;
    vec3 c3;
};
#define T tm
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
float fb(vec2 p){float a=.5,s=0.;for(int i=0;i<5;i++){s+=a*vn(p);p=rot(.6)*p*2.03+7.1;a*=.5;}return s;}
void main(){
 float az=(uv.x-.5)*6.28318,el=uv.y*uv.y*1.5708;
 vec3 d=vec3(sin(az)*cos(el),sin(el),-cos(az)*cos(el));
 float front=.5-.5*d.z;
 vec3 col=mix(mix(c3,c2,.25)*.085,mix(vec3(.0022,.003,.009),c3*.05,.75),smoothstep(0.,.55,d.y));
 // the sunset that won't go: pink low down, violet over it, bands of thin cloud through it
 float band=fb(vec2(az*2.2+T*.01,d.y*26.));
 col+=mix(c1,vec3(1.,.55,.35),.30*smoothstep(.02,.15,max(c1.r,max(c1.g,c1.b))-min(c1.r,min(c1.g,c1.b))))*.27*exp(-d.y*21.)*(.25+.75*front*front)*(.55+.9*band);
 col+=c1*.050*exp(-d.y*8.)*front*(.6+.6*band);
 col+=c2*.075*exp(-d.y*4.6)*(.35+.65*front);
 // the milky way, turning with the stars
 vec3 q=d;q.xy=rot(turnS)*q.xy;
 float m=dot(q,normalize(vec3(.62,-.42,.55)));
 float n=fb(q.xz*3.2+q.y*2.),n2=fb(q.zx*8.+q.y*5.+3.);
 float mw=exp(-m*m*16.)*(.35+1.1*n)*smoothstep(.25,.75,n2+.15);
 col+=mix(c2,mix(c1,vec3(1),.4),n2)*mw*.17*smoothstep(.02,.35,d.y);
 col*=1.-.55*exp(-m*m*120.)*smoothstep(.45,.62,n)*smoothstep(.1,.4,d.y);
 // veils
 vec3 a=vec3(0);
 for(int i=0;i<12;i++){float f=float(i)/12.;vec2 p=d.xz/(d.y+.25)*(1.+f*.5);
  p+=vec2(vn(p*.6+T*.03),vn(p*.6+9.-T*.025))*1.6;
  float k=vn(p*vec2(.9,.5)+vec2(T*.03,0.)),r=pow(max(0.,1.-abs(2.*k-1.)*1.2),12.);
  r*=.2+1.1*pow(vn(p*vec2(8.,1.3)+vec2(T*.22,f*.6)),2.);
  a+=mix(c3,mix(c2,c1,.35),smoothstep(0.,.7,f))*r*exp(-f*2.2);}
 col+=a*.16*smoothstep(.10,.34,d.y)*smoothstep(1.3,.5,d.y)*(.3+.7*uLit);
 col=mix(col,vec3(dot(col,vec3(.45)))*vec3(1.7,.13,.07),uRed*.88);
 o=vec4(col,1);}
