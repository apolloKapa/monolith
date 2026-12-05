//! Hyprland: while a Monolith menu is open, the mouse bindings that drag or resize windows (Super
//! + left / right button, or whatever yours are) are switched off, and put back as they were when
//! it closes (the shell's core/HyprMouse). Hyprland hands those to the window under the pointer
//! even when a menu is over it, so Super + click on a menu grabbed the window behind instead.
//! It reads the live bindings each time, and remembers what it switched off (hypr.mouseHeld), so a
//! shell that stops mid-menu puts them back when it starts again.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Bind { pub mods: u64, pub key: String, pub what: String }

#[derive(Default)]
pub struct HyprMouse {
    pub held: Vec<Bind>,
    lua: bool,
    /// put back a moment ago: looked at again then, put back once more if missing (a few times)
    expect: Vec<Bind>,
    check_at: Option<Instant>,
    tries: u32,
    started: Option<Instant>,
    restored_left: bool,
}

/// Hyprland's modifier mask as the keys its config takes
fn keys_for(mask: u64, key: &str) -> Vec<String> {
    let mut m = Vec::new();
    if mask & 64 != 0 { m.push("SUPER".to_string()); }
    if mask & 4 != 0 { m.push("CTRL".into()); }
    if mask & 8 != 0 { m.push("ALT".into()); }
    if mask & 1 != 0 { m.push("SHIFT".into()); }
    m.push(key.into());
    m
}

fn hyprctl(args: &[&str]) { let _ = std::process::Command::new("hyprctl").args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); }

/// the bindings written down as switched off by a menu (hypr.mouseHeld); whether those were Lua
fn left() -> (Vec<Bind>, bool) {
    let left = crate::settings::get("hypr.mouseHeld");
    let l: Vec<Bind> = left.as_array().into_iter().flatten().filter_map(|b| Some(Bind { mods: b["mods"].as_u64()?, key: b["key"].as_str()?.into(), what: b["what"].as_str()?.into() })).collect();
    (l, left[0]["lua"].as_bool() != Some(false))
}

/// the mouse bindings that move or resize windows (left / right button); whether the config is Lua
fn read() -> (Vec<Bind>, bool) {
    let out = std::process::Command::new("hyprctl").args(["binds", "-j"]).output().map(|o| o.stdout).unwrap_or_default();
    let v: Value = serde_json::from_slice(&out).unwrap_or_default();
    let mut l: Vec<Bind> = Vec::new();
    let mut lua = false;
    for b in v.as_array().into_iter().flatten() {
        let key = b["key"].as_str().unwrap_or("");
        let disp = b["dispatcher"].as_str().unwrap_or("");
        if disp.starts_with("HL.") { lua = true; }
        if b["mouse"].as_bool() != Some(true) || (key != "mouse:272" && key != "mouse:273") { continue; }
        let d = format!("{disp} {}", b["arg"].as_str().unwrap_or("")).to_lowercase();
        let what = if d.contains("resize") { "resize" } else if d.contains("move") || d.contains("drag") { "move" } else { continue };
        let mods = b["modmask"].as_u64().unwrap_or(0);
        if !l.iter().any(|x| x.mods == mods && x.key == key) { l.push(Bind { mods, key: key.into(), what: what.into() }); }
    }
    (l, lua)
}

impl HyprMouse {
    /// `wanted`: a menu is open. Called often: does something only when that changes (or to check)
    pub fn tick(&mut self, wanted: bool) {
        let started = *self.started.get_or_insert_with(Instant::now);
        // (what a shell that stopped mid-menu left switched off: back, a moment after start)
        // (not while a menu is open: a shell restarted from Settings opens it again at once, and
        // looking only then left them off for good; it waits for the first moment none is open)
        if !self.restored_left && !wanted && started.elapsed() > Duration::from_millis(2500) {
            self.restored_left = true;
            if self.held.is_empty() {
                let (l, lua) = left();
                if !l.is_empty() { self.lua = lua; self.held = l; self.restore(); }
            }
        }
        if wanted && self.held.is_empty() {
            let (l, lua) = read();
            if l.is_empty() {
                // (none there to switch off, but the ones a menu switched off before are written
                // down: still off from then. Taken as this menu's, so closing it puts them back)
                let (l, lua) = left();
                if !l.is_empty() { self.lua = lua; self.held = l; }
                return;
            }
            self.lua = lua;
            crate::settings::write("hypr.mouseHeld", Value::Array(l.iter().map(|b| json!({ "mods": b.mods, "key": b.key, "what": b.what, "lua": lua })).collect()));
            for b in &l {
                let k = keys_for(b.mods, &b.key);
                if lua { hyprctl(&["eval", &format!("hl.unbind({})", serde_json::to_string(&k.join(" + ")).unwrap_or_default())]); }
                else { hyprctl(&["keyword", "unbind", &format!("{},{}", k[..k.len() - 1].join(" "), b.key)]); }
            }
            self.held = l;
        } else if !wanted && !self.held.is_empty() {
            self.restore();
        }
        // (a moment after putting them back: are they really there?)
        if !wanted && self.held.is_empty() && self.check_at.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            self.check_at = None;
            let (have, _) = read();
            let missing: Vec<Bind> = self.expect.iter().filter(|b| !have.iter().any(|h| h.mods == b.mods && h.key == b.key)).cloned().collect();
            if missing.is_empty() { self.expect.clear(); self.tries = 0; return; }
            self.tries += 1;
            if self.tries > 3 { self.expect.clear(); self.tries = 0; return; }
            self.held = missing;
            self.restore();
        }
    }

    /// Hyprland read its config again: every binding in it is back, the ones switched off for the
    /// menu that's open too (Super + drag on that menu then took the window behind it, as long as
    /// the menu stayed open; a setting changed in Settings is enough to make Hyprland read it).
    /// Off again while a menu is open; with none open they're back as they should be
    pub fn reloaded(&mut self, wanted: bool) {
        if self.held.is_empty() { return; }
        self.held.clear();
        if wanted { self.tick(true); } else { crate::settings::write("hypr.mouseHeld", Value::Array(Vec::new())); }
    }

    /// each one cleared and put back in one command, in that order (as two, they could run the
    /// other way round and the binding ended up cleared for good)
    fn restore(&mut self) {
        for b in &self.held {
            let k = keys_for(b.mods, &b.key);
            if self.lua {
                let keys = serde_json::to_string(&k.join(" + ")).unwrap_or_default();
                let disp = if b.what == "resize" { "hl.dsp.window.resize()" } else { "hl.dsp.window.drag()" };
                hyprctl(&["eval", &format!("hl.unbind({keys}); hl.bind({keys}, {disp}, {{ mouse = true }})")]);
            } else {
                let mods = k[..k.len() - 1].join(" ");
                hyprctl(&["keyword", "unbind", &format!("{mods},{}", b.key)]);
                hyprctl(&["keyword", "bindm", &format!("{mods},{},{}", b.key, if b.what == "resize" { "resizewindow" } else { "movewindow" })]);
            }
        }
        self.expect = std::mem::take(&mut self.held);
        crate::settings::write("hypr.mouseHeld", Value::Array(Vec::new()));
        self.check_at = Some(Instant::now());
    }
}
