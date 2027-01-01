#version 440
layout(location = 0) in vec3 vP;
layout(location = 1) in vec3 vL;
layout(location = 2) in vec2 vUv;
layout(location = 3) in vec2 vE;
layout(location = 0) out vec4 o;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 ro, cR, cU, cF, c1;
    vec2 from, size, grid;
    float uT, asp, tanf, yaw, off, build, mir;
};
layout(binding = 1) uniform sampler2D desk;
// (alpha: 0 nothing there, half a brick, whole a brick that shows the wallpaper as it is)
void main() {
    vec3 D = texture(desk, vec2(vUv.x, 1. - vUv.y)).rgb, v = vP - ro, n = normalize(cross(dFdx(vP), dFdy(vP)));
    if (dot(n, v) > 0.) n = -n;
    // behind what stands of the slab already
    if (mir < .5 && build > 0.) {
        float c = cos(yaw), s = sin(yaw), top = 9. * build; mat2 m = mat2(c, -s, s, c);
        vec3 p = ro - vec3(0., .42 + top * .5, 0.), d = v; p.xz = m * p.xz; d.xz = m * d.xz;
        vec3 i = 1. / (d + vec3(equal(d, vec3(0.))) * 1e-6), a = -p * i, k = abs(i) * vec3(2., top * .5, .5), t1 = a - k, t2 = a + k;
        float near = max(max(t1.x, t1.y), t1.z), far = min(min(t2.x, t2.y), t2.z);
        if (near < far && near > 0. && near < .992) discard;
    }
    float front = step(.999, vL.z), e = vE.x, w = vE.y;
    float gone = min(1., smoothstep(0., .12, e) + min(1., w * 2.) * .6);
    float rim = front * smoothstep(.86, 1., max(abs(vL.x), abs(vL.y)));
    vec3 f = vec3(dot(n, cR), dot(n, cU), -dot(n, cF)); f = mix(f, n, smoothstep(0., .5, e));
    vec3 L = pow(D, vec3(2.2)), lin = L * (1.05 * (.55 + .45 * f.z + .25 * f.y) + .15) * (1. - smoothstep(.62, .95, e));
    vec3 side = (c1 * .07 + L * .35) * (.6 + .8 * f.y * f.y) + vec3(.003) + c1 * .5 * smoothstep(.7, 1., e);
    vec3 c = mix(side, lin, front);
    c += mix(c1, vec3(1.), .3) * rim * (w * .9 + .30 * sin(3.1416 * e) + 1.5 * smoothstep(.72, .93, e) * (1. - smoothstep(.93, 1., e)));
    float raw = front * (1. - gone);
    c = mix(c, D, raw);
    o = mir > .5 ? vec4(c * .22 * smoothstep(0., .1, e), 0.) : vec4(c, .5 + .5 * raw);
}
