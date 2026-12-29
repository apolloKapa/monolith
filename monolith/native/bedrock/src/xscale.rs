//! X11 apps on a scaled screen. Xwayland is told a screen's size in points, so on a 2560x1600
//! screen at 150 % a game saw a 1707x1067 screen, drew at that and was stretched: blurred, and
//! with no way to pick the screen's own resolution. With "Real size for games and X11 apps"
//! (Settings → Display) Xwayland counts in the screen's own pixels: a game sees 2560x1600.
//!
//! One scale for the whole X11 server: the biggest of the screens'. X11 apps are then one pixel
//! to one on that screen, and what they're told about the scale (Xft.dpi, Xcursor.size: the X11
//! way, read by GTK, Qt, Wine and the pointer's library when an app starts) lets them draw their
//! text as big as before. An app that reads neither is small: that's the price, and why it's a
//! switch.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::wrapper::ConnectionExt as _;

/// the scale X11 apps are counted at: the biggest of the screens' when the switch is on (never
/// under 1: a screen made smaller than itself stays as it is), 1 when it's off
pub fn wanted(on: bool, screens: impl Iterator<Item = f64>) -> f64 {
    if !on { return 1.0; }
    let k = screens.filter(|k| k.is_finite()).fold(1.0f64, f64::max);
    // (in 120ths, as Wayland's own fractions are: 1.5 is 1.5 and not 1.4999)
    ((k * 120.0).round() / 120.0).clamp(1.0, 8.0)
}

/// the X resources with the scale's two lines in place of any there were (`k` 1: none of ours)
pub fn merged(old: &str, k: f64, pointer: u32) -> String {
    let mut out: String = old.lines().filter(|l| { let l = l.trim_start(); !l.starts_with("Xft.dpi:") && !l.starts_with("Xcursor.size:") }).map(|l| format!("{l}\n")).collect();
    if k > 1.0 {
        out.push_str(&format!("Xft.dpi:\t{}\nXcursor.size:\t{}\n", (96.0 * k).round() as u32, (pointer as f64 * k).round() as u32));
    }
    out
}

/// X11 apps told the scale, on a thread of its own (Xwayland answers through Bedrock's own loop:
/// asked from there, each would wait for the other)
pub fn tell(display: u32, k: f64, pointer: u32) {
    let _ = std::thread::Builder::new().name("x11-scale".into()).spawn(move || {
        if let Err(e) = told(display, k, pointer) {
            tracing::warn!("X11 apps not told the scale: {e}");
        }
    });
}

fn told(display: u32, k: f64, pointer: u32) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::rust_connection::RustConnection::connect(Some(&format!(":{display}")))?;
    let root = conn.setup().roots[screen].root;
    let old = conn.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 20)?.reply()?;
    let old = String::from_utf8_lossy(&old.value).into_owned();
    let new = merged(&old, k, pointer);
    if new != old {
        conn.change_property8(PropMode::REPLACE, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, new.as_bytes())?;
    }
    conn.sync()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_or_unscaled_is_one() {
        assert_eq!(wanted(false, [1.5, 2.0].into_iter()), 1.0);
        assert_eq!(wanted(true, [1.0, 1.0].into_iter()), 1.0);
        assert_eq!(wanted(true, std::iter::empty()), 1.0);
        // (a screen at 75 %: X11 apps aren't made bigger than their pixels)
        assert_eq!(wanted(true, [0.75].into_iter()), 1.0);
    }

    #[test]
    fn the_biggest_screen_counts() {
        assert_eq!(wanted(true, [1.0, 1.5].into_iter()), 1.5);
        assert_eq!(wanted(true, [2.0, 1.25].into_iter()), 2.0);
        // (Wayland's own fractions, in 120ths)
        assert_eq!(wanted(true, [1.4999999].into_iter()), 1.5);
        assert_eq!(wanted(true, [f64::NAN, 1.25].into_iter()), 1.25);
        // (a 2560x1600 screen at 150 %: 1707 points wide, and 2560 of the X11 server's pixels)
        let k = wanted(true, [1.5].into_iter());
        assert_eq!((2560.0f64 / 1.5 * k).round() as i32, 2560);
    }

    #[test]
    fn the_resources_keep_what_isnt_ours() {
        let old = "Xft.antialias:\t1\nXft.dpi:\t96\n*background: black\nXcursor.size: 24\n";
        assert_eq!(merged(old, 1.5, 24), "Xft.antialias:\t1\n*background: black\nXft.dpi:\t144\nXcursor.size:\t36\n");
        // (back to 1: ours go, the rest stays)
        assert_eq!(merged("Xft.antialias:\t1\nXft.dpi:\t144\nXcursor.size:\t36\n", 1.0, 24), "Xft.antialias:\t1\n");
        assert_eq!(merged("", 2.0, 24), "Xft.dpi:\t192\nXcursor.size:\t48\n");
        assert_eq!(merged("", 1.0, 24), "");
    }
}
