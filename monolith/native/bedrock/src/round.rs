//! Rounded window corners: windows are drawn through a texture shader that hides what lies
//! past a rounded box (the window's own box, `[look] corner_radius`), as on niri and Umbriel.
//!
//! The shader works in the window's own pixels (from the texture coordinates back to the
//! element's box), so the screen's rotation (a monitor turned 180°) doesn't move the corners.
//! Only what lies inside the window's box is cut: shadows a window draws round itself stay.

use smithay::{
    backend::{
        drm::DrmDeviceFd,
        renderer::{
            element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
            gles::{GlesError, GlesFrame, GlesPixelProgram, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType},
            multigpu::{gbm::GbmGlesBackend, Error as MultiError, MultiFrame, MultiRenderer},
            utils::{CommitCounter, DamageSet, OpaqueRegions},
            Renderer,
        },
    },
    utils::{Buffer as BufferCoords, Physical, Point, Rectangle, Scale, Size},
};

const SHADER: &str = r#"
#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;

#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

uniform vec2 tex_size;   // the texture, in pixels
uniform vec4 src;        // the part of it drawn (x, y, w, h), in pixels
uniform vec2 dst_size;   // where it's drawn: its size on the screen
uniform vec4 clip;       // the window's box, from the drawn spot's corner (x, y, w, h)
uniform float radius;
uniform float margin;    // a band just outside the box cut to its rounded shape too

void main() {
    vec4 color = texture2D(tex, v_coords);

#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0) * alpha;
#else
    color = color * alpha;
#endif

    // (this pixel, on the screen, from the drawn spot's corner)
    vec2 p = (v_coords * tex_size - src.xy) * dst_size / src.zw;
    // (and a couple of pixels past it: a browser draws a line of its own just outside its box,
    // which showed as a square corner round the rounded one. Shadows further out stay)
    if (p.x >= clip.x - margin && p.y >= clip.y - margin && p.x <= clip.x + clip.z + margin && p.y <= clip.y + clip.w + margin) {
        vec2 half_size = clip.zw * 0.5;
        vec2 q = abs(p - (clip.xy + half_size)) - (half_size - vec2(radius));
        float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
        color = color * clamp(0.5 - d, 0.0, 1.0);
    }

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
"#;

/// the border round a rounded window: a ring, its outer corners `radius`, `width` wide
const BORDER: &str = r#"
//_DEFINES_
precision highp float;
uniform vec2 size;
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec4 color;
uniform float radius;
uniform float width;

float rbox(vec2 p, vec2 c, vec2 h, float r) {
    vec2 q = abs(p - c) - (h - vec2(r));
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    vec2 p = v_coords * size;
    vec2 h = size * 0.5;
    float outer = clamp(0.5 - rbox(p, h, h, radius), 0.0, 1.0);
    float inner = clamp(0.5 - rbox(p, h, h - vec2(width), max(radius - width, 0.0)), 0.0, 1.0);
    float a = color.a * alpha * (outer - inner);
    gl_FragColor = vec4(color.rgb * a, a);
}
"#;

/// a window's piece that's one colour (a single-pixel buffer: GTK 4's and Chromium's plain
/// backgrounds) cut to the window's rounded box. Drawn as a colour, not a texture, it passed by
/// the texture shader: those apps' windows had square corners round their own rounded ones
const FILL: &str = r#"
//_DEFINES_
precision highp float;
uniform vec2 size;
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec4 color;
uniform vec4 clip;
uniform float radius;

void main() {
    vec2 p = v_coords * size;
    float k = 1.0;
    if (p.x >= clip.x && p.y >= clip.y && p.x <= clip.x + clip.z && p.y <= clip.y + clip.w) {
        vec2 half_size = clip.zw * 0.5;
        vec2 q = abs(p - (clip.xy + half_size)) - (half_size - vec2(radius));
        float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
        k = clamp(0.5 - d, 0.0, 1.0);
    }
    gl_FragColor = color * alpha * k;
}
"#;

/// Desktop mode's title bar seen through: the wallpaper under it, blurred (as niri's "x-ray" blur:
/// the wallpaper alone, not the windows between). Drawn from the wallpaper's own picture, the part
/// under the bar, each pixel from 48 around it in a disc (turned a little each pixel, so the gaps
/// between them don't show as a pattern), its top corners rounded as the bar's
const BLUR: &str = r#"
#version 100
//_DEFINES_
#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif
precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec2 tex_size;   // the wallpaper's picture, in pixels
uniform vec4 src;        // the part of it under the bar (x, y, w, h), in pixels
uniform vec2 dst_size;   // the bar on the screen
uniform float radius;    // its top corners
uniform float low;       // its bottom ones
uniform float blur;      // how far, in the picture's pixels
void main() {
    vec2 p = (v_coords * tex_size - src.xy) * dst_size / src.zw;
    float k = 1.0;
    if (radius > 0.0 && p.y < radius) {
        vec2 c = vec2(clamp(p.x, radius, dst_size.x - radius), radius);
        k = clamp(0.5 - (length(p - c) - radius), 0.0, 1.0);
    }
    if (low > 0.0 && p.y > dst_size.y - low) {
        vec2 c = vec2(clamp(p.x, low, dst_size.x - low), dst_size.y - low);
        k = min(k, clamp(0.5 - (length(p - c) - low), 0.0, 1.0));
    }
    vec2 px = 1.0 / tex_size;
    float turn = 6.2831853 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    vec4 acc = vec4(0.0);
    float sum = 0.0;
    for (int i = 0; i < 48; i++) {
        float f = float(i) + 0.5;
        float r = sqrt(f / 48.0);
        float a = f * 2.3999632 + turn;
        float w = exp(-2.5 * r * r);
        acc += texture2D(tex, v_coords + vec2(cos(a), sin(a)) * (r * blur) * px) * w;
        sum += w;
    }
    vec4 color = acc / sum;
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0);
#endif
    gl_FragColor = color * alpha * k;
}
"#;

/// What's really behind a pane of glass (behind.rs): the screen's picture under it, frosted, made
/// vivid and tinted as the shell's glass is, and bent along the pane's edge as the shell bends
/// the wallpaper (finish.rs make_shape: the same contours, slope and prism), so the light the
/// shell draws on the rim lies on the bend drawn here. `how.x`: how much it is glass (a menu
/// fading in: nothing at 0, the picture as it is)
const LENS: &str = r#"
#version 100
//_DEFINES_
#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif
precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec2 tex_size;   // the picture: the screen, in pixels
uniform vec4 pane;       // the pane on the screen (x, y, w, h), in pixels
uniform vec4 shape;      // its corner, the continuous corner's reach and power, pixels to a logical one
uniform vec4 how;        // how much it is glass, the frost (pixels), 1 when its edge bends, how vivid
uniform vec4 shade;      // the tint and how much of it
uniform vec2 keep;       // the brightness it's held under (dark: y) or over (light), 0 none; 1 when dark
uniform vec2 soft;       // the picture is frosted already, and small: half a pixel of it (0: as it is)
uniform vec4 ear;        // the curves joining it to the screen's edge: size, their row from its top, 1 hanging from it (else -1); or (w) which of its corners is cut out round: 1 top left, 2 top right, 3 bottom left, 4 bottom right

