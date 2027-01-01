#version 440
// sand in the air: what a fallen star throws up (the first half of them, an eighth for each star), and grains
// the wind carries past (the rest). Four points each, the strips between two drawn to nothing
layout(location = 0) in vec4 qt_Vertex;
layout(location = 1) in vec2 qt_MultiTexCoord0;
layout(location = 0) out vec2 vQ;
layout(location = 1) out float vA;
layout(location = 2) out float vK;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    mat4 stA;
    mat4 stB;
    vec3 ro, cR, cU, cF, c1, c2;
    vec2 size;
    float tm, asp, tanf, off, lit, red, count, wind;
    float mono;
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
    float a = h1(i + .3), b = h1(i + 500.), c = h1(i + 90.), half_ = floor(count * .5), big = .02; vec3 P; vK = h1(i + 7.); vA = 0.;
    if (i < half_) {
        int j = int(floor(i / half_ * 8.)); vec4 s = j < 4 ? stA[j] : stB[j - 4]; float age = s.z, life = .7 + 1.0 * c;
        if (s.w > 0. && age > 0. && age < life) {
            float an = a * 6.28318, up = (2.2 + 6.0 * b * b) * sqrt(s.w), out_ = (.5 + 2.6 * c) * sqrt(s.w) * (1.15 - .6 * b);
            P = vec3(s.x + cos(an) * out_ * age + wind * age * age * 1.2, .15 + up * age - 4.9 * age * age, s.y + sin(an) * out_ * age);
            vA = (P.y > 0. ? 1. : 0.) * (1. - age / life) * (1.2 + 2. * exp(-age * 6.)); big = .020 + .022 * vK;
        }
    } else {
        float l = fract(a + T * (.05 + .07 * b) * (.5 + wind)); float z = 9. - 30. * c * c;
        P = vec3((l - .5) * (22. + (9. - z) * 1.5), .15 + 2.6 * b * b * b + .25 * sin(T * 1.7 + i) + .2 * wind, z + sin(T * .6 + i) * .5);
        vA = sin(3.1416 * l) * (.35 + .65 * sin(T * (1. + vK * 2.) + i)) * (.35 + .5 * lit) * min(1., wind * 2.); big = .012 + .018 * vK;
        // (behind the time: not seen)
        vec3 k = P - ro; if (P.z < 0.) { vec3 q = ro + k * (-ro.z / k.z); if (abs(q.x) < (mono > .5 ? 2.1 : 5.3) && q.y < (mono > .5 ? 9. : 3.95) && lit > .0) vA *= .0; }
    }
    vec3 k = P - ro; float z = dot(k, cF);
    float px = max(big / max(z, .1) / tanf, 2.2 / size.y) * .5;
    vec2 n = vec2(dot(k, cR) / (tanf * asp) + off * z, dot(k, cU) / tanf);
    gl_Position = qt_Matrix * vec4(vec2((n.x * .5 + z * .5) * size.x, (z * .5 - n.y * .5) * size.y) + corner * px * size.y * z, 0., z);
    if (vA <= 0. || z < .6) gl_Position = vec4(2., 2., 2., 1.);
}
