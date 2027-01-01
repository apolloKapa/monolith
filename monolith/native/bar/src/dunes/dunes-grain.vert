#version 440
// What was on the screen, crumbled: one grain a piece of it, four points each, all of them in one long row
// (Qt Quick draws no copies of a shape). The wind takes them from the left, they tumble off over the dunes.
// `lay`: 0 the pieces themselves, 1 and 2 the finer sand that comes out of them
layout(location = 0) in vec4 qt_Vertex;
layout(location = 1) in vec2 qt_MultiTexCoord0;
layout(location = 0) out vec2 vQ;
layout(location = 1) out vec2 vUv;
layout(location = 2) out vec3 vE;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 ro, cR, cU, cF, c1, c2;
    vec2 size, grid;
    float uT, asp, tanf, off, lay;
};
float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
void main() {
    vec2 N = grid; float all = floor(qt_MultiTexCoord0.x * (N.x * N.y * 4. - 1.) + .5), one = floor((all + .5) / 4.), g = all - one * 4.;
    float row = floor((one + .5) / N.x); vec2 ij = vec2(one - row * N.x, row);
    // round it: two points at the left, two at the right; the strip on to the next one is drawn to nothing
    vQ = vec2(g < 1.5 ? -1. : 1., qt_MultiTexCoord0.y * 2. - 1.);
    vec2 p = vec2(vQ.x, g == 0. || g == 3. ? 0. : vQ.y);
    vec2 c = (ij + .5) / N; float r = h2(ij + .7 + lay * 211.), r2 = h2(ij + 31.7 + lay * 157.), r3 = h2(ij + 77.1 + lay * 93.);
    // (in flakes: what lies together goes together, its edge frays)
    float lump = vn(c * vec2(asp, 1.) * 7.) * .55 + vn(c * vec2(asp, 1.) * 19.) * .25;
    float del = .30 + c.x * .95 + (1. - c.y) * .22 + lump * .75 + (r + lay * .4) * .16, e = clamp((uT - del) / (1.15 + .6 * r2), 0., 1.);
    float m = e * e * (1.6 - .6 * e), d0 = 8.; vec2 S = c * 2. - 1.;
    // before it goes it shivers
    float near = smoothstep(.30, 0., del - uT) * (1. - smoothstep(0., .1, e));
    vec3 a = ro + cF * (d0 - near * .10 * r) + (cR * (S.x - off) * asp + cU * S.y) * tanf * d0;
    vec3 b = a + vec3(9. + 15. * r, 0., -7. - 26. * r2); b.y = .25 + .5 * r3;
    vec3 q = mix(a, b, m);
    float up = sin(3.14159 * min(1., e * 1.15)), w = uT * 2.2 + r * 6.3;
    q.y += up * (.5 + 2.4 * r3); q += vec3(sin(w * 1.3 + c.y * 9.), sin(w * 1.7 + c.x * 7.) * .7, cos(w + r2 * 5.)) * up * (.35 + .9 * r);
    vec2 s0 = vec2(tanf * asp * d0 / N.x, tanf * d0 / N.y), s1 = vec2((.014 + .030 * r3 * r3) * (1. - lay * .15));
    if (lay > .5) { s0 *= .62; q += (cR * (r2 - .5) + cU * (r3 - .5)) * smoothstep(0., .3, e) * .8; if (e <= 0.) s0 = s1 = vec2(0.); }
    vec2 half_ = mix(s0, s1, smoothstep(0., .17, e)) * (1. - smoothstep(.90, 1., e));
    float tu = e * (5. + 11. * r), co = cos(tu), si = sin(tu); vec2 pr = mat2(co, -si, si, co) * p;
    vec3 P = q + (cR * pr.x * half_.x + cU * pr.y * half_.y);
    vUv = c + p * .5 / N; vE = vec3(e, near, r);
    vec3 k = P - ro; float z = dot(k, cF);
    vec2 n = vec2(dot(k, cR) / (tanf * asp) + off * z, dot(k, cU) / tanf);
    gl_Position = qt_Matrix * vec4((n.x * .5 + z * .5) * size.x, (z * .5 - n.y * .5) * size.y, 0., z);
    gl_Position.z = gl_Position.w * clamp(1. - .5 / max(z, .5), 0., 1.) * .99;
    if (e >= 1. || z < .2) gl_Position = vec4(2., 2., 2., 1.);
}
