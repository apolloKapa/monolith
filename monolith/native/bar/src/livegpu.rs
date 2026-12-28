//! A video wallpaper played on the graphics card: `monolith-bar livewall <screen> <file>`, a
//! process of its own the shell starts (wall::play_gpu). libmpv decodes the video on the card
//! (VA-API) and draws it with OpenGL straight into a surface of its own on the screen's background
//! layer, just above the shell's wallpaper (which shows the video's still): no picture passes
//! through the processor, so it costs about as little as a video can. Its own Wayland connection
//! (libwayland), EGL and libmpv are all loaded when it starts, so the shell needs none of them;
//! anything missing or failing says "fail …" on its output and the shell plays the video its
//! older way (ffmpeg, wall::play).
//!
//! What it's told on its input, one per line: "pause", "play", "cfg <json>" (how it plays, changed
//! while it plays: nothing started again, so nothing flashes), "out <kind> <ms>" (the wallpaper's
//! transition played backwards, the picture under it showing through, then it ends). Its input
//! closing (the shell gone or done with it) ends it. How it plays comes in MONOLITH_LIVE_CFG
//! (wall::LiveCfg as JSON), and MONOLITH_LIVE_IN ("<kind> <ms>") has it come in over what's under
//! it with the wallpaper's transition (wall::TRANSITIONS).
//! It says "ready" once its first picture is on the screen, "shown" once it's all in.
//! And once, who decodes it: "decode vaapi" (the graphics card), "decode no" (the processor).

#![allow(non_camel_case_types, clippy::missing_safety_doc, unsafe_op_in_unsafe_fn)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::Write;
use std::ptr::{null, null_mut};

// ── libwayland-client, by hand ──

#[repr(C)]
pub struct wl_message { name: *const c_char, signature: *const c_char, types: *const *const wl_interface }
#[repr(C)]
pub struct wl_interface { name: *const c_char, version: c_int, method_count: c_int, methods: *const wl_message, event_count: c_int, events: *const wl_message }
unsafe impl Sync for wl_message {}
unsafe impl Sync for wl_interface {}
struct Types<const N: usize>([*const wl_interface; N]);
unsafe impl<const N: usize> Sync for Types<N> {}

type Proxy = c_void;

macro_rules! cs { ($s:expr) => { concat!($s, "\0").as_ptr() as *const c_char } }

