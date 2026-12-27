//! Desktop mode on Hyprland (the Hyprland half of the shell's core/Desk.qml), sent to Hyprland as
//! Lua (`hyprctl eval`) while Desktop mode is on:
//! - title bars on every window (the hyprbars plugin, built by scripts/hyprbars.sh for this
//!   Hyprland the first time they're wanted and again after Hyprland changes, loaded once): the theme's colours, minimise / maximise / close on the right, a
//!   double click maximising; apps that draw their own bar left without (desktop.noBar);
//! - a rule that floats every window as it opens; an app's own minimise sending it to the
//!   minimised workspace (never shown: hidden at once, a window focused from it comes back);
//!   fullscreen left back to maximised when it was (Electron apps asked for the opposite);
//! - each app's window size, remembered (desktop.sizes) and given back when it opens again;
//! - KDE-like windows (scripts/desk-windows.lua): snapping, tiling by dragging to an edge with an
//!   outline, a right click on a title bar for its menu (both drawn here, called back through
//!   `monolith-bar msg desk …`).
//! - Show desktop (the taskbar's button, `monolith desk show`). No key is bound or changed by
//!   Desktop mode: every shortcut is the same in it as out of it.
//! A config reload forgets what was sent at runtime: it's sent again then.
//!
//! A Hyprland that reads the older hyprland.conf (any before 0.55, and later ones without a
//! hyprland.lua) has no `eval`: all of this was refused without a word, so Desktop mode there was a
//! taskbar and nothing else. `mod conf` does it with `keyword` and `dispatch` instead: floating,
//! title bars, sizes, minimising, Show desktop. Not there: tiling by dragging to an edge, and the
//! menu on a title bar's right click (they need Lua).

use serde_json::Value;

pub const MIN: &str = "monolith-min";

const NO_BAR_DEFAULT: &[&str] = &["firefox", "librewolf", "zen", "brave-browser", "chromium", "google-chrome", "vivaldi-stable", "org.gnome.*", "*discord*", "*vesktop*", "code", "codium", "*vscodium*", "obsidian"];

fn hyprctl_eval(lua: &str) {
    // (waited for, off to the side: each one left behind stayed as a dead process until the shell ended)
    if let Ok(mut c) = std::process::Command::new("hyprctl").args(["eval", lua]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        std::thread::spawn(move || { let _ = c.wait(); });
    }
}
fn q(s: &str) -> String { serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()) }

/// a colour as Hyprland's rgba(rrggbbaa)
fn hex(c: tiny_skia::Color) -> String {
    let h = |x: f32| format!("{:02x}", (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("rgba({}{}{}{})", h(c.red()), h(c.green()), h(c.blue()), h(c.alpha()))
}
fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha(a.clamp(0.0, 1.0)); x }

/// the windows that opened floating by Desktop mode's rule
static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[derive(Default)]
pub struct HyprDesk {
    /// what was last sent (so it's sent once per change)
    sent: String,
    bars_loaded: bool,
    /// the title bars' plugin wouldn't load into this Hyprland: not asked for again
    bars_failed: bool,
    last_sizes: Option<std::time::Instant>,
    /// Desktop mode as it was at the last sync (None: not synced yet this run), and the windows it
    /// floated as it came on (put back into their tiles as it goes off)
    was_on: Option<bool>,
    floated: Vec<String>,
    /// the older config: what's on now was sent since Hyprland last read its config
    conf_sent: bool,
}

/// Desktop mode's settings that matter here
pub struct Want { pub on: bool, pub floating: bool, pub titlebars: bool, pub no_bar: Vec<String>, pub sizes: Vec<(String, u64, u64)>, pub double_ms: u64 }

pub fn want(v: &Value) -> Want {
    let d = &v["desktop"];
    let mut no_bar: Vec<String> = d["noBar"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| NO_BAR_DEFAULT.iter().map(|s| s.to_string()).collect());
    // (Vesktop with its system title bar gets ours)
    let home = std::env::var("HOME").unwrap_or_default();
    let vesktop_native = [format!("{home}/.config/vesktop/settings.json"), format!("{home}/.var/app/dev.vencord.Vesktop/config/vesktop/settings.json")].iter()
        .any(|f| std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|j| j["nativeTitleBar"].as_bool() == Some(true)));
    if vesktop_native { no_bar.retain(|x| !x.to_lowercase().contains("vesktop")); }
    let sizes = d["sizes"].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v[0].as_f64()? as u64, v[1].as_f64()? as u64))).collect()).unwrap_or_default();
    Want {
        on: d["enabled"].as_bool() == Some(true) && v["experimental"]["enabled"].as_bool() != Some(false),
        floating: d["floating"].as_bool() != Some(false),
        titlebars: d["titlebars"].as_bool() != Some(false),
        no_bar, sizes,
        double_ms: d["doubleClickMs"].as_u64().unwrap_or(300).clamp(100, 700),
    }
}

