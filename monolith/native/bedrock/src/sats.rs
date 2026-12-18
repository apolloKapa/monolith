//! A game's little windows: the ones it keeps round its own by itself (a health bar, a frame,
//! pop-ups over the picture), each often a program of its own. They ask to be kept over the
//! others and never to be given the keys. They stand where the game puts them, over its window
//! (a fullscreen one too), on its workspace only, and aren't in the taskbar or Alt+Tab. Treated
//! as ordinary windows they opened in the middle of the screen, behind the game, and some took
//! the keys from it.

use crate::shell::WindowElement;
use crate::state::{AnvilState, Backend};
use crate::wm::win_id;
use smithay::{utils::IsAlive, xwayland::X11Surface};

/// what tells whose window it is: its program, the programs that started it, its Wine prefix
struct Whose {
    pid: u32,
    above: Vec<u32>,
    prefix: Option<String>,
}

fn parent(pid: u32) -> Option<u32> {
    let t = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // (the name, in brackets, may hold anything: what comes after the last one)
    t.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok().filter(|p| *p > 1)
}

/// the Wine prefix a program runs in (None: not a Wine one)
fn prefix(pid: u32) -> Option<String> {
    let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let var = |k: &str| env.split(|b| *b == 0).find_map(|l| l.strip_prefix(k.as_bytes())).map(|v| String::from_utf8_lossy(v).trim_end_matches('/').to_string());
    if let Some(p) = var("WINEPREFIX=").filter(|p| !p.is_empty()) {
        // (set for native programs too, by some launchers: only one that really is Wine)
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        return exe.to_string_lossy().contains("wine").then_some(p);
    }
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    exe.file_name()?.to_string_lossy().starts_with("wine").then(|| format!("{}/.wine", var("HOME=").unwrap_or_default()))
}

fn whose(x: &X11Surface) -> &Whose {
    x.user_data().insert_if_missing_threadsafe(|| {
        // (X's own answer first: what a window says of itself may be a number of a container's)
        let pid = x.get_client_pid().ok().filter(|p| *p > 0).or_else(|| x.pid()).unwrap_or(0);
        let mut above = Vec::new();
        let mut at = pid;
        while let Some(p) = (above.len() < 8 && at > 1).then(|| parent(at)).flatten() {
            above.push(p);
            at = p;
        }
        Whose { pid, above, prefix: prefix(pid) }
    });
    x.user_data().get::<Whose>().expect("just put there")
}

/// how near a relation of `b` the window `a` is (None: none): the same program, the same Wine
/// prefix, the same class, started by it
pub fn kin(a: &X11Surface, b: &X11Surface) -> Option<usize> {
    let (p, q) = (whose(a), whose(b));
    if p.pid > 0 && p.pid == q.pid {
        return Some(0);
    }
    if p.prefix.is_some() && p.prefix == q.prefix {
        return Some(1);
    }
    if !a.class().is_empty() && a.class() == b.class() {
        return Some(2);
    }
    p.above.iter().position(|x| *x == q.pid).map(|i| 3 + i)
}

/// kept over the others, with no frame of its own, and nobody's dialog
pub fn floats_free(x: &X11Surface) -> bool {
    !x.is_override_redirect() && x.is_above() && x.is_decorated() && !x.is_fullscreen() && x.is_transient_for().is_none()
}

impl<B: Backend> AnvilState<B> {
    /// the window it's kept round: the nearest relation's, the one with the keys first, then the
    /// biggest
    pub fn sat_main(&self, x: &X11Surface) -> Option<u64> {
        self.wm
            .windows
            .iter()
            .filter(|(id, _)| !self.wm.closing.contains_key(id))
            .filter_map(|(id, w)| {
                let o = w.0.x11_surface().filter(|o| *o != x && o.alive() && !o.is_above())?;
                let g = o.geometry().size;
                Some((kin(x, o)?, self.wm.focused != Some(*id), -(g.w as i64 * g.h as i64), *id))
            })
            .min()
            .map(|b| b.3)
    }

    pub fn is_sat(&self, w: &WindowElement) -> bool {
        self.wm.sats.iter().any(|(s, _)| s == w)
    }