float box(vec2 p, vec2 hh, float r, float e, float n) {
    if (n > 2.05) {
        vec2 q = abs(p) - (hh - e);
        vec2 o = max(q, 0.0) / e;
        float lp = pow(pow(o.x, n) + pow(o.y, n), 1.0 / n) * e;
        return lp + min(max(q.x, q.y), 0.0) - e;
    }
    vec2 q = abs(p) - (hh - r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

// how deep in the edge a point is, and which way the glass leans there (the shell's `lean`)
vec3 lean(float u, float v, float r, float m) {
    bool side = u <= v;
    float lo = min(u, v);
    float hi = max(u, v);
    float fl = max(lo, 0.0);
    float ra = max(min(r + 0.5 * fl, m - fl), 0.0);
    if (hi >= fl + ra) return side ? vec3(fl, 1.0, 0.0) : vec3(fl, 0.0, 1.0);
    float a = r - u;
    float b = r - v;
    float qa = 2.0 * 1.5 * 1.5 - 0.25;
    float qb = 2.0 * (1.5 * (a + b) - 0.5 * r);
    float qc = a * a + b * b - r * r;
    float d = max((-qb + sqrt(max(qb * qb - 4.0 * qa * qc, 0.0))) / (2.0 * qa), 0.0);
    if (r + 0.5 * d > m - d) {
        vec2 w = max(vec2(m - u, m - v), 0.0);
        d = max(m - length(w), 0.0);
    }
    float c = d + max(min(r + 0.5 * d, m - d), 0.0);
    vec2 n = max(vec2(c - u, c - v), 0.0);
    float l = length(n);
    if (l < 0.0001) return side ? vec3(d, 1.0, 0.0) : vec3(d, 0.0, 1.0);
    return vec3(d, n / l);
}

float lin(float c) { return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4); }
float unlin(float c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055; }

// the picture there, at the screen's edge no further than it goes (it came round from the other side)
vec3 seen(vec2 at) { vec2 e = max(0.5 / tex_size, soft); return texture2D(tex, clamp(at, e, 1.0 - e)).rgb; }

void main() {
    float s = max(shape.w, 0.01);
    float k = how.x;
    vec2 at = v_coords * tex_size;
    vec2 hh = pane.zw * 0.5 / s;
    vec2 p = (at - pane.xy - pane.zw * 0.5) / s;
    float m = min(hh.x, hh.y);
    float r = min(shape.x, m);
    float cover = clamp(0.5 - box(p, hh, r, shape.y, shape.z) * s, 0.0, 1.0);
    // (beside its ears it goes on past its side, less the further from the edge they join it to)
    float wide = 0.0;
    if (ear.x > 0.0) {
        float down = (p.y + hh.y - ear.y) * ear.z;
        float out_x = abs(p.x) - hh.x;
        if (down < ear.x && out_x > -1.0) {
            float dn = max(down, 0.0);
            wide = ear.x - sqrt(max(ear.x * ear.x - (ear.x - dn) * (ear.x - dn), 0.0));
            if (out_x <= 0.0) cover = 1.0;
            else cover = out_x < ear.x ? clamp(0.5 + (length(vec2(ear.x - out_x, ear.x - dn)) - ear.x) * s, 0.0, 1.0) : 0.0;
        } else if (down < ear.x) {
            float dn = max(down, 0.0);
            wide = ear.x - sqrt(max(ear.x * ear.x - (ear.x - dn) * (ear.x - dn), 0.0));
        }
    }
    if (ear.w > 0.5) {
        vec2 o = vec2(ear.w > 1.5 && ear.w < 2.5 || ear.w > 3.5 ? hh.x : -hh.x, ear.w > 2.5 ? hh.y : -hh.y);
        vec2 q = (p - o) / (2.0 * hh);
        float f = max(length(q), 0.001);
        cover *= clamp(0.5 + (f - 1.0) * f / max(length(q / (2.0 * hh)), 0.0001) * s, 0.0, 1.0);
    }
    if (cover <= 0.0) { gl_FragColor = vec4(0.0); return; }
    vec4 plain = texture2D(tex, v_coords);
    vec2 off = vec2(0.0);
    vec2 split = vec2(0.0);
    if (how.z > 0.5) {
        float zr = clamp(m * 0.8, 8.0, 34.0);
        vec3 ln = lean(hh.x + wide - abs(p.x), hh.y - abs(p.y), r, m);
        float d = ln.x;
        if (d < zr) {
            vec2 n = ln.yz * vec2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);
            float dd = max(d, 0.35);
            float slope = min((zr - dd) / sqrt(dd * (2.0 * zr - dd)), 3.0);
            off = -n * (14.0 * 1.15 * slope * (zr / 40.0)) * s;
            float t = clamp(1.0 - d / (m * 0.35), 0.0, 1.0);
            float edge = t * t * (3.0 - 2.0 * t);
            split = n * (slope / sqrt(1.0 + slope * slope)) * (0.55 * 18.0 * (edge * 0.7 + 0.3) * 0.5) * s;
        }
    }
    vec2 px = 1.0 / tex_size;
    vec2 base = v_coords + off * k * px;
    vec2 sp = split * k * px;
    float far = how.y * k;
    vec3 col;
    if (soft.x > 0.0) {
        // (a grain too faint to see, so a slow change of shade doesn't show as steps)
        col = vec3(seen(base + sp).r, seen(base).g, seen(base - sp).b);
        col += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    } else if (far < 0.6) {
        col = vec3(seen(base + sp).r, seen(base).g, seen(base - sp).b);
    } else {
        float taps = clamp(floor(10.0 + far * 2.5), 12.0, 48.0);
        float turn = 6.2831853 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
        vec3 acc = vec3(0.0);
        float sum = 0.0;
        bool prism = dot(abs(sp), tex_size) > 0.2;
        for (int i = 0; i < 48; i++) {
            float f = float(i) + 0.5;
            if (f > taps) break;
            float rr = sqrt(f / taps);
            float a = f * 2.3999632 + turn;
            float w = exp(-2.5 * rr * rr);
            vec2 o = base + vec2(cos(a), sin(a)) * (rr * far) * px;
            vec3 c = seen(o);
            if (prism) { c.r = seen(o + sp).r; c.b = seen(o - sp).b; }
            acc += c * w;
            sum += w;
        }
        col = acc / sum;
    }
    // (a touch more vivid, then the glass's tint: the shell's `adapt`)
    float lum = dot(col, vec3(0.299, 0.587, 0.114));
    vec3 v = lum + (col - lum) * how.w;
    v = clamp(v + (shade.rgb - v) * shade.a, 0.0, 1.0);
    if (keep.x > 0.0) {
        vec3 c = vec3(lin(v.r), lin(v.g), lin(v.b));
        float y = dot(c, vec3(0.2126, 0.7152, 0.0722));
        if (keep.y > 0.5) {
            float y2 = keep.x * (1.0 - exp(-y / keep.x));
            c *= y > 0.00001 ? y2 / y : 1.0;
        } else {
            float dm = 1.0 - keep.x;
            float y2 = 1.0 - dm * (1.0 - exp(-(1.0 - y) / dm));
            c += (1.0 - c) * (y < 0.9999 ? (y2 - y) / (1.0 - y) : 0.0);
        }
        c = clamp(c, 0.0, 1.0);
        v = vec3(unlin(c.r), unlin(c.g), unlin(c.b));
    }
    vec3 color = mix(plain.rgb, v, k);
    gl_FragColor = vec4(color, 1.0) * alpha * cover;
}
"#;

