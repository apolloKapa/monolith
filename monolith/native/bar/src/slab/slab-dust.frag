#version 440
layout(location = 0) in vec2 vQ;
layout(location = 1) in float vA;
layout(location = 2) in float vK;
layout(location = 0) out vec4 o;
// (both halves of it read the same block: the two have to be written the same)
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec3 ro, cR, cU, cF, c1, c2;
    vec2 size;
    float tm, asp, tanf, off, burst, lit, yaw, red, count;
};
#define T tm
// (alpha 0: light added to what's there)
void main() { float d = max(0., 1. - dot(vQ, vQ)); o = vec4(mix(mix(c1, c2, vK), vec3(1., .15, .08), red) * d * d * max(0., vA) * 1.5, 0.); }
