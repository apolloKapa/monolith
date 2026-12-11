//! Minimising a window the way a taskbar does on wlroots desktops (wlr-foreign-toplevel-management):
//! mango has no command of its own for it, only this. A short connection of its own, on the
//! caller's thread: the windows listed, the one asked for found by its app id and title, then
//! minimised or brought back

use wayland_client::{event_created_child, globals::{registry_queue_init, GlobalListContents}, protocol::wl_registry, Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1},
};

#[derive(Default)]
struct Top { h: Option<ZwlrForeignToplevelHandleV1>, app: String, title: String, minimized: bool, activated: bool }

#[derive(Default)]
struct St { tops: Vec<Top> }

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for St {
    fn event(st: &mut Self, _: &ZwlrForeignToplevelManagerV1, e: manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let manager::Event::Toplevel { toplevel } = e { st.tops.push(Top { h: Some(toplevel), ..Default::default() }); }
    }
    event_created_child!(St, ZwlrForeignToplevelManagerV1, [manager::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ())]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for St {
    fn event(st: &mut Self, h: &ZwlrForeignToplevelHandleV1, e: handle::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(t) = st.tops.iter_mut().find(|t| t.h.as_ref().is_some_and(|x| x.id() == h.id())) else { return };
        match e {
            handle::Event::Title { title } => t.title = title,
            handle::Event::AppId { app_id } => t.app = app_id,
            handle::Event::State { state } => {
                let s: Vec<u32> = state.chunks_exact(4).map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]])).collect();
                t.minimized = s.contains(&(handle::State::Minimized as u32));
                t.activated = s.contains(&(handle::State::Activated as u32));
            }
            handle::Event::Closed => t.h = None,
            _ => {}
        }
    }
}

/// the window of `app` titled `title` minimised (true) or brought back (false). True: it was found
/// and asked. The title picks between an app's windows; when none has it, the one in front (to
/// minimise) or a minimised one (to bring back)
pub fn set_minimized(app: &str, title: &str, min: bool) -> bool {
    let Ok(conn) = Connection::connect_to_env() else { return false };
    let Ok((globals, mut q)) = registry_queue_init::<St>(&conn) else { return false };
    let qh = q.handle();
    let Ok(mgr) = globals.bind::<ZwlrForeignToplevelManagerV1, St, ()>(&qh, 1..=3, ()) else { return false };
    let mut st = St::default();
    // (the list, then each one's details)
    for _ in 0..2 { if q.roundtrip(&mut st).is_err() { return false; } }
    let same = |t: &&Top| t.h.is_some() && t.app.eq_ignore_ascii_case(app);
    // (to minimise: the one in front first, among ones with the title (two terminals both titled
    // "~"); to bring back, a minimised one with it)
    let pick = (if min { st.tops.iter().filter(same).find(|t| t.title == title && t.activated && !t.minimized) } else { None })
        .or_else(|| st.tops.iter().filter(same).find(|t| t.title == title && t.minimized != min))
        .or_else(|| st.tops.iter().filter(same).find(|t| if min { t.activated && !t.minimized } else { t.minimized }));
    let done = match pick.and_then(|t| t.h.as_ref()) {
        Some(h) => { if min { h.set_minimized(); } else { h.unset_minimized(); } true }
        None => false,
    };
    mgr.stop();
    let _ = q.roundtrip(&mut st);
    done
}
