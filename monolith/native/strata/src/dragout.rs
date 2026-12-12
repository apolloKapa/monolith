//! Files dragged out of the window into other apps (Wayland). winit can't start a drag, so this
//! does it on the same connection with an event queue of its own: its own wl_pointer (on the same
//! seat) hears the button presses, whose serial the compositor wants; a wl_data_source offers the
//! files (text/uri-list, and their paths as text); start_drag hands the drag to the compositor
//! from Strata's surface while the button is still held. The queue is gone through on the main
//! thread each frame (winit reads the socket; a thread of its own waiting on it missed events
//! winit had read first), and frames keep coming while a drag is out, so the files are handed over.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::WlDataOffer;
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};

const KINDS: [&str; 4] = ["text/uri-list", "text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

#[derive(Clone, Default)]
struct Shared {
    /// the last button press's serial (0: none yet)
    serial: Arc<AtomicU32>,
    files: Arc<Mutex<Vec<PathBuf>>>,
    /// a drag out is going on
    active: Arc<AtomicBool>,
}

pub struct DragOut {
    conn: Connection,
    qh: QueueHandle<Shared>,
    surface: WlSurface,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    _pointer: WlPointer,
    queue: Mutex<EventQueue<Shared>>,
    sh: Shared,
}

impl DragOut {
    /// set up on Strata's own Wayland connection (`display`: its wl_display, `surface`: the
    /// window's wl_surface). None: not on Wayland, or the compositor can't drag
    pub fn new(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> Option<DragOut> {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<Shared>(&conn).ok()?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=7, ()).ok()?;
        let manager: WlDataDeviceManager = globals.bind(&qh, 3..=3, ()).ok()?;
        let pointer = seat.get_pointer(&qh, ());
        let device = manager.get_data_device(&seat, &qh, ());
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, id).ok()?;
        Some(DragOut { conn, qh, surface, manager, device, _pointer: pointer, queue: Mutex::new(queue), sh: Shared::default() })
    }

    /// what came for it since: each frame (the socket itself is read by winit)
    pub fn pump(&self) {
        let mut st = self.sh.clone();
        if let Ok(mut q) = self.queue.lock() {
            let _ = q.dispatch_pending(&mut st);
            let _ = self.conn.flush();
        }
    }

    /// these files dragged on into the other apps (the button still held). False: no press to
    /// start from
    pub fn start(&self, files: Vec<PathBuf>) -> bool {
        self.pump();
        let serial = self.sh.serial.load(Ordering::Relaxed);
        if serial == 0 || files.is_empty() {
            return false;
        }
        *self.sh.files.lock().unwrap() = files;
        let source = self.manager.create_data_source(&self.qh, ());
        for k in KINDS {
            source.offer(k.into());
        }
        source.set_actions(DndAction::Copy | DndAction::Move);
        self.device.start_drag(Some(&source), &self.surface, None, serial);
        self.sh.active.store(true, Ordering::Relaxed);
        let _ = self.conn.flush();
        true
    }

    pub fn active(&self) -> bool {
        self.sh.active.load(Ordering::Relaxed)
    }
}

/// what is given for a kind asked for: file:// addresses for text/uri-list, else the paths
pub fn payload(kind: &str, files: &[PathBuf]) -> String {
    if kind == "text/uri-list" {
        files.iter().map(|p| format!("{}\r\n", crate::util::uri_of(p))).collect()
    } else {
        files.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Shared {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSeat, ()> for Shared {
    fn event(_: &mut Self, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDeviceManager, ()> for Shared {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlPointer, ()> for Shared {
    fn event(st: &mut Self, _: &WlPointer, ev: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_pointer::Event::Button { serial, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } = ev {
            st.serial.store(serial, Ordering::Relaxed);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Shared {
    fn event(_: &mut Self, _: &WlDataDevice, ev: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // (what others offer is winit's business: these copies are let go at once)
        match ev {
            wl_data_device::Event::Enter { id: Some(o), .. } | wl_data_device::Event::Selection { id: Some(o) } => o.destroy(),
            _ => {}
        }
    }

    event_created_child!(Shared, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for Shared {
    fn event(_: &mut Self, _: &WlDataOffer, _: <WlDataOffer as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataSource, ()> for Shared {
    fn event(st: &mut Self, source: &WlDataSource, ev: wl_data_source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            wl_data_source::Event::Send { mime_type, fd } => {
                let text = payload(&mime_type, &st.files.lock().unwrap());
                let mut f = std::fs::File::from(fd);
                let _ = f.write_all(text.as_bytes());
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                source.destroy();
                st.active.store(false, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_handed_over() {
        let f = vec![PathBuf::from("/home/me/a b.txt"), PathBuf::from("/tmp/c")];
        assert_eq!(payload("text/uri-list", &f), "file:///home/me/a%20b.txt\r\nfile:///tmp/c\r\n");
        assert_eq!(payload("text/plain", &f), "/home/me/a b.txt\n/tmp/c");
    }
}
