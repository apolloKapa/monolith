//! The screens as a wlroots compositor (mango) tells them: wlr-output-management, read once on a
//! connection of its own (every screen with its sizes and rates, the one in use, its place, scale
//! and turn; the ones switched off too). mango's own IPC has the screens in use only, and no list
//! of what each can show. Given in `niri msg -j outputs`' shape, which Settings → Displays reads.

use std::collections::HashMap;

use serde_json::{json, Value};
use smithay_client_toolkit::reexports::protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};
use wayland_client::backend::ObjectId;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_registry;
use wayland_client::{event_created_child, Connection, Dispatch, Proxy, QueueHandle};

#[derive(Default)]
struct Mode { w: i32, h: i32, refresh: i32 }

#[derive(Default)]
struct Head { name: String, make: String, model: String, modes: Vec<ObjectId>, enabled: bool, current: Option<ObjectId>, x: i32, y: i32, transform: u32, scale: f64, proxy: Option<ZwlrOutputHeadV1> }

#[derive(Default)]
struct St { heads: Vec<(ObjectId, Head)>, modes: HashMap<ObjectId, Mode>, done: bool, serial: u32, applied: Option<bool> }

impl Dispatch<ZwlrOutputConfigurationV1, ()> for St {
    fn event(s: &mut St, _: &ZwlrOutputConfigurationV1, e: zwlr_output_configuration_v1::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {
        match e {
            zwlr_output_configuration_v1::Event::Succeeded => s.applied = Some(true),
            zwlr_output_configuration_v1::Event::Failed | zwlr_output_configuration_v1::Event::Cancelled => s.applied = Some(false),
            _ => {}
        }
    }
}
impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for St {
    fn event(_: &mut St, _: &ZwlrOutputConfigurationHeadV1, _: zwlr_output_configuration_head_v1::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {}
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(_: &mut St, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<St>) {}
}

impl Dispatch<ZwlrOutputManagerV1, ()> for St {
    fn event(s: &mut St, _: &ZwlrOutputManagerV1, e: zwlr_output_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {
        match e {
            zwlr_output_manager_v1::Event::Head { head } => s.heads.push((head.id(), Head { scale: 1.0, proxy: Some(head.clone()), ..Default::default() })),
            zwlr_output_manager_v1::Event::Done { serial } => { s.done = true; s.serial = serial; }
            _ => {}
        }
    }
    event_created_child!(St, ZwlrOutputManagerV1, [zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ())]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for St {
    fn event(s: &mut St, head: &ZwlrOutputHeadV1, e: zwlr_output_head_v1::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {
        let id = head.id();
        let Some((_, h)) = s.heads.iter_mut().find(|(i, _)| *i == id) else { return };
        use zwlr_output_head_v1::Event as E;
        match e {
            E::Name { name } => h.name = name,
            E::Make { make } => h.make = make,
            E::Model { model } => h.model = model,
            E::Mode { mode } => h.modes.push(mode.id()),
            E::Enabled { enabled } => { h.enabled = enabled != 0; if !h.enabled { h.current = None; } }
            E::CurrentMode { mode } => h.current = Some(mode.id()),
            E::Position { x, y } => { h.x = x; h.y = y; }
            E::Transform { transform } => h.transform = match transform { wayland_client::WEnum::Value(t) => t as u32, wayland_client::WEnum::Unknown(n) => n },
            E::Scale { scale } => h.scale = scale,
            _ => {}
        }
    }
    event_created_child!(St, ZwlrOutputHeadV1, [zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ())]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for St {
    fn event(s: &mut St, mode: &ZwlrOutputModeV1, e: zwlr_output_mode_v1::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {
        let m = s.modes.entry(mode.id()).or_default();
        match e {
            zwlr_output_mode_v1::Event::Size { width, height } => { m.w = width; m.h = height; }
            zwlr_output_mode_v1::Event::Refresh { refresh } => m.refresh = refresh,
            _ => {}
        }
    }
}

/// the screens now, name → what niri says of an output (modes, current_mode, logical; `logical`
/// null for one that's off). Null when the compositor doesn't say (no output management)
pub fn outputs() -> Value {
    let Ok(conn) = Connection::connect_to_env() else { return Value::Null };
    let Ok((globals, mut q)) = registry_queue_init::<St>(&conn) else { return Value::Null };
    let qh = q.handle();
    let Ok(_mgr) = globals.bind::<ZwlrOutputManagerV1, _, _>(&qh, 1..=4, ()) else { return Value::Null };
    let mut st = St::default();
    for _ in 0..8 {
        if q.roundtrip(&mut st).is_err() { return Value::Null; }
        if st.done { break; }
    }
    let mut out = serde_json::Map::new();
    for (_, h) in &st.heads {
        if h.name.is_empty() { continue; }
        let modes: Vec<Value> = h.modes.iter().filter_map(|id| st.modes.get(id)).map(|m| json!({ "width": m.w, "height": m.h, "refresh_rate": m.refresh })).collect();
        let cur = h.current.as_ref().and_then(|c| h.modes.iter().position(|m| m == c));
        let logical = match (h.enabled, cur.and_then(|i| h.modes.get(i)).and_then(|id| st.modes.get(id))) {
            (true, Some(m)) => {
                let sc = if h.scale > 0.0 { h.scale } else { 1.0 };
                let (mut w, mut hh) = ((m.w as f64 / sc).round() as i64, (m.h as f64 / sc).round() as i64);
                if h.transform % 2 == 1 { std::mem::swap(&mut w, &mut hh); }
                json!({ "x": h.x, "y": h.y, "width": w, "height": hh, "scale": sc, "transform": h.transform })
            }
            _ => Value::Null,
        };
        out.insert(h.name.clone(), json!({ "name": h.name, "make": h.make, "model": h.model, "modes": modes,
            "current_mode": if h.enabled { cur.map(Value::from).unwrap_or(Value::Null) } else { Value::Null }, "mirror_of": "", "logical": logical }));
    }
    Value::Object(out)
}

/// A screen switched off through output management: that screen alone turned off, every other
/// one left as it is. mango's own ways (a rule with disable, disable_monitor) go through a state it
/// keeps between tries: after a commit that failed, what's left in it (a picture, a mode) makes
/// every later one fail too, and the screen stays "on" with nothing shown on it (it logged
/// "Basic output test failed" for each frame, and the pointer and windows could go there). This
/// asks with a state of its own. True when the compositor took it
pub fn switch_off(name: &str) -> bool {
    let Ok(conn) = Connection::connect_to_env() else { return false };
    let Ok((globals, mut q)) = registry_queue_init::<St>(&conn) else { return false };
    let qh = q.handle();
    let Ok(mgr) = globals.bind::<ZwlrOutputManagerV1, _, _>(&qh, 1..=4, ()) else { return false };
    let mut st = St::default();
    for _ in 0..8 {
        if q.roundtrip(&mut st).is_err() { return false; }
        if st.done { break; }
    }
    if !st.heads.iter().any(|(_, h)| h.name == name) { return false; }
    let cfg = mgr.create_configuration(st.serial, &qh, ());
    for (_, h) in &st.heads {
        let Some(p) = &h.proxy else { continue };
        if h.name == name || !h.enabled { cfg.disable_head(p); } else { let _ = cfg.enable_head(p, &qh, ()); }
    }
    cfg.apply();
    for _ in 0..20 {
        if q.roundtrip(&mut st).is_err() { return false; }
        if st.applied.is_some() { break; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    cfg.destroy();
    let _ = conn.flush();
    st.applied == Some(true)
}