/// The frost of a picture (behind.rs), made once on a small copy of it and kept: a glass taking 48
/// pixels of the whole picture for each of its own, again for every frame of whatever moved near it,
/// was five times the work of the rest of the screen, and a laptop's graphics chip lost its frames.
/// `way` 0,0: the picture shrunk, every pixel of it counted; else a blur along `way`
const FROST: &str = r#"
#version 100
//_DEFINES_
#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif
precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec2 px;     // a pixel of what's read
uniform vec2 way;
uniform float much;  // shrunk: pairs of pixels a side; blurred: how far (sigma, in pixels)
vec3 at(vec2 p) { return texture2D(tex, clamp(p, 0.5 * px, 1.0 - 0.5 * px)).rgb; }
void main() {
    vec3 c = vec3(0.0);
    if (way.x + way.y < 0.5) {
        for (int y = 0; y < 8; y++) {
            if (float(y) >= much) break;
            for (int x = 0; x < 8; x++) {
                if (float(x) >= much) break;
                c += at(v_coords + (vec2(float(x), float(y)) * 2.0 - much + 1.0) * px);
            }
        }
        c /= much * much;
    } else {
        // (two pixels with each look, between them)
        float k = -0.5 / (much * much);
        c = at(v_coords);
        float sum = 1.0;
        for (int i = 0; i < 16; i++) {
            float a = float(i) * 2.0 + 1.0;
            if (a > much * 3.0 + 1.0) break;
            float wa = exp(a * a * k);
            float wb = exp((a + 1.0) * (a + 1.0) * k);
            float w = wa + wb;
            vec2 o = way * (a + wb / w) * px;
            c += (at(v_coords + o) + at(v_coords - o)) * w;
            sum += 2.0 * w;
        }
        c /= sum;
    }
    gl_FragColor = vec4(c, 1.0) * alpha;
}
"#;

/// HDR's last step (hdr.rs): the screen's picture, in the desktop's own terms (gamma 2.2, white = 1,
/// BT.709's colours, more than 1 = brighter than white), turned into what an HDR screen is sent:
/// the PQ curve over BT.2020's colours, white at `sdr_nits`, nothing past `max_nits`
const HDR_OUT: &str = r#"
#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;

#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

uniform float sdr_nits;
uniform float max_nits;

void main() {
    vec3 c = texture2D(tex, v_coords).rgb;
    vec3 l = sign(c) * pow(abs(c), vec3(2.2)) * sdr_nits;
    l = mat3(0.627404, 0.069097, 0.016391, 0.329283, 0.919540, 0.088013, 0.043313, 0.011362, 0.895595) * l;
    l = clamp(l, 0.0, max_nits) / 10000.0;
    vec3 p = pow(l, vec3(0.1593017578125));
    vec3 e = pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), vec3(78.84375));
    gl_FragColor = vec4(e, 1.0) * alpha;
}
"#;

/// what the rounded corners' shader gets more to bring an app's HDR picture into the desktop's
/// terms as it's drawn (hdr.rs's Grade): its curve undone, its colours turned, its light counted
/// in desktop whites, and gamma 2.2 put on again (above 1 where it's brighter than white)
const GRADE_UNIFORMS: &str = r#"
uniform float hdr_tf;     // 0: gamma 2.2, 1: the PQ curve, 2: none (light itself)
uniform mat3 hdr_mat;     // its colours -> BT.709's
uniform float hdr_scale;  // light -> desktop whites

"#;
const GRADE_MAIN: &str = r#"
    if (color.a > 0.0) {
        vec3 c = color.rgb / color.a;
        vec3 l;
        if (hdr_tf > 1.5) {
            l = c;
        } else if (hdr_tf > 0.5) {
            vec3 e = pow(clamp(c, 0.0, 1.0), vec3(1.0 / 78.84375));
            l = pow(max(e - 0.8359375, 0.0) / (18.8515625 - 18.6875 * e), vec3(1.0 / 0.1593017578125));
        } else {
            l = sign(c) * pow(abs(c), vec3(2.2));
        }
        l = hdr_mat * l * hdr_scale;
        color.rgb = sign(l) * pow(abs(l), vec3(1.0 / 2.2)) * color.a;
    }

"#;
const GRADE_AT: (&str, &str) = ("void main() {", "    // (this pixel, on the screen, from the drawn spot's corner)");

/// the rounded corners' shader with the grading in it
fn graded_source() -> String {
    debug_assert!(SHADER.matches(GRADE_AT.0).count() == 1 && SHADER.matches(GRADE_AT.1).count() == 1);
    SHADER.replacen(GRADE_AT.0, &format!("{GRADE_UNIFORMS}{}", GRADE_AT.0), 1).replacen(GRADE_AT.1, &format!("{GRADE_MAIN}{}", GRADE_AT.1), 1)
}

/// HDR's two: the last step, and the rounded corners' with the grading
struct HdrProgram(Option<GlesTexProgram>, Option<GlesTexProgram>);

/// the compiled shaders, kept with their GL context
struct RoundProgram(Option<GlesTexProgram>, Option<GlesPixelProgram>, Option<GlesPixelProgram>, Option<GlesTexProgram>, Option<GlesTexProgram>, Option<GlesTexProgram>);

