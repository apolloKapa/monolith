#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 d;
    float k;
};
layout(binding = 1) uniform sampler2D t;
layout(binding = 2) uniform sampler2D under;
#define uv vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y)
vec4 tx(sampler2D s, vec2 p) { return texture(s, vec2(p.x, 1.0 - p.y)); }

float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
void main(){vec3 c=tx(t,uv).rgb*4.;
 c+=(tx(t,uv+vec2(d.x,0)).rgb+tx(t,uv-vec2(d.x,0)).rgb+tx(t,uv+vec2(0,d.y)).rgb+tx(t,uv-vec2(0,d.y)).rgb)*2.;
 c+=tx(t,uv+d).rgb+tx(t,uv-d).rgb+tx(t,uv+vec2(d.x,-d.y)).rgb+tx(t,uv+vec2(-d.x,d.y)).rgb;o=vec4(c/16.*k+tx(under,uv).rgb,1);}
