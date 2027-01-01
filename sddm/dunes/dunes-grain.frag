#version 440
layout(location = 0) in vec2 vQ;
layout(location = 1) in vec2 vUv;
layout(location = 2) in vec3 vE;
layout(location = 0) out vec4 o;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 ro, cR, cU, cF, c1, c2;
    vec2 size, grid;
    float uT, asp, tanf, off, lay;
};
layout(binding = 1) uniform sampler2D desk;
// (alpha: 0 nothing there, half a grain, whole a piece that shows what was on the screen as it was)
void main() {
    float e = vE.x, d = dot(vQ, vQ);
    if (d > mix(2.1, .95, smoothstep(.02, .22, e))) discard;
    vec3 D = texture(desk, vec2(vUv.x, 1. - vUv.y)).rgb, L = pow(D, vec3(2.2));
    vec3 hot = mix(c1, vec3(1., .62, .42), .3);
    float go = smoothstep(0., .6, e), gone = min(1., smoothstep(0., .05, e) + vE.y * .35);
    vec3 c = mix(L * 1.15, mix(c2 * .35, hot, .35 + .65 * vE.z) * (.20 + .75 * dot(L, vec3(.3, .6, .1))) + hot * .05, go * .8);
    c *= 1.15 - .4 * d * go;
    c += mix(hot, vec3(1.), .45) * (vE.y * .22 + .42 * smoothstep(0., .04, e) * (1. - smoothstep(.04, .2, e))) * (.3 + vE.z * vE.z);
    float raw = 1. - gone; c = mix(c, D, raw);
    o = vec4(c, .5 + .5 * raw);
}