static NULLS: Types<8> = Types([null(); 8]);
// (zwlr_layer_shell_v1 and zwlr_layer_surface_v1: only what's used, as the protocol's XML says)
static LAYER_SHELL_TYPES: Types<5> = Types([&LAYER_SURFACE as *const _, null(), null(), null(), null()]);
static LAYER_SHELL_METHODS: [wl_message; 2] = [
    wl_message { name: cs!("get_layer_surface"), signature: cs!("no?ous"), types: LAYER_SHELL_TYPES.0.as_ptr() },
    wl_message { name: cs!("destroy"), signature: cs!("3"), types: NULLS.0.as_ptr() },
];
pub static LAYER_SHELL: wl_interface = wl_interface { name: cs!("zwlr_layer_shell_v1"), version: 1, method_count: 2, methods: LAYER_SHELL_METHODS.as_ptr(), event_count: 0, events: null() };
static LAYER_SURFACE_METHODS: [wl_message; 8] = [
    wl_message { name: cs!("set_size"), signature: cs!("uu"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("set_anchor"), signature: cs!("u"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("set_exclusive_zone"), signature: cs!("i"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("set_margin"), signature: cs!("iiii"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("set_keyboard_interactivity"), signature: cs!("u"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("get_popup"), signature: cs!("o"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("ack_configure"), signature: cs!("u"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("destroy"), signature: cs!(""), types: NULLS.0.as_ptr() },
];
static LAYER_SURFACE_EVENTS: [wl_message; 2] = [
    wl_message { name: cs!("configure"), signature: cs!("uuu"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("closed"), signature: cs!(""), types: NULLS.0.as_ptr() },
];
pub static LAYER_SURFACE: wl_interface = wl_interface { name: cs!("zwlr_layer_surface_v1"), version: 1, method_count: 8, methods: LAYER_SURFACE_METHODS.as_ptr(), event_count: 2, events: LAYER_SURFACE_EVENTS.as_ptr() };
// (wp_viewporter and wp_viewport: a lower quality drawn small and scaled up by the compositor)
static VIEWPORTER_TYPES: Types<2> = Types([&VIEWPORT as *const _, null()]);
static VIEWPORTER_METHODS: [wl_message; 2] = [
    wl_message { name: cs!("destroy"), signature: cs!(""), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("get_viewport"), signature: cs!("no"), types: VIEWPORTER_TYPES.0.as_ptr() },
];
pub static VIEWPORTER: wl_interface = wl_interface { name: cs!("wp_viewporter"), version: 1, method_count: 2, methods: VIEWPORTER_METHODS.as_ptr(), event_count: 0, events: null() };
static VIEWPORT_METHODS: [wl_message; 3] = [
    wl_message { name: cs!("destroy"), signature: cs!(""), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("set_source"), signature: cs!("ffff"), types: NULLS.0.as_ptr() },
    wl_message { name: cs!("set_destination"), signature: cs!("ii"), types: NULLS.0.as_ptr() },
];
pub static VIEWPORT: wl_interface = wl_interface { name: cs!("wp_viewport"), version: 1, method_count: 3, methods: VIEWPORT_METHODS.as_ptr(), event_count: 0, events: null() };

type Marshal = unsafe extern "C" fn(*mut Proxy, u32, *const wl_interface, u32, u32, ...) -> *mut Proxy;

struct Wl {
    _lib: Lib,
    connect: unsafe extern "C" fn(*const c_char) -> *mut Proxy,
    disconnect: unsafe extern "C" fn(*mut Proxy),
    roundtrip: unsafe extern "C" fn(*mut Proxy) -> c_int,
    dispatch_pending: unsafe extern "C" fn(*mut Proxy) -> c_int,
    flush: unsafe extern "C" fn(*mut Proxy) -> c_int,
    get_fd: unsafe extern "C" fn(*mut Proxy) -> c_int,
    prepare_read: unsafe extern "C" fn(*mut Proxy) -> c_int,
    read_events: unsafe extern "C" fn(*mut Proxy) -> c_int,
    cancel_read: unsafe extern "C" fn(*mut Proxy),
    marshal: Marshal,
    add_listener: unsafe extern "C" fn(*mut Proxy, *const c_void, *mut c_void) -> c_int,
    get_version: unsafe extern "C" fn(*mut Proxy) -> u32,
    proxy_destroy: unsafe extern "C" fn(*mut Proxy),
    registry_iface: *const wl_interface,
    compositor_iface: *const wl_interface,
    surface_iface: *const wl_interface,
    region_iface: *const wl_interface,
    output_iface: *const wl_interface,
    callback_iface: *const wl_interface,
}

/// a library loaded with dlopen (kept loaded for the process's life)
pub struct Lib(*mut c_void);
impl Lib {
    pub unsafe fn open(names: &[&str]) -> Result<Lib, String> {
        for n in names {
            let c = CString::new(*n).unwrap_or_default();
            let h = libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if !h.is_null() { return Ok(Lib(h)); }
        }
        Err(format!("{} not found", names.first().copied().unwrap_or("")))
    }
    unsafe fn ptr(&self, name: &[u8]) -> Result<*mut c_void, String> {
        let p = libc::dlsym(self.0, name.as_ptr() as *const c_char);
        if p.is_null() { Err(format!("{} missing", String::from_utf8_lossy(&name[..name.len().saturating_sub(1)]))) } else { Ok(p) }
    }
}
pub unsafe fn sym<T: Copy>(lib: &Lib, name: &[u8]) -> Result<T, String> {
    let p = lib.ptr(name)?;
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
}

impl Wl {
    unsafe fn load() -> Result<Wl, String> {
        let lib = Lib::open(&["libwayland-client.so.0", "libwayland-client.so"])?;
        let data = |n: &[u8]| -> Result<*const wl_interface, String> { lib.ptr(n).map(|p| p as *const wl_interface) };
        Ok(Wl {
            connect: sym(&lib, b"wl_display_connect\0")?, disconnect: sym(&lib, b"wl_display_disconnect\0")?, roundtrip: sym(&lib, b"wl_display_roundtrip\0")?,
            dispatch_pending: sym(&lib, b"wl_display_dispatch_pending\0")?, flush: sym(&lib, b"wl_display_flush\0")?, get_fd: sym(&lib, b"wl_display_get_fd\0")?,
            prepare_read: sym(&lib, b"wl_display_prepare_read\0")?, read_events: sym(&lib, b"wl_display_read_events\0")?, cancel_read: sym(&lib, b"wl_display_cancel_read\0")?,
            marshal: sym(&lib, b"wl_proxy_marshal_flags\0")?, add_listener: sym(&lib, b"wl_proxy_add_listener\0")?, get_version: sym(&lib, b"wl_proxy_get_version\0")?,
            proxy_destroy: sym(&lib, b"wl_proxy_destroy\0")?,
            registry_iface: data(b"wl_registry_interface\0")?, compositor_iface: data(b"wl_compositor_interface\0")?, surface_iface: data(b"wl_surface_interface\0")?,
            region_iface: data(b"wl_region_interface\0")?, output_iface: data(b"wl_output_interface\0")?, callback_iface: data(b"wl_callback_interface\0")?,
            _lib: lib,
        })
    }
}

// ── EGL, libwayland-egl, libmpv ──

const EGL_NONE: i32 = 0x3038;
struct Egl {
    _lib: Lib, _wle: Lib,
    get_display: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    initialize: unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> u32,
    bind_api: unsafe extern "C" fn(u32) -> u32,
    choose_config: unsafe extern "C" fn(*mut c_void, *const i32, *mut *mut c_void, i32, *mut i32) -> u32,
    create_context: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void,
    create_window_surface: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const isize) -> *mut c_void,
    make_current: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> u32,
    swap_buffers: unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32,
    swap_interval: unsafe extern "C" fn(*mut c_void, i32) -> u32,
    get_proc_address: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    window_create: unsafe extern "C" fn(*mut Proxy, c_int, c_int) -> *mut c_void,
    window_resize: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    window_destroy: unsafe extern "C" fn(*mut c_void),
    destroy_surface: unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32,
}
impl Egl {
    unsafe fn load() -> Result<Egl, String> {
        let lib = Lib::open(&["libEGL.so.1", "libEGL.so"])?;
        let wle = Lib::open(&["libwayland-egl.so.1", "libwayland-egl.so"])?;
        Ok(Egl {
            get_display: sym(&lib, b"eglGetDisplay\0")?, initialize: sym(&lib, b"eglInitialize\0")?, bind_api: sym(&lib, b"eglBindAPI\0")?,
            choose_config: sym(&lib, b"eglChooseConfig\0")?, create_context: sym(&lib, b"eglCreateContext\0")?, create_window_surface: sym(&lib, b"eglCreateWindowSurface\0")?,
            make_current: sym(&lib, b"eglMakeCurrent\0")?, swap_buffers: sym(&lib, b"eglSwapBuffers\0")?, swap_interval: sym(&lib, b"eglSwapInterval\0")?,
            get_proc_address: sym(&lib, b"eglGetProcAddress\0")?, window_create: sym(&wle, b"wl_egl_window_create\0")?, window_resize: sym(&wle, b"wl_egl_window_resize\0")?,
            window_destroy: sym(&wle, b"wl_egl_window_destroy\0")?, destroy_surface: sym(&lib, b"eglDestroySurface\0")?,
            _lib: lib, _wle: wle,
        })
    }
}

#[repr(C)]
pub struct MpvParam { pub kind: c_int, pub data: *mut c_void }
#[repr(C)]
pub struct MpvGlInit { pub get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void, pub ctx: *mut c_void }
#[repr(C)]
pub struct MpvFbo { pub fbo: c_int, pub w: c_int, pub h: c_int, pub internal_format: c_int }
#[repr(C)]
pub struct MpvEvent { pub event_id: c_int, error: c_int, reply_userdata: u64, pub data: *mut c_void }

pub struct Mpv {
    _lib: Lib,
    pub create: unsafe extern "C" fn() -> *mut c_void,
    pub set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    pub initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
    pub set_property_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    pub wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent,
    pub get_property_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    pub free: unsafe extern "C" fn(*mut c_void),
    pub set_wakeup_callback: unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    pub terminate_destroy: unsafe extern "C" fn(*mut c_void),
    pub render_create: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvParam) -> c_int,
    pub render_set_update_callback: unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    pub render_update: unsafe extern "C" fn(*mut c_void) -> u64,
    pub render_render: unsafe extern "C" fn(*mut c_void, *mut MpvParam) -> c_int,
    pub render_report_swap: unsafe extern "C" fn(*mut c_void),
    pub render_free: unsafe extern "C" fn(*mut c_void),
}
impl Mpv {
    pub unsafe fn load() -> Result<Mpv, String> {
        let lib = Lib::open(&["libmpv.so.2", "libmpv.so.1", "libmpv.so"])?;
        Ok(Mpv {
            create: sym(&lib, b"mpv_create\0")?, set_option_string: sym(&lib, b"mpv_set_option_string\0")?, initialize: sym(&lib, b"mpv_initialize\0")?,
            command: sym(&lib, b"mpv_command\0")?, set_property_string: sym(&lib, b"mpv_set_property_string\0")?, wait_event: sym(&lib, b"mpv_wait_event\0")?, get_property_string: sym(&lib, b"mpv_get_property_string\0")?, free: sym(&lib, b"mpv_free\0")?,
            set_wakeup_callback: sym(&lib, b"mpv_set_wakeup_callback\0")?, terminate_destroy: sym(&lib, b"mpv_terminate_destroy\0")?,
            render_create: sym(&lib, b"mpv_render_context_create\0")?, render_set_update_callback: sym(&lib, b"mpv_render_context_set_update_callback\0")?,
            render_update: sym(&lib, b"mpv_render_context_update\0")?, render_render: sym(&lib, b"mpv_render_context_render\0")?,
            render_report_swap: sym(&lib, b"mpv_render_context_report_swap\0")?, render_free: sym(&lib, b"mpv_render_context_free\0")?,
            _lib: lib,
        })
    }
}

// ── OpenGL ES, for the transitions: mpv draws into a texture, drawn onto the screen through a
// little shader that fades it or shapes it (a slide, a wipe, a circle, tiles, drops, …) ──

const VS: &str = "attribute vec2 p; varying vec2 uv; void main() { uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }\0";
const FS: &str = "#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 uv; uniform sampler2D t; uniform float k; uniform float kind; uniform float asp; uniform vec2 cut;
float ease(float x) { return x < 0.5 ? 4.0 * x * x * x : 1.0 - pow(-2.0 * x + 2.0, 3.0) / 2.0; }
float speck(vec2 c) { vec3 q = fract(vec3(c.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float cloud(vec2 c) {
    vec2 i = floor(c); vec2 f = fract(c); f = f * f * (3.0 - 2.0 * f);
    return mix(mix(speck(i), speck(i + vec2(1.0, 0.0)), f.x), mix(speck(i + vec2(0.0, 1.0)), speck(i + vec2(1.0, 1.0)), f.x), f.y);
}
float drop(vec2 z, vec3 at) { return at.z + length((z - at.xy) * vec2(asp, 1.0) / max(asp, 1.0)) * 1.6; }
// (when the video gets to a place, 0 first to 1 last: the same shapes as wall.rs turn_at, z down from the top)
float turn(vec2 z) {
    if (kind < 5.5) return (z.x + z.y) * 0.5;
    if (kind < 6.5) return abs(z.x - 0.5) * 2.0;
    if (kind < 7.5) { float q = z.x * 12.0; float i = min(floor(q), 11.0); return (q - i) * 0.5 + i / 11.0 * 0.5; }
    if (kind < 8.5) { float q = (z.x * asp + (z.y - 0.5) * 0.35 + 0.175) / (asp + 0.35) * 9.0; float i = clamp(floor(q), 0.0, 8.0); return (mod(i, 2.0) < 0.5 ? z.y : 1.0 - z.y) * 0.6 + i / 8.0 * 0.4; }
    if (kind < 9.5) { float x = (z.x - 0.5) * asp; float y = 0.5 - z.y; float g = (abs(x) + abs(y) < 0.00001 ? 0.0 : atan(x, y)) / 6.2831853; return g < 0.0 ? g + 1.0 : g; }
    if (kind < 10.5) { float d = 9.0;
        d = min(d, drop(z, vec3(0.22, 0.3, 0.0)));
        d = min(d, drop(z, vec3(0.74, 0.62, 0.08)));
        d = min(d, drop(z, vec3(0.48, 0.86, 0.17)));
        d = min(d, drop(z, vec3(0.88, 0.14, 0.24)));
        d = min(d, drop(z, vec3(0.08, 0.8, 0.3)));
        d = min(d, drop(z, vec3(0.52, 0.22, 0.36)));
        d = min(d, drop(z, vec3(0.97, 0.93, 0.42)));
        return d / (0.42 + 0.30 * min(asp, 1.0 / asp)); }
    if (kind < 11.5) { float x = z.x * asp; float y = 1.0 - z.y; return (y + 0.055 * sin(x * 6.0 + y * 4.0) + 0.025 * sin(x * 13.0 + 2.0) + 0.08) / 1.16; }
    vec2 c = vec2(z.x * asp, z.y);
    return (cloud(c * 6.0) * 0.7 + cloud(c * 19.0 + vec2(40.0, 0.0)) * 0.3 - 0.12) / 0.76;
}
float soft() { return kind < 5.5 ? 0.2 : kind < 6.5 ? 0.12 : kind < 7.5 ? 0.08 : kind < 10.5 ? 0.05 : kind < 11.5 ? 0.06 : 0.16; }
void main() {
    float e = ease(clamp(k, 0.0, 1.0));
    vec2 q = uv; float a = 1.0;
    if (kind < 0.5) { a = e; }
    else if (kind < 1.5) { float off = 1.0 - e; q.x = uv.x - off; a = q.x >= 0.0 ? 1.0 : 0.0; }
    else if (kind < 2.5) { float f = 0.22; float edge = e * (1.0 + f); a = clamp((edge - uv.x) / f, 0.0, 1.0); }
    else if (kind < 3.5) { vec2 d = (uv - 0.5) * vec2(asp, 1.0); float big = length(vec2(asp, 1.0) * 0.5); float f = 0.16 * min(asp, 1.0); float r = e * (big + f); a = clamp((r - length(d)) / f, 0.0, 1.0); }
    else if (kind < 4.5) { vec2 g = floor(vec2(uv.x * 12.0, uv.y * 12.0 / asp)); float n = fract(sin(dot(g, vec2(12.9898, 78.233))) * 43758.5453); a = clamp((k - n * 0.7) / 0.3, 0.0, 1.0); }
    else { float f = soft(); a = clamp((e * (1.0 + f) - clamp(turn(vec2(uv.x, 1.0 - uv.y)), 0.0, 1.0)) / f, 0.0, 1.0); }
    vec2 v = (q - 0.5) * cut + 0.5;
    vec4 c = any(greaterThan(abs(v - 0.5), vec2(0.5005))) ? vec4(0.0, 0.0, 0.0, 1.0) : texture2D(t, v);
    gl_FragColor = vec4(c.rgb * a, a);
}\0";

/// a transition's number in the shader: its place among them all
pub fn kind_no(name: &str) -> f32 { crate::wall::TRANSITIONS.iter().position(|t| *t == name).unwrap_or(0) as f32 }

struct Gl {
    _lib: Option<Lib>,
    gen_textures: unsafe extern "C" fn(c_int, *mut u32), bind_texture: unsafe extern "C" fn(u32, u32),
    tex_image_2d: unsafe extern "C" fn(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void),
    tex_parameteri: unsafe extern "C" fn(u32, u32, c_int), gen_framebuffers: unsafe extern "C" fn(c_int, *mut u32),
    bind_framebuffer: unsafe extern "C" fn(u32, u32), framebuffer_texture_2d: unsafe extern "C" fn(u32, u32, u32, u32, c_int),
    check_framebuffer_status: unsafe extern "C" fn(u32) -> u32, create_shader: unsafe extern "C" fn(u32) -> u32,
    shader_source: unsafe extern "C" fn(u32, c_int, *const *const c_char, *const c_int), compile_shader: unsafe extern "C" fn(u32),
    get_shaderiv: unsafe extern "C" fn(u32, u32, *mut c_int), create_program: unsafe extern "C" fn() -> u32,
    attach_shader: unsafe extern "C" fn(u32, u32), bind_attrib_location: unsafe extern "C" fn(u32, u32, *const c_char),
    link_program: unsafe extern "C" fn(u32), get_programiv: unsafe extern "C" fn(u32, u32, *mut c_int), use_program: unsafe extern "C" fn(u32),
    get_uniform_location: unsafe extern "C" fn(u32, *const c_char) -> c_int, uniform1f: unsafe extern "C" fn(c_int, f32), uniform1i: unsafe extern "C" fn(c_int, c_int),
    vertex_attrib_pointer: unsafe extern "C" fn(u32, c_int, u32, u8, c_int, *const c_void), enable_vertex_attrib_array: unsafe extern "C" fn(u32),
    draw_arrays: unsafe extern "C" fn(u32, c_int, c_int), viewport: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    clear_color: unsafe extern "C" fn(f32, f32, f32, f32), clear: unsafe extern "C" fn(u32), disable: unsafe extern "C" fn(u32),
    active_texture: unsafe extern "C" fn(u32), bind_buffer: unsafe extern "C" fn(u32, u32),
    bind_vertex_array: Option<unsafe extern "C" fn(u32)>,
    // (made by `setup`)
    tex: u32, fbo: u32, prog: u32, u_k: c_int, u_kind: c_int, u_asp: c_int, u_cut: c_int, uniform2f: unsafe extern "C" fn(c_int, f32, f32), size: (c_int, c_int),
}

impl Gl {
    /// its functions: from libGLESv2, or EGL's lookup
    unsafe fn load(egl: &Egl) -> Option<Gl> {
        let lib = Lib::open(&["libGLESv2.so.2", "libGLESv2.so"]).ok();
        let f = |n: &[u8]| -> Option<*mut c_void> {
            let p = lib.as_ref().and_then(|l| l.ptr(n).ok()).unwrap_or(null_mut());
            let p = if p.is_null() { (egl.get_proc_address)(n.as_ptr() as *const c_char) } else { p };
            (!p.is_null()).then_some(p)
        };
        macro_rules! g { ($n:literal) => { std::mem::transmute_copy(&f($n)?) } }
        Some(Gl {
            gen_textures: g!(b"glGenTextures\0"), bind_texture: g!(b"glBindTexture\0"), tex_image_2d: g!(b"glTexImage2D\0"), tex_parameteri: g!(b"glTexParameteri\0"),
            gen_framebuffers: g!(b"glGenFramebuffers\0"), bind_framebuffer: g!(b"glBindFramebuffer\0"), framebuffer_texture_2d: g!(b"glFramebufferTexture2D\0"),
            check_framebuffer_status: g!(b"glCheckFramebufferStatus\0"), create_shader: g!(b"glCreateShader\0"), shader_source: g!(b"glShaderSource\0"),
            compile_shader: g!(b"glCompileShader\0"), get_shaderiv: g!(b"glGetShaderiv\0"), create_program: g!(b"glCreateProgram\0"), attach_shader: g!(b"glAttachShader\0"),
            bind_attrib_location: g!(b"glBindAttribLocation\0"), link_program: g!(b"glLinkProgram\0"), get_programiv: g!(b"glGetProgramiv\0"), use_program: g!(b"glUseProgram\0"),
            get_uniform_location: g!(b"glGetUniformLocation\0"), uniform1f: g!(b"glUniform1f\0"), uniform1i: g!(b"glUniform1i\0"), uniform2f: g!(b"glUniform2f\0"),
            vertex_attrib_pointer: g!(b"glVertexAttribPointer\0"), enable_vertex_attrib_array: g!(b"glEnableVertexAttribArray\0"), draw_arrays: g!(b"glDrawArrays\0"),
            viewport: g!(b"glViewport\0"), clear_color: g!(b"glClearColor\0"), clear: g!(b"glClear\0"), disable: g!(b"glDisable\0"), active_texture: g!(b"glActiveTexture\0"),
            bind_buffer: g!(b"glBindBuffer\0"),
            bind_vertex_array: f(b"glBindVertexArray\0").map(|p| std::mem::transmute_copy(&p)),
            _lib: lib, tex: 0, fbo: 0, prog: 0, u_k: -1, u_kind: -1, u_asp: -1, u_cut: -1, size: (0, 0),
        })
    }

    /// the texture (`w`×`h`) mpv draws into, and the shader; false if the driver won't
    unsafe fn setup(&mut self, w: c_int, h: c_int) -> bool {
        let shader = |kind: u32, src: &str| -> Option<u32> {
            let sh = (self.create_shader)(kind);
            let p = src.as_ptr() as *const c_char;
            (self.shader_source)(sh, 1, &p, null());
            (self.compile_shader)(sh);
            let mut ok = 0; (self.get_shaderiv)(sh, 0x8B81, &mut ok);
            (ok != 0).then_some(sh)
        };
        let (Some(vs), Some(fs)) = (shader(0x8B31, VS), shader(0x8B30, FS)) else { return false };
        self.prog = (self.create_program)();
        (self.attach_shader)(self.prog, vs); (self.attach_shader)(self.prog, fs);
        (self.bind_attrib_location)(self.prog, 0, b"p\0".as_ptr() as *const c_char);
        (self.link_program)(self.prog);
        let mut ok = 0; (self.get_programiv)(self.prog, 0x8B82, &mut ok);
        if ok == 0 { return false; }
        self.u_k = (self.get_uniform_location)(self.prog, b"k\0".as_ptr() as *const c_char);
        self.u_kind = (self.get_uniform_location)(self.prog, b"kind\0".as_ptr() as *const c_char);
        self.u_asp = (self.get_uniform_location)(self.prog, b"asp\0".as_ptr() as *const c_char);
        self.u_cut = (self.get_uniform_location)(self.prog, b"cut\0".as_ptr() as *const c_char);
        (self.gen_textures)(1, &mut self.tex);
        (self.gen_framebuffers)(1, &mut self.fbo);
        self.resize(w, h)
    }

    /// the texture made `w`×`h` (a quality change)
    unsafe fn resize(&mut self, w: c_int, h: c_int) -> bool {
        (self.bind_texture)(0x0DE1, self.tex);
        (self.tex_image_2d)(0x0DE1, 0, 0x1908, w, h, 0, 0x1908, 0x1401, null());
        for (k, v) in [(0x2801, 0x2601), (0x2800, 0x2601), (0x2802, 0x812F), (0x2803, 0x812F)] { (self.tex_parameteri)(0x0DE1, k, v); }
        (self.bind_framebuffer)(0x8D40, self.fbo);
        (self.framebuffer_texture_2d)(0x8D40, 0x8CE0, 0x0DE1, self.tex, 0);
        let ok = (self.check_framebuffer_status)(0x8D40) == 0x8CD5;
        (self.bind_framebuffer)(0x8D40, 0);
        self.size = (w, h);
        ok
    }

    /// the texture onto the screen (`w`×`h`), `k` of the way in with transition `kind`; `cut`: how
    /// much of it the screen shows (cut_for)
    unsafe fn draw(&self, w: c_int, h: c_int, k: f32, kind: f32, cut: (f32, f32)) {
        // (mpv leaves its own state behind: all of it that matters set again)
        if let Some(bva) = self.bind_vertex_array { bva(0); }
        (self.bind_buffer)(0x8892, 0);
        (self.bind_framebuffer)(0x8D40, 0);
        (self.viewport)(0, 0, w, h);
        (self.disable)(0x0BE2); (self.disable)(0x0C11);
        (self.clear_color)(0.0, 0.0, 0.0, 0.0);
        (self.clear)(0x4000);
        (self.use_program)(self.prog);
        (self.active_texture)(0x84C0);
        (self.bind_texture)(0x0DE1, self.tex);
        (self.uniform1f)(self.u_k, k);
        (self.uniform1f)(self.u_kind, kind);
        (self.uniform1f)(self.u_asp, w as f32 / h.max(1) as f32);
        (self.uniform2f)(self.u_cut, cut.0, cut.1);
        let _ = self.uniform1i;
        static QUAD: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        (self.vertex_attrib_pointer)(0, 2, 0x1406, 0, 0, QUAD.as_ptr() as *const c_void);
        (self.enable_vertex_attrib_array)(0);
        (self.draw_arrays)(0x0005, 0, 4);
    }
}

// ── the state the listeners fill in ──

#[derive(Default)]
struct State {
    compositor: Option<(u32, u32)>, layer_shell: Option<(u32, u32)>, viewporter: Option<(u32, u32)>,
    outputs: Vec<(u32, *mut Proxy, String)>,
    /// screens unplugged (switched off) since last looked at: their globals' names
    removed: Vec<u32>,
}

/// one screen's surface's news (its listeners' data)
#[derive(Default)]
struct Ev { configured: Option<(u32, u32, u32)>, closed: bool, frame_done: bool }

unsafe extern "C" fn reg_global(data: *mut c_void, _r: *mut Proxy, name: u32, iface: *const c_char, version: u32) {
    let st = &mut *(data as *mut State);
    match CStr::from_ptr(iface).to_bytes() {
        b"wl_compositor" => st.compositor = Some((name, version.min(4))),
        b"zwlr_layer_shell_v1" => st.layer_shell = Some((name, 1)),
        b"wp_viewporter" => st.viewporter = Some((name, 1)),
        b"wl_output" => st.outputs.push((name, null_mut(), String::new())),
        _ => {}
    }
}
unsafe extern "C" fn reg_remove(data: *mut c_void, _r: *mut Proxy, name: u32) {
    let st = &mut *(data as *mut State);
    if st.outputs.iter().any(|o| o.0 == name) { st.removed.push(name); }
}
static REG_LISTENER: [unsafe extern "C" fn(); 2] = unsafe { [std::mem::transmute::<*const (), unsafe extern "C" fn()>(reg_global as *const ()), std::mem::transmute::<*const (), unsafe extern "C" fn()>(reg_remove as *const ())] };

unsafe extern "C" fn out_geometry(_d: *mut c_void, _o: *mut Proxy, _x: i32, _y: i32, _pw: i32, _ph: i32, _sp: i32, _mk: *const c_char, _md: *const c_char, _t: i32) {}
unsafe extern "C" fn out_mode(_d: *mut c_void, _o: *mut Proxy, _f: u32, _w: i32, _h: i32, _r: i32) {}
unsafe extern "C" fn out_done(_d: *mut c_void, _o: *mut Proxy) {}
unsafe extern "C" fn out_scale(_d: *mut c_void, _o: *mut Proxy, _s: i32) {}
unsafe extern "C" fn out_name(data: *mut c_void, o: *mut Proxy, name: *const c_char) {
    let st = &mut *(data as *mut State);
    let n = CStr::from_ptr(name).to_string_lossy().to_string();
    if let Some(e) = st.outputs.iter_mut().find(|e| e.1 == o) { e.2 = n; }
}
unsafe extern "C" fn out_desc(_d: *mut c_void, _o: *mut Proxy, _s: *const c_char) {}
static OUT_LISTENER: [unsafe extern "C" fn(); 6] = unsafe { [
    std::mem::transmute::<*const (), unsafe extern "C" fn()>(out_geometry as *const ()), std::mem::transmute::<*const (), unsafe extern "C" fn()>(out_mode as *const ()),
    std::mem::transmute::<*const (), unsafe extern "C" fn()>(out_done as *const ()), std::mem::transmute::<*const (), unsafe extern "C" fn()>(out_scale as *const ()),
    std::mem::transmute::<*const (), unsafe extern "C" fn()>(out_name as *const ()), std::mem::transmute::<*const (), unsafe extern "C" fn()>(out_desc as *const ()),
] };

unsafe extern "C" fn ls_configure(data: *mut c_void, _s: *mut Proxy, serial: u32, w: u32, h: u32) { (*(data as *mut Ev)).configured = Some((serial, w, h)); }
unsafe extern "C" fn ls_closed(data: *mut c_void, _s: *mut Proxy) { (*(data as *mut Ev)).closed = true; }
static LS_LISTENER: [unsafe extern "C" fn(); 2] = unsafe { [std::mem::transmute::<*const (), unsafe extern "C" fn()>(ls_configure as *const ()), std::mem::transmute::<*const (), unsafe extern "C" fn()>(ls_closed as *const ())] };

/// wl_proxy_destroy, for the frame callbacks (set once libwayland is loaded)
static PROXY_DESTROY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// the screen took the last picture: its callback done with and let go (kept, one a frame grew
/// the player by 2.8 MB a minute, 150 MB an hour)
unsafe extern "C" fn frame_done(data: *mut c_void, cb: *mut Proxy, _t: u32) {
    (*(data as *mut Ev)).frame_done = true;
    let d = PROXY_DESTROY.load(std::sync::atomic::Ordering::Relaxed);
    if d != 0 && !cb.is_null() { std::mem::transmute::<usize, unsafe extern "C" fn(*mut Proxy)>(d)(cb); }
}
static FRAME_LISTENER: [unsafe extern "C" fn(); 1] = unsafe { [std::mem::transmute::<*const (), unsafe extern "C" fn()>(frame_done as *const ())] };

// (mpv's threads say "something to do" by writing to a pipe the loop below waits on)
static WAKE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
unsafe extern "C" fn mpv_wake(_d: *mut c_void) { let b = 1u8; let fd = WAKE.load(std::sync::atomic::Ordering::Relaxed); let _ = libc::write(fd, &b as *const u8 as *const c_void, 1); }
unsafe extern "C" fn gl_proc(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    let f: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(ctx);
    f(name)
}

/// mpv told how the video fits what it's drawn into: `whole`, all of it, each screen cutting its part
fn fit_now(fit: &str, whole: bool, prop: &dyn Fn(&str, &str)) {
    let (keep, pan) = if whole || fit == "stretch" { ("no", "0") } else if fit == "fit" { ("yes", "0") } else { ("yes", "1.0") };
    prop("keepaspect", keep); prop("panscan", pan);
}

fn say(s: &str) { let mut o = std::io::stdout(); let _ = writeln!(o, "{s}"); let _ = o.flush(); }
fn fail(s: &str) -> i32 { say(&format!("fail {s}")); 2 }

/// `monolith-bar livewall <screen> <file>`: plays until its input closes, or every screen it
/// plays on has gone. One player plays its video on as many screens as the shell gives it (the
/// same video on two screens: decoded once, not twice). Its lines, each screen's by the number
/// the shell gave it (MONOLITH_LIVE_ID for the first):
///   in:  "add <id> <screen> <scale> [<kind> <ms>]", "pause <id>", "play <id>", "out <id> <kind> <ms>",
///        "drop <id>", "cfg <id> <json>"
///   out: "ready <id>", "shown <id>", "gone <id>", "fail <why>" (all of it)
pub fn main(args: &[String]) -> i32 {
    let (Some(screen), Some(file)) = (args.first(), args.get(1)) else { return fail("usage: livewall <screen> <file>") };
    let cfg: serde_json::Value = std::env::var("MONOLITH_LIVE_CFG").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    match unsafe { run(screen, file, &cfg) } { Ok(()) => 0, Err(e) => fail(&e) }
}

/// a transition: its kind, how long (ms), coming in (or going out), since when (its first picture)
type Anim = (f32, f64, bool, Option<std::time::Instant>);

/// a screen the video plays on
struct Screen {
    id: u32, ev: *mut Ev, surface: *mut Proxy, ls: *mut Proxy, viewport: Option<*mut Proxy>,
    /// the screen's wl_output global it's on (gone with it when the monitor's switched off)
    out: u32,
    win: *mut c_void, esurf: *mut c_void, sw: i32, sh: i32, scale: i32, bw: i32, bh: i32,
    anim: Option<Anim>, leaving: bool, shown: bool, ready: bool, opaque: bool, waiting: bool, paused: bool, sound: bool,
    /// its picture has to come from the texture again (it was drawn straight on, or it's new)
    stale: bool,
    /// pictures put on it, and since when it's waited for the compositor to show the last one
    /// (MONOLITH_LIVE_DEBUG's counts)
    drawn: u32, wait_since: Option<std::time::Instant>,
}

/// what everything shares: the connection, EGL, the protocols
struct Ctx { wl: Wl, egl: Egl, display: *mut Proxy, st: *mut State, compositor: *mut Proxy, layer_shell: *mut Proxy, viewporter: Option<*mut Proxy>, dpy: *mut c_void, config: *mut c_void, ctx: *mut c_void }

/// its size at quality `q`: the screen's pixels, or fewer scaled up by the compositor
fn buf_size(sw: i32, sh: i32, scale: i32, q: f64, vp: bool) -> (i32, i32) {
    if q < 0.99 && vp { (((sw * scale) as f64 * q) as i32 & !1, ((sh * scale) as f64 * q) as i32 & !1) } else { (sw * scale, sh * scale) }
}

/// the squares a compressed video has in its dark and smooth parts, smoothed out by mpv (`deband`):
/// they read as a picture of too few pixels, at any size (the owner's 4K ones at 16 Mb/s: "pixelated").
/// Edges and detail stay as they are. At Full and High quality; below, the picture is meant to be cheap
fn smooth(quality: f64) -> &'static str { if quality >= 0.74 { "yes" } else { "no" } }
/// whether a picture of 16 whole bits a colour can be drawn into and read smoothly with this
/// context (OpenGL ES 3 with EXT_texture_norm16, and the driver takes one as a drawing target).
/// mpv's working pictures are made of that then ("rgba16"): as many bits as its own first choice,
/// 16-bit floats, which with the Radeon driver held another 55 MB of ordinary memory for a 1440p
/// video (drm-memory-gtt in the player's fdinfo; 72 while it starts), for the same picture: a held
/// frame differs by one step of 255 in a few places, under grain that changes with every frame.
/// Asked for without being there, mpv would drop its smoothing altogether: so it's tried here first.
/// (The context must be current.)
unsafe fn norm16(egl: &Egl) -> bool {
    let lib = Lib::open(&["libGLESv2.so.2", "libGLESv2.so"]).ok();
    let f = |n: &[u8]| -> Option<*mut c_void> {
        let p = lib.as_ref().and_then(|l| l.ptr(n).ok()).unwrap_or(null_mut());
        let p = if p.is_null() { (egl.get_proc_address)(n.as_ptr() as *const c_char) } else { p };
        (!p.is_null()).then_some(p)
    };
    let go = || -> Option<bool> {
        macro_rules! g { ($n:literal) => { std::mem::transmute_copy(&f($n)?) } }
        let get_string: unsafe extern "C" fn(u32) -> *const c_char = g!(b"glGetString\0");
        let get_error: unsafe extern "C" fn() -> u32 = g!(b"glGetError\0");
        let gen_textures: unsafe extern "C" fn(c_int, *mut u32) = g!(b"glGenTextures\0");
        let delete_textures: unsafe extern "C" fn(c_int, *const u32) = g!(b"glDeleteTextures\0");
        let bind_texture: unsafe extern "C" fn(u32, u32) = g!(b"glBindTexture\0");
        let tex_image_2d: unsafe extern "C" fn(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void) = g!(b"glTexImage2D\0");
        let tex_parameteri: unsafe extern "C" fn(u32, u32, c_int) = g!(b"glTexParameteri\0");
        let gen_framebuffers: unsafe extern "C" fn(c_int, *mut u32) = g!(b"glGenFramebuffers\0");
        let delete_framebuffers: unsafe extern "C" fn(c_int, *const u32) = g!(b"glDeleteFramebuffers\0");
        let bind_framebuffer: unsafe extern "C" fn(u32, u32) = g!(b"glBindFramebuffer\0");
        let framebuffer_texture_2d: unsafe extern "C" fn(u32, u32, u32, u32, c_int) = g!(b"glFramebufferTexture2D\0");
        let check: unsafe extern "C" fn(u32) -> u32 = g!(b"glCheckFramebufferStatus\0");
        let text = |what: u32| { let p = get_string(what); if p.is_null() { String::new() } else { std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned() } };
        // (mpv knows the format on ES 3 with the extension only)
        if !text(0x1F02).contains("OpenGL ES 3") || !text(0x1F03).split(' ').any(|e| e == "GL_EXT_texture_norm16") { return Some(false); }
        while get_error() != 0 {}
        let (mut tex, mut fbo) = (0u32, 0u32);
        gen_textures(1, &mut tex);
        bind_texture(0x0DE1, tex);
        tex_image_2d(0x0DE1, 0, 0x805B, 16, 16, 0, 0x1908, 0x1403, null()); // RGBA16, unsigned short
        for (k, v) in [(0x2801, 0x2601), (0x2800, 0x2601)] { tex_parameteri(0x0DE1, k, v); }
        gen_framebuffers(1, &mut fbo);
        bind_framebuffer(0x8D40, fbo);
        framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, tex, 0);
        let ok = check(0x8D40) == 0x8CD5 && get_error() == 0;
        bind_framebuffer(0x8D40, 0);
        bind_texture(0x0DE1, 0);
        delete_framebuffers(1, &fbo);
        delete_textures(1, &tex);
        while get_error() != 0 {}
        Some(ok)
    };
    go().unwrap_or(false)
}

/// the screens a video plays on aren't all as wide for their height: each cuts its own part out of
/// the whole video. (A player each before: the video decoded twice, and with NVIDIA's decoder some
/// 450 MB for each of them)
fn mixed(sizes: &[(i32, i32)]) -> bool {
    let of = |s: &(i32, i32)| s.0.max(1) as f64 / s.1.max(1) as f64;
    sizes.first().is_some_and(|a| sizes.iter().any(|b| (of(a) / of(b) - 1.0).abs() > 0.01))
}
/// how much of the whole video (`video`: its size) a `w`×`h` screen shows, across and down: under 1
/// its edges are cut off (fill), over 1 there are bars beside it (fit)
fn cut_for(fit: &str, w: i32, h: i32, video: (i32, i32)) -> (f32, f32) {
    if fit == "stretch" || video.0 <= 0 || video.1 <= 0 { return (1.0, 1.0); }
    let k = (w.max(1) as f32 / h.max(1) as f32) / (video.0 as f32 / video.1 as f32);
    // (k: how much wider the screen is than the video)
    if (k > 1.0) == (fit == "fit") { (k, 1.0) } else { (1.0, 1.0 / k) }
}
/// the texture for a whole video that these screens cut from: as large as the one that needs it
/// largest, never larger than the video
fn whole_size(sizes: &[(i32, i32)], video: (i32, i32)) -> (i32, i32) {
    if video.0 <= 0 || video.1 <= 0 { return sizes.iter().fold((2, 2), |a, s| (a.0.max(s.0), a.1.max(s.1))); }
    let k = sizes.iter().fold(0.0f64, |k, s| k.max(s.0 as f64 / video.0 as f64).max(s.1 as f64 / video.1 as f64)).clamp(0.01, 1.0);
    (((video.0 as f64 * k).ceil() as i32).max(2), ((video.1 as f64 * k).ceil() as i32).max(2))
}

/// a surface on screen `name`'s background layer, the whole screen, taking no input, with EGL on it
unsafe fn add_screen(c: &Ctx, id: u32, name: &str, scale: i32, quality: f64, anim: Option<Anim>) -> Result<Screen, String> {
    let (wl, m) = (&c.wl, c.wl.marshal);
    let Some((out, output)) = (&*c.st).outputs.iter().find(|o| o.2 == name && !o.1.is_null()).map(|o| (o.0, o.1)) else { return Err(format!("no screen {name}")) };
    let ev: *mut Ev = Box::into_raw(Box::default());
    let surface = m(c.compositor, 0, wl.surface_iface, (wl.get_version)(c.compositor), 0, null_mut::<c_void>());
    let region = m(c.compositor, 1, wl.region_iface, (wl.get_version)(c.compositor), 0, null_mut::<c_void>());
    m(surface, 5, null(), (wl.get_version)(surface), 0, region);
    m(region, 0, null(), (wl.get_version)(region), 1);
    let ns = CString::new("monolith-native-wallpaper-video").unwrap_or_default();
    let ls = m(c.layer_shell, 0, &LAYER_SURFACE, 1, 0, null_mut::<c_void>(), surface, output, 0u32, ns.as_ptr());
    (wl.add_listener)(ls, LS_LISTENER.as_ptr() as *const c_void, ev as *mut c_void);
    m(ls, 1, null(), 1, 0, 15u32); // anchored to every edge
    m(ls, 2, null(), 1, 0, -1i32); // over the bars' room too
    m(surface, 6, null(), (wl.get_version)(surface), 0); // commit, for its size
    (wl.roundtrip)(c.display);
    let Some((serial, sw, sh)) = (*ev).configured.take() else { return Err("not configured".into()) };
    m(ls, 6, null(), 1, 0, serial);
    let (sw, sh) = (sw.max(1) as i32, sh.max(1) as i32);
    let viewport = c.viewporter.map(|vp| m(vp, 1, &VIEWPORT, 1, 0, null_mut::<c_void>(), surface));
    let (bw, bh) = buf_size(sw, sh, scale, quality, viewport.is_some());
    if let Some(v) = viewport { m(v, 2, null(), 1, 0, sw, sh); }
    else if scale > 1 { m(surface, 8, null(), (wl.get_version)(surface), 0, scale); }
    let win = (c.egl.window_create)(surface, bw, bh);
    if win.is_null() { return Err("no EGL window".into()) }
    let esurf = (c.egl.create_window_surface)(c.dpy, c.config, win, null());
    if esurf.is_null() || (c.egl.make_current)(c.dpy, esurf, esurf, c.ctx) == 0 { return Err("EGL surface failed".into()) }
    (c.egl.swap_interval)(c.dpy, 0);
    Ok(Screen { id, ev, surface, ls, viewport, out, win, esurf, sw, sh, scale, bw, bh, anim, leaving: false, shown: false, ready: false, opaque: false, waiting: false, paused: false, sound: false, stale: true, drawn: 0, wait_since: None })
}

/// a screen's surface gone
unsafe fn drop_screen(c: &Ctx, sc: Screen) {
    let m = c.wl.marshal;
    (c.egl.make_current)(c.dpy, null_mut(), null_mut(), null_mut());
    (c.egl.destroy_surface)(c.dpy, sc.esurf);
    (c.egl.window_destroy)(sc.win);
    if let Some(v) = sc.viewport { m(v, 0, null(), 1, 1); }
    m(sc.ls, 7, null(), 1, 1);
    m(sc.surface, 0, null(), (c.wl.get_version)(sc.surface), 1);
    drop(Box::from_raw(sc.ev));
    (c.wl.flush)(c.display);
}

unsafe fn run(screen: &str, file: &str, cfg: &serde_json::Value) -> Result<(), String> {
    // (the video's size and rate, asked for while everything else is set up)
    let threads = { let (f, speed) = (std::path::PathBuf::from(file), cfg["speed"].as_f64().unwrap_or(1.0)); std::thread::spawn(move || crate::wall::decode_threads_for(&f, speed)) };
    let mpv = Mpv::load()?;
    let egl = Egl::load()?;
    let wl = Wl::load()?;
    PROXY_DESTROY.store(wl.proxy_destroy as usize, std::sync::atomic::Ordering::Relaxed);
    let display = (wl.connect)(null());
    if display.is_null() { return Err("no Wayland display".into()); }
    let st: *mut State = Box::into_raw(Box::default());
    let m = wl.marshal;
    // (the registry: wl_display.get_registry is request 1)
    let registry = m(display, 1, wl.registry_iface, (wl.get_version)(display), 0, null_mut::<c_void>());
    (wl.add_listener)(registry, REG_LISTENER.as_ptr() as *const c_void, st as *mut c_void);
    (wl.roundtrip)(display);
    let bind = |name: u32, iface: *const wl_interface, ver: u32| m(registry, 0, iface, ver, 0, name, (*iface).name, ver, null_mut::<c_void>());
    let (Some(comp), Some(shell)) = ((*st).compositor, (*st).layer_shell) else { return Err("no layer shell".into()) };
    let compositor = bind(comp.0, wl.compositor_iface, comp.1);
    let layer_shell = bind(shell.0, &LAYER_SHELL, 1);
    let viewporter = (*st).viewporter.map(|v| bind(v.0, &VIEWPORTER, 1));
    // (each screen's name: wl_output version 4 says it)
    let outs: Vec<u32> = (&mut *st).outputs.iter().map(|o| o.0).collect();
    for (i, name) in outs.into_iter().enumerate() {
        let o = bind(name, wl.output_iface, 4);
        (&mut *st).outputs[i].1 = o;
        (wl.add_listener)(o, OUT_LISTENER.as_ptr() as *const c_void, st as *mut c_void);
    }
    (wl.roundtrip)(display);

    // EGL: one context for every screen's surface
    let dpy = (egl.get_display)(display);
    if dpy.is_null() || (egl.initialize)(dpy, null_mut(), null_mut()) == 0 { return Err("EGL didn't start".into()) }
    (egl.bind_api)(0x30A0); // OpenGL ES
    // (with an alpha channel, for the transitions: see-through where it isn't in yet)
    let mut config: *mut c_void = null_mut();
    let mut n = 0;
    let alpha_attrs = [0x3033, 0x0004, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3040, 0x0040, EGL_NONE];
    let has_alpha = (egl.choose_config)(dpy, alpha_attrs.as_ptr(), &mut config, 1, &mut n) != 0 && n >= 1;
    let attrs = [0x3033, 0x0004, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3040, 0x0040, EGL_NONE]; // window, RGB888, ES 3
    if !has_alpha && ((egl.choose_config)(dpy, attrs.as_ptr(), &mut config, 1, &mut n) == 0 || n < 1) {
        let attrs2 = [0x3033, 0x0004, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3040, 0x0004, EGL_NONE]; // ES 2
        if (egl.choose_config)(dpy, attrs2.as_ptr(), &mut config, 1, &mut n) == 0 || n < 1 { return Err("no EGL config".into()) }
    }
    let ctx = (egl.create_context)(dpy, config, null_mut(), [0x3098, 3, EGL_NONE].as_ptr());
    let ctx = if ctx.is_null() { (egl.create_context)(dpy, config, null_mut(), [0x3098, 2, EGL_NONE].as_ptr()) } else { ctx };
    if ctx.is_null() { return Err("no EGL context".into()) }
    let c = Ctx { wl, egl, display, st, compositor, layer_shell, viewporter, dpy, config, ctx };
    let (wl, egl) = (&c.wl, &c.egl);

    let parse = |t: &str| { let mut w = t.split_whitespace(); let k = kind_no(w.next().unwrap_or("fade")); let ms = w.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(700.0).clamp(50.0, 5000.0); (k, ms) };
    let mut quality = cfg["quality"].as_f64().unwrap_or(1.0).clamp(0.2, 1.0);
    let first_id: u32 = std::env::var("MONOLITH_LIVE_ID").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let first_in: Option<Anim> = std::env::var("MONOLITH_LIVE_IN").ok().filter(|_| has_alpha).map(|t| { let (k, ms) = parse(&t); (k, ms, true, None) });
    let mut screens: Vec<Screen> = vec![add_screen(&c, first_id, screen, cfg["scale"].as_i64().unwrap_or(1).clamp(1, 4) as i32, quality, first_in)?];
    screens[0].sound = cfg["sound"].as_bool() == Some(true);
    // (the transitions' texture and shader, as big as the biggest screen; without them each
    // picture's drawn straight on, nothing animated)
    let tex_size = |screens: &[Screen]| screens.iter().fold((1, 1), |a, s| (a.0.max(s.bw), a.1.max(s.bh)));
    let mut gl = if has_alpha { Gl::load(egl) } else { None };
    { let (tw, th) = tex_size(&screens); if let Some(g) = gl.as_mut() { if !g.setup(tw, th) { gl = None; } } }
    if gl.is_none() { screens[0].anim = None; }

    // mpv: drawn here, decoded on the card, quietly, over and over
    let h = (mpv.create)();
    if h.is_null() { return Err("mpv didn't start".into()) }
    let opt = |k: &str, v: &str| { let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default()); (mpv.set_option_string)(h, k.as_ptr(), v.as_ptr()) };
    for (k, v) in [("config", "no"), ("terminal", "no"), ("msg-level", "all=no"), ("vo", "libmpv"), ("hwdec", "auto-safe"), ("loop-file", "inf"), ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"), ("osc", "no"), ("ytdl", "no"), ("idle", "yes"), ("keep-open", "yes"), ("profile", "fast"), ("interpolation", "no"), ("video-sync", "audio"),
        ("demuxer-max-bytes", "32MiB"), ("demuxer-max-back-bytes", "8MiB"), ("audio-client-name", "Monolith"), ("hr-seek", "no"), ("background-color", "#000000"), ("sub", "no")] { opt(k, v); }
    // (mpv's own helpers, each a script with a thread and memory of its own: statistics, its
    // console, menus. Nothing here ever shows them. A name this mpv doesn't know is just refused)
    for k in ["load-stats-overlay", "load-console", "load-osd-console", "load-auto-profiles", "load-select", "load-positioning", "load-commands", "load-context-menu", "load-scripts"] { opt(k, "no"); }
    // (should the processor have to decode it, no video decoding on the graphics card: as many
    // threads as the video needs (wall::decode_threads), not mpv's one a core, which held 600 MB
    // for a 4K video; and a picture too late is skipped in the decoder already)
    opt("vd-lavc-threads", &threads.join().unwrap_or(4).to_string());
    opt("framedrop", "decoder+vo");
    opt("deband", smooth(quality));
    // (its working pictures in 16 whole bits where the card can: less ordinary memory, see norm16)
    if norm16(egl) { opt("fbo-format", "rgba16"); }
    // (MONOLITH_LIVE_MPV: more of mpv's options, "name=value;name=value", to try one out or to work
    // round a driver)
    if let Ok(more) = std::env::var("MONOLITH_LIVE_MPV") { for kv in more.split(';') { if let Some((k, v)) = kv.split_once('=') { opt(k.trim(), v.trim()); } } }
    match cfg["fit"].as_str() { Some("fit") => { opt("panscan", "0"); } Some("stretch") => { opt("keepaspect", "no"); } _ => { opt("panscan", "1.0"); } }
    let speed = cfg["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 3.0);
    opt("speed", &format!("{speed:.3}"));
    let mut volume = cfg["volume"].as_f64().unwrap_or(0.5);
    if screens[0].sound && volume > 0.0 { opt("volume", &format!("{:.0}", volume * 100.0)); } else { opt("aid", "no"); }
    if (mpv.initialize)(h) < 0 { return Err("mpv didn't initialize".into()) }
    let api = CString::new("opengl").unwrap_or_default();
    let mut init = MpvGlInit { get_proc_address: gl_proc, ctx: egl.get_proc_address as *mut c_void };
    let mut params = [MpvParam { kind: 1, data: api.as_ptr() as *mut c_void }, MpvParam { kind: 2, data: &mut init as *mut _ as *mut c_void },
        MpvParam { kind: 9, data: display }, MpvParam { kind: 0, data: null_mut() }];
    let mut rctx: *mut c_void = null_mut();
    if (mpv.render_create)(&mut rctx, h, params.as_mut_ptr()) < 0 { (mpv.terminate_destroy)(h); return Err("mpv can't draw here".into()) }
    let mut fds = [0 as c_int; 2];
    if libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 { return Err("pipe".into()) }
    WAKE.store(fds[1], std::sync::atomic::Ordering::Relaxed);
    (mpv.set_wakeup_callback)(h, Some(mpv_wake), null_mut());
    (mpv.render_set_update_callback)(rctx, Some(mpv_wake), null_mut());
    let cmd = [CString::new("loadfile").unwrap_or_default(), CString::new(file).unwrap_or_default()];
    let argv = [cmd[0].as_ptr(), cmd[1].as_ptr(), null()];
    (mpv.command)(h, argv.as_ptr());
    let prop = |k: &str, v: &str| { let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default()); (mpv.set_property_string)(h, k.as_ptr(), v.as_ptr()); };

    // the loop: Wayland's events, mpv's wake-ups, the shell's lines
    let gap = |fps: f64| if fps > 0.0 { std::time::Duration::from_secs_f64(1.0 / fps) } else { std::time::Duration::ZERO };
    let mut min_gap = gap(cfg["fps"].as_f64().unwrap_or(30.0));
    let debug = std::env::var_os("MONOLITH_LIVE_DEBUG").is_some();
    let mut drawn = 0u32;
    let mut pending = false;
    let mut wait_ms: c_int = 1000;
    let mut stat_at = std::time::Instant::now();
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    // (mpv held still: every screen's paused)
    let mut mpv_paused = false;
    let mut decode_said = false;
    // (MONOLITH_LIVE_DEBUG: each screen's pictures a second, held or not, how long it's waited for
    // the compositor, written each second to $XDG_RUNTIME_DIR/monolith-livewall.log)
    let dlog = std::env::var_os("MONOLITH_LIVE_DEBUG").map(|_| std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()) + "/monolith-livewall.log");
    let mut debug_at = std::time::Instant::now();
    let mut sound_on = screens[0].sound && volume > 0.0;
    // (the texture holds the newest picture: else, drawn straight onto the one screen's surface
    // (a whole screen's copy a picture less, 2560x1440 60 times a second). Once it's all in on a
    // screen, the compositor's told that surface is opaque: it needn't draw what's under it)
    let mut tex_fresh = false;
    // (how it fits, the video's size once it's known, and whether the texture holds all of it)
    let mut fit = cfg["fit"].as_str().unwrap_or("fill").to_string();
    let mut video = (0i32, 0i32);
    let mut whole = false;
    let mut line = Vec::<u8>::new();
    let wfd = (wl.get_fd)(display);
    let result: Result<(), String> = 'run: loop {
        (wl.flush)(display);
        let mut p = [libc::pollfd { fd: wfd, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: fds[0], events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 }];
        while (wl.prepare_read)(display) != 0 { (wl.dispatch_pending)(display); }
        let r = libc::poll(p.as_mut_ptr(), 3, wait_ms);
        wait_ms = 1000;
        if r > 0 && p[0].revents & libc::POLLIN != 0 { (wl.read_events)(display); } else { (wl.cancel_read)(display); }
        if (wl.dispatch_pending)(display) < 0 { break 'run Err("Wayland connection lost".into()); }
        if p[0].revents & (libc::POLLERR | libc::POLLHUP) != 0 { break 'run Err("Wayland connection lost".into()); }
        // (a monitor switched off or unplugged: its screen's surface let go, its output forgotten
        // (it kept its name, and the monitor back again got the video on the dead one: nothing
        // played); one plugged in after the start: bound, so its name is known)
        let removed: Vec<u32> = std::mem::take(&mut (*c.st).removed);
        if !removed.is_empty() {
            let mut k = 0;
            while k < screens.len() {
                if removed.contains(&screens[k].out) { let sc = screens.remove(k); say(&format!("gone {}", sc.id)); drop_screen(&c, sc); } else { k += 1; }
            }
            for o in (&*c.st).outputs.iter().filter(|o| removed.contains(&o.0) && !o.1.is_null()) { m(o.1, 0, null(), 4, 1); }
            (&mut *c.st).outputs.retain(|o| !removed.contains(&o.0));
        }
        let fresh: Vec<usize> = (&*c.st).outputs.iter().enumerate().filter(|(_, o)| o.1.is_null()).map(|(i, _)| i).collect();
        for i in fresh {
            let o = bind((&*c.st).outputs[i].0, wl.output_iface, 4);
            (&mut *c.st).outputs[i].1 = o;
            (wl.add_listener)(o, OUT_LISTENER.as_ptr() as *const c_void, c.st as *mut c_void);
            // (its name, before the shell asks for a surface on it)
            (wl.roundtrip)(display);
        }
        let mut k = 0;
        while k < screens.len() {
            if (*screens[k].ev).closed { let sc = screens.remove(k); say(&format!("gone {}", sc.id)); drop_screen(&c, sc); } else {
                if let Some((serial, _, _)) = (*screens[k].ev).configured.take() { m(screens[k].ls, 6, null(), 1, 0, serial); }
                k += 1;
            }
        }
        // (the shell's lines)
        let mut sound_changed = false;
        if p[2].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
            let mut buf = [0u8; 512];
            let n = libc::read(0, buf.as_mut_ptr() as *mut c_void, buf.len());
            if n <= 0 { break 'run Ok(()); }
            line.extend_from_slice(&buf[..n as usize]);
            while let Some(i) = line.iter().position(|&b| b == b'\n') {
                let l: Vec<u8> = line.drain(..=i).collect();
                let l = String::from_utf8_lossy(&l).trim().to_string();
                let mut w = l.splitn(3, ' ');
                let (verb, id, rest) = (w.next().unwrap_or(""), w.next().and_then(|x| x.parse::<u32>().ok()), w.next().unwrap_or(""));
                let Some(id) = id else { continue };
                let at = screens.iter().position(|s| s.id == id);
                match (verb, at) {
                    ("add", None) => {
                        let mut a = rest.split_whitespace();
                        let name = a.next().unwrap_or("").to_string();
                        let scale = a.next().and_then(|x| x.parse::<i32>().ok()).unwrap_or(1).clamp(1, 4);
                        let t: String = a.collect::<Vec<_>>().join(" ");
                        let anim = (!t.is_empty() && gl.is_some()).then(|| { let (k, ms) = parse(&t); (k, ms, true, None) });
                        match add_screen(&c, id, &name, scale, quality, anim) {
                            Ok(sc) => {
                                screens.push(sc);
                                let (tw, th) = tex_size(&screens);
                                if let Some(g) = gl.as_mut() { if g.size != (tw, th) && !g.resize(tw, th) { break 'run Err("the texture can't be resized".into()); } }
                                tex_fresh = false;
                                pending = true;
                            }
                            Err(e) => say(&format!("fail {e}")),
                        }
                    }
                    ("pause", Some(i)) => screens[i].paused = true,
                    ("play", Some(i)) => screens[i].paused = false,
                    ("drop", Some(i)) => { let sc = screens.remove(i); drop_screen(&c, sc); sound_changed = true; }
                    // (going: the transition backwards, then the end; no transitions: at once)
                    ("out", Some(i)) => {
                        if gl.is_none() || !screens[i].ready { let sc = screens.remove(i); say(&format!("gone {id}")); drop_screen(&c, sc); sound_changed = true; continue; }
                        let (k, ms) = parse(rest);
                        screens[i].anim = Some((k, ms, false, Some(std::time::Instant::now())));
                        screens[i].leaving = true;
                        screens[i].stale = true;
                    }
                    // (how it plays, changed in place: Settings' sliders while it plays)
                    ("cfg", Some(i)) => {
                        let Ok(j) = serde_json::from_str::<serde_json::Value>(rest) else { continue };
                        min_gap = gap(j["fps"].as_f64().unwrap_or(30.0));
                        prop("speed", &format!("{:.3}", j["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 3.0)));
fit = j["fit"].as_str().unwrap_or("fill").to_string();
                        if !whole { fit_now(&fit, false, &prop); }
                        screens[i].sound = j["sound"].as_bool() == Some(true);
                        volume = j["volume"].as_f64().unwrap_or(0.5);
                        sound_changed = true;
                        let q = j["quality"].as_f64().unwrap_or(1.0).clamp(0.2, 1.0);
                        if (q - quality).abs() > 0.001 {
                            quality = q;
                            prop("deband", smooth(q));
                            for sc in screens.iter_mut() {
                                if sc.viewport.is_none() { continue; }
                                (sc.bw, sc.bh) = buf_size(sc.sw, sc.sh, sc.scale, q, true);
                                (egl.window_resize)(sc.win, sc.bw, sc.bh, 0, 0);
                            }
                            let (tw, th) = tex_size(&screens);
                            if let Some(g) = gl.as_mut() { if !g.resize(tw, th) { break 'run Err("the texture can't be resized".into()); } }
                            tex_fresh = false;
                            pending = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        if screens.is_empty() { break 'run Ok(()); }
        if let Some(f) = dlog.as_ref().filter(|_| debug_at.elapsed() >= std::time::Duration::from_secs(1)) {
            debug_at = std::time::Instant::now();
            let line = screens.iter().map(|sc| format!("[{} {}fps paused={} waiting={} {}ms]", sc.id, sc.drawn, sc.paused, sc.waiting && !(*sc.ev).frame_done,
                sc.wait_since.filter(|_| sc.waiting && !(*sc.ev).frame_done).map_or(0, |t| t.elapsed().as_millis()))).collect::<Vec<_>>().join(" ");
            for sc in screens.iter_mut() { sc.drawn = 0; }
            if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) { use std::io::Write; let _ = writeln!(o, "{line} mpv_paused={mpv_paused}"); }
        }
        // (the sound: on if a screen it plays on wants it (only the first screen with a live wallpaper does))
        if sound_changed {
            let want = volume > 0.0 && screens.iter().any(|s| s.sound);
            if want { prop("aid", "auto"); prop("volume", &format!("{:.0}", volume * 100.0)); } else if sound_on { prop("aid", "no"); }
            sound_on = want;
        }
        // (held still when no screen shows it)
        let all_paused = screens.iter().all(|s| s.paused);
        if all_paused != mpv_paused { mpv_paused = all_paused; prop("pause", if all_paused { "yes" } else { "no" }); }
        if p[1].revents & libc::POLLIN != 0 {
            let mut drain = [0u8; 64];
            while libc::read(fds[0], drain.as_mut_ptr() as *mut c_void, drain.len()) > 0 {}
        }
        // (mpv's news: a file that can't be played ends it)
        loop {
            let e = (mpv.wait_event)(h, 0.0);
            if e.is_null() || (*e).event_id == 0 { break; }
            if (*e).event_id == 1 { break 'run Err("mpv stopped".into()); }
            if (*e).event_id == 7 && !(*e).data.is_null() && *((*e).data as *const c_int) == 4 { break 'run Err("the video can't be played".into()); }
        }
        // (a new picture: drawn once the frame rate allows; a screen that hasn't taken the last one
        // yet gets the next. Telling mpv to skip pictures instead threw its timing off: it then
        // offered only a few a second)
        if (mpv.render_update)(rctx) & 1 != 0 { pending = true; tex_fresh = false; }
        let now = std::time::Instant::now();
        let gap_left = min_gap.saturating_sub(std::time::Duration::from_millis(2)).saturating_sub(now.duration_since(last));
        let fresh = pending && gap_left.is_zero();
        // the screens to draw on now: the screen's taken the last picture, and there's a new one,
        // or its transition moves on
        let due: Vec<usize> = (0..screens.len()).filter(|&i| {
            let sc = &screens[i];
            let ready = !sc.waiting || (*sc.ev).frame_done;
            let moving = sc.anim.is_some_and(|a| a.3.is_some()) || (sc.anim.is_some() && !sc.ready);
            ready && !sc.paused && (fresh || (moving && sc.ready) || sc.stale && tex_fresh && gl.is_some())
        }).collect();
        if !due.is_empty() {
            // (straight onto the screen: one screen showing it, all in; else into the texture)
            let direct = gl.is_none() || (screens.len() == 1 && screens[0].anim.is_none());
            if fresh || (!direct && !tex_fresh) {
                // (screens of different shapes, or not any more: the texture the whole video, or cut to them)
                if let Some(g) = gl.as_mut() {
                    let sizes: Vec<(i32, i32)> = screens.iter().map(|s| (s.bw, s.bh)).collect();
                    let now_whole = !direct && mixed(&sizes);
                    if now_whole && video == (0, 0) {
                        let num = |k: &str| { let k = CString::new(k).unwrap_or_default(); let v = (mpv.get_property_string)(h, k.as_ptr()); if v.is_null() { return 0; } let n = CStr::from_ptr(v).to_string_lossy().parse::<i32>().unwrap_or(0); (mpv.free)(v as *mut c_void); n };
                        video = (num("dwidth"), num("dheight"));
                    }
                    if now_whole != whole { whole = now_whole; fit_now(&fit, whole, &prop); }
                    if !direct {
                        let want = if whole { whole_size(&sizes, video) } else { tex_size(&screens) };
                        if g.size != want && !g.resize(want.0, want.1) { break 'run Err("the texture can't be resized".into()); }
                    }
                }
                let (fbo, fw, fh, tgt) = if direct { (0, screens[due[0]].bw, screens[due[0]].bh, due[0]) } else { let g = gl.as_ref().unwrap(); (g.fbo as c_int, g.size.0, g.size.1, due[0]) };
                (egl.make_current)(dpy, screens[tgt].esurf, screens[tgt].esurf, ctx);
                let mut fbo = MpvFbo { fbo, w: fw, h: fh, internal_format: 0 };
                let mut flip: c_int = 1;
                let mut block: c_int = 0;
                let mut rp = [MpvParam { kind: 3, data: &mut fbo as *mut _ as *mut c_void }, MpvParam { kind: 4, data: &mut flip as *mut _ as *mut c_void },
                    MpvParam { kind: 12, data: &mut block as *mut _ as *mut c_void }, MpvParam { kind: 0, data: null_mut() }];
                (mpv.render_render)(rctx, rp.as_mut_ptr());
                if fresh { pending = false; last = now; }
                tex_fresh = !direct;
            }
            for &i in &due {
                let sc = &mut screens[i];
                (egl.make_current)(dpy, sc.esurf, sc.esurf, ctx);
                // (through the texture: how far in, by the clock since the first picture)
                let mut k = 1.0f32;
                let mut kind = 0.0f32;
                if let Some(a) = sc.anim.as_mut() {
                    let t0 = *a.3.get_or_insert(now);
                    let t = (now.duration_since(t0).as_secs_f64() * 1000.0 / a.1).min(1.0) as f32;
                    k = if a.2 { t } else { 1.0 - t };
                    kind = a.0;
                }
                if !direct { if let Some(g) = &gl { g.draw(sc.bw, sc.bh, k, kind, if whole { cut_for(&fit, sc.bw, sc.bh, video) } else { (1.0, 1.0) }); } }
                sc.stale = false;
                let want_opaque = sc.anim.is_none();
                if want_opaque != sc.opaque {
                    sc.opaque = want_opaque;
                    let sv = (wl.get_version)(sc.surface);
                    if sc.opaque {
                        let r = m(compositor, 1, wl.region_iface, (wl.get_version)(compositor), 0, null_mut::<c_void>());
                        m(r, 1, null(), (wl.get_version)(r), 0, 0i32, 0i32, sc.sw, sc.sh);
                        m(sc.surface, 4, null(), sv, 0, r);
                        m(r, 0, null(), (wl.get_version)(r), 1);
                    } else { m(sc.surface, 4, null(), sv, 0, null_mut::<c_void>()); }
                }
                (*sc.ev).frame_done = false;
                sc.waiting = true;
                sc.drawn += 1;
                sc.wait_since = Some(now);
                let cb = m(sc.surface, 3, wl.callback_iface, (wl.get_version)(sc.surface), 0, null_mut::<c_void>());
                (wl.add_listener)(cb, FRAME_LISTENER.as_ptr() as *const c_void, sc.ev as *mut c_void);
                (egl.swap_buffers)(dpy, sc.esurf);
                if !sc.ready { sc.ready = true; say(&format!("ready {}", sc.id)); }
            }
            // (who decodes it, said once: "decode vaapi", or "decode no" when it's the processor)
            if !decode_said {
                let k = CString::new("hwdec-current").unwrap_or_default();
                let v = (mpv.get_property_string)(h, k.as_ptr());
                if !v.is_null() { decode_said = true; say(&format!("decode {}", CStr::from_ptr(v).to_string_lossy())); (mpv.free)(v as *mut c_void); }
            }
            (mpv.render_report_swap)(rctx);
            if debug { drawn += 1; }
            // (all in: said; all out: gone)
            let mut k = 0;
            while k < screens.len() {
                let sc = &mut screens[k];
                let over = sc.anim.is_some_and(|a| a.3.is_some_and(|t0| now.duration_since(t0).as_secs_f64() * 1000.0 >= a.1));
                if over { sc.anim = None; if sc.leaving { let sc = screens.remove(k); say(&format!("gone {}", sc.id)); drop_screen(&c, sc); continue; } }
                if sc.anim.is_none() && sc.ready && !sc.shown { sc.shown = true; say(&format!("shown {}", sc.id)); }
                k += 1;
            }
            if screens.is_empty() { break 'run Ok(()); }
        }
        // (woken again when the frame rate allows it, or a screen takes its picture)
        if pending && !fresh { wait_ms = (gap_left.as_millis() as c_int).max(1); }
        if debug && stat_at.elapsed().as_secs() >= 1 { eprintln!("livewall: drawn {drawn} a second"); drawn = 0; stat_at = std::time::Instant::now(); }
    };
    (mpv.render_free)(rctx);
    (mpv.terminate_destroy)(h);
    (c.wl.disconnect)(display);
    result
}

#[cfg(test)]
mod fit_tests {
    use super::*;
    /// two screens of different shapes, one player: each shows its own part of the whole video
    #[test]
    fn each_screen_cuts_its_own_part() {
        assert!(!mixed(&[(2560, 1440), (1920, 1080), (1366, 768)]));
        // (Full 1.0 and High 0.75 smooth a compressed video's squares; Medium 0.5 and Low 0.34 don't)
        assert_eq!([smooth(1.0), smooth(0.75), smooth(0.5), smooth(0.34)], ["yes", "yes", "no", "no"]);
        assert!(mixed(&[(2560, 1440), (3440, 1440)]) && mixed(&[(1920, 1080), (1080, 1920)]) && !mixed(&[]));
        let v = (3840, 2160);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.002 && (a.1 - b.1).abs() < 0.002;
        assert!(near(cut_for("fill", 1920, 1080, v), (1.0, 1.0)));
        // (wider than the video: its top and bottom cut; upright: its sides)
        assert!(near(cut_for("fill", 3440, 1440, v), (1.0, 0.744)));
        assert!(near(cut_for("fill", 1080, 1920, v), (0.3164, 1.0)));
        // (all of it: bars beside it, or over and under it)
        assert!(near(cut_for("fit", 3440, 1440, v), (1.3437, 1.0)));
        assert!(near(cut_for("fit", 1080, 1920, v), (1.0, 3.1605)));
        assert_eq!(cut_for("stretch", 1080, 1920, v), (1.0, 1.0));
        // (as large as the largest needs, never larger than the video)
        assert_eq!(whole_size(&[(1920, 1080), (1080, 1920)], v), (3414, 1920));
        assert_eq!(whole_size(&[(3440, 1440)], (1920, 1080)), (1920, 1080));
        assert_eq!(whole_size(&[(800, 600), (640, 900)], (0, 0)), (800, 900));
    }
}
