#version 440
// what's carved into the slab: red carved, green lit, blue the glow around the carving (from the small, softened copy)
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
layout(std140, binding = 0) uniform buf { mat4 qt_Matrix; float qt_Opacity; };
layout(binding = 1) uniform sampler2D raw;
layout(binding = 2) uniform sampler2D soft;
void main() { o = vec4(texture(raw, qt_TexCoord0).rg, texture(soft, qt_TexCoord0).r, 1.0); }
