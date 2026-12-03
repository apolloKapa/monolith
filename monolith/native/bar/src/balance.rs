//! The left/right balance (core/AudioBalance.qml): per output (audio.balance in the settings, by
//! the sink's name), put on as the sink's softVolumes, each side's channels turned down; read again
//! whenever the sink changes (an output that evens its channel volumes out undoes it, so it's
//! put back), as the shell does.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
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
    let v: serde_json::Value = (*crate::settings::current()).clone();
    v["audio"]["balance"][sink].as_f64().unwrap_or(0.0)
}

/// a balance kept for an output (0: none)
pub fn set(sink: &str, b: f64) {
    let b = b.clamp(-1.0, 1.0);
    let b = if b.abs() < 0.02 { 0.0 } else { (b * 100.0).round() / 100.0 };
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let mut all = v["audio"]["balance"].as_object().cloned().unwrap_or_default();
    if b == 0.0 { all.remove(sink); } else { all.insert(sink.to_string(), b.into()); }
    crate::settings::write("audio.balance", serde_json::Value::Object(all));
}

/// the default sink: its name and PipeWire id
fn sink() -> Option<(String, u32)> {
    let name = String::from_utf8_lossy(&Command::new("pactl").arg("get-default-sink").output().ok()?.stdout).trim().to_string();
    let list: serde_json::Value = serde_json::from_slice(&Command::new("pactl").args(["-f", "json", "list", "sinks"]).output().ok()?.stdout).ok()?;
    let id = list.as_array()?.iter().find(|s| s["name"].as_str() == Some(name.as_str()))?["properties"]["object.id"].as_str()?.parse().ok()?;
    Some((name, id))
}

fn same(a: &[f64], b: &[f64]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-5) }

/// the balance put on (or taken off) the default sink, if it isn't what it should be
fn apply(state: &mut HashMap<u32, (Vec<f64>, Vec<f64>)>) {
    let Some((name, id)) = sink() else { return };
    let value = value(&name);
    let Some(dump) = Command::new("pw-dump").arg(id.to_string()).output().ok().and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()) else { return };
    let Some(props) = dump.as_array().into_iter().flatten().filter_map(|o| o["info"]["params"]["Props"].as_array()).flatten().find(|p| p["softVolumes"].is_array()) else { return };
    let soft: Vec<f64> = props["softVolumes"].as_array().into_iter().flatten().filter_map(|x| x.as_f64()).collect();
    let map: Vec<String> = props["channelMap"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    if soft.is_empty() { return; }
    let st = state.get(&id).cloned();
    if st.is_none() && value == 0.0 { return; }
    // (what it was before the balance: kept while what's there is what was written)
    let base = match &st { Some((b, wrote)) if same(&soft, wrote) => b.clone(), _ => soft.clone() };
    let g = [if value > 0.0 { (1.0 - value).powi(3) } else { 1.0 }, if value < 0.0 { (1.0 + value).powi(3) } else { 1.0 }];
    let want: Vec<f64> = base.iter().enumerate().map(|(i, v)| match side(map.get(i).map(String::as_str).unwrap_or(""), i, soft.len()) { Some(s) => v * g[s], None => *v }).collect();
    if value == 0.0 { state.remove(&id); } else { state.insert(id, (base, want.iter().map(|w| (w * 1e6).round() / 1e6).collect())); }
    if same(&want, &soft) { return; }
    let vals = want.iter().map(|w| format!("{w:.6}")).collect::<Vec<_>>().join(", ");
    let _ = Command::new("pw-cli").args(["s", &id.to_string(), "Props", &format!("{{ softVolumes: [ {vals} ] }}")]).output();
}

/// kept on for good: on each change to a sink (a little after), and every few seconds
pub fn watch() {
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::spawn(move || loop {
        // (it ends when the shell does: left behind, one a restart, they filled the sound server's
        // room for clients and nothing new could listen)
        let mut cmd = Command::new("pactl");
        cmd.arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null());
        unsafe { use std::os::unix::process::CommandExt; cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
        if let Ok(mut c) = cmd.spawn() {
            if let Some(out) = c.stdout.take() {
                for line in BufReader::new(out).lines() {
                    let Ok(l) = line else { break };
                    if l.contains(" sink ") || l.contains(" server ") { if tx.send(()).is_err() { let _ = c.kill(); return; } }
                }
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        std::thread::sleep(Duration::from_secs(3));
    });
    std::thread::spawn(move || {
        let mut state = HashMap::new();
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