fn prepare_gles(r: &mut GlesRenderer) {
    if r.egl_context().user_data().get::<RoundProgram>().is_some() {
        return;
    }
    {
        let names = [UniformName::new("sdr_nits", UniformType::_1f), UniformName::new("max_nits", UniformType::_1f)];
        let out = r.compile_custom_texture_shader(HDR_OUT, &names).map_err(|e| tracing::warn!("hdr: the last step's shader didn't compile: {e}")).ok();
        let names = [
            UniformName::new("tex_size", UniformType::_2f),
            UniformName::new("src", UniformType::_4f),
            UniformName::new("dst_size", UniformType::_2f),
            UniformName::new("clip", UniformType::_4f),
            UniformName::new("radius", UniformType::_1f),
            UniformName::new("margin", UniformType::_1f),
            UniformName::new("hdr_tf", UniformType::_1f),
            UniformName::new("hdr_mat", UniformType::Matrix3x3),
            UniformName::new("hdr_scale", UniformType::_1f),
        ];
        let graded = r.compile_custom_texture_shader(graded_source(), &names).map_err(|e| tracing::warn!("hdr: the grading shader didn't compile: {e}")).ok();
        r.egl_context().user_data().insert_if_missing(|| HdrProgram(out, graded));
    }
    let names = [
        UniformName::new("tex_size", UniformType::_2f),
        UniformName::new("src", UniformType::_4f),
        UniformName::new("dst_size", UniformType::_2f),
        UniformName::new("clip", UniformType::_4f),
        UniformName::new("radius", UniformType::_1f),
        UniformName::new("margin", UniformType::_1f),
    ];
    let p = match r.compile_custom_texture_shader(SHADER, &names) {
        Ok(p) => Some(p),
        Err(e) => {
            // (square corners then, nothing worse)
            tracing::warn!("rounded corners: the shader didn't compile: {e}");
            None
        }
    };
    let names = [
        UniformName::new("color", UniformType::_4f),
        UniformName::new("radius", UniformType::_1f),
        UniformName::new("width", UniformType::_1f),
    ];
    let b = match r.compile_custom_pixel_shader(BORDER, &names) {
        Ok(b) => Some(b),
        Err(e) => {
            tracing::warn!("rounded borders: the shader didn't compile: {e}");
            None
        }
    };
    let names = [
        UniformName::new("color", UniformType::_4f),
        UniformName::new("clip", UniformType::_4f),
        UniformName::new("radius", UniformType::_1f),
    ];
    let f = match r.compile_custom_pixel_shader(FILL, &names) {
        Ok(f) => Some(f),
        Err(e) => {
            tracing::warn!("rounded fills: the shader didn't compile: {e}");
            None
        }
    };
    let names = [
        UniformName::new("tex_size", UniformType::_2f),
        UniformName::new("src", UniformType::_4f),
        UniformName::new("dst_size", UniformType::_2f),
        UniformName::new("radius", UniformType::_1f),
        UniformName::new("low", UniformType::_1f),
        UniformName::new("blur", UniformType::_1f),
    ];
    let g = match r.compile_custom_texture_shader(BLUR, &names) {
        Ok(g) => Some(g),
        Err(e) => {
            tracing::warn!("title bar blur: the shader didn't compile: {e}");
            None
        }
    };
    let names = [
        UniformName::new("tex_size", UniformType::_2f),
        UniformName::new("pane", UniformType::_4f),
        UniformName::new("shape", UniformType::_4f),
        UniformName::new("how", UniformType::_4f),
        UniformName::new("shade", UniformType::_4f),
        UniformName::new("keep", UniformType::_2f),
        UniformName::new("soft", UniformType::_2f),
        UniformName::new("ear", UniformType::_4f),
    ];
    let l = match r.compile_custom_texture_shader(LENS, &names) {
        Ok(l) => Some(l),
        Err(e) => {
            // (no glass behind panels then: they stay see-through, as before)
            tracing::warn!("glass: the shader didn't compile: {e}");
            None
        }
    };
    let names = [UniformName::new("px", UniformType::_2f), UniformName::new("way", UniformType::_2f), UniformName::new("much", UniformType::_1f)];
    // (not there: the glass frosts for itself, as it did)
    let s = r.compile_custom_texture_shader(FROST, &names).map_err(|e| tracing::warn!("frost: the shader didn't compile: {e}")).ok();
    r.egl_context().user_data().insert_if_missing(|| RoundProgram(p, b, f, g, l, s));
}

fn border_gles(f: &mut GlesFrame<'_, '_>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), GlesError> {
    let Some(b) = f.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.1.clone()) else {
        return Ok(());
    };
    let size: Size<i32, BufferCoords> = (dst.size.w, dst.size.h).into();
    f.render_pixel_shader_to(&b, Rectangle::from_size(size.to_f64()), dst, size, Some(damage), alpha, u)
}

/// false: the shader isn't there (drawn square then)
fn fill_gles(f: &mut GlesFrame<'_, '_>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<bool, GlesError> {
    let Some(b) = f.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.2.clone()) else {
        return Ok(false);
    };
    let size: Size<i32, BufferCoords> = (dst.size.w, dst.size.h).into();
    f.render_pixel_shader_to(&b, Rectangle::from_size(size.to_f64()), dst, size, Some(damage), alpha, u).map(|_| true)
}

fn glass_gles(f: &mut GlesFrame<'_, '_>, u: Vec<Uniform<'static>>) -> bool {
    let Some(p) = f.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.3.clone()) else {
        return false;
    };
    f.override_default_tex_program(p, u);
    true
}

/// a part of one of Bedrock's own pictures drawn through the glass's shader (nothing when it
/// isn't there)
fn lens_gles(f: &mut GlesFrame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), GlesError> {
    let Some(p) = f.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.4.clone()) else {
        return Ok(());
    };
    f.render_texture_from_to(tex, src, dst, damage, &[], smithay::utils::Transform::Normal, alpha, Some(&p), u)
}

/// a picture of Bedrock's own to draw into, `size` big
fn own_gles(r: &mut GlesRenderer, size: Size<i32, BufferCoords>) -> Option<GlesTexture> {
    use smithay::backend::renderer::Offscreen;
    prepare_gles(r);
    r.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.4.as_ref())?;
    Offscreen::<GlesTexture>::create_buffer(r, smithay::backend::allocator::Fourcc::Abgr8888, size).map_err(|e| tracing::warn!("glass: no picture to draw in: {e:?}")).ok()
}

