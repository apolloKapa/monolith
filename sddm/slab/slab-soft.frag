#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 o;
layout(std140, binding = 0) uniform buf { mat4 qt_Matrix; float qt_Opacity; vec2 d; };
layout(binding = 1) uniform sampler2D t;
void main() {
    float a = 0.0, w = 0.0;
    for (int y = -5; y <= 5; y++) for (int x = -5; x <= 5; x++) {
        float k = exp(-float(x * x + y * y) / 11.0);
        a += texture(t, qt_TexCoord0 + vec2(x, y) * d).r * k; w += k;
    }
    o = vec4(a / w, 0.0, 0.0, 1.0);
}
