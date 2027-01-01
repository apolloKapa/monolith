#version 440
// two points of a colour the design reads back: shaders of this kind work here, or they don't
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
layout(std140, binding = 0) uniform buf { mat4 qt_Matrix; float qt_Opacity; mat4 m; };
void main() { int k = 3 + int(qt_TexCoord0.x * 0.5); o = vec4(m[k / 4][k % 4], 0.5, 0.0, 1.0); }
