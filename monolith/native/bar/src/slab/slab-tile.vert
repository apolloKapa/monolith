#version 440
// Your wallpaper cut into bricks that pour into the slab. One grid of points, as long as all the bricks
// in a row, is folded into them (Qt Quick draws no copies of a shape): 6 points round a brick by 4 up it.
// The first and the last of the 6 are one point, so the strip between two bricks is a line: nothing shows.
layout(location = 0) in vec4 qt_Vertex;
layout(location = 1) in vec2 qt_MultiTexCoord0;
layout(location = 0) out vec3 vP;
layout(location = 1) out vec3 vL;
layout(location = 2) out vec2 vUv;
layout(location = 3) out vec2 vE;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 ro, cR, cU, cF, c1;
    vec2 from, size, grid;
    float uT, asp, tanf, yaw, off, build, mir;
};
const float PI = 3.14159265;
float h1(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
mat3 ax(vec3 a, float t) { float c = cos(t), s = sin(t); vec3 k = a * (1. - c); return mat3(k * a.x + vec3(c, a.z * s, -a.y * s), k * a.y + vec3(-a.z * s, c, a.x * s), k * a.z + vec3(a.y * s, -a.x * s, c)); }
void main() {
    vec2 N = grid; float all = floor(qt_MultiTexCoord0.x * (N.x * N.y * 6. - 1.) + .5), one = floor((all + .5) / 6.);
    float row = floor((one + .5) / N.x);
    vec2 ij = vec2(one - row * N.x, row), g = vec2(all - one * 6., floor(qt_MultiTexCoord0.y * 3. + .5));
    // round the brick: its back left, front left, front right, back right; its under side and its top
    vec3 p = vec3(g.x < 2.5 ? -1. : 1., g.y < 1.5 ? -1. : 1., g.x > 1.5 && g.x < 3.5 ? 1. : -1.);
    if (g.y == 0. || g.y == 3.) p = vec3(0., p.y, 0.);
    if (g.x == 0. || g.x == 5.) p = vec3(0., 0., -1.);
    vec2 c = (ij + .5) / N; float r = h2(ij + .7), r2 = h2(ij + 31.7), r3 = h2(ij + 77.1);
    float del = .55 + c.y * .95 + r * .38 + abs(c.x - .5) * .35, e = clamp((uT - del) / 1.65, 0., 1.);
    float m = e * e * e * (e * (e * 6. - 15.) + 10.), arc = sin(PI * m);
    float d0 = 8.; vec2 S = c * 2. - 1.; float dist = length((c - from) * vec2(asp, 1.));
    float x = dist - uT * 1.7, w = exp(-x * x * 70.) * smoothstep(0., .1, uT) * (1. - e);
    vec3 a = ro + cF * (d0 - w * 1.1) + (cR * (S.x - off) * asp + cU * S.y) * tanf * d0;
    vec3 b = vec3((c.x - .5) * 4., .42 + c.y * 9., .1); b.xz = rot(-yaw) * b.xz;
    float ra = length(a.xz), rb = length(b.xz), aa = atan(a.x, a.z), ab = atan(b.x, b.z);
    ab = aa + mod(ab - aa + PI, 2. * PI) - PI;
    float R = mix(ra, rb, m) + arc * (r2 * 5. - 1.2) * (1. - m * .6), A = mix(aa, ab, m) + m * m * 2. * PI * (1. + floor(r3 * 1.6));
    vec3 q = vec3(sin(A) * R, mix(a.y, b.y, m) + arc * (r - .35) * 3.6, cos(A) * R);
    vec3 s0 = vec3(tanf * asp * d0 / N.x, tanf * d0 / N.y, .10), s1 = vec3(2. / N.x, 4.5 / N.y, .36);
    vec3 l = p * mix(s0, s1, smoothstep(.25, 1., m)) * (1. - smoothstep(.97, 1., e));
    l *= 1. - .10 * smoothstep(0., .12, uT - dist * .55) * (1. - m);
    mat3 cam = mat3(cR, cU, -cF), T = ax(normalize(vec3(r - .5, r2 - .5, r3 - .5) + 1e-3), arc * (4. + 7. * r) + w * .9);
    float ya = yaw * m + (A - aa) * smoothstep(0., .3, m);
    mat3 Y = mat3(cos(ya), 0, -sin(ya), 0, 1, 0, sin(ya), 0, cos(ya));
    vec3 P = q + mix(cam * (T * l), Y * (T * l), smoothstep(0., .55, m));
    vP = P; vL = p; vUv = (ij + (p.xy * .5 + .5)) / N; vE = vec2(e, w);
    if (mir > .5) { P.y = -P.y; P.x += sin(P.y * 3. + uT * 4.) * .12; }
    vec3 k = P - ro; float z = dot(k, cF);
    vec2 n = vec2(dot(k, cR) / (tanf * asp) + off * z, dot(k, cU) / tanf);
    // (where it goes on the screen is the item's own places: Qt knows which way up the picture is)
    gl_Position = qt_Matrix * vec4((n.x * .5 + z * .5) * size.x, (z * .5 - n.y * .5) * size.y, 0., z);
    gl_Position.z = mir > .5 ? gl_Position.w * .999 : gl_Position.w * clamp(1. - .5 / max(z, .5), 0., 1.) * .99;
    if (e >= 1.) gl_Position = vec4(2., 2., 2., 1.);
}
