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
//! it with the wallpaper's transition (fade, slide, wipe, grow, shuffle).
//! It says "ready" once its first picture is on the screen, "shown" once it's all in.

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
    unsafe fn open(names: &[&str]) -> Result<Lib, String> {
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
unsafe fn sym<T: Copy>(lib: &Lib, name: &[u8]) -> Result<T, String> {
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
            _lib: lib, _wle: wle,
        })
    }
}

#[repr(C)]
struct MpvParam { kind: c_int, data: *mut c_void }
#[repr(C)]
struct MpvGlInit { get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void, ctx: *mut c_void }
#[repr(C)]
struct MpvFbo { fbo: c_int, w: c_int, h: c_int, internal_format: c_int }
#[repr(C)]
struct MpvEvent { event_id: c_int, error: c_int, reply_userdata: u64, data: *mut c_void }

struct Mpv {
    _lib: Lib,
    create: unsafe extern "C" fn() -> *mut c_void,
    set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent,
    set_wakeup_callback: unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    terminate_destroy: unsafe extern "C" fn(*mut c_void),
    render_create: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvParam) -> c_int,
    render_set_update_callback: unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    render_update: unsafe extern "C" fn(*mut c_void) -> u64,
    render_render: unsafe extern "C" fn(*mut c_void, *mut MpvParam) -> c_int,
    render_report_swap: unsafe extern "C" fn(*mut c_void),
    render_free: unsafe extern "C" fn(*mut c_void),
}
impl Mpv {
    unsafe fn load() -> Result<Mpv, String> {
        let lib = Lib::open(&["libmpv.so.2", "libmpv.so.1", "libmpv.so"])?;
        Ok(Mpv {
            create: sym(&lib, b"mpv_create\0")?, set_option_string: sym(&lib, b"mpv_set_option_string\0")?, initialize: sym(&lib, b"mpv_initialize\0")?,
            command: sym(&lib, b"mpv_command\0")?, set_property_string: sym(&lib, b"mpv_set_property_string\0")?, wait_event: sym(&lib, b"mpv_wait_event\0")?,
            set_wakeup_callback: sym(&lib, b"mpv_set_wakeup_callback\0")?, terminate_destroy: sym(&lib, b"mpv_terminate_destroy\0")?,
            render_create: sym(&lib, b"mpv_render_context_create\0")?, render_set_update_callback: sym(&lib, b"mpv_render_context_set_update_callback\0")?,
            render_update: sym(&lib, b"mpv_render_context_update\0")?, render_render: sym(&lib, b"mpv_render_context_render\0")?,
            render_report_swap: sym(&lib, b"mpv_render_context_report_swap\0")?, render_free: sym(&lib, b"mpv_render_context_free\0")?,
            _lib: lib,
        })
    }
}

// ── OpenGL ES, for the transitions: mpv draws into a texture, drawn onto the screen through a
// little shader that fades it or shapes it (a slide, a wipe, a circle, tiles) ──

const VS: &str = "attribute vec2 p; varying vec2 uv; void main() { uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }\0";
const FS: &str = "precision mediump float; varying vec2 uv; uniform sampler2D t; uniform float k; uniform float kind; uniform float asp;
float ease(float x) { return x < 0.5 ? 4.0 * x * x * x : 1.0 - pow(-2.0 * x + 2.0, 3.0) / 2.0; }
void main() {
    float e = ease(clamp(k, 0.0, 1.0));
    vec2 q = uv; float a = 1.0;
    if (kind < 0.5) { a = e; }
    else if (kind < 1.5) { float off = 1.0 - e; q.x = uv.x - off; a = q.x >= 0.0 ? 1.0 : 0.0; }
    else if (kind < 2.5) { float f = 0.22; float edge = e * (1.0 + f); a = clamp((edge - uv.x) / f, 0.0, 1.0); }
    else if (kind < 3.5) { vec2 d = (uv - 0.5) * vec2(asp, 1.0); float big = length(vec2(asp, 1.0) * 0.5); float f = 0.16 * min(asp, 1.0); float r = e * (big + f); a = clamp((r - length(d)) / f, 0.0, 1.0); }
    else { vec2 g = floor(vec2(uv.x * 12.0, uv.y * 12.0 / asp)); float n = fract(sin(dot(g, vec2(12.9898, 78.233))) * 43758.5453); a = clamp((k - n * 0.7) / 0.3, 0.0, 1.0); }
    vec4 c = texture2D(t, q);
    gl_FragColor = vec4(c.rgb * a, a);
}\0";

