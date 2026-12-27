//! The sound's bars (cava, as the shell runs it: its settings, raw numbers on stdout), read only
//! while something showing needs them; 36 levels (0..1) a frame, passed on at most 30 times a second.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};


use calloop::channel::Sender;

/// cava running, and the settings it was started with (changed: started again with the new ones)
pub struct Cava { child: Child, pub conf: String, since: std::time::Instant }

/// when one ended by itself, how long to wait before the next, and when this one began. One that
/// can't run (no sound server) is tried less and less: 5 s, 10, 20 … 5 min
struct Again { ended: std::time::Instant, wait: u64 }
static AGAIN: std::sync::Mutex<Option<Again>> = std::sync::Mutex::new(None);

impl Cava {
    pub fn ended(&mut self) -> bool {
        let over = !matches!(self.child.try_wait(), Ok(None));
        if over {
            if let Ok(mut a) = AGAIN.lock() {
                let wait = match &*a { Some(b) if self.since.elapsed().as_secs() < 30 => (b.wait * 2).min(300), _ => 5 };
                *a = Some(Again { ended: std::time::Instant::now(), wait });
            }
        }
        over
    }
}

impl Drop for Cava {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

/// cava's config as the settings say now
pub fn config() -> String {
    let v = crate::settings::current();
    let c = &v["cava"];
    let n = |k: &str, d: f64, lo: f64, hi: f64| c[k].as_f64().unwrap_or(d).clamp(lo, hi);
    let b = |k: &str, d: bool| if c[k].as_bool().unwrap_or(d) { 1 } else { 0 };
    let method = c["method"].as_str().filter(|m| ["pipewire", "pulse", "alsa", "jack", "sndio", "oss", "portaudio"].contains(m)).unwrap_or("pipewire");
    let source = c["source"].as_str().filter(|s| !s.is_empty()).unwrap_or("auto");
    let lo = n("lowerCutoff", 50.0, 10.0, 2000.0);
    let hi = n("higherCutoff", 10000.0, 1000.0, 22000.0).max(lo + 100.0);
    let mut out = format!("[general]\nbars = {}\nframerate = {}\nautosens = {}\novershoot = {}\nsensitivity = {}\nlower_cutoff_freq = {lo}\nhigher_cutoff_freq = {hi}\nsleep_timer = {}\n",
        n("bars", 36.0, 4.0, 256.0), n("framerate", 60.0, 1.0, 360.0), b("autosens", true), n("overshoot", 20.0, 0.0, 100.0), n("sensitivity", 100.0, 1.0, 1000.0), n("sleepTimer", 3.0, 0.0, 3600.0));
    out += &format!("[input]\nmethod = {method}\nsource = {source}\n[output]\nmethod = raw\nraw_target = /dev/stdout\ndata_format = ascii\nascii_max_range = 1000\nbar_delimiter = 59\nframe_delimiter = 10\nchannels = {}\n",
        if c["channels"].as_str() == Some("mono") { "mono" } else { "stereo" });
    out += &format!("[smoothing]\nmonstercat = {}\nwaves = {}\nnoise_reduction = {}\n[eq]\n", n("monstercat", 0.0, 0.0, 10.0), b("waves", false), n("noiseReduction", 77.0, 0.0, 100.0));
    for i in 1..=5 { out += &format!("{i} = {}\n", n(&format!("eq{i}"), 1.0, 0.0, 4.0)); }
    out
}

/// cava started (its levels to `tx`); stopped when the handle drops
pub fn start(tx: Sender<Vec<f32>>) -> Option<Cava> {
    if AGAIN.lock().is_ok_and(|a| a.as_ref().is_some_and(|a| a.ended.elapsed().as_secs() < a.wait)) { return None; }
    // (in a folder only you can write to: a fixed name in a shared /tmp could be someone's link)
    let conf = crate::secure::runtime_dir().join("monolith-native-cava.conf");
    let text = config();
    if !crate::secure::write_private(&conf, text.as_bytes()) { return None; }
    let conf = conf.to_string_lossy().to_string();
    let mut child = Command::new("cava").args(["-p", &conf]).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { return };
            // (every one cava sends, at its framerate: the shell glides between them each frame)
            let v: Vec<f32> = line.split(';').filter_map(|x| x.trim().parse::<f32>().ok()).map(|x| x / 1000.0).collect();
            if tx.send(v).is_err() { return; }
        }
    });
    Some(Cava { child, conf: text, since: std::time::Instant::now() })
}

/// `count` levels resampled from cava's (none, or all quiet: zeros)
pub fn resample(src: &[f32], count: usize) -> Vec<f32> {
    if src.is_empty() || src.iter().all(|x| *x < 0.01) { return vec![0.0; count]; }
    (0..count).map(|i| {
        let p = i as f32 / (count.max(2) - 1) as f32 * (src.len() - 1) as f32;
        let (a, b) = (p.floor() as usize, (p.floor() as usize + 1).min(src.len() - 1));
        src[a] + (src[b] - src[a]) * (p - a as f32)
    }).collect()
}
