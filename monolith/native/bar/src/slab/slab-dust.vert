#version 440
// 420 specks of light around the slab: four points each, the strips between two of them drawn to nothing
layout(location = 0) in vec4 qt_Vertex;
layout(location = 1) in vec2 qt_MultiTexCoord0;
layout(location = 0) out vec2 vQ;
layout(location = 1) out float vA;
layout(location = 2) out float vK;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 ro, cR, cU, cF, c1, c2;
    vec2 size;
    float tm, asp, tanf, off, burst, lit, yaw, red, count;
};
#define T tm
float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
void main() {
    float at = floor(qt_MultiTexCoord0.x * (count * 4. - 1.) + .5), i = floor((at + .5) / 4.), g = at - i * 4.;
    vQ = vec2(g < 1.5 ? -1. : 1., qt_MultiTexCoord0.y * 2. - 1.);
    vec2 corner = g == 0. || g == 3. ? vec2(vQ.x, 0.) : vQ;
    float a = h1(i) * 6.28318, l = fract(h1(i + 500.) + T * (.018 + .03 * h1(i + 90.)));
    float r = 1.9 + h1(i + 40.) * h1(i + 41.) * 9.; a += T * .12 * (3. / r) + burst * 2.; r *= 1. + burst * 1.4;
    vec3 P = vec3(sin(a) * r, l * 11., cos(a) * r) + vec3(sin(T * .4 + i), 0., cos(T * .5 + i)) * .2;
    vec3 k = P - ro; float z = dot(k, cF); vK = h1(i + 7.);
    vA = sin(3.1416 * l) * (.35 + .65 * sin(T * (1. + vK * 2.) + i)) * lit * (1. + burst * 3.);
    // (behind the slab: not seen)
    { float c = cos(yaw), s = sin(yaw); mat2 m = mat2(c, -s, s, c); vec3 p = ro - vec3(0., 4.92, 0.), d = k; p.xz = m * p.xz; d.xz = m * d.xz;
      vec3 q = 1. / (d + 1e-6), t0 = -p * q, h = abs(q) * vec3(2., 4.5, .5), t1 = t0 - h, t2 = t0 + h;
      float near = max(max(t1.x, t1.y), t1.z), far = min(min(t2.x, t2.y), t2.z); if (near < far && near > 0. && near < 1.) vA = 0.; }
    // (two points high at least on the picture, or it flickers)
    float px = max(.75 * 1.5 * (.035 + .05 * vK) / max(z, .1), 2. / size.y) * .5;
    vec2 n = vec2(dot(k, cR) / (tanf * asp) + off * z, dot(k, cU) / tanf);
    vec2 at2 = vec2((n.x * .5 + z * .5) * size.x, (z * .5 - n.y * .5) * size.y) + corner * px * size.y * z;
    gl_Position = qt_Matrix * vec4(at2, 0., z);
    if (vA <= 0. || z < .2) gl_Position = vec4(2., 2., 2., 1.);
}