pub fn kind_no(name: &str) -> f32 { match name { "slide" => 1.0, "wipe" => 2.0, "grow" => 3.0, "shuffle" => 4.0, _ => 0.0 } }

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
    tex: u32, fbo: u32, prog: u32, u_k: c_int, u_kind: c_int, u_asp: c_int, size: (c_int, c_int),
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
            get_uniform_location: g!(b"glGetUniformLocation\0"), uniform1f: g!(b"glUniform1f\0"), uniform1i: g!(b"glUniform1i\0"),
            vertex_attrib_pointer: g!(b"glVertexAttribPointer\0"), enable_vertex_attrib_array: g!(b"glEnableVertexAttribArray\0"), draw_arrays: g!(b"glDrawArrays\0"),
            viewport: g!(b"glViewport\0"), clear_color: g!(b"glClearColor\0"), clear: g!(b"glClear\0"), disable: g!(b"glDisable\0"), active_texture: g!(b"glActiveTexture\0"),
            bind_buffer: g!(b"glBindBuffer\0"),
            bind_vertex_array: f(b"glBindVertexArray\0").map(|p| std::mem::transmute_copy(&p)),
            _lib: lib, tex: 0, fbo: 0, prog: 0, u_k: -1, u_kind: -1, u_asp: -1, size: (0, 0),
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

    /// the texture onto the screen (`w`×`h`), `k` of the way in with transition `kind`
    unsafe fn draw(&self, w: c_int, h: c_int, k: f32, kind: f32) {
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
    configured: Option<(u32, u32, u32)>, closed: bool, frame_done: bool,
}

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
unsafe extern "C" fn reg_remove(_d: *mut c_void, _r: *mut Proxy, _n: u32) {}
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

unsafe extern "C" fn ls_configure(data: *mut c_void, _s: *mut Proxy, serial: u32, w: u32, h: u32) { (*(data as *mut State)).configured = Some((serial, w, h)); }
unsafe extern "C" fn ls_closed(data: *mut c_void, _s: *mut Proxy) { (*(data as *mut State)).closed = true; }
static LS_LISTENER: [unsafe extern "C" fn(); 2] = unsafe { [std::mem::transmute::<*const (), unsafe extern "C" fn()>(ls_configure as *const ()), std::mem::transmute::<*const (), unsafe extern "C" fn()>(ls_closed as *const ())] };

unsafe extern "C" fn frame_done(data: *mut c_void, _cb: *mut Proxy, _t: u32) { (*(data as *mut State)).frame_done = true; }
static FRAME_LISTENER: [unsafe extern "C" fn(); 1] = unsafe { [std::mem::transmute::<*const (), unsafe extern "C" fn()>(frame_done as *const ())] };

// (mpv's threads say "something to do" by writing to a pipe the loop below waits on)
static WAKE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
unsafe extern "C" fn mpv_wake(_d: *mut c_void) { let b = 1u8; let fd = WAKE.load(std::sync::atomic::Ordering::Relaxed); let _ = libc::write(fd, &b as *const u8 as *const c_void, 1); }
unsafe extern "C" fn gl_proc(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    let f: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(ctx);
    f(name)
}

fn say(s: &str) { let mut o = std::io::stdout(); let _ = writeln!(o, "{s}"); let _ = o.flush(); }
fn fail(s: &str) -> i32 { say(&format!("fail {s}")); 2 }

/// `monolith-bar livewall <screen> <file>`: plays until its input closes
pub fn main(args: &[String]) -> i32 {
    let (Some(screen), Some(file)) = (args.first(), args.get(1)) else { return fail("usage: livewall <screen> <file>") };
    let cfg: serde_json::Value = std::env::var("MONOLITH_LIVE_CFG").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    match unsafe { run(screen, file, &cfg) } { Ok(()) => 0, Err(e) => fail(&e) }
}