/// one step of a frost: `from` drawn through its shader all over `to` (`size` big), in `parts` of it alone. `reads`: the box
/// of `from` that is
#[allow(clippy::too_many_arguments)]
fn frost_gles(r: &mut GlesRenderer, from: &GlesTexture, reads: Rectangle<f64, BufferCoords>, to: &GlesTexture, size: Size<i32, Physical>, parts: &[Rectangle<i32, Physical>], way: (f32, f32), much: f32) -> bool {
    use smithay::backend::renderer::{Bind, Frame, Texture};
    let Some(p) = r.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.5.clone()) else { return false };
    let px = (1.0 / from.width().max(1) as f32, 1.0 / from.height().max(1) as f32);
    let u = [Uniform::new("px", px), Uniform::new("way", way), Uniform::new("much", much)];
    let mut to = to.clone();
    let done = (|| -> Result<(), GlesError> {
        let mut fb = r.bind(&mut to)?;
        let mut f = r.render(&mut fb, size, smithay::utils::Transform::Normal)?;
        f.render_texture_from_to(from, reads, Rectangle::from_size(size), parts, &[], smithay::utils::Transform::Normal, 1.0, Some(&p), &u)?;
        f.finish().map(|_| ())
    })();
    done.map_err(|e| tracing::warn!("frost: {e:?}")).is_ok()
}

/// a row of a texture read back (RGBA bytes, the texture's alpha or none): started, then read
/// a frame or more later, when the GPU has long finished it (no wait)
fn sample_start_gles(r: &mut GlesRenderer, tex: &smithay::backend::renderer::gles::GlesTexture, region: Rectangle<i32, BufferCoords>) -> Option<Box<dyn std::any::Any>> {
    use smithay::backend::renderer::{ExportMem, Texture};
    let alpha = tex.format().is_none_or(smithay::backend::allocator::format::has_alpha);
    let m = r.copy_texture(tex, region, smithay::backend::allocator::Fourcc::Abgr8888).ok()?;
    Some(Box::new((m, alpha)))
}
fn sample_read_gles(r: &mut GlesRenderer, job: &dyn std::any::Any) -> Option<(Vec<u8>, bool)> {
    use smithay::backend::renderer::ExportMem;
    let (m, alpha) = job.downcast_ref::<(smithay::backend::renderer::gles::GlesMapping, bool)>()?;
    r.map_texture(m).ok().map(|b| (b.to_vec(), *alpha))
}

/// a screen's picture through HDR's last step. The shader not there: as it is, its colours wrong
/// on the screen but there to be seen (and said, once)
fn hdr_gles(f: &mut GlesFrame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], u: &[Uniform<'_>]) -> Result<(), GlesError> {
    match f.egl_context().user_data().get::<HdrProgram>().and_then(|p| p.0.clone()) {
        Some(p) => f.render_texture_from_to(tex, src, dst, damage, &[], smithay::utils::Transform::Normal, 1.0, Some(&p), u),
        None => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!("hdr: no shader for the last step: the screen's colours will be wrong, switch HDR off"));
            f.render_texture_from_to(tex, src, dst, damage, &[], smithay::utils::Transform::Normal, 1.0, None, &[])
        }
    }
}

fn graded_gles(f: &mut GlesFrame<'_, '_>, u: Vec<Uniform<'static>>) -> bool {
    let Some(p) = f.egl_context().user_data().get::<HdrProgram>().and_then(|p| p.1.clone()) else {
        return false;
    };
    f.override_default_tex_program(p, u);
    true
}

fn on_gles(f: &mut GlesFrame<'_, '_>, u: Vec<Uniform<'static>>) -> bool {
    let Some(p) = f.egl_context().user_data().get::<RoundProgram>().and_then(|p| p.0.clone()) else {
        return false;
    };
    f.override_default_tex_program(p, u);
    true
}

