//! The equalizer (Media → Equaliser): ten bands of PipeWire's own filters, in a small `pipewire`
//! of its own (a filter chain) that runs only while it's on: some 4 MB, where EasyEffects took
//! over 100. WirePlumber puts it between the apps and whatever output is in use (a "smart filter",
//! 0.5 and newer), so the output stays the default one: the volume keys, the outputs' list, the
//! levels and headphones being plugged in work as without it.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const FREQS: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// the filter as the sound server knows it (its other end: "monolith_eq_out")
pub const NODE: &str = "monolith_eq";
/// one of the equalizer's own ends: not an output to pick, not an app that plays
pub fn ours(name: &str) -> bool { name.starts_with(NODE) }

/// the equaliser as set (eq.*), and whether it can work here ("pipewire": the sound isn't
/// PipeWire's, "old": a WirePlumber without smart filters)
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Eq { pub gains: [f32; 10], pub preset: String, pub enabled: bool, pub missing: String }

pub fn read() -> Eq { Eq { missing: missing().into(), ..read_from(&crate::settings::current()["eq"]) } }
fn read_from(v: &serde_json::Value) -> Eq {
    let mut gains = [0.0; 10];
    for (i, g) in v["gains"].as_array().into_iter().flatten().take(10).enumerate() { gains[i] = (g.as_f64().unwrap_or(0.0) as f32).clamp(-12.0, 12.0); }
    Eq { gains, preset: v["preset"].as_str().unwrap_or("Flat").into(), enabled: v["enabled"].as_bool() == Some(true), missing: String::new() }
}

fn missing() -> &'static str {
    if crate::audio::backend() != crate::audio::Backend::Wp { return "pipewire"; }
    static OLD: OnceLock<bool> = OnceLock::new();
    if *OLD.get_or_init(|| Command::new("wireplumber").arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output().is_ok_and(|o| too_old(&String::from_utf8_lossy(&o.stdout)))) { "old" } else { "" }
}
/// "Linked with libwireplumber 0.4.13" (nothing that can be read: taken as new enough)
fn too_old(said: &str) -> bool {
    let mut n = said.split_whitespace().rfind(|w| w.starts_with(|c: char| c.is_ascii_digit())).unwrap_or("").split('.').map(|p| p.parse::<u32>().ok());
    matches!((n.next().flatten(), n.next().flatten()), (Some(0), Some(m)) if m < 5)
}

/// kept (eq.*) and put on
pub fn apply(e: &Eq) {
    // (the three in one write: one at a time, a write that stopped halfway brought the new curve
    // back under the old name. And a failed one is said (#658))
    let mut all = crate::settings::current()["eq"].as_object().cloned().unwrap_or_default();
    all.insert("gains".into(), serde_json::json!(e.gains.iter().map(|g| *g as f64).collect::<Vec<_>>()));
    all.insert("preset".into(), e.preset.clone().into());
    all.insert("enabled".into(), e.enabled.into());
    if !crate::settings::write("eq", serde_json::Value::Object(all)) { say("The equalizer wasn't saved", "It's on for now, but comes back as it was"); }
    send(e);
}

fn say(title: &str, line: &str) {
    crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr(title), crate::i18n::tr(line)]).spawn());
}

static WANT: Mutex<Option<[f32; 10]>> = Mutex::new(None);
/// (true: the sound server said something of itself, a new default output say)
static WAKE: OnceLock<Mutex<Sender<bool>>> = OnceLock::new();

/// put on, nothing kept (a band while it's dragged)
pub fn send(e: &Eq) {
    *WANT.lock().unwrap_or_else(|p| p.into_inner()) = (e.enabled && e.missing.is_empty()).then_some(e.gains);
    if let Some(w) = WAKE.get() { if let Ok(w) = w.lock() { let _ = w.send(false); } }
}

/// the settings looked at now and then: changed some other way than on the page (a profile, a
/// backup brought back, undo), it follows
pub fn follow() {
    static LAST: Mutex<Option<serde_json::Value>> = Mutex::new(None);
    let now = crate::settings::current()["eq"].clone();
    let mut l = LAST.lock().unwrap_or_else(|p| p.into_inner());
    if l.as_ref() != Some(&now) { *l = Some(now); drop(l); send(&read()); }
}

fn conf_file() -> std::path::PathBuf { crate::secure::runtime_dir().join("monolith-eq.conf") }

