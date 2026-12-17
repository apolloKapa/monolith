//! The picking window made a child of the window that asked for it (xdg-foreign): the compositor
//! puts it on top of that one, as a dialog, as it does with the app's own.

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::foreign::zv2::client::{zxdg_imported_v2::ZxdgImportedV2, zxdg_importer_v2::ZxdgImporterV2};

struct Quiet;

macro_rules! quiet {
    ($($t:ty => $d:ty),*) => { $(impl Dispatch<$t, $d> for Quiet {
        fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &$d, _: &Connection, _: &QueueHandle<Self>) {}
    })* };
}
quiet!(WlRegistry => GlobalListContents, ZxdgImporterV2 => (), ZxdgImportedV2 => ());

/// `display`, `surface`: the window's wl_display and wl_surface; `parent`: as the portal has it,
/// "wayland:<handle>". Done before the window is first shown; nothing happens where it can't be
pub fn child_of(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void, parent: &str) -> Option<()> {
    let handle = parent.strip_prefix("wayland:").filter(|h| !h.is_empty() && h.len() < 200)?;
    let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
    let (globals, queue) = registry_queue_init::<Quiet>(&conn).ok()?;
    let qh = queue.handle();
    let importer: ZxdgImporterV2 = globals.bind(&qh, 1..=1, ()).ok()?;
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
    let surface = WlSurface::from_id(&conn, id).ok()?;
    let imported = importer.import_toplevel(handle.to_string(), &qh, ());
    imported.set_parent_of(&surface);
    conn.flush().ok()?;
    // (kept as long as the window is: let go of, it is nobody's child again)
    std::mem::forget((imported, importer, queue));
    Some(())
}
