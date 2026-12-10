//! The screens off and on again through wlr-output-power-management (DriftWM, sway and other
//! wlroots-style compositors: the ones with no command of their own for it). A connection of its
//! own on a thread, each screen set, then closed.

use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::output_power_management::v1::client::{zwlr_output_power_manager_v1 as mgr, zwlr_output_power_v1 as power};

#[derive(Default)]
struct S { manager: Option<mgr::ZwlrOutputPowerManagerV1>, outputs: Vec<wl_output::WlOutput> }

impl Dispatch<wl_registry::WlRegistry, ()> for S {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "zwlr_output_power_manager_v1" => s.manager = Some(r.bind(name, version.min(1), qh, ())),
                "wl_output" => s.outputs.push(r.bind(name, version.min(4), qh, ())),
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for S {
    fn event(_: &mut Self, _: &wl_output::WlOutput, _: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<mgr::ZwlrOutputPowerManagerV1, ()> for S {
    fn event(_: &mut Self, _: &mgr::ZwlrOutputPowerManagerV1, _: mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<power::ZwlrOutputPowerV1, ()> for S {
    fn event(_: &mut Self, _: &power::ZwlrOutputPowerV1, _: power::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// every screen off (`false`) or on; false back: the compositor has no such protocol
pub fn set(on: bool) -> bool {
    let Ok(conn) = Connection::connect_to_env() else { return false };
    let mut q = conn.new_event_queue();
    let qh = q.handle();
    let _reg = conn.display().get_registry(&qh, ());
    let mut s = S::default();
    if q.roundtrip(&mut s).is_err() || q.roundtrip(&mut s).is_err() { return false; }
    let Some(m) = s.manager.clone() else { return false };
    let mode = if on { power::Mode::On } else { power::Mode::Off };
    let made: Vec<power::ZwlrOutputPowerV1> = s.outputs.iter().map(|o| { let p = m.get_output_power(o, &qh, ()); p.set_mode(mode); p }).collect();
    let ok = q.roundtrip(&mut s).is_ok();
    for p in made { p.destroy(); }
    m.destroy();
    let _ = conn.flush();
    ok
}

/// `set` on a thread (the main loop doesn't wait for it)
pub fn screens(on: bool) { std::thread::spawn(move || { let _ = set(on); }); }

#[cfg(test)]
mod tests {
    /// WAYLAND_DISPLAY=<a nested test session> cargo test --release -- --ignored outpower_live
    #[test]
    #[ignore]
    fn outpower_live() {
        if std::env::var_os("MONOLITH_TEST_OUTPOWER").is_none() { return; }
        assert!(super::set(false));
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(super::set(true));
    }
}