fn conf(gains: &[f32; 10]) -> String {
    let nodes = FREQS.iter().zip(gains).enumerate().map(|(i, (f, g))| format!("  {{ type = builtin name = b{i} label = bq_peaking control = {{ \"Freq\" = {f}.0 \"Q\" = 1.5 \"Gain\" = {g:.2} }} }}\n")).collect::<String>();
    let links = (0..9).map(|i| format!("  {{ output = \"b{i}:Out\" input = \"b{}:In\" }}\n", i + 1)).collect::<String>();
    // (its levels are never the server's to keep: a quiet one from some day would stay under it.
    // The lowest of outputs: with none left it isn't taken for one)
    format!(r#"# Monolith's equalizer (Media → Equaliser), written each time it's switched on
context.properties = {{ log.level = 1 }}
context.spa-libs = {{ audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }}
context.modules = [
 {{ name = libpipewire-module-rt args = {{ nice.level = -11 }} flags = [ ifexists nofail ] }}
 {{ name = libpipewire-module-protocol-native }}
 {{ name = libpipewire-module-client-node }}
 {{ name = libpipewire-module-adapter }}
 {{ name = libpipewire-module-filter-chain args = {{
  node.description = "Monolith Equalizer" media.name = "Monolith Equalizer"
  filter.graph = {{ nodes = [
{nodes}  ] links = [
{links}  ] inputs = [ "b0:In" ] outputs = [ "b9:Out" ] }}
  audio.channels = 2 audio.position = [ FL FR ]
  capture.props = {{ node.name = "{NODE}" media.class = Audio/Sink filter.smart = true filter.smart.name = "monolith-eq" priority.session = -1 priority.driver = 1 state.restore-props = false }}
  playback.props = {{ node.name = "{NODE}_out" node.passive = true state.restore-props = false state.restore-target = false }}
 }} }}
]
"#)
}

fn start(gains: &[f32; 10]) -> Option<Child> {
    let file = conf_file();
    std::fs::File::create(&file).and_then(|mut f| f.write_all(conf(gains).as_bytes())).ok()?;
    let mut cmd = Command::new("pipewire");
    cmd.arg("-c").arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // (it goes with the shell; the thread that starts it is there as long)
    #[cfg(target_os = "linux")]
    unsafe { use std::os::unix::process::CommandExt; cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
    cmd.spawn().ok()
}
/// the bands of the running one: at once, with no gap in the sound
fn set(gains: &[f32; 10]) -> bool {
    let p = gains.iter().enumerate().map(|(i, g)| format!("\"b{i}:Gain\" {g:.2} ")).collect::<String>();
    // (pw-cli ends well whatever happens: it says what it set, or an error)
    Command::new("pw-cli").args(["s", NODE, "Props", &format!("{{ params = [ {p}] }}")]).stdin(Stdio::null()).stderr(Stdio::null()).output().is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("Error") && !o.stdout.is_empty())
}
/// pw-cli is here (Alpine keeps it apart): without it the filter is started again for new bands
fn live() -> bool { std::env::var("PATH").unwrap_or_default().split(':').any(|d| !d.is_empty() && std::path::Path::new(d).join("pw-cli").is_file()) }
fn there() -> bool {
    Command::new("pactl").args(["list", "short", "sinks"]).stdin(Stdio::null()).stderr(Stdio::null()).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split('\t').nth(1) == Some(NODE)))
}
fn stop(c: &mut Child) {
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM); }
    for _ in 0..40 { if !matches!(c.try_wait(), Ok(None)) { return; } std::thread::sleep(Duration::from_millis(25)); }
    let _ = c.kill();
    let _ = c.wait();
}