unsafe fn run(screen: &str, file: &str, cfg: &serde_json::Value) -> Result<(), String> {
    let mpv = Mpv::load()?;
    let egl = Egl::load()?;
    let wl = Wl::load()?;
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
    let Some(output) = (&mut *st).outputs.iter().find(|o| o.2 == screen).map(|o| o.1) else { return Err(format!("no screen {screen}")) };

    // the surface: on the background layer, the whole screen, taking no input
    let surface = m(compositor, 0, wl.surface_iface, (wl.get_version)(compositor), 0, null_mut::<c_void>());
    let region = m(compositor, 1, wl.region_iface, (wl.get_version)(compositor), 0, null_mut::<c_void>());
    m(surface, 5, null(), (wl.get_version)(surface), 0, region);
    m(region, 0, null(), (wl.get_version)(region), 1);
    let ns = CString::new("monolith-native-wallpaper-video").unwrap_or_default();
    let ls = m(layer_shell, 0, &LAYER_SURFACE, 1, 0, null_mut::<c_void>(), surface, output, 0u32, ns.as_ptr());
    (wl.add_listener)(ls, LS_LISTENER.as_ptr() as *const c_void, st as *mut c_void);
    m(ls, 1, null(), 1, 0, 15u32); // anchored to every edge
    m(ls, 2, null(), 1, 0, -1i32); // over the bars' room too
    m(surface, 6, null(), (wl.get_version)(surface), 0); // commit, for its size
    (wl.roundtrip)(display);
    let Some((serial, sw, sh)) = (*st).configured.take() else { return Err("not configured".into()) };
    m(ls, 6, null(), 1, 0, serial);
    let (sw, sh) = (sw.max(1) as i32, sh.max(1) as i32);
    // (how sharp: the screen's pixels, or fewer scaled up by the compositor)
    let scale = cfg["scale"].as_i64().unwrap_or(1).clamp(1, 4) as i32;
    let quality = cfg["quality"].as_f64().unwrap_or(1.0).clamp(0.2, 1.0);
    let viewport = viewporter.map(|vp| m(vp, 1, &VIEWPORT, 1, 0, null_mut::<c_void>(), surface));
    let (bw, bh) = if quality < 0.99 && viewport.is_some() { (((sw * scale) as f64 * quality) as i32 & !1, ((sh * scale) as f64 * quality) as i32 & !1) } else { (sw * scale, sh * scale) };
    if let Some(v) = viewport { m(v, 2, null(), 1, 0, sw, sh); }
    else if scale > 1 { m(surface, 8, null(), (wl.get_version)(surface), 0, scale); }

    // EGL on that surface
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
    let win = (egl.window_create)(surface, bw, bh);
    if win.is_null() { return Err("no EGL window".into()) }
    let esurf = (egl.create_window_surface)(dpy, config, win, null());
    if esurf.is_null() || (egl.make_current)(dpy, esurf, esurf, ctx) == 0 { return Err("EGL surface failed".into()) }
    (egl.swap_interval)(dpy, 0);
    // (the transitions' texture and shader; without them it's drawn straight on, nothing animated)
    let mut gl = if has_alpha { Gl::load(&egl) } else { None };
    if let Some(g) = gl.as_mut() { if !g.setup(bw, bh) { gl = None; } }
    let (mut bw, mut bh) = (bw, bh);

    // mpv: drawn here, decoded on the card, quietly, over and over
    let h = (mpv.create)();
    if h.is_null() { return Err("mpv didn't start".into()) }
    let opt = |k: &str, v: &str| { let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default()); (mpv.set_option_string)(h, k.as_ptr(), v.as_ptr()) };
    for (k, v) in [("config", "no"), ("terminal", "no"), ("msg-level", "all=no"), ("vo", "libmpv"), ("hwdec", "auto-safe"), ("loop-file", "inf"), ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"), ("osc", "no"), ("ytdl", "no"), ("idle", "yes"), ("keep-open", "yes"), ("profile", "fast"), ("interpolation", "no"), ("video-sync", "audio"),
        ("demuxer-max-bytes", "32MiB"), ("demuxer-max-back-bytes", "8MiB"), ("audio-client-name", "Monolith"), ("hr-seek", "no"), ("background-color", "#000000"), ("sub", "no")] { opt(k, v); }
    match cfg["fit"].as_str() { Some("fit") => { opt("panscan", "0"); } Some("stretch") => { opt("keepaspect", "no"); } _ => { opt("panscan", "1.0"); } }
    let speed = cfg["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 3.0);
    opt("speed", &format!("{speed:.3}"));
    if cfg["sound"].as_bool() == Some(true) && cfg["volume"].as_f64().unwrap_or(0.0) > 0.0 {
        opt("volume", &format!("{:.0}", cfg["volume"].as_f64().unwrap_or(0.5) * 100.0));
    } else { opt("aid", "no"); opt("audio", "no"); }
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

    // the loop: Wayland's events, mpv's wake-ups, the shell's lines
    let gap = |fps: f64| if fps > 0.0 { std::time::Duration::from_secs_f64(1.0 / fps) } else { std::time::Duration::ZERO };
    let mut min_gap = gap(cfg["fps"].as_f64().unwrap_or(30.0));
    let mut cur_quality = quality;
    // (a transition playing: its kind, how long, coming in (or going out), and since when (its
    // first picture); "shown" said once in)
    let parse = |t: &str| { let mut w = t.split_whitespace(); let k = kind_no(w.next().unwrap_or("fade")); let ms = w.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(700.0).clamp(50.0, 5000.0); (k, ms) };
    let mut anim: Option<(f32, f64, bool, Option<std::time::Instant>)> = std::env::var("MONOLITH_LIVE_IN").ok().filter(|_| gl.is_some()).map(|t| { let (k, ms) = parse(&t); (k, ms, true, None) });
    let mut shown = false;
    let mut leaving = false;
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let mut waiting_frame = false;
    let debug = std::env::var_os("MONOLITH_LIVE_DEBUG").is_some();
    let mut drawn = 0u32;
    let mut pending = false;
    let mut wait_ms: c_int = 1000;
    let mut stat_at = std::time::Instant::now();
    let mut ready = false;
    let mut paused = false;
    let mut line = Vec::<u8>::new();
    let wfd = (wl.get_fd)(display);
    let result: Result<(), String> = 'run: loop {
        (wl.flush)(display);
        let mut p = [libc::pollfd { fd: wfd, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: fds[0], events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 }];
        while (wl.prepare_read)(display) != 0 { (wl.dispatch_pending)(display); }
        let r = libc::poll(p.as_mut_ptr(), 3, wait_ms);
        if r > 0 && p[0].revents & libc::POLLIN != 0 { (wl.read_events)(display); } else { (wl.cancel_read)(display); }
        if (wl.dispatch_pending)(display) < 0 { break 'run Err("Wayland connection lost".into()); }
        if p[0].revents & (libc::POLLERR | libc::POLLHUP) != 0 { break 'run Err("Wayland connection lost".into()); }
        if (*st).closed { break 'run Ok(()); }
        if let Some((serial, _, _)) = (*st).configured.take() { m(ls, 6, null(), 1, 0, serial); }
        // (the shell: pause, play; its end is ours)
        if p[2].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
            let mut buf = [0u8; 256];
            let n = libc::read(0, buf.as_mut_ptr() as *mut c_void, buf.len());
            if n <= 0 { break 'run Ok(()); }
            line.extend_from_slice(&buf[..n as usize]);
            while let Some(i) = line.iter().position(|&b| b == b'\n') {
                let l: Vec<u8> = line.drain(..=i).collect();
                let l = String::from_utf8_lossy(&l).trim().to_string();
                let prop = |k: &str, v: &str| { let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default()); (mpv.set_property_string)(h, k.as_ptr(), v.as_ptr()); };
                let want = match l.as_str() { "pause" => Some(true), "play" => Some(false), _ => None };
                if let Some(w) = want { if w != paused { paused = w; prop("pause", if w { "yes" } else { "no" }); } }
                // (how it plays, changed in place: Settings' sliders while it plays)
                if let Some(j) = l.strip_prefix("cfg ").and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok()) {
                    min_gap = gap(j["fps"].as_f64().unwrap_or(30.0));
                    prop("speed", &format!("{:.3}", j["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 3.0)));
                    match j["fit"].as_str() { Some("fit") => { prop("keepaspect", "yes"); prop("panscan", "0"); } Some("stretch") => { prop("keepaspect", "no"); prop("panscan", "0"); } _ => { prop("keepaspect", "yes"); prop("panscan", "1.0"); } }
                    if j["sound"].as_bool() == Some(true) && j["volume"].as_f64().unwrap_or(0.0) > 0.0 { prop("aid", "auto"); prop("volume", &format!("{:.0}", j["volume"].as_f64().unwrap_or(0.5) * 100.0)); } else { prop("aid", "no"); }
                    let q = j["quality"].as_f64().unwrap_or(1.0).clamp(0.2, 1.0);
                    if (q - cur_quality).abs() > 0.001 && viewport.is_some() {
                        cur_quality = q;
                        (bw, bh) = if q < 0.99 { (((sw * scale) as f64 * q) as i32 & !1, ((sh * scale) as f64 * q) as i32 & !1) } else { (sw * scale, sh * scale) };
                        (egl.window_resize)(win, bw, bh, 0, 0);
                        if let Some(g) = gl.as_mut() { if !g.resize(bw, bh) { break 'run Err("the texture can't be resized".into()); } }
                        pending = true;
                    }
                }
                // (going: the transition backwards, then the end)
                if let Some(t) = l.strip_prefix("out ") {
                    if gl.is_none() || !ready { break 'run Ok(()); }
                    let (k, ms) = parse(t);
                    anim = Some((k, ms, false, Some(std::time::Instant::now())));
                    leaving = true;
                }
            }
        }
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
        // (a new picture: drawn once the screen took the last one and the frame rate allows; until
        // then it waits (mpv keeps only the newest). Telling mpv to skip pictures instead threw its
        // timing off: it then offered only a few a second)
        if (mpv.render_update)(rctx) & 1 != 0 { pending = true; }
        let now = std::time::Instant::now();
        let screen_ready = !waiting_frame || (*st).frame_done;
        let gap_left = min_gap.saturating_sub(std::time::Duration::from_millis(2)).saturating_sub(now.duration_since(last));
        wait_ms = 1000;
        // (a transition's next step: drawn each frame of the screen, a new picture or not)
        let moving = anim.is_some_and(|a| a.3.is_some());
        let fresh = pending && gap_left.is_zero();
        if screen_ready && (fresh || (moving && ready)) {
            if fresh {
                let mut fbo = MpvFbo { fbo: gl.as_ref().map_or(0, |g| g.fbo as c_int), w: bw, h: bh, internal_format: 0 };
            let mut flip: c_int = 1;
            let mut block: c_int = 0;
            let mut rp = [MpvParam { kind: 3, data: &mut fbo as *mut _ as *mut c_void }, MpvParam { kind: 4, data: &mut flip as *mut _ as *mut c_void },
                MpvParam { kind: 12, data: &mut block as *mut _ as *mut c_void }, MpvParam { kind: 0, data: null_mut() }];
                (mpv.render_render)(rctx, rp.as_mut_ptr());
                pending = false;
            }
            // (through the texture: how far in, by the clock since the first picture)
            let mut k = 1.0f32;
            let mut kind = 0.0f32;
            if let Some(a) = anim.as_mut() {
                let t0 = *a.3.get_or_insert(now);
                let t = (now.duration_since(t0).as_secs_f64() * 1000.0 / a.1).min(1.0) as f32;
                k = if a.2 { t } else { 1.0 - t };
                kind = a.0;
            }
            if let Some(g) = &gl { g.draw(bw, bh, k, kind); }
            (*st).frame_done = false;
            waiting_frame = true;
            let cb = m(surface, 3, wl.callback_iface, (wl.get_version)(surface), 0, null_mut::<c_void>());
            (wl.add_listener)(cb, FRAME_LISTENER.as_ptr() as *const c_void, st as *mut c_void);
            (egl.swap_buffers)(dpy, esurf);
            (mpv.render_report_swap)(rctx);
            last = now;
            if debug { drawn += 1; }
            if !ready { ready = true; say("ready"); }
            // (all in: said; all out: done)
            let over = anim.is_some_and(|a| a.3.is_some_and(|t0| now.duration_since(t0).as_secs_f64() * 1000.0 >= a.1));
            if over { anim = None; if leaving { break 'run Ok(()); } }
            if anim.is_none() && !shown { shown = true; say("shown"); }
        } else if pending && screen_ready && !moving {
            // (woken again when the frame rate allows it)
            wait_ms = (gap_left.as_millis() as c_int).max(1);
        }
        if debug && stat_at.elapsed().as_secs() >= 1 { eprintln!("livewall: drawn {drawn} a second"); drawn = 0; stat_at = std::time::Instant::now(); }
    };
    (mpv.render_free)(rctx);
    (mpv.terminate_destroy)(h);
    (wl.disconnect)(display);
    result
}