    /// a new window: one of these, not the layout's?
    pub fn sat_add(&mut self, w: &WindowElement) -> bool {
        let Some(x) = w.0.x11_surface().cloned() else { return false };
        if !floats_free(&x) || !x.refuses_keys() {
            return false;
        }
        let Some(main) = self.sat_main(&x) else { return false };
        tracing::info!("{}: kept where it puts itself, over its app's window, without the keys", x.class());
        let geo = x.geometry();
        let _ = x.configure(geo);
        self.wm.sats.push((w.clone(), main));
        self.sats_sync();
        self.menus_over_full();
        self.restack();
        crate::redraw::dirty();
        true
    }

    /// a window shown already says only now that it's one of these: out of the layout, and the
    /// keys it took back to the window it's kept round
    pub fn sat_turned(&mut self, x: &X11Surface) {
        let Some((id, w)) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(x)).map(|(i, w)| (*i, w.clone())) else { return };
        if !floats_free(x) {
            self.relayout();
            self.restack();
            return;
        }
        let Some(main) = self.sat_main(x) else { return };
        if !x.refuses_keys() {
            // (kept over the others, but it may have the keys)
            if let Some(win) = self.wm.win_mut(id) {
                win.floating = true;
            }
            self.relayout();
            self.restack();
            return;
        }
        // (where it said it wanted to be, not where the layout had put it)
        let at = self.wm.asked_at.remove(&id);
        let had = self.wm.focused == Some(id);
        let ms = std::mem::take(&mut self.wm.close_ms);
        self.wm_remove(&w);
        self.wm.close_ms = ms;
        w.set_border(0, self.wm.inactive_color);
        w.set_radius(0.0);
        if let Some(at) = at {
            let mut g = x.geometry();
            g.loc = at;
            let _ = x.configure(g);
        }
        if !self.sat_add(&w) {
            self.wm_add(w);
            return;
        }
        if had {
            self.wm_focus(Some(main));
        }
    }

    /// shown while the window it's kept round is on its screen, gone with it when not; that one
    /// closed: kept round another of its app's, or shown by itself
    pub fn sats_sync(&mut self) {
        if self.wm.sats.is_empty() {
            return;
        }
        let mut sats = std::mem::take(&mut self.wm.sats);
        sats.retain(|(w, _)| w.alive());
        for (w, main) in sats.iter_mut() {
            let Some(x) = w.0.x11_surface().cloned() else { continue };
            if !self.wm.windows.contains_key(main) {
                *main = self.sat_main(&x).unwrap_or(0);
            }
            let m = self.wm.windows.get(main);
            let shown = match m {
                Some(m) => self.space.element_location(m).is_some() && !self.wm.leaving.contains(main) && !self.wm.win(*main).is_some_and(|x| x.minimized),
                None => true,
            };
            let there = self.space.element_location(w).is_some();
            if shown && !there {
                self.space.map_element(w.clone(), x.geometry().loc, false);
            } else if !shown && there {
                self.space.unmap_elem(w);
            }
        }
        self.wm.sats = sats;
    }

    /// it moves or resizes itself: let it
    pub fn sat_moves(&mut self, x: &X11Surface, at: (Option<i32>, Option<i32>), size: (Option<u32>, Option<u32>)) -> bool {
        let Some(w) = self.wm.sats.iter().find(|(w, _)| w.0.x11_surface() == Some(x)).map(|s| s.0.clone()) else { return false };
        let was = x.geometry();
        let mut g = was;
        g.loc.x = at.0.unwrap_or(g.loc.x);
        g.loc.y = at.1.unwrap_or(g.loc.y);
        g.size.w = size.0.map_or(g.size.w, |v| v as i32).max(1);
        g.size.h = size.1.map_or(g.size.h, |v| v as i32).max(1);
        let _ = x.configure(g);
        if g.loc != was.loc && self.space.element_location(&w).is_some() {
            self.space.map_element(w, g.loc, false);
            self.restack();
            crate::redraw::dirty();
        }
        true
    }

    /// gone
    pub fn sat_remove(&mut self, x: &X11Surface) -> bool {
        let Some(i) = self.wm.sats.iter().position(|(w, _)| w.0.x11_surface() == Some(x)) else { return false };
        let (w, _) = self.wm.sats.remove(i);
        self.space.unmap_elem(&w);
        crate::redraw::dirty();
        true
    }
}
