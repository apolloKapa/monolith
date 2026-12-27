//! The left/right balance (core/AudioBalance.qml): per output (audio.balance in the settings, by
//! the sink's name), put on as the sink's softVolumes, each side's channels turned down; read again
//! whenever the sink changes (an output that evens its channel volumes out undoes it, so it's
//! put back), as the shell does.

use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

const LEFTS: [&str; 10] = ["FL", "RL", "SL", "FLC", "RLC", "TFL", "TRL", "TSL", "FLW", "FLH"];
const RIGHTS: [&str; 10] = ["FR", "RR", "SR", "FRC", "RRC", "TFR", "TRR", "TSR", "FRW", "FRH"];

fn side(pos: &str, i: usize, n: usize) -> Option<usize> {
    if LEFTS.contains(&pos) { return Some(0); }
    if RIGHTS.contains(&pos) { return Some(1); }
    (n == 2 && !["MONO", "FC", "LFE", "RC", "TC", "TFC", "TRC"].contains(&pos)).then_some(i)
}

/// the balance set for an output (-1 left .. 1 right)
pub fn value(sink: &str) -> f64 {
    crate::settings::current()["audio"]["balance"][sink].as_f64().unwrap_or(0.0)
}

/// a balance kept for an output (0: none)
pub fn set(sink: &str, b: f64) {
    let b = b.clamp(-1.0, 1.0);
    let b = if b.abs() < 0.02 { 0.0 } else { (b * 100.0).round() / 100.0 };
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let mut all = v["audio"]["balance"].as_object().cloned().unwrap_or_default();
    if b == 0.0 { all.remove(sink); } else { all.insert(sink.to_string(), b.into()); }
    crate::settings::write("audio.balance", serde_json::Value::Object(all));
    // (the worker told at once: it waited for the next sink event or its 5 s look, and the
    // slider moved seconds before the sound did (#653))
    if let Some(w) = WAKE.get() { if let Ok(w) = w.lock() { let _ = w.send(()); } }
}
static WAKE: std::sync::OnceLock<std::sync::Mutex<mpsc::Sender<()>>> = std::sync::OnceLock::new();

/// what was put on each output (by its name): its levels from before and what was written. Kept
/// in the session's runtime folder, so a restarted shell doesn't take levels it turned down itself
/// for the ones from before and turn them down again (#654)
type State = HashMap<String, (Vec<f64>, Vec<f64>)>;
fn state_file() -> std::path::PathBuf { std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("monolith-balance.json") }
fn state_load() -> State { std::fs::read_to_string(state_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }
fn state_save(s: &State) {
    let f = state_file();
    if s.is_empty() { let _ = std::fs::remove_file(&f); return; }
    let tmp = f.with_extension("new");
    if serde_json::to_string(s).ok().is_some_and(|t| std::fs::write(&tmp, t).is_ok()) { let _ = std::fs::rename(&tmp, &f); }
}

/// the default sink: its name and PipeWire id, and the names of every sink there is
fn sink() -> Option<(String, u32, Vec<String>)> {
    if !crate::audio::pulse_ok() { return None; }
    let name = String::from_utf8_lossy(&Command::new("pactl").arg("get-default-sink").output().ok()?.stdout).trim().to_string();
    let list: serde_json::Value = serde_json::from_slice(&Command::new("pactl").env_remove("LC_ALL").env("LC_NUMERIC", "C").args(["-f", "json", "list", "sinks"]).output().ok()?.stdout).ok()?;
    let all: Vec<String> = list.as_array()?.iter().filter_map(|s| s["name"].as_str().map(String::from)).collect();
    let id = list.as_array()?.iter().find(|s| s["name"].as_str() == Some(name.as_str()))?["properties"]["object.id"].as_str()?.parse().ok()?;
    Some((name, id, all))
}

fn same(a: &[f64], b: &[f64]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-5) }

