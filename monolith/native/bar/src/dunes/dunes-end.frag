#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
// the lens over the dunes: clear night air, so hardly any glow, and edges kept sharp
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 c1;
    vec2 shake;
    float tm;
    float ca;
    float flash;
    float red;
    float dark;
    float edges;
    float inK;
};
#define T tm
layout(binding = 1) uniform sampler2D s;
layout(binding = 2) uniform sampler2D b;
layout(binding = 3) uniform sampler2D ry;
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
vec4 tx(sampler2D s, vec2 p) { return texture(s, vec2(p.x, 1.0 - p.y)); }

float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
vec3 aces(vec3 x){return clamp(x*(2.51*x+.03)/(x*(2.43*x+.59)+.14),0.,1.);}
float lu(vec3 c){c=c/(1.+c);return dot(c,vec3(.3,.6,.1));}
vec4 aa(vec2 u){vec2 e=1./vec2(textureSize(s,0));vec4 M=tx(s,u);
 vec4 a4=tx(s,u+e*vec2(-1,-1)),b4=tx(s,u+e*vec2(1,-1)),c4=tx(s,u+e*vec2(-1,1)),d4=tx(s,u+e);
 // (only stars here: left round)
 if(min(M.a,min(min(a4.a,b4.a),min(c4.a,d4.a)))>.001)return M;
 float a=lu(a4.rgb),b=lu(b4.rgb),c=lu(c4.rgb),d=lu(d4.rgb),m=lu(M.rgb);
 float lo=min(m,min(min(a,b),min(c,d))),hi=max(m,max(max(a,b),max(c,d)));if(hi-lo<max(.05,hi*.18)||M.a>.5)return M;
 vec2 g=vec2(-((a+b)-(c+d)),(a+c)-(b+d));g=clamp(g/(min(abs(g.x),abs(g.y))+.01),-6.,6.)*e;
 vec3 A=.5*(tx(s,u+g*(1./3.-.5)).rgb+tx(s,u+g*(2./3.-.5)).rgb),B=A*.5+.25*(tx(s,u-g*.5).rgb+tx(s,u+g*.5).rgb);
 float l=lu(B);return vec4(l<lo||l>hi?A:B,M.a);}
void main(){
 vec2 q=uv-.5;vec4 A=tx(s,uv);vec2 u=mix(uv+shake,uv,A.a);
 float k=(ca*.45+.0004)*dot(q,q)*3.*(1.-A.a);
 vec4 m=aa(u);vec3 c=ca<.004?m.rgb:vec3(tx(s,u+q*k).r,m.g,tx(s,u-q*k).b);
 float raw=m.a;
 // (a point sharper than what's round it: as it was before the smoothing)
 if(raw<.001){vec2 e=1./vec2(textureSize(s,0));vec3 n=.25*(tx(s,u+vec2(e.x,0)).rgb+tx(s,u-vec2(e.x,0)).rgb+tx(s,u+vec2(0,e.y)).rgb+tx(s,u-vec2(0,e.y)).rgb);c=max(c+clamp(c-n,-.02,.12)*.38,0.);}
 c+=tx(b,u).rgb*(.070+.05*flash)+tx(ry,u).rgb*(.04+flash*.5);
 c+=mix(c1,vec3(1),.5)*flash*.05*exp(-dot(q,q)*3.);
 c*=1.-dot(q,q)*.55;c*=1.-dark;c*=1.-edges*smoothstep(.06,.6,dot(q,q)*1.3);
 c=pow(aces(c*1.12),vec3(1./2.2));
 c+=(h2(gl_FragCoord.xy+fract(T*7.)*300.)-.5)*.010;
 vec3 d=m.rgb+(mix(c1,vec3(1),.7)*flash+tx(b,u).rgb*.25)*(1.-smoothstep(0.,1.,raw)*.4);
 o=vec4(mix(c,d,raw)*inK,1)*qt_Opacity;}
