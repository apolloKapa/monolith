#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the night sky, drawn small once a frame; the sea and the slab mirror this picture
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float tm;
    float uLit;
    float uRed;
    vec3 c1;
    vec3 c2;
    vec3 c3;
};
#define T tm
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
vec4 tx(sampler2D s, vec2 p) { return texture(s, vec2(p.x, 1.0 - p.y)); }

float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
void main(){
 float az=(uv.x-.5)*6.28318,el=uv.y*uv.y*1.5708;
 vec3 d=vec3(sin(az)*cos(el),sin(el),-cos(az)*cos(el));
 vec3 col=mix(mix(c3,c2,.35)*.075,mix(vec3(.0025,.004,.008),c3*.03,.6),smoothstep(0.,.5,d.y));
 col+=mix(c1,c2,.25)*.13*exp(-d.y*26.)*(.5+.5*d.z*-1.);
 col+=c2*.15*exp(-d.y*13.)*(.55+.45*d.z*-1.);
 vec3 a=vec3(0);
 for(int i=0;i<18;i++){
  float f=float(i)/18.;
  vec2 p=d.xz/(d.y+.22)*(1.+f*.55);
  p+=vec2(vn(p*.7+T*.03),vn(p*.7+9.-T*.025))*1.5;
  float n=vn(p*vec2(1.1,.55)+vec2(T*.035,0.));
  float r=pow(max(0.,1.-abs(2.*n-1.)*1.25),11.);
  r*=.25+1.1*pow(vn(p*vec2(9.,1.4)+vec2(T*.25,f*.6)),2.);
  a+=mix(mix(c2,c1,smoothstep(0.,.45,f)),c3,smoothstep(.5,1.,f)*.7)*r*exp(-f*2.6);
 }
 col+=a*.24*smoothstep(.02,.24,d.y)*smoothstep(1.25,.4,d.y);
 vec3 L=normalize(vec3(0.,.27,-1.));float k=max(0.,dot(d,L));       // the light that stands behind it
 col+=mix(c1,vec3(1),.35)*(pow(k,18.)*.045+pow(k,90.)*.20+pow(k,600.)*.9)*(.35+.65*uLit);
 col=mix(col,vec3(dot(col,vec3(.4)))*vec3(1.5,.13,.1),uRed*.85);
 o=vec4(col,1);}