/// for as long as the shell runs: the filter is there while it's wanted, with the bands as they are
pub fn watch() {
    let (tx, rx) = channel::<bool>();
    let _ = WAKE.set(Mutex::new(tx.clone()));
    let lines = crate::pulse::listen();
    std::thread::spawn(move || { for l in lines { if l.contains(" server ") && tx.send(true).is_err() { return; } } });
    std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(leave_easyeffects);
        follow();
        let mut on: Option<(Child, [f32; 10])> = None;
        let mut fell: Vec<Instant> = Vec::new();
        let mut round = crate::pulse::round();
        let mut asked = false;
        loop {
            let mut said = false;
            match rx.recv_timeout(if on.is_some() || !fell.is_empty() { Duration::from_secs(3) } else { Duration::from_secs(3600) }) {
                Ok(s) => { said = s; while let Ok(s) = rx.try_recv() { said |= s; } }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // (a band dragged, and only a new start brings it: once it's quiet for a moment)
            let live = on.is_none() || live();
            if !live { while rx.recv_timeout(Duration::from_millis(350)).is_ok() {} }
            let want = *WANT.lock().unwrap_or_else(|p| p.into_inner());
            // (the sound server started again: the filter went with it, whether its program knows or not)
            let r = crate::pulse::round();
            if r != round {
                round = r;
                fell.clear();
                if on.is_some() && !there() { if let Some((mut c, _)) = on.take() { stop(&mut c); } }
            }
            if on.as_mut().is_some_and(|(c, _)| !matches!(c.try_wait(), Ok(None))) { on = None; fell.push(Instant::now()); }
            // (with no output left it's the default itself, and the volume keys turned it down: it would
            // stay quiet under the next one)
            if said && on.is_some() { for a in [["set-sink-volume", NODE, "100%"], ["set-sink-mute", NODE, "0"]] { let _ = Command::new("pactl").args(a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(); } }
            // (switched off and on again: tried anew)
            if want.is_some() != asked { asked = want.is_some(); fell.clear(); }
            fell.retain(|t| t.elapsed() < Duration::from_secs(600));
            match (want, &mut on) {
                (None, Some((c, _))) => { stop(c); on = None; let _ = std::fs::remove_file(conf_file()); }
                (Some(g), None) if fell.len() < 3 => {
                    match start(&g) { Some(c) => on = Some((c, g)), None => fell.push(Instant::now()) }
                }
                // (its three tries used up: said once, if there's a sound server at all)
                (Some(_), None) if fell.len() == 3 => {
                    if crate::pulse::running() { say("The equalizer couldn't be put on", "PipeWire didn't load it"); }
                    fell.push(Instant::now());
                }
                (Some(g), Some((_, is))) if *is != g => {
                    // (just started, it may not be there yet)
                    if live && (0..20).any(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(50)); } set(&g) }) { *is = g; }
                    // (no pw-cli here, or it can't: started again with the new bands)
                    else if let Some((mut c, _)) = on.take() { stop(&mut c); let g = WANT.lock().unwrap_or_else(|p| p.into_inner()).unwrap_or(g); on = start(&g).map(|c| (c, g)); }
                }
                _ => {}
            }
        }
    });
}

// ── from the days it ran through EasyEffects ──

const EE_ID: &str = "com.github.wwmm.easyeffects";

