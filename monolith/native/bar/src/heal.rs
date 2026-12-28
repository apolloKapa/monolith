//! The shell looking after itself, and Settings → General → System check.
//!
//! * A shell that's stuck (its main loop hasn't come round for a minute) ends itself, and its
//!   keeper (`monolith native-run`) starts it again: before, a frozen bar stayed until a terminal
//!   was found for `monolith restart`.
//! * Your settings are kept as they were each day (settings.rs); a file cut short is mended from them.
//! * Safe mode: the keeper starts the shell with its own settings when it keeps stopping with yours.
//! * The page shows what `monolith doctor` finds (shell/scripts/doctor.py: it works without the
//!   shell too), repairs it, and has the ways back: an earlier day's settings, the version before.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{json, Value};
use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;
use crate::prefs::{Hit, Prefs};

/// questions the main loop hasn't answered yet
static OPEN: AtomicU32 = AtomicU32::new(0);
static BORN: AtomicU64 = AtomicU64::new(0);
fn secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// asked every few seconds from a thread of its own; `ask` puts the question to the main loop
/// (beat() is its answer). Counted in questions, not by the clock: asleep, nobody asks
const EVERY: u64 = 6;
const STUCK: u32 = 10;
pub fn watch(ask: impl Fn() -> bool + Send + 'static) {
    BORN.store(secs(), Ordering::Relaxed);
    std::thread::spawn(move || {
        let mut n = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(EVERY));
            let open = OPEN.fetch_add(1, Ordering::Relaxed);
            if open >= STUCK {
                eprintln!("the shell was stuck for {} seconds: it ends, and is started again", open as u64 * EVERY);
                // (nothing of it can be put away tidily: its main loop doesn't come back)
                unsafe { libc::_exit(76) }
            }
            if !ask() { return; }
            n += 1;
            // (up for a minute with these settings: they're worth keeping. On a thread of its own:
            // this one never touches the disk, or a home folder that stopped answering held it too)
            if n == 25 || n % 600 == 25 { std::thread::spawn(daily); }
            if n == 10 || n % 600 == 0 { std::thread::spawn(|| { if let Some(day) = today() { crate::settings::keep_copy(&day); } }); }
        }
    });
}
pub fn beat() { OPEN.store(0, Ordering::Relaxed); }
fn today() -> Option<String> { std::process::Command::new("date").arg("+%F").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|d| d.len() == 10) }
/// what the doctor's told
pub fn health() -> String {
    json!({ "up": secs().saturating_sub(BORN.load(Ordering::Relaxed)), "safe": crate::settings::safe(), "pid": std::process::id(), "desktop": crate::carry::desktop() }).to_string()
}