/// a renderer that can draw rounded windows
pub trait RoundRenderer: Renderer {
    /// the shader made ready (once per GL context)
    fn round_prepare(&mut self);
    /// the next textures drawn through it; false: not available (square then)
    fn round_on(frame: &mut Self::Frame<'_, '_>, u: Vec<Uniform<'static>>) -> bool;
    fn round_off(frame: &mut Self::Frame<'_, '_>);
    /// a rounded border drawn at dst (nothing when the shader isn't there)
    fn round_border(frame: &mut Self::Frame<'_, '_>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), Self::Error>;
    /// one colour drawn at dst cut to a rounded box (false: not available)
    fn round_fill(frame: &mut Self::Frame<'_, '_>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<bool, Self::Error>;
    /// the next textures drawn blurred (the title bar's glass; round_off after)
    fn glass_on(frame: &mut Self::Frame<'_, '_>, u: Vec<Uniform<'static>>) -> bool;
    /// the next textures drawn rounded and brought into the desktop's terms (hdr.rs's Grade;
    /// round_off after); false: not available
    fn round_on_graded(frame: &mut Self::Frame<'_, '_>, u: Vec<Uniform<'static>>) -> bool;
    /// a screen's picture through HDR's last step (hdr.rs)
    fn hdr_texture(frame: &mut Self::Frame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], u: &[Uniform<'_>]) -> Result<(), Self::Error>;
    /// a texture of Bedrock's own drawn as it is (zoom.rs)
    fn plain_texture(frame: &mut Self::Frame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>]) -> Result<(), Self::Error>;
    /// a part of one of Bedrock's own pictures through the glass's shader (behind.rs)
    #[allow(clippy::too_many_arguments)]
    fn lens_texture(frame: &mut Self::Frame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), Self::Error>;
    /// a picture to draw what's under the panels into (None: this renderer can't, or the glass's
    /// shader isn't there)
    fn own_texture(&mut self, size: Size<i32, BufferCoords>) -> Option<GlesTexture>;
    /// a step of a picture's frost (behind.rs); false: it can't
    #[allow(clippy::too_many_arguments)]
    fn frost(&mut self, from: &GlesTexture, reads: Rectangle<f64, BufferCoords>, to: &GlesTexture, size: Size<i32, Physical>, parts: &[Rectangle<i32, Physical>], way: (f32, f32), much: f32) -> bool;
    /// whether pictures of Bedrock's own can be drawn by this one at all (not for a screen another graphics card shows)
    fn can_own(&self) -> bool;
    /// a part of a texture read back to memory: started now, read with sample_read later
    fn sample_start(&mut self, tex: &Self::TextureId, region: Rectangle<i32, BufferCoords>) -> Option<Box<dyn std::any::Any>>;
    /// what it read (RGBA bytes, and whether the alpha in them means anything)
    fn sample_read(&mut self, job: &dyn std::any::Any) -> Option<(Vec<u8>, bool)>;
}

impl RoundRenderer for GlesRenderer {
    fn round_prepare(&mut self) {
        prepare_gles(self);
    }
    fn round_on(frame: &mut GlesFrame<'_, '_>, u: Vec<Uniform<'static>>) -> bool {
        on_gles(frame, u)
    }
    fn round_off(frame: &mut GlesFrame<'_, '_>) {
        frame.clear_tex_program_override();
    }
    fn round_border(frame: &mut GlesFrame<'_, '_>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), GlesError> {
        border_gles(frame, dst, damage, alpha, u)
    }
    fn round_fill(frame: &mut GlesFrame<'_, '_>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<bool, GlesError> {
        fill_gles(frame, dst, damage, alpha, u)
    }
    fn glass_on(frame: &mut GlesFrame<'_, '_>, u: Vec<Uniform<'static>>) -> bool {
        glass_gles(frame, u)
    }
    fn round_on_graded(frame: &mut GlesFrame<'_, '_>, u: Vec<Uniform<'static>>) -> bool {
        graded_gles(frame, u)
    }
    fn hdr_texture(frame: &mut GlesFrame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], u: &[Uniform<'_>]) -> Result<(), GlesError> {
        hdr_gles(frame, tex, src, dst, damage, u)
    }
    fn plain_texture(frame: &mut GlesFrame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>]) -> Result<(), GlesError> {
        frame.render_texture_from_to(tex, src, dst, damage, &[], smithay::utils::Transform::Normal, 1.0, None, &[])
    }
    fn lens_texture(frame: &mut GlesFrame<'_, '_>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), GlesError> {
        lens_gles(frame, tex, src, dst, damage, alpha, u)
    }
    fn own_texture(&mut self, size: Size<i32, BufferCoords>) -> Option<GlesTexture> {
        own_gles(self, size)
    }
    fn frost(&mut self, from: &GlesTexture, reads: Rectangle<f64, BufferCoords>, to: &GlesTexture, size: Size<i32, Physical>, parts: &[Rectangle<i32, Physical>], way: (f32, f32), much: f32) -> bool {
        frost_gles(self, from, reads, to, size, parts, way, much)
    }
    fn can_own(&self) -> bool {
        true
    }
    fn sample_start(&mut self, tex: &Self::TextureId, region: Rectangle<i32, BufferCoords>) -> Option<Box<dyn std::any::Any>> {
        sample_start_gles(self, tex, region)
    }
    fn sample_read(&mut self, job: &dyn std::any::Any) -> Option<(Vec<u8>, bool)> {
        sample_read_gles(self, job)
    }
}

type Gbm = GbmGlesBackend<GlesRenderer, DrmDeviceFd>;

impl<'render, 'target> RoundRenderer for MultiRenderer<'render, 'target, Gbm, Gbm> {
    fn round_prepare(&mut self) {
        prepare_gles(self.as_mut());
    }
    fn round_on(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, u: Vec<Uniform<'static>>) -> bool {
        on_gles(frame.as_mut(), u)
    }
    fn round_off(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>) {
        frame.as_mut().clear_tex_program_override();
    }
    fn round_border(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), MultiError<Gbm, Gbm>> {
        border_gles(frame.as_mut(), dst, damage, alpha, u).map_err(MultiError::Render)
    }
    fn round_fill(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<bool, MultiError<Gbm, Gbm>> {
        fill_gles(frame.as_mut(), dst, damage, alpha, u).map_err(MultiError::Render)
    }
    fn glass_on(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, u: Vec<Uniform<'static>>) -> bool {
        glass_gles(frame.as_mut(), u)
    }
    fn round_on_graded(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, u: Vec<Uniform<'static>>) -> bool {
        graded_gles(frame.as_mut(), u)
    }
    fn hdr_texture(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], u: &[Uniform<'_>]) -> Result<(), MultiError<Gbm, Gbm>> {
        hdr_gles(frame.as_mut(), tex, src, dst, damage, u).map_err(MultiError::Render)
    }
    fn plain_texture(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>]) -> Result<(), MultiError<Gbm, Gbm>> {
        frame.as_mut().render_texture_from_to(tex, src, dst, damage, &[], smithay::utils::Transform::Normal, 1.0, None, &[]).map_err(MultiError::Render)
    }
    fn lens_texture(frame: &mut MultiFrame<'render, 'target, '_, '_, Gbm, Gbm>, tex: &GlesTexture, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], alpha: f32, u: &[Uniform<'_>]) -> Result<(), MultiError<Gbm, Gbm>> {
        lens_gles(frame.as_mut(), tex, src, dst, damage, alpha, u).map_err(MultiError::Render)
    }
    fn own_texture(&mut self, size: Size<i32, BufferCoords>) -> Option<GlesTexture> {
        // (shown by another graphics card than draws it: its picture can't be drawn apart, as zoom.rs)
        if !self.is_single() {
            return None;
        }
        own_gles(self.as_mut(), size)
    }
    fn frost(&mut self, from: &GlesTexture, reads: Rectangle<f64, BufferCoords>, to: &GlesTexture, size: Size<i32, Physical>, parts: &[Rectangle<i32, Physical>], way: (f32, f32), much: f32) -> bool {
        self.is_single() && frost_gles(self.as_mut(), from, reads, to, size, parts, way, much)
    }
    fn can_own(&self) -> bool {
        self.is_single()
    }
    fn sample_start(&mut self, tex: &Self::TextureId, region: Rectangle<i32, BufferCoords>) -> Option<Box<dyn std::any::Any>> {
        use smithay::backend::renderer::ExportMem;
        // (a texture on this GPU: read here, through the multi-GPU renderer's own read)
        let m = self.copy_texture(tex, region, smithay::backend::allocator::Fourcc::Abgr8888).ok()?;
        let alpha = smithay::backend::renderer::Texture::format(tex).is_none_or(smithay::backend::allocator::format::has_alpha);
        Some(Box::new((m, alpha)))
    }
    fn sample_read(&mut self, job: &dyn std::any::Any) -> Option<(Vec<u8>, bool)> {
        use smithay::backend::renderer::ExportMem;
        let (m, alpha) = job.downcast_ref::<(<Self as ExportMem>::TextureMapping, bool)>()?;
        self.map_texture(m).ok().map(|b| (b.to_vec(), *alpha))
    }
}

/// the wallpaper under a title bar (or a window that asks for it: blur.rs), blurred: the part of
/// its picture under it
#[derive(Debug, Clone)]
pub struct Glass<T> {
    pub id: Id,
    pub commit: CommitCounter,
    pub tex: T,
    pub tex_size: Size<i32, BufferCoords>,
    /// the part of the wallpaper's picture under the bar
    pub src: Rectangle<f64, BufferCoords>,
    /// the bar on the screen (physical)
    pub geo: Rectangle<i32, Physical>,
    /// its top corners (physical px)
    pub radius: f32,
    /// its bottom corners
    pub low: f32,
    /// how far, in the picture's pixels
    pub blur: f32,
    pub alpha: f32,
}

impl<T> Element for Glass<T> {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        self.src
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geo
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
}

impl<R> RenderElement<R> for Glass<R::TextureId>
where
    R: RoundRenderer,
{
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        use smithay::backend::renderer::Frame;
        if dst.is_empty() || src.size.w <= 0.0 || src.size.h <= 0.0 {
            return Ok(());
        }
        let k = dst.size.w as f32 / self.geo.size.w.max(1) as f32;
        let u = vec![
            Uniform::new("tex_size", (self.tex_size.w as f32, self.tex_size.h as f32)),
            Uniform::new("src", (src.loc.x as f32, src.loc.y as f32, src.size.w as f32, src.size.h as f32)),
            Uniform::new("dst_size", (dst.size.w as f32, dst.size.h as f32)),
            // (a title bar's: only its top is round, so it may be rounder than half its height)
            Uniform::new("radius", (self.radius * k).min(if self.low > 0.0 { dst.size.h } else { dst.size.w } as f32 / 2.0)),
            Uniform::new("low", (self.low * k).min(dst.size.h as f32 / 2.0)),
            Uniform::new("blur", self.blur),
        ];
        if !R::glass_on(frame, u) {
            return Ok(());
        }
        let r = frame.render_texture_from_to(&self.tex, src, dst, damage, &[], smithay::utils::Transform::Normal, self.alpha);
        R::round_off(frame);
        r
    }
}

/// a rounded border round a window: the window's box grown by its width on each side
#[derive(Debug, Clone)]
pub struct RoundBorder {
    pub id: Id,
    pub commit: CommitCounter,
    /// the outer box (physical)
    pub geo: Rectangle<i32, Physical>,
    pub radius: f32,
    pub width: f32,
    pub color: [f32; 4],
    pub alpha: f32,
}

impl Element for RoundBorder {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        Rectangle::from_size((self.geo.size.w as f64, self.geo.size.h as f64).into())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geo
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
}

impl<R: RoundRenderer> RenderElement<R> for RoundBorder {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        let u = [
            Uniform::new("color", (self.color[0], self.color[1], self.color[2], self.color[3])),
            Uniform::new("radius", self.radius),
            Uniform::new("width", self.width),
        ];
        R::round_border(frame, dst, damage, self.alpha, &u)
    }
}

/// the box of what isn't cut to its window's (its menus, its tooltips)
pub fn uncut() -> Rectangle<i32, Physical> {
    Rectangle::new((-(1 << 24), -(1 << 24)).into(), (1 << 25, 1 << 25).into())
}

/// a window's surface (or one of its subsurfaces), cut to the window's rounded box
#[derive(Debug)]
pub struct Rounded<E> {
    pub inner: E,
    /// the window's box on the screen (physical)
    pub clip: Rectangle<i32, Physical>,
    /// physical pixels
    pub radius: f32,
    /// the texture's size in pixels (None: not a texture, drawn as it is)
    pub tex: Option<Size<i32, BufferCoords>>,
    /// not a texture but one colour (premultiplied, as the surface gave it): drawn cut by FILL
    pub solid: Option<[f32; 4]>,
    /// the output's scale it was made for
    pub scale: Scale<f64>,
}

impl<E: Element> Rounded<E> {
    /// the four corner squares, from the window's box
    fn corners(&self) -> [Rectangle<i32, Physical>; 4] {
        let r = self.radius.ceil() as i32;
        let c = self.clip;
        let s: Size<i32, Physical> = (r, r).into();
        [
            Rectangle::new(c.loc, s),
            Rectangle::new((c.loc.x + c.size.w - r, c.loc.y).into(), s),
            Rectangle::new((c.loc.x, c.loc.y + c.size.h - r).into(), s),
            Rectangle::new((c.loc.x + c.size.w - r, c.loc.y + c.size.h - r).into(), s),
        ]
    }
}

impl<E: Element> Element for Rounded<E> {
    fn id(&self) -> &Id {
        self.inner.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        self.inner.src()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }
    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.inner.location(scale)
    }
    fn transform(&self) -> smithay::utils::Transform {
        self.inner.transform()
    }
    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        // (the cut corners see through: not opaque there)
        let regions = self.inner.opaque_regions(scale);
        if self.radius <= 0.0 {
            return regions;
        }
        let at = self.inner.geometry(scale).loc;
        let mut corners: Vec<Rectangle<i32, Physical>> = self.corners().iter().map(|c| Rectangle::new(c.loc - at, c.size)).collect();
        // (and the band just outside the box the shader cuts too (its margin): see-through there)
        let m = (2.0 * self.scale.x).ceil() as i32;
        let c = self.clip;
        let big = 1 << 20;
        for b in [
            Rectangle::new((c.loc.x - big, c.loc.y - m).into(), (2 * big, m).into()),
            Rectangle::new((c.loc.x - big, c.loc.y + c.size.h).into(), (2 * big, m).into()),
            Rectangle::new((c.loc.x - m, c.loc.y).into(), (m, c.size.h).into()),
            Rectangle::new((c.loc.x + c.size.w, c.loc.y).into(), (m, c.size.h).into()),
        ] {
            corners.push(Rectangle::new(b.loc - at, b.size));
        }
        let kept = Rectangle::subtract_rects_many(regions.iter().copied(), corners);
        OpaqueRegions::from_slice(&kept)
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl<R, E> RenderElement<R> for Rounded<E>
where
    R: RoundRenderer,
    E: RenderElement<R>,
{
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        let tex = self.tex_size();
        // (one colour reaching into a corner: drawn here, cut to the rounded box)
        if let (Some(c), true) = (self.solid, self.radius > 0.0 && !dst.is_empty() && src.size.w > 0.0 && src.size.h > 0.0 && self.touches_corner()) {
            let (cx, cy, cw, ch, k) = clip_in_dst(self.clip, self.inner.geometry(self.scale), self.inner.src(), src, dst);
            let radius = (self.radius * k).min(cw / 2.0).min(ch / 2.0).max(0.0);
            let u = [
                Uniform::new("color", (c[0], c[1], c[2], c[3])),
                Uniform::new("clip", (cx, cy, cw, ch)),
                Uniform::new("radius", radius),
            ];
            if R::round_fill(frame, dst, damage, self.inner.alpha(), &u)? {
                return Ok(());
            }
        }
        // (an app's HDR picture: brought into the desktop's terms as it's drawn, hdr.rs)
        let grade = crate::hdr::grade_of(self.inner.id());
        if self.radius <= 0.0 || dst.is_empty() || src.size.w <= 0.0 || src.size.h <= 0.0 || tex.is_none() {
            if let Some(g) = grade.filter(|_| !dst.is_empty()) {
                // (no corners to cut: a box far round it all)
                let mut u = vec![
                    Uniform::new("tex_size", (1.0f32, 1.0f32)),
                    Uniform::new("src", (0.0f32, 0.0f32, 1.0f32, 1.0f32)),
                    Uniform::new("dst_size", (1.0f32, 1.0f32)),
                    Uniform::new("clip", (-8.0f32, -8.0f32, 16.0f32, 16.0f32)),
                    Uniform::new("radius", 0.0f32),
                    Uniform::new("margin", 0.0f32),
                ];
                u.extend(g.uniforms());
                if R::round_on_graded(frame, u) {
                    let r = self.inner.draw(frame, src, dst, damage, opaque_regions);
                    R::round_off(frame);
                    return r;
                }
            }
            return self.inner.draw(frame, src, dst, damage, opaque_regions);
        }
        let tex = tex.unwrap();
        // (the window's box where it's drawn now: a zoomed canvas draws it smaller (or a crop only
        // a part of it), and `dst` is that, while the box was worked out at its own size. Taken
        // as it was, the box reached past the smaller picture: its right and bottom corners, then
        // all four, came out square)
        let (cx, cy, cw, ch, k) = clip_in_dst(self.clip, self.inner.geometry(self.scale), self.inner.src(), src, dst);
        // (no wider than half the box)
        let radius = (self.radius * k).min(cw / 2.0).min(ch / 2.0).max(0.0);
        let u = vec![
            Uniform::new("tex_size", (tex.0, tex.1)),
            Uniform::new("src", (src.loc.x as f32, src.loc.y as f32, src.size.w as f32, src.size.h as f32)),
            Uniform::new("dst_size", (dst.size.w as f32, dst.size.h as f32)),
            Uniform::new("clip", (cx, cy, cw, ch)),
            Uniform::new("radius", radius),
            // (2 of the window's pixels, on this screen)
            Uniform::new("margin", (2.0 * self.scale.x as f32 * k).max(1.0)),
        ];
        let on = match grade {
            Some(g) => {
                let mut both = u.clone();
                both.extend(g.uniforms());
                R::round_on_graded(frame, both) || R::round_on(frame, u)
            }
            None => R::round_on(frame, u),
        };
        if !on {
            return self.inner.draw(frame, src, dst, damage, opaque_regions);
        }
        let r = self.inner.draw(frame, src, dst, damage, opaque_regions);
        R::round_off(frame);
        r
    }

    fn underlying_storage(&self, renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        // (put straight on a display plane, the shader would be skipped: square corners)
        if self.radius > 0.0 && self.touches_corner() {
            return None;
        }
        // (nor an HDR picture: put there as it is, its curve would be shown as the desktop's)
        if crate::hdr::grade_of(self.inner.id()).is_some() {
            return None;
        }
        self.inner.underlying_storage(renderer)
    }
}

/// the window's box `clip` (worked out for the element at its own size, `geo`, the whole of its
/// buffer `full`) where it lands in this drawing of the part `src` of the buffer at `dst`: from
/// the drawn spot's corner, and how much smaller (or bigger) it's drawn
fn clip_in_dst(clip: Rectangle<i32, Physical>, geo: Rectangle<i32, Physical>, full: Rectangle<f64, BufferCoords>, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>) -> (f32, f32, f32, f32, f32) {
    // (screen pixels per buffer pixel, drawn now and at its own size: their ratio is the zoom)
    let (nx, ny) = (dst.size.w as f64 / src.size.w.max(1e-6), dst.size.h as f64 / src.size.h.max(1e-6));
    let (ox, oy) = (geo.size.w as f64 / full.size.w.max(1e-6), geo.size.h as f64 / full.size.h.max(1e-6));
    let (kx, ky) = if ox > 0.0 && oy > 0.0 { (nx / ox, ny / oy) } else { (1.0, 1.0) };
    // (where the buffer's corner would be drawn: the drawn part starts that far into it)
    let (bx, by) = (dst.loc.x as f64 - (src.loc.x - full.loc.x) * nx, dst.loc.y as f64 - (src.loc.y - full.loc.y) * ny);
    let x = bx + (clip.loc.x - geo.loc.x) as f64 * kx - dst.loc.x as f64;
    let y = by + (clip.loc.y - geo.loc.y) as f64 * ky - dst.loc.y as f64;
    (x as f32, y as f32, (clip.size.w as f64 * kx) as f32, (clip.size.h as f64 * ky) as f32, kx.min(ky) as f32)
}

impl<E: Element> Rounded<E> {
    fn tex_size(&self) -> Option<(f32, f32)> {
        self.tex.map(|s| (s.w as f32, s.h as f32))
    }