/// EasyEffects still has Monolith's preset on: opened again, or still running from before the
/// update, its equalizer would come on top of this one. Taken out of it once, and what was on
/// before Monolith's put back; one that ran only for this is closed. It isn't uninstalled
fn leave_easyeffects() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = |v: &str, d: &str| std::env::var(v).ok().filter(|x| x.starts_with('/')).unwrap_or_else(|| format!("{home}/{d}"));
    let own = format!("{home}/.var/app/{EE_ID}");
    let before = format!("{}/monolith/eq-before", dir("XDG_STATE_HOME", ".local/state"));
    for (data, config, flatpak) in [(dir("XDG_DATA_HOME", ".local/share"), dir("XDG_CONFIG_HOME", ".config"), false), (format!("{own}/data"), format!("{own}/config"), true)] {
        let preset = format!("{data}/easyeffects/output/monolith.json");
        if !std::path::Path::new(&preset).is_file() { continue; }
        let rc = format!("{config}/easyeffects/db/easyeffectsrc");
        let text = std::fs::read_to_string(&rc).unwrap_or_default();
        let runs = Command::new("pgrep").args(["-u", &unsafe { libc::getuid() }.to_string(), "-x", r"easyeffects|\.easyeffects-wr"]).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
        if text.lines().any(|l| l.trim() == "lastLoadedOutputPreset=monolith") {
            if runs {
                let was = std::fs::read_to_string(&before).ok().map(|p| p.trim().to_string()).filter(|p| !p.is_empty() && !p.contains(['/', '\n', ':']) && std::path::Path::new(&preset).with_file_name(format!("{p}.json")).is_file());
                // (none before: Monolith's with nothing in it)
                if was.is_none() { let _ = std::fs::write(&preset, r#"{"output":{"blocklist":[],"plugins_order":[]}}"#); }
                let mut ee = if flatpak { let mut c = Command::new("flatpak"); c.args(["run", "--command=easyeffects", EE_ID]); c } else { Command::new("easyeffects") };
                let _ = ee.args(["-l", was.as_deref().unwrap_or("monolith")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                if was.is_none() {
                    std::thread::sleep(Duration::from_millis(500));
                    let mut ee = if flatpak { let mut c = Command::new("flatpak"); c.args(["run", "--command=easyeffects", EE_ID]); c } else { Command::new("easyeffects") };
                    let _ = ee.arg("-q").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                }
            } else if let Some(t) = without_ours(&text) { crate::secure::write_private(std::path::Path::new(&rc), t.as_bytes()); }
        }
        let _ = std::fs::remove_file(&preset);
    }
    let _ = std::fs::remove_file(&before);
}

/// EasyEffects' settings without Monolith's preset: the equalizer off its output, when that's all
/// there is on it (None: it has more on it, or another preset, and stays as it is)
fn without_ours(rc: &str) -> Option<String> {
    let mut sec = "";
    let mut out = String::new();
    let mut ours = false;
    for l in rc.lines() {
        let t = l.trim();
        if t.starts_with('[') { sec = t; }
        if sec == "[Presets]" && t == "lastLoadedOutputPreset=monolith" { ours = true; continue; }
        if sec == "[StreamOutputs]" { if let Some(p) = t.strip_prefix("plugins=") { if p != "equalizer#0" { return None; } continue; } }
        out.push_str(l);
        out.push('\n');
    }
    ours.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// on a new computer the equalizer is off and nothing of it runs
    #[test]
    fn off_until_you_turn_it_on() {
        for v in [serde_json::Value::Null, serde_json::json!({}), serde_json::json!({ "gains": [6, 0, 0, 0, 0, 0, 0, 0, 0, 0], "preset": "Bass" })] { assert!(!read_from(&v).enabled); }
        assert_eq!(read_from(&serde_json::Value::Null).preset, "Flat");
    }

    #[test]
    fn the_filter_has_every_band_once_in_a_row() {
        let mut g = [0.0; 10];
        g[5] = 6.0; g[9] = -4.5;
        let c = conf(&g);
        assert_eq!((c.matches("bq_peaking").count(), c.matches("output = \"b").count()), (10, 9));
        assert!(c.contains(r#"name = b5 label = bq_peaking control = { "Freq" = 1000.0 "Q" = 1.5 "Gain" = 6.00 }"#));
        assert!(c.contains(r#""Freq" = 16000.0 "Q" = 1.5 "Gain" = -4.50"#) && c.contains("filter.smart = true"));
        assert_eq!(c.matches('{').count(), c.matches('}').count());
        assert_eq!(c.matches('[').count(), c.matches(']').count());
    }

    #[test]
    fn an_old_wireplumber_is_known() {
        assert!(too_old("wireplumber\nCompiled with libwireplumber 0.4.17\nLinked with libwireplumber 0.4.17\n"));
        for s in ["Linked with libwireplumber 0.5.8", "Linked with libwireplumber 1.0.0", "", "what"] { assert!(!too_old(s), "{s}"); }
        assert!(ours("monolith_eq") && ours("monolith_eq_out") && !ours("alsa_output.a"));
    }

    #[test]
    fn easyeffects_loses_only_what_was_monoliths() {
        let rc = "[Presets]\nlastLoadedOutputPreset=monolith\n\n[StreamInputs]\nplugins=rnnoise#0\n\n[StreamOutputs]\noutputDevice=a\nplugins=equalizer#0\nusedPresets=monolith:1\n";
        assert_eq!(without_ours(rc).unwrap(), "[Presets]\n\n[StreamInputs]\nplugins=rnnoise#0\n\n[StreamOutputs]\noutputDevice=a\nusedPresets=monolith:1\n");
        assert_eq!(without_ours(&rc.replace("plugins=equalizer#0", "plugins=equalizer#0,limiter#0")), None);
        assert_eq!(without_ours(&rc.replace("Preset=monolith", "Preset=mine")), None);
    }

    /// (by hand, h-harness/sound/eqlive.sh: a sound server of its own; each line it reads is one step)
    #[test]
    #[ignore]
    fn by_hand() {
        crate::pulse::listen();
        watch();
        for l in std::io::stdin().lines().map_while(Result::ok) {
            let mut e = read();
            match l.split_once(' ') {
                Some(("on", g)) => { e.enabled = true; for (i, x) in g.split(',').enumerate() { e.gains[i] = x.parse().unwrap(); } apply(&e); }
                Some(("drag", n)) => for i in 0..n.parse::<i32>().unwrap() { e.enabled = true; e.gains[5] = (i % 24) as f32 / 2.0 - 6.0; send(&e); std::thread::sleep(Duration::from_millis(8)); },
                _ if l == "off" => { e.enabled = false; apply(&e); }
                _ => {}
            }
            eprintln!("EQ did {}", l.split(' ').next().unwrap_or(""));
        }
    }
}
