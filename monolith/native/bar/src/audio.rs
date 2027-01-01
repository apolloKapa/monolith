//! The volume, on whatever the system's sound is: PipeWire (wpctl), PulseAudio (pactl), or sndio
//! (sndioctl: OpenBSD's own, in its base system), or OSS (mixer: FreeBSD's own). The rest of the shell speaks wpctl's and pactl's
//! words; on a system without them those are carried over to the one it has here.

use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backend { Wp, Pa, Sndio, Oss, None }

fn on_path(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// the one here (looked for once)
pub fn backend() -> Backend {
    static B: OnceLock<Backend> = OnceLock::new();
    *B.get_or_init(|| {
        // (OpenBSD: sndio is the system's sound, and PipeWire's and PulseAudio's tools come along as
        // dependencies of other packages without either running. Each is used only when it runs:
        // wpctl with no PipeWire, the volume did nothing)
        if cfg!(target_os = "openbsd") && on_path("sndioctl") {
            return if running("pipewire") && on_path("wpctl") { Backend::Wp } else if running("pulseaudio") && on_path("pactl") { Backend::Pa } else { Backend::Sndio };
        }
        // (FreeBSD: OSS is the system's sound, mixer(8) its volume; PipeWire only when it runs)
        if cfg!(target_os = "freebsd") && on_path("mixer") {
            return if running("pipewire") && on_path("wpctl") { Backend::Wp } else if running("pulseaudio") && on_path("pactl") { Backend::Pa } else { Backend::Oss };
        }
        // (PulseAudio runs, and WirePlumber is only there for screen sharing: wpctl has no sound to change)
        if on_path("wpctl") && !(on_path("pactl") && running("pulseaudio")) { Backend::Wp } else if on_path("pactl") { Backend::Pa } else if on_path("sndioctl") { Backend::Sndio } else { Backend::None }
    })
}

/// PipeWire or PulseAudio is the sound here: pactl may be asked. (Not on sndio: pactl, asked
/// anything, starts PulseAudio by itself where it's installed, and it took the sound card)
pub fn pulse_ok() -> bool { matches!(backend(), Backend::Wp | Backend::Pa) }

/// pactl is installed (looked for each time it's asked: it may be installed while the shell runs)
pub fn pactl() -> bool { on_path("pactl") }

/// the output's (or the microphone's) name as PipeWire has it, where only wpctl can be asked
/// (kept a few seconds: the open sound panel asks each second, #942)
pub fn name(mic: bool) -> Option<String> {
    if backend() != Backend::Wp { return None; }
    static KEPT: std::sync::Mutex<[Option<(std::time::Instant, Option<String>)>; 2]> = std::sync::Mutex::new([None, None]);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, n)) = &kept[mic as usize] { if at.elapsed().as_secs() < 5 { return n.clone(); } }
    let n = out("wpctl", &["inspect", if mic { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" }]).and_then(|t| desc_of(&t));
    kept[mic as usize] = Some((std::time::Instant::now(), n.clone()));
    n
}

/// wpctl inspect's `  * node.description = "Built-in Audio Analog Stereo"`: the name in it
pub fn desc_of(text: &str) -> Option<String> {
    let line = text.lines().find_map(|l| l.trim().trim_start_matches('*').trim().strip_prefix("node.description"))?;
    Some(line.trim().strip_prefix('=')?.trim().trim_matches('"').to_string()).filter(|n| !n.is_empty())
}

#[cfg_attr(not(any(target_os = "openbsd", target_os = "freebsd")), allow(dead_code))]
fn running(name: &str) -> bool {
    Command::new("pgrep").args(["-x", "-u", &unsafe { libc::getuid() }.to_string(), name]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    // (in English: "Mute: ja" was never taken for muted)
    let o = crate::reap::plain_words(Command::new(cmd).args(args)).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}
fn run(cmd: &str, args: &[&str]) { let _ = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(); }

/// sndio's names for the output and the microphone
fn sndio_name(mic: bool) -> &'static str { if mic { "input" } else { "output" } }

/// OSS's control for the output (vol) and the microphone (mic, else rec): the first the card has
fn oss_name(mic: bool) -> String {
    if !mic { return "vol".into(); }
    let all = out("mixer", &["-o"]).unwrap_or_default();
    for n in ["mic", "rec", "igain"] { if all.lines().any(|l| l.starts_with(&format!("{n}.volume="))) { return n.into(); } }
    "mic".into()
}

/// mixer -o's "vol.volume=0.75:0.80": the louder side; "vol.mute=on"
pub fn from_mixer(text: &str, n: &str) -> Option<(f32, bool)> {
    let line = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(&format!("{n}.{k}=")).map(str::to_string));
    let level = line("volume")?.split(':').filter_map(|x| x.trim().parse::<f32>().ok()).fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.max(x))))?;
    Some((level, line("mute").is_some_and(|m| m == "on" || m == "1")))
}

