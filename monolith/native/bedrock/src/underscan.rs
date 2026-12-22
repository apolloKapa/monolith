//! HDMI scaling for a TV that cuts the picture's edges off: the borders the graphics card puts
//! around it (its "underscan" settings: AMD's amdgpu and radeon, and nouveau have them), per
//! screen, from ~/.config/aquamarine/underscan, one line each:
//!     HDMI-A-1 48 27        (name, border across, border down, in pixels)
//! It's the file Monolith's patches for niri and Hyprland read, so what was set there holds here.
//! Read as a screen comes on, and again when Settings → Displays asks (`bedrock ipc underscan`).

use smithay::reexports::drm::control::{connector, property, Device};
use std::path::PathBuf;

/// what a screen can take and has now
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Borders {
    pub h: u64,
    pub v: u64,
    pub max_h: u64,
    pub max_v: u64,
}

fn file() -> Option<PathBuf> {
    let dir = match std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME").filter(|x| !x.is_empty())?).join(".config"),
    };
    Some(dir.join("aquamarine/underscan"))
}

/// a screen's borders in the file's text (none, or a line that can't be read: 0, 0)
fn wanted(text: &str, name: &str) -> (u64, u64) {
    let mut out = (0, 0);
    for l in text.lines() {
        let mut it = l.split_whitespace();
        if let (Some(n), Some(h), Some(v)) = (it.next(), it.next(), it.next()) {
            if n == name {
                out = (h.parse().unwrap_or(0), v.parse().unwrap_or(0));
            }
        }
    }
    out
}

/// the file's borders given to a screen, off when it has none there. None: this graphics driver
/// has no such setting. Only what differs is set
pub fn apply<D: Device>(dev: &D, con: connector::Handle, name: &str) -> Result<Option<Borders>, String> {
    let props = dev.get_properties(con).map_err(|e| e.to_string())?;
    let (mut on, mut h, mut v) = (None, None, None);
    for (handle, now) in props {
        let Ok(info) = dev.get_property(handle) else { continue };
        match info.name().to_bytes() {
            b"underscan" => on = Some((info, now)),
            b"underscan hborder" => h = Some((info, now)),
            b"underscan vborder" => v = Some((info, now)),
            _ => {}
        }
    }
    let (Some((on, on_now)), Some((h, h_now)), Some((v, v_now))) = (on, h, v) else { return Ok(None) };
    let property::ValueType::Enum(names) = on.value_type() else { return Ok(None) };
    let value = |want: &std::ffi::CStr| names.values().1.iter().find(|e| e.name() == want).map(|e| e.value());
    let (Some(yes), Some(no)) = (value(c"on"), value(c"off")) else { return Ok(None) };
    let most = |i: &property::Info| match i.value_type() {
        property::ValueType::UnsignedRange(_, hi) => hi,
        _ => 128,
    };
    let (want_h, want_v) = file().and_then(|p| std::fs::read_to_string(p).ok()).map_or((0, 0), |t| wanted(&t, name));
    let b = Borders { h: want_h.min(most(&h)), v: want_v.min(most(&v)), max_h: most(&h), max_v: most(&v) };
    let set = |i: &property::Info, now: u64, want: u64| if now == want { Ok(()) } else { dev.set_property(con, i.handle(), want).map_err(|e| e.to_string()) };
    set(&h, h_now, b.h)?;
    set(&v, v_now, b.v)?;
    set(&on, on_now, if b.h > 0 || b.v > 0 { yes } else { no })?;
    Ok(Some(b))
}

#[cfg(test)]
mod tests {
    use super::wanted;

    #[test]
    fn a_screen_s_borders_are_its_own_line() {
        let t = "DP-1 10 6\nHDMI-A-1 48 27\n\nHDMI-A-2 x 5\nbroken 3\n";
        assert_eq!(wanted(t, "HDMI-A-1"), (48, 27));
        assert_eq!(wanted(t, "DP-1"), (10, 6));
        assert_eq!(wanted(t, "HDMI-A"), (0, 0));
        assert_eq!(wanted(t, "HDMI-A-2"), (0, 5));
        assert_eq!(wanted(t, "broken"), (0, 0));
        assert_eq!(wanted("", "HDMI-A-1"), (0, 0));
        assert_eq!(wanted("HDMI-A-1 -4 99999999999999999999999", "HDMI-A-1"), (0, 0));
    }
}