/// the balance put on (or taken off) the default sink, if it isn't what it should be
fn apply(state: &mut State) {
    let before = state.clone();
    apply_one(state);
    if *state != before { state_save(state); }
}
fn apply_one(state: &mut State) {
    // (no balance set for any output and none put on: nothing to do, and nothing asked of pactl
    // and pw-dump. They were run every 5 s, three programs, for nothing)
    if state.is_empty() && crate::settings::current()["audio"]["balance"].as_object().is_none_or(|o| o.values().all(|v| v.as_f64().unwrap_or(0.0) == 0.0)) { return; }
    let Some((name, id, all)) = sink() else { return };
    // (an output that's gone is let go of: kept, it kept these looks going every 5 s for good (#656))
    state.retain(|k, _| all.contains(k));
    let value = value(&name);
    let Some(dump) = Command::new("pw-dump").arg(id.to_string()).output().ok().and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()) else { return };
    let Some(props) = dump.as_array().into_iter().flatten().filter_map(|o| o["info"]["params"]["Props"].as_array()).flatten().find(|p| p["softVolumes"].is_array()) else { return };
    let soft: Vec<f64> = props["softVolumes"].as_array().into_iter().flatten().filter_map(|x| x.as_f64()).collect();
    let map: Vec<String> = props["channelMap"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    if soft.is_empty() { return; }
    let st = state.get(&name).cloned();
    if st.is_none() && value == 0.0 { return; }
    // (what it was before the balance: kept while what's there is what was written)
    let base = match &st { Some((b, wrote)) if same(&soft, wrote) => b.clone(), _ => soft.clone() };
    let g = [if value > 0.0 { (1.0 - value).powi(3) } else { 1.0 }, if value < 0.0 { (1.0 + value).powi(3) } else { 1.0 }];
    let want: Vec<f64> = base.iter().enumerate().map(|(i, v)| match side(map.get(i).map(String::as_str).unwrap_or(""), i, soft.len()) { Some(s) => v * g[s], None => *v }).collect();
    let wrote: Vec<f64> = want.iter().map(|w| (w * 1e6).round() / 1e6).collect();
    if same(&want, &soft) {
        // (back to the middle and it is so: the levels from before no longer needed)
        if value == 0.0 { state.remove(&name); } else { state.insert(name, (base, wrote)); }
        return;
    }
    let vals = want.iter().map(|w| format!("{w:.6}")).collect::<Vec<_>>().join(", ");
    let ok = Command::new("pw-cli").args(["s", &id.to_string(), "Props", &format!("{{ softVolumes: [ {vals} ] }}")]).output().is_ok_and(|o| o.status.success());
    // (the levels from before kept till the middle is really back: forgotten first, a failed
    // write left one side quiet with the slider in the middle, and nothing tried again (#167))
    // (failed: what's there now is what's known as written, so the next look still starts from
    // the levels before, and tries again)
    if !ok { state.insert(name, (base, soft.iter().map(|w| (w * 1e6).round() / 1e6).collect())); }
    else if value == 0.0 { state.remove(&name); } else { state.insert(name, (base, wrote)); }
}

/// kept on for good: on each change to a sink (a little after), and every few seconds
pub fn watch() {
    let (tx, rx) = mpsc::channel::<()>();
    let _ = WAKE.set(std::sync::Mutex::new(tx.clone()));
    // (the shell's one `pactl subscribe`)
    let lines = crate::pulse::listen();
    std::thread::spawn(move || {
        for l in lines {
            if (l.contains(" sink ") || l.contains(" server ")) && tx.send(()).is_err() { return; }
        }
    });
    std::thread::spawn(move || {
        let mut state = state_load();
        std::thread::sleep(Duration::from_millis(300));
        apply(&mut state);
        loop {
            let got = rx.recv_timeout(Duration::from_secs(5));
            if got.is_ok() {
                std::thread::sleep(Duration::from_millis(60));
                while rx.try_recv().is_ok() {}
                apply(&mut state);
                std::thread::sleep(Duration::from_millis(440));
            }
            apply(&mut state);
        }
    });
}