fn plugins_dir() -> String {
    format!("{}/monolith/plugins", std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{}/.local/share", std::env::var("HOME").unwrap_or_default())))
}

/// the title bars' plugin is built for the Hyprland that's running
pub fn bars_ready() -> bool {
    let built = std::fs::read_to_string(format!("{}/hyprbars.for", plugins_dir())).unwrap_or_default().trim().to_string();
    if built.is_empty() { return false; }
    // (it wouldn't load into the Hyprland that's running now: not again until Hyprland starts anew.
    // A plugin Hyprland refused stays in its memory for good, and what that one was built for is
    // what every later one is held against: a new build is refused too, until Hyprland restarts)
    if std::fs::read_to_string(format!("{}/hyprbars.failed", plugins_dir())).is_ok_and(|f| f.trim() == running()) { return false; }
    // (Hyprland built again from the same source against newer libraries takes no plugin made
    // before: what its headers said then, and say now)
    if let Ok(abi) = std::fs::read_to_string(format!("{}/hyprbars.abi", plugins_dir())) {
        let mut l = abi.lines();
        if let Some(now) = l.next().and_then(|p| std::fs::read_to_string(p).ok()) {
            let then: Vec<&str> = l.collect();
            let now: Vec<&str> = now.lines().filter(|x| x.contains("_VERSION ")).collect();
            if then != now { return false; }
        }
    }
    let v: Value = std::process::Command::new("hyprctl").args(["version", "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    v["commit"].as_str().is_some_and(|c| c == built)
}

/// The Hyprland that's installed, as a plugin has to match it: its commit and what its headers
/// say it was built against. One build is tried for each (`hyprbars.tried`): a build that fails
/// isn't started again every time the shell starts
fn build_id() -> String {
    let v: Value = std::process::Command::new("hyprctl").args(["version", "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    // (Debian and Ubuntu keep them in a folder for the processor. Not found, a build that failed for
    // want of them wasn't tried again once they were installed)
    let head = ["/usr/include/hyprland/src/version.h".to_string(), format!("/usr/include/{}-linux-gnu/hyprland/src/version.h", std::env::consts::ARCH)].iter().find_map(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let abi: Vec<&str> = head.lines().filter(|x| x.contains("_VERSION ")).collect();
    format!("{} {} {}", v["commit"].as_str().unwrap_or(""), abi.join(" "), BAR_FEATURES.join(" "))
}

/// what Monolith's own changes to the plugin add (hyprbars.sh writes those that fitted into
/// hyprbars.features): apps' own minimise buttons working
const BAR_FEATURES: &[&str] = &["minimize"];

/// the build there is from before one of them: built again (once), for the next login
fn bars_behind() -> bool {
    let f = std::fs::read_to_string(format!("{}/hyprbars.features", plugins_dir())).unwrap_or_default();
    BAR_FEATURES.iter().any(|x| !f.split_whitespace().any(|h| h == *x))
}

fn notice(title: &str, body: &str, warn: bool) {
    if let Ok(mut c) = std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", if warn { "dialog-warning" } else { "preferences-desktop" }, title, body]).spawn() {
        std::thread::spawn(move || { let _ = c.wait(); });
    }
}

/// The title bars built for this Hyprland, off to the side, when they're wanted and there are
/// none that fit: once for each Hyprland (a notice says so: it takes a minute). Done, the shell
/// is told (`msg desk bars`) and loads them. They used to be built only by a button in Settings:
/// Desktop mode without it simply had no title bars, and said nothing. `again`: the ones there
/// were refused by the Hyprland that's running, so they're built anew whatever was tried (once:
/// it's refused once in a session), for the next time Hyprland starts
fn build_bars(script: std::path::PathBuf, me: String, again: bool) { build_bars_as(script, me, again, false) }

/// `newer`: the ones there work and stay; these, with something new, are for the next login
fn build_bars_as(script: std::path::PathBuf, me: String, again: bool, newer: bool) {
    static BUILDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let id = build_id();
    let tried = format!("{}/hyprbars.tried", plugins_dir());
    if !again && std::fs::read_to_string(&tried).is_ok_and(|t| t.trim() == id.trim()) { return; }
    // (the plugin's source comes from GitHub: not with Internet lookups off (#70). Said once, and
    // built as soon as they're on again)
    if crate::net::off() {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) { notice("Title bars can't be built now", crate::i18n::tr("Their source comes from the internet, and Internet lookups are off (Settings → General)"), false); }
        return;
    }
    if BUILDING.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
    let _ = std::fs::create_dir_all(plugins_dir());
    let _ = std::fs::write(&tried, &id);
    if newer { notice("Updating title bars", "So apps' own minimise buttons work too: a minute or so, once. Log out and back in afterwards", false); }
    else if again { notice("Title bars come back when you log in again", "The Hyprland that's running has changed since they were built, and takes no others until it starts anew. They're being built again now: log out and back in, and windows get them", true); }
    else { notice("Setting up title bars", "Building them for this Hyprland: a minute or so, once. Windows get them when it's done", false); }
    std::thread::spawn(move || {
        let out = crate::net::script(&script).stdin(std::process::Stdio::null()).output();
        BUILDING.store(false, std::sync::atomic::Ordering::Relaxed);
        match out {
            Ok(o) if o.status.success() => {
                if newer {
                    // (built without it after all: the change doesn't fit this plugin version)
                    if !bars_behind() { notice("Title bars updated", "Log out and back in: apps' own minimise buttons work then", false); }
                    return;
                }
                let _ = std::process::Command::new(&me).args(["msg", "desk", "bars"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
            }
            Ok(o) => {
                // (what it said last: what's missing, or where the build stopped)
                let said = String::from_utf8_lossy(&o.stdout).lines().chain(String::from_utf8_lossy(&o.stderr).lines()).map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("").chars().take(160).collect::<String>();
                notice("Title bars couldn't be built", &format!("{said}\nSettings → Desktop → Desktop mode → Title bars on every window → Build shows all of it"), true);
            }
            Err(_) => {}
        }
    });
}

/// the Hyprland that's running, this very one
fn running() -> String { std::env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_default() }
fn bars_listed() -> bool {
    std::process::Command::new("hyprctl").args(["plugin", "list"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("hyprbars")).unwrap_or(false)
}

pub fn sizes_lua(sizes: &[(String, u64, u64)]) -> String {
    let parts: Vec<String> = sizes.iter().map(|(id, w, h)| format!("[{}] = {{ {w}, {h} }}", q(id))).collect();
    format!("MonolithDesk.sizes = {{ {} }};", parts.join(", "))
}

/// what a title bar button does, whole: the window under the pointer (the focused one when it's
/// there, else whichever's bar is under it) closed, maximised or minimised. Self-contained, as
/// `hyprctl eval` code goes with the next config reload
fn bar_act_lua(kind: &str) -> String {
    let what = match kind {
        "close" => "hl.dispatch(hl.dsp.window.close({ window = s }))".to_string(),
        "max" => "hl.dispatch(hl.dsp.window.fullscreen({ mode = \"maximized\", action = \"toggle\", window = s }))".to_string(),
        _ => format!("if MonolithDesk and MonolithDesk.minimizeWin then MonolithDesk.minimizeWin(s) else hl.dispatch(hl.dsp.window.move({{ workspace = \"special:{MIN}\", follow = false, window = s }})) end"),
    };
    format!("local c = hl.get_cursor_pos(); if not c then return end; local cx, cy = c.x or c[1], c.y or c[2]; \
local bh = tonumber((hl.get_config(\"plugin:hyprbars:bar_height\"))) or 34; \
local function xy(v) if type(v) == \"table\" then return (v.x or v[1] or 0), (v.y or v[2] or 0) end return 0, 0 end; \
local function hit(w) if not w then return false end; local ax, ay = xy(w.at); local zw, zh = xy(w.size); return cx >= ax and cx <= ax + zw and cy >= ay - bh - 6 and cy <= ay + zh end; \
local win = hl.get_active_window(); \
if not hit(win) then win = nil; for _, w in ipairs(hl.get_windows()) do if w.mapped and w.visible and hit(w) then win = w; break end end end; \
if not win then return end; \
local a = tostring(win.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; local s = \"address:\" .. a; {what}")
}

fn bars_lua(w: &Want, c: &crate::palette::Colors, font: &str, blur: bool) -> String {
    // (each button runs all of its own Lua: Hyprland reading its config again wipes everything
    // set up with `hyprctl eval`, and a button that called MonolithDesk.barAct did nothing from
    // then on, until the shell had sent it again; a reload it missed left them dead for good)
    let act = |k: &str| { let l = bar_act_lua(k); debug_assert!(!l.contains("]]") && !l.contains('\'')); format!("[[hyprctl eval '{l}']]") };
    let frame = c.frame();
    let bg = alpha(frame, frame.alpha().max(0.55));
    let pat: Vec<String> = w.no_bar.iter().filter(|x| x.chars().all(|ch| ch.is_ascii_alphanumeric() || "_.*+-".contains(ch))).map(|x| x.replace('.', "\\.").replace('*', ".*")).collect();
    let pat = pat.join("|");
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);
    let mut s = String::from("MonolithDesk = MonolithDesk or {}; ");
    s += &format!("hl.config({{ plugin = {{ hyprbars = {{ enabled = true, bar_height = 34, bar_color = \"{}\", col = {{ text = \"{}\" }}, bar_text_size = 12, bar_text_font = {}, bar_text_align = \"center\", bar_blur = {}, bar_part_of_window = true, bar_precedence_over_border = true, bar_padding = 10, bar_button_padding = 6, inactive_button_color = \"{}\", on_double_click = {} }} }} }}); ",
        hex(bg), hex(c.text), q(&format!("{font}, Material Symbols Rounded")), blur, hex(alpha(sub, 0.35)), act("max"));
    // (not in the plugin of Hyprland 0.55, and a key it doesn't know stops everything after it: no buttons)
    s += "if hl.get_config(\"plugin:hyprbars:bar_text_weight\") ~= nil then hl.config({ plugin = { hyprbars = { bar_text_weight = \"medium\" } } }) end; ";
    s += &format!("if hl.get_config(\"plugin:hyprbars:double_click_ms\") ~= nil then hl.config({{ plugin = {{ hyprbars = {{ double_click_ms = {} }} }} }}) end; ", w.double_ms);
    s += "if not MonolithDesk.reloadHook then MonolithDesk.reloadHook = hl.on(\"config.reloaded\", function() MonolithDesk.barButtons = nil end) end; ";
    let [close, maxi, mini] = signs();
    s += &format!("if MonolithDesk.barButtons ~= 2 then MonolithDesk.barButtons = 2; \
hl.plugin.hyprbars.add_button({{ bg_color = \"{}\", fg_color = \"{}\", size = 22, icon = \"{close}\", action = {} }}); \
hl.plugin.hyprbars.add_button({{ bg_color = \"{}\", fg_color = \"{}\", size = 22, icon = \"{maxi}\", action = {} }}); \
hl.plugin.hyprbars.add_button({{ bg_color = \"{}\", fg_color = \"{}\", size = 22, icon = \"{mini}\", action = {} }}) end; ",
        hex(alpha(danger, 0.92)), hex(c.card()), act("close"), hex(alpha(c.text, 0.12)), hex(c.text), act("max"), hex(alpha(c.text, 0.12)), hex(c.text), act("min"));
    if pat.is_empty() { s += "if MonolithDesk.noBar then MonolithDesk.noBar:set_enabled(false); MonolithDesk.noBar = nil end"; }
    else {
        let tag: String = format!("{:x}", md5::compute(pat.as_bytes())).chars().take(8).collect();
        s += &format!("if MonolithDesk.noBar then MonolithDesk.noBar:set_enabled(false) end; MonolithDesk.noBar = hl.window_rule({{ name = \"monolith-nobar-{tag}\", match = {{ class = [[(?i)^({pat})$]] }}, [\"hyprbars:no_bar\"] = true }})");
    }
    s
}

/// The minimised windows' workspace is never shown: it's put away again, and a window of it that
/// was focused from elsewhere (not just minimised) comes to the workspace that's there. Lua, run
/// by Hyprland's own event where it has one and by the shell where it hasn't
fn special_lua() -> String {
    format!("for _, m in ipairs(hl.get_monitors()) do local sp = hl.get_active_special_workspace(m); \
if sp and sp.name == \"special:{MIN}\" then \
local w = hl.get_active_window(); local ws = m.active_workspace; \
hl.dispatch(hl.dsp.workspace.toggle_special(\"{MIN}\")); \
if not MonolithDesk.justMin and w and w.workspace and w.workspace.name == \"special:{MIN}\" and ws then \
local a = tostring(w.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; \
hl.dispatch(hl.dsp.window.move({{ workspace = ws.id, window = \"address:\" .. a }})); hl.dispatch(hl.dsp.focus({{ window = \"address:\" .. a }})) end \
end end")
}

/// the same from the shell, for a Lua config on a Hyprland without the event (before 0.57)
pub fn special_shown_lua(v: &Value) {
    if !want(v).on || conf::here() || lua_minimize() { return; }
    crate::hypr::eval(&format!("MonolithDesk = MonolithDesk or {{}}; {}", special_lua()));
}

fn rules_lua(w: &Want, bars: bool, cmd: &str, script: &str) -> String {
    let fl = if w.floating { "true" } else { "false" };
    let mut s = String::from("MonolithDesk = MonolithDesk or {}; ");
    // (binds.drag_center_window: Hyprland 0.55 doesn't know it, and setting it there was a red
    // error across the screen. Only where asking for it gives something)
    s += if w.on { "if MonolithDesk.dragWas == nil then MonolithDesk.dragWas = hl.get_config(\"binds.drag_center_window\") end; if MonolithDesk.dragWas ~= nil then hl.config({ binds = { drag_center_window = false } }) end; " }
         else { "if MonolithDesk.dragWas ~= nil then hl.config({ binds = { drag_center_window = MonolithDesk.dragWas } }); MonolithDesk.dragWas = nil end; " };
    // (a window is picked by clicking it, as on a desktop, not by the pointer passing over it:
    // follow_mouse 2 while Desktop mode is on, yours again when it's off)
    s += if w.on { "if MonolithDesk.followWas == nil then MonolithDesk.followWas = hl.get_config(\"input.follow_mouse\") or 1 end; hl.config({ input = { follow_mouse = 2 } }); " }
         else { "if MonolithDesk.followWas ~= nil then hl.config({ input = { follow_mouse = MonolithDesk.followWas } }); MonolithDesk.followWas = nil end; " };
    s += "if MonolithDesk.hv ~= 9 then for _, k in ipairs({ \"min\", \"open\", \"reloadHook\", \"spHook\", \"fsHook\", \"casc\" }) do if MonolithDesk[k] then pcall(function() MonolithDesk[k]:remove() end); MonolithDesk[k] = nil end end; MonolithDesk.hv = 10 end; ";
    // out of fullscreen, back to maximised when it was (Electron asks for the opposite as it leaves)
    s += "if not MonolithDesk.fsHook then MonolithDesk.fsMode = { }; MonolithDesk.fsBack = { }; \
for _, v in ipairs(hl.get_windows() or { }) do local a = tostring(v.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; MonolithDesk.fsMode[a] = v.fullscreen or 0 end; \
MonolithDesk.fsFix = function(a) local b = MonolithDesk.fsBack[a]; if not b then return end; local s = \"address:\" .. a; local v = hl.get_window(s); \
if not v then MonolithDesk.fsBack[a] = nil; return end; local m = v.fullscreen or 0; if b.want ~= 1 or m ~= 0 then return end; \
hl.dispatch(hl.dsp.window.fullscreen({ mode = \"maximized\", action = \"set\", window = s })) end; \
MonolithDesk.fsHook = hl.on(\"window.fullscreen\", function(w) \
if not MonolithDesk.on or not w then return end; \
local a = tostring(w.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; \
local m = w.fullscreen or 0; local was = MonolithDesk.fsMode[a] or 0; MonolithDesk.fsMode[a] = m; \
if m >= 2 then if was < 2 then MonolithDesk.fsBack[a] = { want = was } end; return end; \
if was >= 2 and not MonolithDesk.fsBack[a] then MonolithDesk.fsBack[a] = { want = 1 } end; \
local b = MonolithDesk.fsBack[a]; if not b then return end; if m == 1 then b.want = 1 end; \
if was >= 2 then b.out = true; b.n = (b.n or 0) + 1; local n = b.n; \
hl.timer(function() MonolithDesk.fsFix(a) end, { timeout = 120, type = \"oneshot\" }); \
hl.timer(function() MonolithDesk.fsFix(a) end, { timeout = 700, type = \"oneshot\" }); \
hl.timer(function() if MonolithDesk.fsBack[a] and MonolithDesk.fsBack[a].n == n then MonolithDesk.fsFix(a); MonolithDesk.fsBack[a] = nil end end, { timeout = 1600, type = \"oneshot\" }); \
end; \
if m == 0 and b.out and b.want == 1 then hl.dispatch(hl.dsp.window.fullscreen({ mode = \"maximized\", action = \"set\", window = \"address:\" .. a })) end \
end) end; ";
    s += &format!("MonolithDesk.minimizeWin = function(s) MonolithDesk.justMin = true; \
hl.dispatch(hl.dsp.window.move({{ workspace = \"special:{MIN}\", follow = false, window = s }})); \
hl.timer(function() MonolithDesk.justMin = false end, {{ timeout = 700, type = \"oneshot\" }}) end; ");
    s += &show_lua();
    // (the event is newer than Hyprland 0.55, which listed every event it does know in a red error:
    // there the shell hears of it on the socket and runs the same lines, special_shown_lua)
    if lua_minimize() { s += &format!("if not MonolithDesk.spHook then MonolithDesk.spHook = hl.on(\"workspace.special_active\", function() {} end) end; ", special_lua()); }
    // (Desktop mode off: the windows opened in it, floating by its rule, back into tiles)
    if !w.on {
        s += "if MonolithDesk.on and MonolithDesk.opened then for a in pairs(MonolithDesk.opened) do local v = hl.get_window(\"address:\" .. a); \
if v and v.floating and (v.fullscreen or 0) == 0 and v.workspace and (v.workspace.id or -1) >= 0 then hl.dispatch(hl.dsp.window.float({ action = \"disable\", window = \"address:\" .. a })) end end end; MonolithDesk.opened = { }; ";
    }
    s += &format!("MonolithDesk.on = {}; ", w.on);
    s += &format!("if MonolithDesk.rule then MonolithDesk.rule:set_enabled(MonolithDesk.on and {fl}) \
elseif MonolithDesk.on and {fl} then MonolithDesk.rule = hl.window_rule({{ name = \"monolith-desktop\", match = {{ class = \".*\" }}, float = true }}) end; ");
    if lua_minimize() { s += "if not MonolithDesk.min then MonolithDesk.min = hl.on(\"window.minimize\", function(w, m) \
if not MonolithDesk.on or not w or not (m == true or m == 1) then return end; \
local a = tostring(w.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; \
MonolithDesk.minimizeWin(\"address:\" .. a) end) end; "; }
    // (a window opening right on top of another of the workspace (every one centred): a step down
    // and right, as a desktop does, while it still fits on its screen)
    s += "if not MonolithDesk.casc then MonolithDesk.casc = hl.on(\"window.open\", function(w) \
if not MonolithDesk.on or not w then return end; local a = tostring(w.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; \
local first = true; for _, o in ipairs(hl.get_windows() or { }) do if tostring(o.address) ~= tostring(w.address) and o.pid == w.pid then first = false end end; \
hl.timer(function() local s = \"address:\" .. a; local v = hl.get_window(s); \
if not v or not v.floating or (v.fullscreen or 0) ~= 0 or not v.workspace then return end; \
local function xy(t) if type(t) == \"table\" then return (t.x or t[1] or 0), (t.y or t[2] or 0) end; return 0, 0 end; \
local x, y = xy(v.at); local ww, wh = xy(v.size); local d = 0; \
if first and ww >= 300 and wh >= 200 then MonolithDesk.opened = MonolithDesk.opened or { }; MonolithDesk.opened[a] = true end; \
for _ = 1, 12 do local hit = false; \
for _, o in ipairs(hl.get_windows() or { }) do if tostring(o.address) ~= tostring(v.address) and o.floating and o.workspace and o.workspace.id == v.workspace.id then \
local ox, oy = xy(o.at); if math.abs(ox - (x + d)) < 8 and math.abs(oy - (y + d)) < 8 then hit = true; break end end end; \
if not hit then break end; d = d + 40 end; \
if d == 0 then return end; local m = v.monitor; \
if type(m) == \"table\" and m.width then local mx = m.x or (type(m.position) == \"table\" and m.position.x) or 0; local my = m.y or (type(m.position) == \"table\" and m.position.y) or 0; \
if x + d + ww > mx + m.width or y + d + wh > my + m.height then return end end; \
hl.dispatch(hl.dsp.window.move({ x = math.floor(x + d), y = math.floor(y + d), window = s })) end, { timeout = 90, type = \"oneshot\" }) end) end; ";
    s += &sizes_lua(&w.sizes);
    s += " if not MonolithDesk.open then MonolithDesk.open = hl.on(\"window.open\", function(w) \
if not MonolithDesk.on or not w or not w.floating then return end; \
local m = w.monitor; local z = w.size; local ww, wh = 0, 0; \
if type(z) == \"table\" then ww = z[1] or z.x or 0; wh = z[2] or z.y or 0 end; \
if ww < 300 or wh < 200 then return end; \
local cls = string.lower(tostring(w.class)); local me = tostring(w.address); \
for _, o in ipairs(hl.get_windows()) do if tostring(o.address) ~= me and string.lower(tostring(o.class)) == cls and o.pid == w.pid then return end end; \
local s = MonolithDesk.sizes and MonolithDesk.sizes[string.lower(tostring(w.class))]; \
if not s and m and ww >= m.width * 0.8 and wh >= m.height * 0.8 then s = { math.floor(m.width * 0.62), math.floor(m.height * 0.68) } end; \
if not s then return end; \
local sw, sh = s[1], s[2]; if m then sw = math.min(sw, m.width - 40); sh = math.min(sh, m.height - 80) end; \
local a = tostring(w.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; \
hl.dispatch(hl.dsp.window.resize({ x = sw, y = sh, window = \"address:\" .. a })); \
hl.dispatch(hl.dsp.window.center({ window = \"address:\" .. a })) end) end";
    if w.on {
        let nb: Vec<String> = w.no_bar.iter().filter(|x| x.chars().all(|ch| ch.is_ascii_alphanumeric() || "_.+-".contains(ch))).map(|x| q(&x.to_lowercase())).collect();
        s += &format!("; MonolithDesk.kdeCfg = {{ cmd = {}, bars = {}, noBar = {{ {} }} }}; dofile({})", q(cmd), w.titlebars && bars, nb.join(", "), q(script));
    }
    s
}

/// Show desktop, as Lua: every window of the screens' workspaces out of the way (minimised),
/// and what's still there of them back with their focus the next time
fn show_lua() -> String {
    format!("MonolithDesk.showDesk = function() \
local min = \"special:{MIN}\"; local was = MonolithDesk.shown; MonolithDesk.shown = nil; \
if was then local any = false; \
for _, e in ipairs(was.list) do local w = hl.get_window(\"address:\" .. e[1]); \
if w and w.workspace and w.workspace.name == min then any = true; hl.dispatch(hl.dsp.window.move({{ workspace = e[2], follow = false, window = \"address:\" .. e[1] }})) end end; \
if any then if was.focus then hl.dispatch(hl.dsp.focus({{ window = \"address:\" .. was.focus }})) end; return end end; \
local act = {{ }}; for _, m in ipairs(hl.get_monitors()) do local ws = m.active_workspace; if ws then act[ws.id] = true end end; \
local list = {{ }}; local f = hl.get_active_window(); local fa = nil; \
if f then fa = tostring(f.address); if fa:sub(1, 2) ~= \"0x\" then fa = \"0x\" .. fa end end; \
for _, w in ipairs(hl.get_windows()) do local ws = w.workspace; \
if ws and act[ws.id] then local a = tostring(w.address); if a:sub(1, 2) ~= \"0x\" then a = \"0x\" .. a end; list[#list + 1] = {{ a, ws.id }} end end; \
if #list == 0 then return end; \
MonolithDesk.justMin = true; \
for _, e in ipairs(list) do hl.dispatch(hl.dsp.window.move({{ workspace = min, follow = false, window = \"address:\" .. e[1] }})) end; \
hl.timer(function() MonolithDesk.justMin = false end, {{ timeout = 700, type = \"oneshot\" }}); \
MonolithDesk.shown = {{ list = list, focus = fa }} end; ")
}

/// the desktop shown, or the windows it hid brought back (the taskbar's end, `monolith msg desk show`)
pub fn show_desktop() {
    if conf::here() { conf::show_desktop(); return; }
    hyprctl_eval("if MonolithDesk and MonolithDesk.on and MonolithDesk.showDesk then MonolithDesk.showDesk() end");
}

impl HyprDesk {
    /// Desktop mode's state handed to Hyprland, once per change (`force`: after a config reload)
    pub fn sync(&mut self, v: &Value, c: &crate::palette::Colors, force: bool) {
        let w = want(v);
        // (switched on: the windows already open float too, as on niri and as the shell did;
        // switched off: those back into their tiles. Only as it changes, never on a sync after:
        // a window you tiled yourself stays tiled)
        let was = self.was_on.replace(w.on);
        if was == Some(false) && w.on && w.floating { self.floated = float_open(&w.sizes); }
        // (a shell that started with Desktop mode on, after an update or a restart: the windows
        // floating by now taken as opened in it, or they stayed floating when it went off)
        if was.is_none() && w.on && w.floating { adopt(); }
        if was == Some(true) && !w.on {
            // (the minimised ones first: with the taskbar gone nothing would bring them back)
            back_from_min();
            let mut l = std::mem::take(&mut self.floated);
            l.append(&mut OPENED.lock().unwrap_or_else(|e| e.into_inner()));
            tile_back(&l);
        }
        let Some(dir) = crate::makepal::shell_dir() else { return };
        let script = dir.join("scripts/desk-windows.lua").to_string_lossy().to_string();
        let me = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "monolith-bar".into());
        let cmd = format!("{me} msg desk");
        let ready = w.on && w.titlebars && !self.bars_failed && bars_ready();
        // (wanted, none that fit this Hyprland, and not because it refused them this session:
        // built now, on their own)
        if w.on && w.titlebars && !ready && !self.bars_failed && !std::fs::read_to_string(format!("{}/hyprbars.failed", plugins_dir())).is_ok_and(|f| f.trim() == running()) {
            build_bars(dir.join("scripts/hyprbars.sh"), me.clone(), false);
        }
        // (working, but from before something of Monolith's own: a new build beside it, once)
        if ready && bars_behind() { build_bars_as(dir.join("scripts/hyprbars.sh"), me.clone(), false, true); }
        let font = v["theme"]["font"].as_str().filter(|f| !f.is_empty()).unwrap_or("Google Sans").to_string();
        let blur = v["theme"]["blur"].as_bool() == Some(true);
        if conf::here() { return self.sync_conf(&w, ready, c, &font, blur, force, &dir, &me); }
        let rules = rules_lua(&w, ready, &cmd, &script);
        let bars = if ready { bars_lua(&w, c, &font, blur) } else { String::new() };
        let key = format!("{}|{rules}|{bars}|{}", w.on, w.titlebars);
        if key == self.sent && !force { return; }
        // (off and never on: nothing to undo)
        if !w.on && self.sent.is_empty() { self.sent = key; return; }
        self.sent = key;
        hyprctl_eval(&rules);
        if ready {
            // (loaded once: taking a plugin out of a running Hyprland isn't safe)
            let so = format!("{}/hyprbars.so", plugins_dir());
            if (!self.bars_loaded || force) && !bars_listed() {
                let _ = std::process::Command::new("hyprctl").args(["plugin", "load", &so]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                // (it didn't take, Hyprland having been built again since: asked for once, never
                // again. Hyprland reads its config anew after every try, which asked for the plugin
                // anew: hundreds of tries a second, its red notices down the whole screen)
                if !bars_listed() {
                    self.bars_failed = true;
                    let _ = std::fs::write(format!("{}/hyprbars.failed", plugins_dir()), running());
                    build_bars(dir.join("scripts/hyprbars.sh"), me.clone(), true);
                    // (the windows' rules again, for windows without title bars)
                    self.sent.clear();
                    return self.sync(v, c, false);
                }
            }
            self.bars_loaded = true;
            hyprctl_eval(&bars);
        } else if !w.on || !w.titlebars {
            // (only where the plugin is loaded: without it Hyprland said "unknown config key
            // 'plugin.hyprbars.enabled'", after every reload of its config)
            hyprctl_eval("if hl.get_config(\"plugin:hyprbars:enabled\") ~= nil then hl.config({ plugin = { hyprbars = { enabled = false } } }) end");
        }
    }

    /// Hyprland has read its config again: nothing sent at runtime is left
    pub fn reloaded(&mut self) { self.conf_sent = false; }

    /// the same for the older config. What's sent there can only be taken back by reading the config
    /// again (a rule, a title bar's button), so a change asks for that, and the notice of it
    /// (`reloaded`, then a forced sync) sends it all anew
    #[allow(clippy::too_many_arguments)]
    fn sync_conf(&mut self, w: &Want, ready: bool, c: &crate::palette::Colors, font: &str, blur: bool, force: bool, dir: &std::path::Path, me: &str) {
        let lines = if w.on { conf::lines(w, ready.then_some((c, font, blur))) } else { Vec::new() };
        let key = lines.join("\n");
        if key == self.sent && !force { return; }
        if !w.on && self.sent.is_empty() && !self.bars_loaded { return; }
        self.sent = key;
        if self.conf_sent { self.conf_sent = false; conf::reload(); return; }
        if ready && !bars_listed() {
            let _ = std::process::Command::new("hyprctl").args(["plugin", "load", &format!("{}/hyprbars.so", plugins_dir())]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
            if !bars_listed() {
                self.bars_failed = true;
                let _ = std::fs::write(format!("{}/hyprbars.failed", plugins_dir()), running());
                build_bars(dir.join("scripts/hyprbars.sh"), me.to_string(), true);
                return self.sync_conf(w, false, c, font, blur, true, dir, me);
            }
            // (Hyprland reads its config again for a new plugin, and what's sent before that is
            // gone or there twice: sent when it says so, or when `bars_lost` finds it never was)
            self.bars_loaded = true;
            return;
        }
        // (two reads of the config close together, a notice for each: what the first one's put back is
        // still there at the second, and every button came twice. The bar's height says so: ours,
        // or the plugin's own again)
        // (not a reload's notice: a shell that started again finds what the one before it sent)
        if ready && w.on && !self.bars_lost_now() {
            self.bars_loaded = true;
            if force { self.conf_sent = true; } else { conf::reload(); }
            return;
        }
        if ready { self.bars_loaded = true; }
        if w.on { conf::batch(&lines); self.conf_sent = true; }
        // (off, or without title bars: the plugin stays in, its bars don't)
        if self.bars_loaded && !(w.on && w.titlebars) { conf::batch(&["keyword plugin:hyprbars:enabled false".into()]); }
    }

    /// a window has opened in Desktop mode (`addr`, "0x…"): noted, to go back into a tile when it's
    /// off (the Lua's own list goes with every reload of the config, and Hyprland 0.55 doesn't tell
    /// it a window's process). With the older config also given the size its app had, a step away
    /// from one it would cover, as the Lua does by itself
    pub fn opened(&self, v: &Value, addr: &str) {
        let w = want(v);
        if !w.on || !w.floating || !addr_ok(addr) { return; }
        let addr = addr.to_string();
        std::thread::spawn(move || conf::opened(&addr, &w.sizes, conf::here()));
    }

    /// the title bars' setup gone without the shell hearing of it: Hyprland read its config again
    /// (which clears the plugin's buttons and puts its settings back to their own) and the
    /// reload's notice never came, so the bars stayed without buttons, or with buttons that did
    /// nothing. Looked at every few seconds while Desktop mode has title bars: the bar's height
    /// isn't ours (34) any more
    pub fn bars_lost(&self, v: &Value) -> bool {
        let w = want(v);
        if !w.on || !w.titlebars || !self.bars_loaded || self.bars_failed { return false; }
        self.bars_lost_now()
    }
    fn bars_lost_now(&self) -> bool {
        let out = std::process::Command::new("hyprctl").args(["getoption", "plugin:hyprbars:bar_height", "-j"]).output().map(|o| o.stdout).unwrap_or_default();
        let j: Value = serde_json::from_slice(&out).unwrap_or_default();
        // (no answer, or one without a number: nothing to go on, left as it is)
        j["int"].as_i64().is_some_and(|h| h != 34)
    }

    /// Hyprland says nothing when a window is resized: read every couple of seconds while windows
    /// float, the focused one's size noted for its app (not a little window, nor one as big as the screen)
    pub fn note_sizes(&mut self, v: &Value) -> Option<Value> {
        let w = want(v);
        if !w.on || !w.floating { return None; }
        if self.last_sizes.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) { return None; }
        self.last_sizes = Some(std::time::Instant::now());
        let clients: Value = std::process::Command::new("hyprctl").args(["clients", "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok())?;
        let mons: Value = std::process::Command::new("hyprctl").args(["monitors", "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok())?;
        let c = clients.as_array()?.iter().find(|c| c["focusHistoryID"].as_i64() == Some(0))?;
        if c["floating"].as_bool() != Some(true) || c["fullscreen"].as_i64().unwrap_or(0) != 0 || c["workspace"]["name"].as_str().is_some_and(|n| n.starts_with("special:")) { return None; }
        let id = c["class"].as_str()?.to_lowercase();
        let (sw, sh) = (c["size"][0].as_f64()?, c["size"][1].as_f64()?);
        if id.is_empty() || sw < 480.0 || sh < 360.0 { return None; }
        let m = mons.as_array()?.iter().find(|m| m["id"] == c["monitor"])?;
        let k = m["scale"].as_f64().unwrap_or(1.0).max(0.1);
        let (mw, mh) = (m["width"].as_f64().unwrap_or(1920.0) / k, m["height"].as_f64().unwrap_or(1080.0) / k);
        if sw >= mw * 0.95 || sh >= mh * 0.88 { return None; }
        let (sw, sh) = (sw.round() as u64, sh.round() as u64);
        if w.sizes.iter().any(|(k, a, b)| *k == id && *a == sw && *b == sh) { return None; }
        let mut all = v["desktop"]["sizes"].as_object().cloned().unwrap_or_default();
        all.insert(id, serde_json::json!([sw, sh]));
        Some(Value::Object(all))
    }
}

/// Hyprland is 0.`minor` or newer (one that doesn't say counts as new)
pub fn since(minor: u32) -> bool {
    static V: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
    let v = match V.get() {
        Some(v) => *v,
        None => {
            let j = hyprctl_json("version");
            let t = j["version"].as_str().filter(|x| !x.is_empty()).or(j["tag"].as_str()).unwrap_or("").trim_start_matches('v').to_string();
            // (no answer yet: asked again the next time)
            if t.is_empty() { return true; }
            *V.get_or_init(|| version(&t))
        }
    };
    v == (0, 0) || v.0 > 0 || v.1 >= minor
}
fn version(t: &str) -> (u32, u32) {
    let mut n = t.split('.').map(|x| x.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// the title bar's buttons, close, maximise, minimise: the shell's own icons where the plugin draws
/// them in the font it's given (0.57's), plain signs in any font before (they came out as boxes, or
/// as another font's pictures)
fn signs() -> [char; 3] { if since(57) { ['\u{e5cd}', '\u{e3c6}', '\u{e15b}'] } else { ['\u{d7}', '\u{25a1}', '\u{2212}'] } }

/// an app's own minimise button is told to Lua (`window.minimize`); before 0.57 there's no such
/// event, and asking for it put a red error over the screen: the shell hears of it itself then
pub fn lua_minimize() -> bool { !conf::here() && since(57) }

fn hyprctl_json(what: &str) -> Value {
    std::process::Command::new("hyprctl").args([what, "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default()
}

fn addr_ok(a: &str) -> bool { a.starts_with("0x") && a.len() > 2 && a[2..].chars().all(|c| c.is_ascii_hexdigit()) }

/// the tiled windows of the workspaces floated, each at its app's size (else about two thirds of
/// its screen) and centred; full-screen, maximised and minimised ones left as they are. Their addresses
fn float_open(sizes: &[(String, u64, u64)]) -> Vec<String> {
    let clients = hyprctl_json("clients");
    let monitors = hyprctl_json("monitors");
    let mut lua = String::new();
    let mut old: Vec<String> = Vec::new();
    let mut done = Vec::new();
    let tiled: Vec<&Value> = clients.as_array().into_iter().flatten().filter(|c| c["floating"].as_bool() == Some(false) && c["fullscreen"].as_i64().unwrap_or(0) == 0 && c["workspace"]["id"].as_i64().unwrap_or(-1) >= 0).collect();
    // (each screen's windows a step apart, as a desktop cascades them, the pile centred)
    let mut placed: std::collections::HashMap<i64, i64> = Default::default();
    for c in clients.as_array().into_iter().flatten() {
        let a = c["address"].as_str().unwrap_or("");
        if !addr_ok(a) || c["floating"].as_bool() != Some(false) || c["fullscreen"].as_i64().unwrap_or(0) != 0 || c["workspace"]["id"].as_i64().unwrap_or(-1) < 0 || c["mapped"].as_bool() == Some(false) { continue; }
        let class = c["class"].as_str().unwrap_or("").to_lowercase();
        let m = monitors.as_array().into_iter().flatten().find(|m| m["id"] == c["monitor"]);
        let (mw, mh) = m.map_or((1920, 1080), |m| {
            let sc = m["scale"].as_f64().unwrap_or(1.0).max(0.5);
            let t = m["transform"].as_i64().unwrap_or(0) % 2 == 1;
            let (w, h) = ((m["width"].as_f64().unwrap_or(1920.0) / sc) as u64, (m["height"].as_f64().unwrap_or(1080.0) / sc) as u64);
            if t { (h, w) } else { (w, h) }
        });
        let (w, h) = sizes.iter().find(|x| x.0 == class).map_or((mw * 62 / 100, mh * 68 / 100), |x| (x.1, x.2));
        let (w, h) = (w.min(mw.saturating_sub(40)).max(300), h.min(mh.saturating_sub(80)).max(200));
        let s = format!("address:{a}");
        let mon = c["monitor"].as_i64().unwrap_or(0);
        let n = tiled.iter().filter(|o| o["monitor"].as_i64().unwrap_or(0) == mon).count() as i64;
        let k = { let e = placed.entry(mon).or_insert(0); *e += 1; *e - 1 };
        let step = 40;
        let (ox, oy) = m.map_or((0, 0), |m| (m["x"].as_i64().unwrap_or(0), m["y"].as_i64().unwrap_or(0)));
        let x = ox + (mw as i64 - w as i64) / 2 + k * step - (n - 1) * step / 2;
        let y = oy + (mh as i64 - h as i64) / 2 + k * step - (n - 1) * step / 2;
        old.push(format!("dispatch setfloating {s}"));
        old.push(format!("dispatch resizewindowpixel exact {w} {h},{s}"));
        old.push(format!("dispatch movewindowpixel exact {} {},{s}", x.max(ox), y.max(oy)));
        lua += &format!("hl.dispatch(hl.dsp.window.float({{ action = 'enable', window = '{s}' }})); hl.dispatch(hl.dsp.window.resize({{ x = {w}, y = {h}, window = '{s}' }})); hl.dispatch(hl.dsp.window.move({{ x = {}, y = {}, window = '{s}' }})); ", x.max(ox), y.max(oy));
        done.push(a.to_string());
    }
    if conf::here() { conf::batch(&old); } else if !lua.is_empty() { hyprctl_eval(&lua); }
    done
}

/// each program's biggest floating window, noted as opened by Desktop mode
fn adopt() {
    let clients = hyprctl_json("clients");
    let mut best: std::collections::HashMap<String, (i64, String)> = Default::default();
    for c in clients.as_array().into_iter().flatten() {
        let (a, area) = (c["address"].as_str().unwrap_or(""), c["size"][0].as_i64().unwrap_or(0) * c["size"][1].as_i64().unwrap_or(0));
        if !addr_ok(a) || c["floating"].as_bool() != Some(true) || c["size"][0].as_i64().unwrap_or(0) < 300 || c["size"][1].as_i64().unwrap_or(0) < 200 { continue; }
        // (a program Hyprland can't tell the number of (0, or none: one from a sandbox or another
        // namespace) isn't lumped with every other such: each of its windows by itself)
        let pid = c["pid"].as_i64().unwrap_or(0);
        let e = best.entry(if pid > 0 { pid.to_string() } else { a.to_string() }).or_insert((0, String::new()));
        if area > e.0 { *e = (area, a.to_string()); }
    }
    let mut l = OPENED.lock().unwrap_or_else(|e| e.into_inner());
    for (_, a) in best.into_values() { if !l.contains(&a) { l.push(a); } }
}

/// the minimised windows back on the workspace their screen shows
fn back_from_min() {
    let (clients, monitors) = (hyprctl_json("clients"), hyprctl_json("monitors"));
    let (mut lua, mut old) = (String::new(), Vec::new());
    for c in clients.as_array().into_iter().flatten() {
        let a = c["address"].as_str().unwrap_or("");
        if !addr_ok(a) || c["workspace"]["name"].as_str() != Some(&format!("special:{MIN}")) { continue; }
        let ws = monitors.as_array().into_iter().flatten().find(|m| m["id"] == c["monitor"]).and_then(|m| m["activeWorkspace"]["id"].as_i64()).unwrap_or(1);
        lua += &format!("hl.dispatch(hl.dsp.window.move({{ workspace = {ws}, follow = false, window = 'address:{a}' }})); ");
        old.push(format!("dispatch movetoworkspacesilent {ws},address:{a}"));
    }
    if conf::here() { conf::batch(&old); } else if !lua.is_empty() { hyprctl_eval(&lua); }
}

/// the windows Desktop mode floated, back into their tiles (those still there and still floating)
fn tile_back(addrs: &[String]) {
    if addrs.is_empty() { return; }
    let clients = hyprctl_json("clients");
    let mut lua = String::new();
    let mut old: Vec<String> = Vec::new();
    for c in clients.as_array().into_iter().flatten() {
        let a = c["address"].as_str().unwrap_or("");
        if !addr_ok(a) || !addrs.iter().any(|x| x == a) || c["floating"].as_bool() != Some(true) { continue; }
        lua += &format!("hl.dispatch(hl.dsp.window.float({{ action = 'disable', window = 'address:{a}' }})); ");
        old.push(format!("dispatch settiled address:{a}"));
    }
    if conf::here() { conf::batch(&old); return; }
    if !lua.is_empty() { hyprctl_eval(&lua); }
}

/// the focused window maximised, or back (`monolith desk maximize` on Hyprland)
pub fn toggle_max_focused() {
    let w = hyprctl_json("activewindow");
    if let Some(a) = w["address"].as_str() { act("max", a, 0); }
}

/// a window's actions (the taskbar, the window menu): Hyprland's address "0x…"
pub fn act(kind: &str, addr: &str, arg: i64) {
    if !addr.starts_with("0x") || !addr[2..].chars().all(|c| c.is_ascii_hexdigit()) { return; }
    let s = format!("address:{addr}");
    if conf::here() { conf::act(kind, addr, arg); return; }
    let lua = match kind {
        "min" => format!("if MonolithDesk and MonolithDesk.minimizeWin then MonolithDesk.minimizeWin('{s}') else hl.dispatch(hl.dsp.window.move({{ workspace = 'special:{MIN}', follow = false, window = '{s}' }})) end"),
        "max" => format!("hl.dispatch(hl.dsp.window.fullscreen({{ mode = 'maximized', action = 'toggle', window = '{s}' }}))"),
        "full" => format!("hl.dispatch(hl.dsp.window.fullscreen({{ mode = 'fullscreen', action = 'toggle', window = '{s}' }}))"),
        "left" | "right" => format!("MonolithDesk.tileWin('{s}', '{kind}')"),
        "pin" => format!("hl.dispatch(hl.dsp.window.pin({{ action = 'toggle', window = '{s}' }}))"),
        "ws" => format!("hl.dispatch(hl.dsp.window.move({{ workspace = {arg}, follow = false, window = '{s}' }}))"),
        "close" => format!("hl.dispatch(hl.dsp.window.close({{ window = '{s}' }}))"),
        "restore" => format!("hl.dispatch(hl.dsp.window.move({{ workspace = {arg}, window = '{s}' }})); hl.dispatch(hl.dsp.focus({{ window = '{s}' }}))"),
        "focus" => format!("hl.dispatch(hl.dsp.focus({{ window = '{s}' }}))"),
        _ => return,
    };
    hyprctl_eval(&lua);
}

/// the taskbar's click on an app (Hyprland, Desktop mode): its window you're in minimised, a
/// minimised one back onto the workspace you're on, else its most recent window focused. Whether
/// it had a window
pub fn activate(app_id: &str) -> bool {
    let clients: Value = std::process::Command::new("hyprctl").args(["clients", "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    let mut mine: Vec<&Value> = clients.as_array().into_iter().flatten().filter(|c| c["class"].as_str().is_some_and(|k| crate::appmatch::same(k, app_id))).collect();
    if mine.is_empty() { return false; }
    mine.sort_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(999));
    let w = mine[0];
    let addr = w["address"].as_str().unwrap_or("").to_string();
    let minimised = w["workspace"]["name"].as_str() == Some(&format!("special:{MIN}"));
    if minimised {
        let ws: Value = std::process::Command::new("hyprctl").args(["activeworkspace", "-j"]).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
        act("restore", &addr, ws["id"].as_i64().unwrap_or(1));
    } else if w["focusHistoryID"].as_i64() == Some(0) { act("min", &addr, 0); }
    else { act("focus", &addr, 0); }
    true
}

/// Desktop mode for a Hyprland that reads hyprland.conf (see the top of this file)
pub mod conf {
    use super::{addr_ok, alpha, hex, hyprctl_json, Want, MIN};
    use serde_json::Value;
    use std::sync::{Mutex, OnceLock};

    /// Hyprland is here and takes no Lua. Asked once it answers: which of the two it reads is
    /// settled as it starts
    pub fn here() -> bool {
        static OLD: OnceLock<bool> = OnceLock::new();
        if let Some(o) = OLD.get() { return *o; }
        let Some(said) = crate::hypr::ask("eval local _ = 1") else { return false };
        *OLD.get_or_init(|| said.trim() != "ok")
    }

    /// 0.53 changed how a rule is written
    fn new_rules() -> bool { super::since(53) }

    pub fn batch(lines: &[String]) {
        if lines.is_empty() { return; }
        let said = crate::hypr::ask(&format!("[[BATCH]]{}", lines.join(";")));
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("hypr conf: {lines:?}: {said:?}"); }
    }
    pub fn reload() { let _ = crate::hypr::ask("reload"); }

    /// a layer or window rule's line, as this Hyprland writes it
    pub fn layer_no_anim(ns: &str) -> String {
        if new_rules() { format!("keyword layerrule no_anim on, match:namespace {ns}") } else { format!("keyword layerrule noanim, {ns}") }
    }

    /// a window rule for how solid windows of this class are, focused and not (winalpha.rs)
    pub fn opacity(class: &str, focused: &str, other: &str) -> String {
        if new_rules() { format!("keyword windowrule opacity {focused} override {other} override, match:class {class}") } else { format!("keyword windowrulev2 opacity {focused} override {other} override, class:{class}") }
    }

    /// an app's window rules, a line for each thing (apprules.rs)
    pub fn app(class: &str, r: &crate::apprules::Rule, size: Option<(u32, u32)>, follow: bool) -> Vec<String> {
        use crate::apprules::How;
        let mut f: Vec<(String, String)> = Vec::new();
        let on = |a: &str| (format!("{a} on"), a.to_string());
        let same = |a: String| (a.clone(), a);
        if !r.out.is_empty() { f.push(same(format!("monitor {}", r.out))); }
        if r.ws > 0 { f.push(same(format!("workspace {}{}", r.ws, if follow { "" } else { " silent" }))); }
        match r.how { How::Float => f.push(on("float")), How::Tile => f.push(on("tile")), How::Max => f.push(on("maximize")), How::Full => f.push(on("fullscreen")), How::Usual => {} }
        if let Some((w, h)) = size { f.push(same(format!("size {w} {h}"))); }
        let new = new_rules();
        f.into_iter().map(|(n, o)| if new { format!("keyword windowrule {n}, match:class {class}") } else { format!("keyword windowrulev2 {o}, class:{class}") }).collect()
    }

    /// what Desktop mode asks for while it's on
    pub fn lines(w: &Want, bars: Option<(&crate::palette::Colors, &str, bool)>) -> Vec<String> {
        lines_as(w, bars, new_rules())
    }
    pub fn lines_as(w: &Want, bars: Option<(&crate::palette::Colors, &str, bool)>, new: bool) -> Vec<String> {
        let k = |a: &str, b: &str| format!("keyword {a} {b}");
        let mut l = vec![k("input:follow_mouse", "2"), k("general:snap:enabled", "true"), k("general:snap:window_gap", "10"), k("general:snap:monitor_gap", "10")];
        if w.floating { l.push(k("windowrule", if new { "float on, match:class .*" } else { "float, class:.*" })); }
        let Some((c, font, blur)) = bars else { return l };
        let b = |a: &str, v: &str| format!("keyword plugin:hyprbars:{a} {v}");
        let frame = c.frame();
        let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
        let danger = c.m("error", (255, 180, 171), 1.0);
        // (a comma or a semicolon would end the value)
        let font: String = font.chars().filter(|x| !",;#".contains(*x)).collect();
        l.extend([b("enabled", "true"), b("bar_height", "34"), b("bar_color", &hex(alpha(frame, frame.alpha().max(0.55)))), b("col.text", &hex(c.text)), b("bar_text_size", "12"),
            b("bar_text_font", &font), b("bar_text_align", "center"), b("bar_blur", if blur { "true" } else { "false" }), b("bar_part_of_window", "true"),
            b("bar_precedence_over_border", "true"), b("bar_padding", "10"), b("bar_button_padding", "6"), b("inactive_button_color", &hex(alpha(sub, 0.35))),
            b("on_double_click", "hyprctl dispatch fullscreen 1")]);
        let quiet = hex(alpha(c.text, 0.12));
        let button = |bg: &str, icon: char, act: &str, fg: tiny_skia::Color| b("hyprbars-button", &format!("{bg}, 22, {icon}, {act}, {}", hex(fg)));
        let [close, maxi, mini] = super::signs();
        l.push(button(&hex(alpha(danger, 0.92)), close, "hyprctl dispatch killactive", c.card()));
        l.push(button(&quiet, maxi, "hyprctl dispatch fullscreen 1", c.text));
        l.push(button(&quiet, mini, &format!("hyprctl dispatch movetoworkspacesilent special:{MIN}"), c.text));
        let pat: Vec<String> = w.no_bar.iter().filter(|x| !x.is_empty() && x.chars().all(|ch| ch.is_ascii_alphanumeric() || "_.*+-".contains(ch))).map(|x| x.replace('.', "\\.").replace('*', ".*")).collect();
        if !pat.is_empty() {
            let p = format!("(?i)^({})$", pat.join("|"));
            l.push(if new { k("windowrule", &format!("hyprbars:no_bar on, match:class {p}")) } else { k("windowrulev2", &format!("plugin:hyprbars:nobar, class:{p}")) });
        }
        l
    }

    /// a screen in the layout: its corner, its size, and what's left of it by the bar and docks
    /// (left, top, right, bottom)
    fn screen(m: &Value) -> (i64, i64, i64, i64, [i64; 4]) {
        let k = m["scale"].as_f64().unwrap_or(1.0).max(0.1);
        let (w, h) = ((m["width"].as_f64().unwrap_or(1920.0) / k) as i64, (m["height"].as_f64().unwrap_or(1080.0) / k) as i64);
        let (w, h) = if m["transform"].as_i64().unwrap_or(0) % 2 == 1 { (h, w) } else { (w, h) };
        let r = |i: usize| m["reserved"][i].as_i64().unwrap_or(0);
        (m["x"].as_i64().unwrap_or(0), m["y"].as_i64().unwrap_or(0), w, h, [r(0), r(1), r(2), r(3)])
    }
    fn find<'a>(all: &'a Value, key: &str, v: &Value) -> Option<&'a Value> { all.as_array()?.iter().find(|x| &x[key] == v) }

    /// a window that has just opened: the size its app was left at (one as big as the screen
    /// otherwise two thirds of it), and a step down and right while it's right on top of another
    pub fn opened(addr: &str, sizes: &[(String, u64, u64)], place: bool) {
        std::thread::sleep(std::time::Duration::from_millis(90));
        let clients = hyprctl_json("clients");
        let Some(c) = find(&clients, "address", &Value::from(addr)) else { return };
        if c["floating"].as_bool() != Some(true) || c["fullscreen"].as_i64().unwrap_or(0) != 0 || c["workspace"]["id"].as_i64().unwrap_or(-1) < 0 { return; }
        let monitors = hyprctl_json("monitors");
        let Some(m) = find(&monitors, "id", &c["monitor"]) else { return };
        let (mx, my, mw, mh, r) = screen(m);
        let (mut w, mut h) = (c["size"][0].as_i64().unwrap_or(0), c["size"][1].as_i64().unwrap_or(0));
        let (mut x, mut y) = (c["at"][0].as_i64().unwrap_or(0), c["at"][1].as_i64().unwrap_or(0));
        // (a little window, a dialog, stays as it is)
        if w < 300 || h < 200 { return; }
        let class = c["class"].as_str().unwrap_or("").to_lowercase();
        let others: Vec<&Value> = clients.as_array().into_iter().flatten().filter(|o| o["address"] != c["address"]).collect();
        // (another window of the same program is a dialog of its own as often as not: floating anyway)
        let first = !others.iter().any(|o| o["pid"] == c["pid"]);
        if first { super::OPENED.lock().unwrap_or_else(|e| e.into_inner()).push(addr.to_string()); }
        if !place { return; }
        let mut l = Vec::new();
        let size = if !first { None } else { sizes.iter().find(|s| s.0 == class).map(|s| (s.1 as i64, s.2 as i64)).or((w * 10 >= mw * 8 && h * 10 >= mh * 8).then_some((mw * 62 / 100, mh * 68 / 100))) };
        if let Some((a, b)) = size {
            (w, h) = (a.min(mw - 40), b.min(mh - 80));
            (x, y) = (mx + r[0] + (mw - r[0] - r[2] - w) / 2, my + r[1] + (mh - r[1] - r[3] - h) / 2);
            l.push(format!("dispatch resizewindowpixel exact {w} {h},address:{addr}"));
        }
        let mut d = 0;
        for _ in 0..12 {
            let hit = others.iter().any(|o| o["floating"].as_bool() == Some(true) && o["workspace"]["id"] == c["workspace"]["id"]
                && (o["at"][0].as_i64().unwrap_or(0) - x - d).abs() < 8 && (o["at"][1].as_i64().unwrap_or(0) - y - d).abs() < 8);
            if !hit { break; }
            d += 40;
        }
        if x + d + w > mx + mw || y + d + h > my + mh { d = 0; }
        if size.is_some() || d > 0 { l.push(format!("dispatch movewindowpixel exact {} {},address:{addr}", x + d, y + d)); }
        batch(&l);
    }

    /// a window's actions
    pub fn act(kind: &str, addr: &str, arg: i64) {
        let s = format!("address:{addr}");
        let l = match kind {
            "min" => vec![format!("dispatch movetoworkspacesilent special:{MIN},{s}")],
            "max" => vec![format!("dispatch focuswindow {s}"), "dispatch fullscreen 1".into()],
            "full" => vec![format!("dispatch focuswindow {s}"), "dispatch fullscreen 0".into()],
            "left" | "right" => half(kind == "right", addr),
            "pin" => vec![format!("dispatch pin {s}")],
            "ws" => vec![format!("dispatch movetoworkspacesilent {arg},{s}")],
            "close" => vec![format!("dispatch closewindow {s}")],
            "restore" => vec![format!("dispatch movetoworkspacesilent {arg},{s}"), format!("dispatch focuswindow {s}")],
            "focus" => vec![format!("dispatch focuswindow {s}")],
            _ => return,
        };
        batch(&l);
    }

    /// a window over one half of its screen, its title bar and border inside it
    fn half(right: bool, addr: &str) -> Vec<String> {
        let (clients, monitors) = (hyprctl_json("clients"), hyprctl_json("monitors"));
        let Some(c) = find(&clients, "address", &Value::from(addr)) else { return Vec::new() };
        let Some(m) = find(&monitors, "id", &c["monitor"]) else { return Vec::new() };
        let int = |o: &str| crate::hypr::ask(&format!("j/getoption {o}")).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["int"].as_i64());
        let bar = if super::bars_listed() && int("plugin:hyprbars:enabled") != Some(0) { int("plugin:hyprbars:bar_height").unwrap_or(0) } else { 0 };
        half_lines(right, addr, screen(m), int("general:border_size").unwrap_or(0), bar)
    }
    fn half_lines(right: bool, addr: &str, (mx, my, mw, mh, r): (i64, i64, i64, i64, [i64; 4]), border: i64, bar: i64) -> Vec<String> {
        const GAP: i64 = 6;
        let (x, y, w, h) = (mx + r[0] + GAP, my + r[1] + GAP, mw - r[0] - r[2] - 2 * GAP, mh - r[1] - r[3] - 2 * GAP);
        let hw = (w - GAP) / 2;
        let x = if right { x + w - hw } else { x };
        vec![format!("dispatch resizewindowpixel exact {} {},address:{addr}", hw - 2 * border, h - 2 * border - bar),
             format!("dispatch movewindowpixel exact {} {},address:{addr}", x + border, y + border + bar)]
    }

    /// an app's own minimise button (Hyprland's event)
    pub fn minimised(v: &Value, addr: &str) {
        if addr_ok(addr) && super::want(v).on { super::act("min", addr, 0); }
    }

    /// the minimised windows' workspace is never shown: one of them focused from elsewhere comes
    /// back to the workspace that's there
    pub fn special_shown(v: &Value) {
        if !super::want(v).on || !here() { return; }
        let w = hyprctl_json("activewindow");
        if w["workspace"]["name"].as_str() == Some(&format!("special:{MIN}")) {
            let monitors = hyprctl_json("monitors");
            if let (Some(a), Some(m)) = (w["address"].as_str(), find(&monitors, "id", &w["monitor"])) {
                act("restore", a, m["activeWorkspace"]["id"].as_i64().unwrap_or(1));
            }
        }
        let still = hyprctl_json("monitors").as_array().is_some_and(|l| l.iter().any(|m| m["specialWorkspace"]["name"].as_str() == Some(&format!("special:{MIN}"))));
        if still { batch(&[format!("dispatch togglespecialworkspace {MIN}")]); }
    }

    type Hidden = (Vec<(String, i64)>, Option<String>);
    static HIDDEN: Mutex<Option<Hidden>> = Mutex::new(None);

    /// Show desktop: the windows on the screens' workspaces put away, or those still away brought back
    pub fn show_desktop() {
        if !super::want(&crate::prefs::load()).on { return; }
        let clients = hyprctl_json("clients");
        let min = format!("special:{MIN}");
        let mut held = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((list, focus)) = held.take() {
            let mut l: Vec<String> = list.iter().filter(|(a, _)| find(&clients, "address", &Value::from(a.as_str())).is_some_and(|c| c["workspace"]["name"].as_str() == Some(&min)))
                .map(|(a, ws)| format!("dispatch movetoworkspacesilent {ws},address:{a}")).collect();
            if !l.is_empty() {
                if let Some(f) = focus { l.push(format!("dispatch focuswindow address:{f}")); }
                batch(&l);
                return;
            }
        }
        let seen: Vec<i64> = hyprctl_json("monitors").as_array().into_iter().flatten().filter_map(|m| m["activeWorkspace"]["id"].as_i64()).collect();
        let list: Vec<(String, i64)> = clients.as_array().into_iter().flatten().filter_map(|c| Some((c["address"].as_str().filter(|a| addr_ok(a))?.to_string(), c["workspace"]["id"].as_i64().filter(|w| seen.contains(w))?))).collect();
        if list.is_empty() { return; }
        let focus = clients.as_array().into_iter().flatten().find(|c| c["focusHistoryID"].as_i64() == Some(0)).and_then(|c| c["address"].as_str()).map(String::from);
        batch(&list.iter().map(|(a, _)| format!("dispatch movetoworkspacesilent {min},address:{a}")).collect::<Vec<_>>());
        *held = Some((list, focus));
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn versions() { assert_eq!(super::super::version("0.55.2"), (0, 55)); assert_eq!(super::super::version("0.53.3+ds"), (0, 53)); assert_eq!(super::super::version("1.0-rc"), (1, 0)); }

        fn w() -> Want { Want { on: true, floating: true, titlebars: true, no_bar: vec!["firefox".into(), "org.gnome.*".into(), "bad;one".into()], sizes: Vec::new(), double_ms: 300 } }

        /// nothing in a line may end it early (a batch is split at every ';'), and a button has its five parts
        #[test]
        fn lines_stay_whole() {
            let c = crate::palette::load();
            for new in [true, false] {
                let l = lines_as(&w(), Some((&c, "Odd, font; name", true)), new);
                assert!(l.iter().all(|x| x.starts_with("keyword ") && !x.contains(';') && !x.contains('\n')), "{l:?}");
                let b: Vec<&String> = l.iter().filter(|x| x.contains("hyprbars-button")).collect();
                assert_eq!(b.len(), 3);
                assert!(b.iter().all(|x| x.split(',').count() == 5), "{b:?}");
                assert_eq!(l.iter().any(|x| x.contains("match:class .*")), new);
                assert!(l.last().unwrap().contains("org\\.gnome\\..*") && !l.last().unwrap().contains("bad"));
            }
            assert!(!lines_as(&w(), None, true).iter().any(|x| x.contains("hyprbars")));
        }

        #[test]
        fn halves_meet_in_the_middle() {
            let s = (0, 0, 1920, 1080, [0, 0, 0, 48]);
            assert_eq!(half_lines(false, "0xa", s, 2, 34), ["dispatch resizewindowpixel exact 947 982,address:0xa", "dispatch movewindowpixel exact 8 42,address:0xa"]);
            assert_eq!(half_lines(true, "0xa", s, 2, 34)[1], "dispatch movewindowpixel exact 965 42,address:0xa");
        }
    }
}

#[cfg(test)]
mod bar_buttons {
    /// prints a title bar button's Lua (BAR_ACT=min|max|close), to try it with `hyprctl eval`
    #[test]
    #[ignore]
    fn print_bar_act() { println!("{}", super::bar_act_lua(&std::env::var("BAR_ACT").unwrap_or_else(|_| "min".into()))); }

    /// each title bar button's command stands alone (no MonolithDesk.barAct, gone after a reload)
    /// and fits in the [[…]] and '…' it's written in
    #[test]
    fn self_contained() {
        for k in ["close", "max", "min"] {
            let l = super::bar_act_lua(k);
            assert!(!l.contains("]]") && !l.contains('\''), "{k}");
            assert!(!l.contains("barAct"));
            if std::env::var("PRINT_BAR_ACT").is_ok() { println!("ACT {k} {l}"); }
        }
    }
}
