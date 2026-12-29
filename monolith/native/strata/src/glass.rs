//! Liquid glass behind Strata's window. A window can't see what's behind it, so the compositor is
//! asked: Bedrock (Monolith's own) draws what's really there, frosted, tinted and bent as the
//! shell's menus have it (protocols/monolith-glass-v1.xml); others that can blur behind a window
//! (ext-background-effect) do that. Where neither is offered the window stays as solid as it was
//! (theme.rs glass_see).
#![allow(non_camel_case_types, non_upper_case_globals, non_snake_case, unused_imports)]

use std::cell::RefCell;
use std::sync::atomic::{AtomicU8, Ordering};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};

#[allow(dead_code, unused_unsafe, unused_variables, missing_docs, clippy::all)]
mod wire {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/monolith-glass-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/monolith-glass-v1.xml");
}
use wire::{monolith_glass_manager_v1::MonolithGlassManagerV1, monolith_glass_surface_v1::MonolithGlassSurfaceV1};

/// what this desktop can show behind the window
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// nothing: the window has a frosted colour of its own
    None,
    /// what's behind it, blurred
    Blur,
    /// what's behind it as glass shows it
    Real,
}
static KIND: AtomicU8 = AtomicU8::new(0);
pub fn kind() -> Kind {
    match KIND.load(Ordering::Relaxed) { 2 => Kind::Real, 1 => Kind::Blur, _ => Kind::None }
}

#[derive(Default)]
struct Quiet { blurs: bool }
macro_rules! quiet {
    ($($t:ty => $d:ty),*) => { $(impl Dispatch<$t, $d> for Quiet {
        fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &$d, _: &Connection, _: &QueueHandle<Self>) {}
    })* };
}
quiet!(WlRegistry => GlobalListContents, WlCompositor => (), WlRegion => (), ExtBackgroundEffectSurfaceV1 => (), MonolithGlassManagerV1 => (), MonolithGlassSurfaceV1 => ());
impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Quiet {
    fn event(q: &mut Self, _: &ExtBackgroundEffectManagerV1, e: ext_background_effect_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let ext_background_effect_manager_v1::Event::Capabilities { flags: WEnum::Value(f) } = e {
            q.blurs = f.contains(ext_background_effect_manager_v1::Capability::Blur);
        }
    }
}

enum How {
    Real(MonolithGlassSurfaceV1),
    Blur(WlCompositor, ExtBackgroundEffectSurfaceV1),
}
struct Behind {
    conn: Connection,
    queue: EventQueue<Quiet>,
    how: How,
    /// what was last said
    said: Option<[f32; 8]>,
}
thread_local! { static ON: RefCell<Option<Behind>> = const { RefCell::new(None) }; }