/// once, a moment after the start: what happened is said (safe mode, a settings file mended)
pub fn say(mended: Option<String>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        let tell = |title: &str, body: &str, acts: &[(&str, &str)]| -> String {
            let mut c = std::process::Command::new("notify-send");
            c.args(["-a", "Monolith", "-u", "critical"]);
            for (k, l) in acts { c.args(["-A", &format!("{k}={}", crate::i18n::tr(l))]); }
            c.args([title, body]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
        };
        if let Some(day) = mended {
            let body = if day.is_empty() { crate::i18n::tr("It was cut short, and there was no copy yet. It's kept beside the new one: ~/.config/monolith").to_string() }
                else { crate::i18n::trf("It was cut short, so your settings of {} are back. The broken file is kept beside it: ~/.config/monolith", &[&day]) };
            tell(crate::i18n::tr("The settings file couldn't be read"), &body, &[]);
        }
        if crate::settings::safe() {
            match tell(crate::i18n::tr("Monolith is in safe mode"), crate::i18n::tr("It kept stopping with your settings, so it started with its own. Yours are untouched, and nothing you change now is kept."), &[("again", "Try mine again"), ("check", "What can I do?")]).as_str() {
                "again" => restart(),
                "check" => { crate::reap::bg(std::process::Command::new("monolith").args(["settings", "health"]).spawn()); }
                _ => {}
            }
        }
    });
}
/// the day's own look, a while after the login: said only when something that worked no longer does
/// (looked at twice, a minute apart: just after a login things are still starting)
fn daily() {
    if crate::settings::safe() || crate::settings::get("health.daily").as_bool() == Some(false) { return; }
    let Some(day) = today() else { return };
    let mark = crate::settings::copies_dir().with_file_name("doctor-day");
    if std::fs::read_to_string(&mark).is_ok_and(|t| t.trim() == day) { return; }
    let last = crate::settings::copies_dir().with_file_name("doctor.json");
    let before = std::fs::read_to_string(last).ok().and_then(|t| read(&t)).map(|x| x.1).unwrap_or_default();
    let look = || std::process::Command::new("monolith").args(["doctor", "--check", "--json"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok().and_then(|o| read(&String::from_utf8_lossy(&o.stdout))).map(|x| x.1).unwrap_or_default();
    let first = news(&before, &look());
    let _ = std::fs::write(&mark, day + "\n");
    if first.is_empty() { return; }
    std::thread::sleep(Duration::from_secs(60));
    let now = look();
    let Some(f) = now.iter().find(|f| f.status == "fix" && first.contains(&f.id)) else { return };
    let o = std::process::Command::new("notify-send").args(["-a", "Monolith", "-A", &format!("fix={}", crate::i18n::tr(&f.fix)), "-A", &format!("show={}", crate::i18n::tr("Show me")), crate::i18n::tr(&f.title), &f.text]).output();
    match o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default().as_str() {
        "fix" => ask(&["--repair", &f.id]),
        "show" => crate::reap::bg(std::process::Command::new("monolith").args(["settings", "health"]).spawn()),
        _ => {}
    }
}
/// what can be repaired now and was fine (or not looked at) before
fn news(before: &[Found], now: &[Found]) -> Vec<String> {
    now.iter().filter(|f| f.status == "fix" && !f.ignored && !before.iter().any(|b| b.id == f.id && b.status == "fix")).map(|f| f.id.clone()).collect()
}
/// the shell started anew, from outside of it (a restart that was its own child would go with it)
pub fn restart() { crate::reap::bg(std::process::Command::new("setsid").args(["-f", "monolith", "restart"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()); }

// ── a screen's change, put back unless it's kept ──

/// A resolution or a rate the screen can't show, a turn, a scale that leaves nothing to press, the
/// screen you look at switched off: there was no way back without seeing. It goes back by itself
/// after a while unless you say it's fine. (`old`: how it was before the first of a row of changes)
pub struct Keep { pub key: &'static str, pub old: Value, pub until: std::time::Instant, note: std::sync::Arc<AtomicU32>, said: std::sync::Arc<AtomicU32> }
pub const KEEP_FOR: Duration = Duration::from_secs(15);
pub fn risky(key: &str) -> bool {
    key.starts_with("dispsize:") || key.starts_with("disprot:") || key.starts_with("niri-off:output") || (key.starts_with("niri:output") && matches!(key.rsplit('|').next(), Some("mode" | "scale" | "transform")))
}
impl Keep {
    pub fn new(key: &'static str, old: Value) -> Keep {
        let (note, said) = (std::sync::Arc::new(AtomicU32::new(0)), std::sync::Arc::new(AtomicU32::new(0)));
        let (n, s) = (note.clone(), said.clone());
        std::thread::spawn(move || {
            use std::io::BufRead;
            // (a moment for the screen to come up in it)
            std::thread::sleep(Duration::from_millis(900));
            let Ok(mut c) = std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "-p", "-A", &format!("keep={}", crate::i18n::tr("Keep it")), "-A", &format!("back={}", crate::i18n::tr("Go back")),
                crate::i18n::tr("Keep the screen like this?"), &crate::i18n::trf("It goes back by itself in {} seconds.", &[&(KEEP_FOR.as_secs())])]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return };
            for l in std::io::BufReader::new(c.stdout.take().unwrap()).lines().map_while(Result::ok) {
                match l.trim() { "keep" => s.store(1, Ordering::Relaxed), "back" => s.store(2, Ordering::Relaxed), id => if let Ok(id) = id.parse() { n.store(id, Ordering::Relaxed) } }
            }
            let _ = c.wait();
        });
        Keep { key, old, until: std::time::Instant::now() + KEEP_FOR + Duration::from_secs(1), note, said }
    }
    /// None: still asking; Some(true): kept; Some(false): back
    pub fn answer(&self) -> Option<bool> {
        match self.said.load(Ordering::Relaxed) { 1 => Some(true), 2 => Some(false), _ => (std::time::Instant::now() >= self.until).then_some(false) }
    }
    pub fn note(&self) -> u32 { self.note.load(Ordering::Relaxed) }
}

// ── the page ──

#[derive(Clone, Debug, PartialEq)]
pub struct Found { pub id: String, pub group: String, pub title: String, pub status: String, pub text: String, pub fix: String, pub step: String, pub ignored: bool, pub repaired: Option<bool> }
#[derive(Clone, Default)]
struct Page { list: Vec<Found>, at: u64, busy: String, asked: bool, all: bool, days: Vec<String>,
    /// it was asked and gave no answer (its command isn't there, or broke off)
    failed: bool }
static PAGE: std::sync::Mutex<Option<Page>> = std::sync::Mutex::new(None);
fn page<R>(f: impl FnOnce(&mut Page) -> R) -> R { let mut g = PAGE.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(Page::default)) }

fn read(t: &str) -> Option<(u64, Vec<Found>)> {
    let v: Value = serde_json::from_str(t).ok()?;
    let s = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let l = v["checks"].as_array()?.iter().map(|x| {
        let args: Vec<String> = x["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
        let refs: Vec<&dyn std::fmt::Display> = args.iter().map(|a| a as &dyn std::fmt::Display).collect();
        // (its sentence in your language, then what it's about put in)
        let d = s(x, "detail");
        let text = if refs.is_empty() { crate::i18n::tr(&d).to_string() } else { crate::i18n::trf(crate::prefs::intern(&d), &refs) };
        Found { id: s(x, "id"), group: s(x, "group"), title: s(x, "title"), status: s(x, "status"), text, fix: s(x, "fix"), step: s(x, "step"), ignored: x["ignored"].as_bool() == Some(true), repaired: x["repaired"].as_bool() }
    }).collect();
    Some((v["at"].as_u64().unwrap_or(0), l))
}

/// the doctor asked in the background: `--check`, `--repair ID`, `--ignore ID`…
pub fn ask(args: &[&str]) {
    let what = args.join(" ");
    if page(|p| { p.asked = true; if p.busy.is_empty() { p.busy = what.clone(); false } else { true } }) { return; }
    crate::pages::redraw();
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        let out = std::process::Command::new("monolith").arg("doctor").args(&args).arg("--json").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        // (so quick that a press looked like nothing happened)
        if let Some(d) = Duration::from_millis(500).checked_sub(t0.elapsed()) { std::thread::sleep(d); }
        let got = read(&out);
        let days = crate::settings::copies().iter().filter_map(|c| c.file_stem().map(|n| n.to_string_lossy().to_string())).collect();
        page(|p| { p.busy.clear(); p.days = days; p.failed = got.is_none(); if let Some((at, l)) = got { p.at = at; p.list = l; } });
        crate::pages::redraw();
    });
}
/// the version kept from before the last update (installer: deploy.sh keep_before)
pub fn before_version() -> String {
    let d = std::env::var("HOME").unwrap_or_default() + "/.local/share/monolith-before/share/version.txt";
    std::fs::read_to_string(d).unwrap_or_default().trim().to_string()
}

/// a press on the page (main.rs sends `health:do`)
pub fn press(v: &str) {
    match v.split_once(' ').unwrap_or((v, "")) {
        ("check", _) => ask(&["--check"]),
        ("repair", "") => ask(&["--repair"]),
        ("repair", id) => ask(&["--repair", id]),
        ("ignore", id) => ask(&["--ignore", id]),
        ("unignore", id) => ask(&["--unignore", id]),
        ("restart", _) => restart(),
        ("all", _) => { page(|p| p.all = !p.all); crate::pages::redraw(); }
        ("copy", c) => { crate::clips::copy_text(c); }
        ("report", _) => {
            std::thread::spawn(|| {
                let Ok(o) = std::process::Command::new("monolith").args(["doctor", "--report", "-"]).stdin(std::process::Stdio::null()).output() else { return };
                crate::clips::copy_text(&String::from_utf8_lossy(&o.stdout));
                crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", crate::i18n::tr("The report is copied"), crate::i18n::tr("Your name and home folder are left out. Read it through before you post it.")]).spawn());
            });
        }
        ("day", d) => { if crate::settings::bring_back(d) { restart(); } }
        _ => {}
    }
}

fn faint(mut c: Color, k: f32) -> Color { c.set_alpha((c.alpha() * k).clamp(0.0, 1.0)); c }
fn hit(v: &str) -> Hit { Hit::Set("health:do", crate::prefs::intern(v)) }

/// a card of the page: how tall it is (and drawn, when `pm` is there)
pub fn card(p: &mut Painter, kind: &str, x: f32, y: f32, w: f32, mut pm: Option<&mut PixmapMut>, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, s: f32) -> Option<f32> {
    let pg = page(|p| p.clone());
    if !pg.asked { ask(&["--check"]); }
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let error = p.colors.m("error", (255, 180, 171), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    let bad = |f: &&Found| !f.ignored && matches!(f.status.as_str(), "fix" | "you");
    match kind {
        "health:top" => {
            let (fixes, yours) = (pg.list.iter().filter(bad).filter(|f| f.status == "fix").count(), pg.list.iter().filter(bad).filter(|f| f.status == "you").count());
            let (busy, failed) = (!pg.busy.is_empty(), pg.failed && pg.busy.is_empty());
            let first = pg.list.is_empty() && !failed;
            let wrong = fixes + yours > 0;
            let repairs = pg.busy.starts_with("--repair");
            let head = if failed { crate::i18n::tr("The check didn't run").to_string() } else if first || busy && !repairs { crate::i18n::tr("Looking…").to_string() } else if !wrong { crate::i18n::tr("Everything's fine").to_string() } else if fixes + yours == 1 { crate::i18n::tr("1 thing isn't right").to_string() } else { crate::i18n::trf("{} things aren't right", &[&(fixes + yours)]) };
            let line = if repairs { crate::i18n::tr("Repairing, then looking again…").to_string() } else if first { String::new() }
                    else if failed { crate::i18n::tr("In a terminal, monolith doctor says more").to_string() }
                    else if fixes > 0 && yours > 0 { crate::i18n::trf("{} can be repaired here, {} need a step of yours", &[&fixes, &yours]) } else if fixes > 0 { crate::i18n::tr("It can be repaired here").to_string() } else if yours > 0 { crate::i18n::tr("It needs a step of yours: written below").to_string() }
                    else { crate::i18n::trf("{} things looked at, {}", &[&pg.list.iter().filter(|f| f.status != "skip").count(), &ago(pg.at)]) };
            let mut acts: Vec<(&'static str, &'static str, bool, Hit)> = Vec::new();
            if fixes > 0 { acts.push((if fixes == 1 { "Repair it" } else { "Repair all" }, "build", true, hit("repair"))); }
            acts.push(("Check again", "refresh", false, hit("check")));
            acts.push(("Restart the shell", "restart_alt", false, hit("restart")));
            acts.push(("Copy a report", "content_copy", false, hit("report")));
            let aw = acts.iter().map(|a| crate::prefs::button_w(p, a.0, a.1, s)).sum::<f32>() + 8.0 * (acts.len() - 1) as f32;
            // (as Updates & about begins: the badge, the words, the buttons at the end, or under the
            // words where there's no room beside them)
            let bare = crate::prefisl::on(st);
            let r = if w < 460.0 { 36.0 } else { 48.0 };
            let edge = if bare { 14.0 } else { 22.0 };
            let tx = x + edge + 2.0 * r + 22.0;
            let all = x + w - 18.0 - tx;
            // (room for the widest words: the buttons don't move when it begins to look)
            let need = [head.as_str(), crate::i18n::tr("Everything's fine"), crate::i18n::tr("Looking…")].into_iter().map(|t| p.width_k(t, 28.0 * s, 3) / s).fold(0.0, f32::max);
            let beside = need + 28.0 + aw <= all;
            let room = if beside { all - 28.0 - aw } else { all };
            let hpx = [28.0f32, 25.0, 22.0, 19.0].into_iter().find(|k| p.width_k(&head, k * s, 3) <= room * s).unwrap_or(19.0);
            let words = 28.0 + 12.0 + 19.0;
            // (the buttons under the words: as many rows as they need)
            let rows = if beside { 0 } else { let (mut n, mut bx) = (1, 0.0); for a in &acts { let bw = crate::prefs::button_w(p, a.0, a.1, s); if bx > 0.0 && bx + bw > all { n += 1; bx = 0.0; } bx += bw + 8.0; } n };
            let inner = words + rows as f32 * 46.0 + if beside { 0.0 } else { 6.0 };
            let total = inner.max(2.0 * r) + 2.0 * if bare { 14.0 } else { 22.0 };
            let top = y + (total - inner) / 2.0;
            if let Some(pm) = pm.as_deref_mut() {
                crate::prefs::boxed(pm, x, y, w, total, 18.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
                let looks = busy || first;
                crate::badge::draw(p, pm, "health", x + edge + r, y + total / 2.0, r, if looks { "refresh" } else if failed { "priority_high" } else if wrong { "build" } else { "check" }, if failed { highest } else { accent }, if failed { text } else { on_accent }, if failed { crate::badge::Turn::No } else if looks { crate::badge::Turn::Fast } else { crate::badge::Turn::Slow }, s);
                let head = p.fit(&head, hpx * s, 3, room * s);
                let line = p.fit(&line, 13.0 * s, 0, room * s);
                p.text_k(pm, &head, tx * s, (top + 14.0) * s, hpx * s, text, 3);
                p.text_k(pm, &line, tx * s, (top + 28.0 + 12.0 + 9.5) * s, 13.0 * s, sub, 0);
            }
            let (mut bx, mut mid) = if beside { (x + w - 18.0 - aw, y + total / 2.0) } else { (tx, top + words + 6.0 + 27.0) };
            for (label, icon, main, ht) in acts {
                let bw = crate::prefs::button_w(p, label, icon, s);
                if !beside && bx > tx && bx + bw > tx + all { bx = tx; mid += 46.0; }
                crate::pages::press(p, pm.as_deref_mut(), bx, mid, label, icon, main, ht, st, hits, s);
                bx += bw + 8.0;
            }
            Some(total)
        }
        "health:list" => {
            // what's wrong first, then what's worth knowing, then (opened) what's fine and what's ignored
            let rank = |f: &Found| if f.ignored { 4 } else { match f.status.as_str() { "fix" => 0, "you" => 1, "note" => 2, _ => 3 } };
            let mut l: Vec<&Found> = pg.list.iter().filter(|f| f.status != "skip" && (pg.all || rank(f) < 3)).collect();
            l.sort_by_key(|f| rank(f));
            let quiet = pg.list.iter().filter(|f| f.status != "skip" && rank(f) >= 3).count();
            let mut cy = y;
            for f in l {
                let r = rank(f);
                let mut acts: Vec<(&'static str, &'static str, bool, Hit)> = Vec::new();
                if r == 0 { acts.push((crate::prefs::intern(&f.fix), "build", true, hit(&format!("repair {}", f.id)))); }
                if (r == 1 || r == 2) && !f.step.is_empty() { acts.push(("Copy the step", "content_copy", r == 1, hit(&format!("copy {}", f.step)))); }
                if r < 3 { acts.push(("Ignore", "", false, hit(&format!("ignore {}", f.id)))); }
                if r == 4 { acts.push(("Show again", "", false, hit(&format!("unignore {}", f.id)))); }
                let aw: f32 = acts.iter().map(|a| crate::prefs::button_w(p, a.0, a.1, s) + 8.0).sum();
                let room = w - 58.0 - 14.0 - aw - 8.0;
                let mut said = f.text.clone();
                if let Some(ok) = f.repaired { said = format!("{} {said}", crate::i18n::tr(if ok { "Repaired." } else { "The repair ran, but it's still there." })); }
                let lines = if said.trim().is_empty() { Vec::new() } else { crate::pages::wrap(p, &said, 12.0 * s, room * s) };
                let step = if r < 3 && !f.step.is_empty() { crate::pages::wrap(p, &f.step, 11.5 * s, (room - 20.0) * s) } else { Vec::new() };
                let h = (34.0 + lines.len() as f32 * 17.0 + if step.is_empty() { 0.0 } else { 12.0 + step.len() as f32 * 16.0 } + 6.0).max(if r >= 3 { 44.0 } else { 60.0 });
                if let Some(pm) = pm.as_deref_mut() {
                    crate::prefs::boxed(pm, x, cy, w, h, 16.0, crate::prefrail::plain(if r >= 3 { faint(high, 0.6) } else { high }), crate::prefrail::edge(ow), oc, s);
                    let (icon, ink) = match r { 0 => ("error", error), 1 => ("handyman", accent), 2 => ("info", sub), 3 => ("check_circle", accent), _ => ("visibility_off", sub) };
                    crate::cc::glyph_f(p, pm, icon, x + 28.0, cy + if lines.is_empty() && step.is_empty() { h / 2.0 } else { 26.0 }, 22.0, ink, s, r != 2);
                    let t = p.fit(crate::i18n::tr(&f.title), 14.0 * s, 5, room * s);
                    let ty = if lines.is_empty() && step.is_empty() { cy + h / 2.0 } else { cy + 20.0 };
                    p.text_k(pm, &t, (x + 58.0) * s, ty * s, 14.0 * s, text, 5);
                    let mut ly = cy + 40.0;
                    for t in &lines { p.text_k(pm, t, (x + 58.0) * s, ly * s, 12.0 * s, sub, 0); ly += 17.0; }
                    if !step.is_empty() {
                        let bh = step.len() as f32 * 16.0 + 8.0;
                        Painter::pill(pm, (x + 58.0) * s, (ly - 6.0) * s, room * s, bh * s, 8.0 * s, faint(highest, 0.8));
                        ly += 6.0;
                        for t in &step { p.text_k(pm, t, (x + 68.0) * s, ly * s, 11.5 * s, text, 0); ly += 16.0; }
                    }
                }
                let mut bx = x + w - 14.0 - aw + 8.0;
                let mid = if h > 72.0 { cy + 30.0 } else { cy + h / 2.0 };
                for (label, icon, main, ht) in acts { bx += crate::pages::press(p, pm.as_deref_mut(), bx, mid, label, icon, main, ht, st, hits, s) + 8.0; }
                cy += h + 8.0;
            }
            if quiet > 0 {
                let label = if pg.all { crate::i18n::tr("Show less").to_string() } else { crate::i18n::trf("Show the {} that are fine", &[&quiet]) };
                let bx = if crate::prefisl::on(st) { x + 14.0 } else { x };
                crate::pages::press(p, pm.as_deref_mut(), bx, cy + 20.0, crate::prefs::intern(&label), "", false, hit("all"), st, hits, s);
                cy += 48.0;
            }
            Some((cy - y - 8.0).max(1.0))
        }
        "health:changes" => Some(crate::undo::card(p, pm, x, y, w, s, st, hits)),
        "health:days" => {
            // the days there's a copy of, as chips; the first is how today began
            let why = if pg.days.is_empty() { "A copy of your settings is kept each day they change, once the shell has run a while with them. None yet." } else { "Your settings as they were at the start of a day. One pressed comes back, and the shell restarts; how they are now is kept beside them (~/.config/monolith/next.json.before-going-back)." };
            let lines = crate::pages::wrap(p, crate::i18n::tr(why), 12.0 * s, (w - 36.0) * s);
            let mut spots = Vec::new();
            let (mut cx, mut row) = (x + 18.0, 0);
            for d in &pg.days {
                let bw = crate::prefs::button_w(p, crate::prefs::intern(d), "history", s);
                if cx + bw > x + w - 18.0 && cx > x + 18.0 { cx = x + 18.0; row += 1; }
                spots.push((cx, row, d.clone()));
                cx += bw + 8.0;
            }
            let top = 16.0 + lines.len() as f32 * 17.0 + 10.0;
            let total = if spots.is_empty() { top } else { top + (row + 1) as f32 * 48.0 + 6.0 };
            if let Some(pm) = pm.as_deref_mut() {
                crate::prefs::boxed(pm, x, y, w, total, 16.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
                let mut ly = y + 24.0;
                for t in &lines { p.text_k(pm, t, (x + 18.0) * s, ly * s, 12.0 * s, sub, 0); ly += 17.0; }
            }
            for (bx, r, d) in spots { crate::pages::press(p, pm.as_deref_mut(), bx, y + top + r as f32 * 48.0 + 20.0, crate::prefs::intern(&d), "history", false, hit(&format!("day {d}")), st, hits, s); }
            Some(total)
        }
        _ => None,
    }
}
/// the version before the last update, when it's kept
pub fn before() -> String {
    static AT: std::sync::Mutex<Option<(std::time::Instant, String)>> = std::sync::Mutex::new(None);
    let mut g = AT.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(20)) { *g = Some((std::time::Instant::now(), before_version())); }
    g.as_ref().map(|x| x.1.clone()).unwrap_or_default()
}

pub fn ago(at: u64) -> String {
    let m = secs().saturating_sub(at) / 60;
    if m < 1 { crate::i18n::tr("just now").to_string() } else if m < 60 { crate::i18n::trf("{} min ago", &[&m]) } else { crate::i18n::trf("{} h ago", &[&(m / 60)]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn which_changes_go_back() {
        for k in ["dispsize:output \"DP-1\"", "disprot:output \"DP-1\"", "niri:output \"DP-1\"|mode", "niri:output \"DP-1\"|scale", "niri-off:output \"DP-1\""] { assert!(risky(k), "{k}"); }
        for k in ["niri-off:animations", "niri:layout|gaps", "niri:output \"DP-1\"|position", "bright:DP-1", "display:pick"] { assert!(!risky(k), "{k}"); }
    }
    /// what the doctor writes is what the page reads, its values put into the sentence
    #[test]
    fn the_doctors_words_are_read() {
        let (at, l) = read(r#"{"at":5,"checks":[{"id":"a","group":"g","title":"T","status":"fix","detail":"{} of them run at once: two bars, everything twice","args":["2"],"fix":"Restart it","step":"","ignored":false,"repaired":false},{"id":"b","status":"ok","detail":"","args":[]}]}"#).unwrap();
        assert_eq!((at, l.len()), (5, 2));
        assert_eq!(l[0].text, "2 of them run at once: two bars, everything twice");
        assert_eq!((l[0].repaired, l[1].repaired), (Some(false), None));
        assert!(read("nonsense").is_none());
        // (the same fault twice is told once)
        assert_eq!(news(&[], &l), ["a"]);
        assert!(news(&l, &l).is_empty());
    }
}