    /// whether this piece reaches into one of the rounded corners at all
    fn touches_corner(&self) -> bool {
        let g = self.inner.geometry(self.scale);
        self.corners().iter().any(|c| c.overlaps(g))
    }
}

#[cfg(test)]
mod clip_tests {
    use super::clip_in_dst;
    use smithay::utils::{Point, Rectangle, Size};

    #[test]
    fn the_box_follows_a_zoomed_picture() {
        // (a window 800 × 600 at (100, 50), its box the whole of it, a 800 × 600 buffer)
        let geo = Rectangle::new(Point::from((100, 50)), Size::from((800, 600)));
        let full = Rectangle::new(Point::from((0.0, 0.0)), Size::from((800.0, 600.0)));
        // (as it is: the box where it was)
        let (x, y, w, h, k) = clip_in_dst(geo, geo, full, full, geo);
        assert_eq!((x, y, w, h, k), (0.0, 0.0, 800.0, 600.0, 1.0));
        // (zoomed out to half about its corner: the box half as big, the corners on the picture's)
        let dst = Rectangle::new(Point::from((100, 50)), Size::from((400, 300)));
        let (x, y, w, h, k) = clip_in_dst(geo, geo, full, full, dst);
        assert_eq!((x, y, w, h, k), (0.0, 0.0, 400.0, 300.0, 0.5));
        // (and only its right half drawn (cut off at a screen's edge): the box starts left of it)
        let src = Rectangle::new(Point::from((400.0, 0.0)), Size::from((400.0, 600.0)));
        let dst = Rectangle::new(Point::from((300, 50)), Size::from((200, 300)));
        let (x, _, w, _, _) = clip_in_dst(geo, geo, full, src, dst);
        assert_eq!((x, w), (-200.0, 400.0));
    }
}