/// `display`, `surface`: the window's own (as parent.rs). Nothing is asked for yet
pub fn start(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> Option<()> {
    let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
    let (globals, mut queue) = registry_queue_init::<Quiet>(&conn).ok()?;
    let qh = queue.handle();
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
    let surface = WlSurface::from_id(&conn, id).ok()?;
    // (a Bedrock from before version 3 draws a panel's glass only, never a window's)
    let how = if let Ok(m) = globals.bind::<MonolithGlassManagerV1, _, _>(&qh, 3..=3, ()) {
        How::Real(m.get_glass(&surface, &qh, ()))
    } else {
        let m: ExtBackgroundEffectManagerV1 = globals.bind(&qh, 1..=1, ()).ok()?;
        let c: WlCompositor = globals.bind(&qh, 1..=4, ()).ok()?;
        let mut q = Quiet::default();
        queue.roundtrip(&mut q).ok()?;
        if !q.blurs { return None; }
        How::Blur(c, m.get_background_effect(&surface, &qh, ()))
    };
    KIND.store(if matches!(how, How::Real(_)) { 2 } else { 1 }, Ordering::Relaxed);
    ON.with(|o| *o.borrow_mut() = Some(Behind { conn, queue, how, said: None }));
    Some(())
}

fn bytes(v: &[f32]) -> Vec<u8> { v.iter().flat_map(|f| f.to_ne_bytes()).collect() }

/// glass behind the window from now on (`look`: how it shows what's there), or none. Asked every
/// frame; said when it's another
pub fn show(look: Option<[f32; 8]>) {
    ON.with(|o| {
        let mut o = o.borrow_mut();
        let Some(b) = o.as_mut() else { return };
        if b.said == look { return; }
        let qh = b.queue.handle();
        match &b.how {
            How::Real(g) => {
                if let Some(l) = &look { g.set_look(bytes(l)); }
                // (one pane: all of the window, whatever size it has)
                let mut p = [0f32; 16];
                (p[2], p[3], p[5], p[14]) = (100.0, 100.0, 1.0, 1.0);
                if look.is_none() { g.set_panes(Vec::new()) } else { g.set_panes(bytes(&p)) }
            }
            How::Blur(c, e) => {
                let all = look.map(|_| { let r = c.create_region(&qh, ()); r.add(0, 0, i32::MAX, i32::MAX); r });
                e.set_blur_region(all.as_ref());
                if let Some(r) = all { r.destroy(); }
            }
        }
        b.said = look;
        let _ = b.conn.flush();
    });
}

/// how the glass shows what's behind it, as the shell's own has it (its finish.rs `Material` and
/// `real_look`): frost, how vivid, the tint, how much of it, dark, and the brightness it's held
/// under (or over) for the words to read. `th`: the shell's theme settings; `dim`: its dimmer words
pub fn look_of(th: &serde_json::Value, dark: bool, dim: egui::Color32) -> [f32; 8] {
    let on = |k: &str| th["a11y"][k].as_bool() == Some(true);
    let (more, solid) = (on("contrast"), on("solid"));
    let frost = (th["glass"]["frost"].as_f64().unwrap_or(0.1).clamp(0.0, 1.0) * 14.0).round() as f32;
    let d = if dark { 1.0 } else { 0.0 };
    if th["glass"]["material"].as_str() != Some("tinted") && !more && !solid {
        let t = if dark { [16.0 / 255.0, 16.0 / 255.0, 20.0 / 255.0] } else { [1.0; 3] };
        return [frost, 1.15, t[0], t[1], t[2], if dark { 0.34 } else { 0.26 }, d, 0.0];
    }
    let t = if dark { [16.0 / 255.0, 16.0 / 255.0, 20.0 / 255.0] } else { [252.0 / 255.0, 250.0 / 255.0, 250.0 / 255.0] };
    let lin = |c: u8| { let c = c as f32 / 255.0; if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    let y = 0.2126 * lin(dim.r()) + 0.7152 * lin(dim.g()) + 0.0722 * lin(dim.b());
    let ratio = if more { 7.0 } else { 4.5 } * 1.03;
    let limit = if dark { ((y + 0.05) / ratio - 0.05).clamp(0.01, 0.6) } else { (ratio * (y + 0.05) - 0.05).clamp(0.3, 0.97) };
    [frost.max(if solid { 18.0 } else { 5.0 }), 1.15, t[0], t[1], t[2], if solid { 0.55 } else if dark { 0.18 } else { 0.14 }, d, limit]
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_glass_is_the_shell_s() {
        let of = |s: &str, dark: bool| super::look_of(&serde_json::from_str(s).unwrap(), dark, egui::Color32::from_gray(if dark { 180 } else { 80 }));
        // (clear, as it comes; Glass frost)
        assert_eq!(&of("{}", true)[..2], &[1.0, 1.15]);
        assert_eq!((of("{}", true)[5], of("{}", true)[7], of("{}", false)[5]), (0.34, 0.0, 0.26));
        assert_eq!(of(r#"{"glass":{"frost":1}}"#, true)[0], 14.0);
        // (tinted, more contrast, less transparency: the words always read)
        let tinted = of(r#"{"glass":{"material":"tinted"}}"#, true);
        assert!(tinted[7] > 0.01 && tinted[0] >= 5.0);
        assert!(of(r#"{"a11y":{"contrast":true}}"#, true)[7] < tinted[7]);
        assert_eq!(of(r#"{"a11y":{"solid":true}}"#, true)[5], 0.55);
        assert!(of(r#"{"glass":{"material":"tinted"}}"#, false)[7] > 0.3);
    }
    #[test]
    fn nothing_is_offered_until_it_is() {
        assert_eq!(super::kind(), super::Kind::None);
        super::show(Some([0.0; 8]));
    }
}