/// the level (0..1, more past 100 %) and whether it's muted: the output, or the microphone
pub fn get(mic: bool) -> Option<(f32, bool)> {
    match backend() {
        Backend::Wp => {
            let s = out("wpctl", &["get-volume", if mic { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" }])?;
            Some((s.split_whitespace().nth(1)?.parse().ok()?, s.contains("MUTED")))
        }
        Backend::Pa => {
            let (d, what) = if mic { ("@DEFAULT_SOURCE@", "source") } else { ("@DEFAULT_SINK@", "sink") };
            let v = out("pactl", &[&format!("get-{what}-volume"), d])?;
            let pct: Vec<f32> = v.split_whitespace().filter_map(|w| w.strip_suffix('%')?.parse::<f32>().ok()).collect();
            let level = if pct.is_empty() { return None } else { pct.iter().sum::<f32>() / pct.len() as f32 / 100.0 };
            Some((level, out("pactl", &[&format!("get-{what}-mute"), d]).is_some_and(|m| m.ends_with("yes"))))
        }
        Backend::Sndio => {
            let n = sndio_name(mic);
            // (both in one go: a line each)
            let o = out("sndioctl", &["-n", &format!("{n}.level"), &format!("{n}.mute")])?;
            let mut l = o.lines();
            let level: f32 = l.next()?.trim().parse().ok()?;
            Some((level, l.next().is_some_and(|m| m.trim() == "1")))
        }
        Backend::Oss => {
            let n = oss_name(mic);
            from_mixer(&out("mixer", &["-o", &n])?, &n)
        }
        Backend::None => None,
    }
}

/// set the level (0..1; sndio's stops at 1)
pub fn set(mic: bool, v: f32) {
    let v = v.max(0.0);
    match backend() {
        Backend::Wp => run("wpctl", &["set-volume", if mic { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" }, &format!("{v:.2}")]),
        Backend::Pa => run("pactl", &[if mic { "set-source-volume" } else { "set-sink-volume" }, if mic { "@DEFAULT_SOURCE@" } else { "@DEFAULT_SINK@" }, &format!("{}%", (v * 100.0).round())]),
        Backend::Sndio => run("sndioctl", &["-q", &format!("{}.level={:.3}", sndio_name(mic), v.min(1.0))]),
        Backend::Oss => run("mixer", &[&format!("{}.volume={:.2}", oss_name(mic), v.min(1.0))]),
        Backend::None => {}
    }
}

/// muted, or not: `Some(on)`, or turned over with None
pub fn mute(mic: bool, on: Option<bool>) {
    let word = match on { Some(true) => "1", Some(false) => "0", None => "toggle" };
    match backend() {
        Backend::Wp => run("wpctl", &["set-mute", if mic { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" }, word]),
        Backend::Pa => run("pactl", &[if mic { "set-source-mute" } else { "set-sink-mute" }, if mic { "@DEFAULT_SOURCE@" } else { "@DEFAULT_SINK@" }, word]),
        Backend::Sndio => run("sndioctl", &["-q", &format!("{}.mute={}", sndio_name(mic), match on { Some(true) => "1", Some(false) => "0", None => "!" })]),
        Backend::Oss => run("mixer", &[&format!("{}.mute={}", oss_name(mic), match on { Some(true) => "1", Some(false) => "0", None => "^" })]),
        Backend::None => {}
    }
}

/// a step up or down (5 % is 0.05), from where it is
pub fn step(mic: bool, by: f32) {
    if let Some((now, _)) = get(mic) { set(mic, (now + by).clamp(0.0, if matches!(backend(), Backend::Sndio | Backend::Oss) { 1.0 } else { 1.5 })); }
}

/// what a wpctl or pactl line asks for
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { Set(bool, f32), Step(bool, f32), Mute(bool, Option<bool>) }

pub fn act(a: Act) {
    match a { Act::Set(m, v) => set(m, v), Act::Step(m, by) => step(m, by), Act::Mute(m, on) => mute(m, on) }
}

/// wpctl's words (`set-volume @DEFAULT_AUDIO_SINK@ 0.40`, `… 5%+`, `set-mute … toggle`)
pub fn from_wpctl(args: &[String]) -> Option<Act> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let (&verb, &dev, &v) = (a.first()?, a.get(1)?, a.get(2)?);
    let mic = dev.contains("SOURCE");
    let pct = |p: &str| p.parse::<f32>().ok().map(|x| x / 100.0);
    match verb {
        "set-volume" => Some(if let Some(p) = v.strip_suffix("%+") { Act::Step(mic, pct(p)?) }
            else if let Some(p) = v.strip_suffix("%-") { Act::Step(mic, -pct(p)?) }
            else if let Some(p) = v.strip_suffix('%') { Act::Set(mic, pct(p)?) }
            else { Act::Set(mic, v.parse().ok()?) }),
        "set-mute" => Some(Act::Mute(mic, match v { "1" => Some(true), "0" => Some(false), _ => None })),
        _ => None,
    }
}

/// pactl's words (`set-sink-volume @DEFAULT_SINK@ 40%`, `… +5%`, `set-source-mute … toggle`)
pub fn from_pactl(args: &[String]) -> Option<Act> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let (&verb, _, &v) = (a.first()?, a.get(1)?, a.get(2)?);
    let mic = verb.contains("source");
    let pct = |p: &str| p.parse::<f32>().ok().map(|x| x / 100.0);
    if verb.ends_with("-volume") {
        return Some(if let Some(p) = v.strip_prefix('+').and_then(|p| p.strip_suffix('%')) { Act::Step(mic, pct(p)?) }
            else if let Some(p) = v.strip_prefix('-').and_then(|p| p.strip_suffix('%')) { Act::Step(mic, -pct(p)?) }
            else { Act::Set(mic, pct(v.strip_suffix('%')?)?) });
    }
    if verb.ends_with("-mute") { return Some(Act::Mute(mic, match v { "1" | "true" | "yes" => Some(true), "0" | "false" | "no" => Some(false), _ => None })); }
    None
}

#[cfg(test)]
mod tests {
    use super::Act;
    // (parsing only: nothing is run, the volume of the machine the tests run on is never touched)
    #[test]
    fn words_are_read() {
        let w = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(super::from_wpctl(&w("set-volume @DEFAULT_AUDIO_SINK@ 0.40")), Some(Act::Set(false, 0.40)));
        assert_eq!(super::from_wpctl(&w("set-volume @DEFAULT_AUDIO_SINK@ 5%+")), Some(Act::Step(false, 0.05)));
        assert_eq!(super::from_wpctl(&w("set-volume @DEFAULT_AUDIO_SOURCE@ 5%-")), Some(Act::Step(true, -0.05)));
        assert_eq!(super::from_wpctl(&w("set-mute @DEFAULT_AUDIO_SOURCE@ toggle")), Some(Act::Mute(true, None)));
        assert_eq!(super::from_wpctl(&w("status")), None);
        assert_eq!(super::from_pactl(&w("set-sink-volume @DEFAULT_SINK@ 40%")), Some(Act::Set(false, 0.40)));
        assert_eq!(super::from_pactl(&w("set-sink-volume @DEFAULT_SINK@ +5%")), Some(Act::Step(false, 0.05)));
        assert_eq!(super::from_pactl(&w("set-source-mute @DEFAULT_SOURCE@ toggle")), Some(Act::Mute(true, None)));
        assert_eq!(super::from_pactl(&w("list sinks")), None);
    }

    /// (#942)
    #[test]
    fn the_outputs_name_is_read_from_wpctl_inspect() {
        let text = "id 56, type PipeWire:Interface:Node\n    alsa.card = \"1\"\n  * node.description = \"Built-in Audio Analog Stereo\"\n  * node.name = \"alsa_output.pci\"\n";
        assert_eq!(super::desc_of(text).as_deref(), Some("Built-in Audio Analog Stereo"));
        assert_eq!(super::desc_of("    node.description = \"USB Mic\"").as_deref(), Some("USB Mic"));
        assert_eq!(super::desc_of("id 56\n  * node.name = \"x\"\n    node.description = \"\""), None);
    }
}
