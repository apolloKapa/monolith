//! Clips in the shell: the keeping started and stopped (clips.rs says how), a key's "save it", and
//! the window (clippage.rs draws it, clipplay.rs plays in it): what's pressed and what comes of it.

use super::*;
use crate::clippage::{self, Hit, Sheet, State};
use crate::clips::{self, Can, Clip, Cut, Info, Opts};
use crate::clipplay::{Player, Said};
use smithay_client_toolkit::seat::pointer::PointerEventKind as P;

pub enum Msg {
    /// the recorder said the file it saved (one that can't be asked by its socket)
    Line(String),
    /// one saved (its file, how long), or why not
    Saved(Result<(std::path::PathBuf, u32, bool), String>),
    Look(std::path::PathBuf, Option<Info>, Option<tiny_skia::Pixmap>), Strip(std::path::PathBuf, Option<tiny_skia::Pixmap>),
    Trashed(bool), Play(u32, Said), Far(f32), Made(Result<std::path::PathBuf, String>),
    /// a link: of which, how long it lasts in seconds
    Link(std::path::PathBuf, u64, Result<String, String>),
    /// a picture taken of it; the recording of a whole session begun, or not
    Grabbed(Result<std::path::PathBuf, String>), Rec(Result<(), String>),
    /// a notification's link: opened with its box
    Ask(std::path::PathBuf),
    /// a notification's Watch
    Open(std::path::PathBuf), Key(crate::keyfeed::Msg),
}

#[derive(Default)]
pub struct Keeper {
    child: Option<std::process::Child>, args: Vec<String>, since: Option<Instant>,
    /// it wouldn't stay up: how many times in a row, its last words, when to try again
    fails: u32, why: String, later: Option<Instant>,
    /// a game was on, or something fullscreen, last at
    game_at: Option<Instant>, screen: String,
    can: Option<(Can, Instant)>,
    /// being saved now; and since when an older one was asked by a signal
    saving: bool, asked: Option<(Instant, Option<u32>)>,
    /// a whole session recorded from here on, and in what; moments marked
    pub rec: Option<(Instant, String)>, marks: Vec<Instant>, tx: Option<channel::Sender<Msg>>, dir: std::path::PathBuf,
    diary: clips::Diary, extra: crate::gamehud::Extra, keys: Option<(Vec<u32>, crate::keyfeed::Feed)>, frames: Option<crate::keyfeed::Feed>, fps: Option<crate::gamehud::Fps>,
}
impl Drop for Keeper { fn drop(&mut self) { self.stop(); } }
impl Keeper {
    fn stop(&mut self) {
        // (one still being waited for from a recorder that goes now: no answer comes, and nothing could be
        // saved after it till the shell was started again. Its file is taken in at the next start)
        if self.asked.take().is_some() { self.saving = false; }
        if let (Some((since, game)), true) = (self.rec.take(), self.child.is_some()) {
            let Some(mut c) = self.child.take() else { return };
            // (a session being recorded is ended and kept; then it stops like any other)
            let (tx, dir, marks) = (self.tx.clone(), self.dir.clone(), std::mem::take(&mut self.marks));
            // (till it's named: started again meanwhile (the screen unlocked), it was taken for one left over)
            self.saving = tx.is_some();
            std::thread::spawn(move || {
                let r = clips::ask(&clips::socket(), "stop-replay-recording", None).and_then(|f| f.ok_or_else(|| "no file".to_string()));
                unsafe { libc::kill(c.id() as i32, libc::SIGINT); }
                let _ = c.wait();
                let r = r.and_then(|raw| after(After { raw, dir, name: clips::now_name(&game), only: None, over: None, game, marks, end: Instant::now(), whole: true }));
                eprintln!("clips: a recording of {} s ended with the keeping", since.elapsed().as_secs());
                if let Some(tx) = tx { let _ = tx.send(Msg::Saved(r)); }
            });
        }
        if let Some(c) = self.child.take() { unsafe { libc::kill(c.id() as i32, libc::SIGINT); } crate::reap::keep(c); let _ = std::fs::remove_file(clips::socket()); }
        self.diary = Default::default();
        // (nothing is kept: nothing is listened to either)
        (self.keys, self.frames, self.fps) = (None, None, None);
        (self.args, self.asked, self.since) = (Vec::new(), None, None);
    }
    fn can(&mut self) -> Can {
        // (looked again now and then: it may be installed meanwhile)
        if self.can.is_none_or(|c| c.1.elapsed().as_secs() >= if c.0 == Can::Yes { 60 } else { 5 }) { self.can = Some((clips::can(), Instant::now())); }
        self.can.map_or(Can::NoRecorder, |c| c.0)
    }
}

pub struct ClipWin { pub p: Panel, st: State, hits: Vec<(f32, f32, f32, f32, Hit)>, player: Option<Player>, asked: (usize, usize), seek: Option<Instant>, /** jumps asked of the player so far; the one on its way and since when */ jumps: u64, going: Option<(u64, Instant)>, turn: u32,
    /// the clip whose pictures are being made for the pointer on it
    peeking: Option<std::path::PathBuf>, no_strip: std::collections::HashSet<std::path::PathBuf> }

fn tell(title: &str, body: &str) { crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "video-x-generic", "--", title, body]).spawn()); }
/// a path as it's told: the home folder as ~
fn near_home(f: &std::path::Path) -> String { match std::env::var_os("HOME").and_then(|h| f.strip_prefix(h).ok().map(|r| r.display().to_string())) { Some(r) => format!("~/{r}"), None => f.display().to_string() } }
fn span(s: u32) -> String { if s >= 60 && s % 60 == 0 { if s == 60 { i18n::tr("1 minute").into() } else { i18n::trf("{} minutes", &[&(s / 60).to_string()]) } } else { i18n::trf("{} seconds", &[&s.to_string()]) } }

/// what's done once the recorder has written its file: cut to the length asked (an old one saves
/// all it has), the overlays put on it, given its name
struct After { raw: std::path::PathBuf, dir: std::path::PathBuf, name: String, only: Option<u32>, over: Option<Over>, game: String, marks: Vec<Instant>, end: Instant,
    /// a whole session, not the last moments
    whole: bool }
struct Over { hud: Option<crate::gamehud::Hud>, pad: Option<crate::gamehud::Pad>, diary: clips::Diary, end: Instant, screen: (f64, f64), at: [(f64, f64); 2], colors: palette::Colors }

fn after(a: After) -> Result<(std::path::PathBuf, u32, bool), String> {
    let i = clips::info(&a.raw);
    if let (Some(n), Some(i)) = (a.only.map(|n| n as f64), i) {
        if i.secs > n + 1.5 {
            // (its pictures as they are: from the whole one a second or less before)
            let part = a.raw.with_extension("last.mp4");
            let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-ss", &format!("{:.2}", i.secs - n), "-i"]).arg(&a.raw).args(["-map", "0", "-c", "copy", "-movflags", "+faststart"]).arg(&part).stdin(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
            if ok { let _ = std::fs::rename(&part, &a.raw); } else { let _ = std::fs::remove_file(&part); }
        }
    }
    let i = clips::info(&a.raw);
    // (the sound and the microphone came apart: put together first)
    if i.is_some_and(|i| i.tracks == 2) { clips::mix_first(&a.raw); }
    if let (Some(o), Some(i)) = (a.over, i) { if let Err(e) = lay(&a.raw, &i, o) { eprintln!("clips: the overlays couldn't be put on it: {e}"); } }
    let to = clips::free_path(&a.dir, &a.name, "mp4");
    std::fs::rename(&a.raw, &to).map_err(|e| e.to_string())?;
    let long = i.map_or(0.0, |i| i.secs);
    let marks: Vec<f64> = a.marks.iter().filter_map(|m| { let t = long - a.end.checked_duration_since(*m)?.as_secs_f64(); (t >= 0.0 && t <= long).then_some(t) }).collect();
    clips::note(&to, |n| { n.game = a.game; n.marks = marks; n.own = true; });
    Ok((to, i.map_or(0, |i| i.secs.round() as u32), a.whole))
}
impl ClipWin {
    /// another size: drawn anew
    pub fn resized(&mut self) { self.st.stale(); }
}

/// the overlays on the clip, as they'd have been on the screen
fn lay(file: &std::path::Path, i: &Info, mut o: Over) -> Result<(), String> {
    use crate::gamehud as g;
    let mut draw = draw::Painter::new();
    draw.colors = o.colors.clone();
    let k = i.w as f64 / o.screen.0.max(1.0);
    let mut lays = Vec::new();
    let (mut w, mut h) = (0u32, 0u32);
    let even = |n: u32| (n + 1) & !1;
    let mut boxes: [Option<[u32; 4]>; 2] = [None, None];
    // (the numbers' box as big as it ever gets)
    let sizes = [o.hud.as_ref().map(|d| { let mut m = (0, 0); for n in &o.diary.nums { let z = g::hud_size(&mut draw, d, &g::lines(&d.items, &n.1)); m = (m.0.max(z.0), m.1.max(z.1)); } m }), o.pad.as_ref().map(g::pad_size)];
    for (n, z) in sizes.iter().enumerate() {
        let Some(z) = z.filter(|z| z.0 > 0 && z.1 > 0) else { continue };
        let (bw, bh) = (even((z.0 as f64 * k).ceil() as u32).min(i.w), even((z.1 as f64 * k).ceil() as u32).min(i.h));
        let to = (((o.screen.0 - z.0 as f64).max(0.0) * o.at[n].0 * k).round() as i32, ((o.screen.1 - z.1 as f64).max(0.0) * o.at[n].1 * k).round() as i32);
        boxes[n] = Some([0, h, bw, bh]);
        lays.push(clips::Lay { from: [0, h, bw, bh], to });
        (w, h) = (w.max(bw), h + bh);
    }
    if lays.is_empty() { return Ok(()); }
    let start = o.end.checked_sub(Duration::from_secs_f64(i.secs)).ok_or("too long ago")?;
    let mut counts = g::Counts::default();
    if let Some(p) = &o.pad { counts.sharp = !p.fades; }
    let mut left = std::mem::take(&mut o.diary.keys);
    let fps = if o.pad.is_some() { (i.fps.round() as u32).clamp(24, 60) } else { 10 };
    clips::lay_over(file, i, (w, h), &lays, fps, Box::new(move |t, px| {
        let now = start + Duration::from_secs_f64(t);
        while left.front().is_some_and(|x| x.0 <= now) { if let Some((at, c, down)) = left.pop_front() { match &o.pad { Some(d) => { d.hear(&mut counts, c, down, at); } None => { counts.key(c, down, at); } } } }
        let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(px, w, h) else { return };
        if let (Some(d), Some(b), Some(n)) = (&o.hud, boxes[0], o.diary.nums_at(now)) { let ls = g::lines(&d.items, n); g::paint_hud(&mut draw, &mut pm, d, &ls, n.fps.as_ref().map_or(&[][..], |f| &f.times), (0.0, b[1] as f32), k as f32); }
        if let (Some(d), Some(b)) = (&o.pad, boxes[1]) { g::paint_pad(&mut draw, &mut pm, d, &mut counts, now, (0.0, b[1] as f32), k as f32); }
    }))
}

impl App {
    /// the screen that's kept: the one set, else the first there is
    fn clips_screen(&self, o: &Opts) -> Option<(String, wl_output::WlOutput, (u32, u32), (i32, i32))> {
        let b = self.bars.iter().find(|b| !o.screen.is_empty() && b.name == o.screen).or_else(|| self.bars.first())?;
        let i = self.outputs.info(&b.output)?;
        let px = i.modes.iter().find(|m| m.current).map(|m| m.dimensions).unwrap_or((1920, 1080));
        Some((b.name.clone(), b.output.clone(), (px.0.max(1) as u32, px.1.max(1) as u32), i.logical_size.unwrap_or(px)))
    }

    /// as the settings say, every second: started, stopped, started again with other settings.
    /// Never while the screen's locked: a lock screen is nobody's clip
    pub fn clips_sync(&mut self, v: &serde_json::Value) {
        self.clips_keep(v);
        if self.clip_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { self.clips_status(); }
    }
    /// the screen locks: over at once, not at the next look a second later
    pub fn clips_locked(&mut self) { self.clips.stop(); (self.clips.keys, self.clips.frames, self.clips.fps) = (None, None, None); self.close_clips(); }
    fn clips_keep(&mut self, v: &serde_json::Value) {
        let o = Opts::of(v);
        let now = Instant::now();
        // (it ended by itself: its last words, and a while before the next try)
        if let Some(st) = self.clips.child.as_mut().and_then(|c| c.try_wait().ok().flatten()) {
            self.clips.child = None;
            if self.clips.rec.take().is_some() { tell(i18n::tr("The recording stopped"), i18n::tr("The recorder ended by itself. What it had written may be in the clips folder")); }
            let short = self.clips.since.is_some_and(|t| t.elapsed().as_secs() < 30);
            self.clips.fails = if short { self.clips.fails + 1 } else { 1 };
            let said = std::fs::read_to_string(clips::log()).unwrap_or_default();
            self.clips.why = said.lines().rev().find(|l| l.to_lowercase().contains("error")).or_else(|| said.lines().rev().find(|l| !l.trim().is_empty())).unwrap_or("").replace("gsr error:", "").trim().chars().take(160).collect();
            self.clips.later = Some(now + Duration::from_secs(match self.clips.fails { 1 => 2, 2 => 10, _ => 60 }));
            eprintln!("clips: gpu-screen-recorder ended ({st}): {}", self.clips.why);
            if self.clips.fails == 3 { tell(i18n::tr("Clips can't be kept"), if self.clips.why.is_empty() { i18n::tr("The recorder stopped. Settings → Gaming → Clips says more") } else { &self.clips.why }); }
            self.clips_status();
        }
        if !o.on || self.lock.is_some() {
            if self.clips.child.is_some() || self.clips.keys.is_some() || self.clips.frames.is_some() { self.clips.stop(); (self.clips.keys, self.clips.frames, self.clips.fps) = (None, None, None); self.clips_status(); }
            if !o.on { (self.clips.fails, self.clips.later) = (0, None); self.clips.why.clear(); }
            return;
        }
        let Some((name, _, px, _)) = self.clips_screen(&o) else { self.clips.stop(); return };
        if o.games {
            if self.game.is_some() || self.quick_fullscreen(&name) { self.clips.game_at = Some(now); }
            // (a look at another window doesn't throw away what's kept)
            if self.clips.rec.is_none() && self.clips.game_at.is_none_or(|t| t.elapsed().as_secs() > 45) { if self.clips.child.is_some() { self.clips.stop(); self.clips_status(); } return; }
        }
        if self.clips.can() != Can::Yes { self.clips.stop(); return; }
        let dir = clips::folder(v).join(".saving");
        let args = clips::args(&o, &name, px, &dir, clips::knows());
        if self.clips.child.is_some() && self.clips.args != args && !self.clips.saving && self.clips.rec.is_none() { self.clips.stop(); (self.clips.fails, self.clips.later) = (0, None); }
        if self.clips.child.is_none() && self.clips.later.is_none_or(|t| now >= t) { self.clips.args = args.clone(); self.clips.screen = name; self.clips_start(&dir, args); self.clips_status(); }
        if self.clips.child.is_some() { self.clips_diary(&o, v, now); }
    }

    fn clips_start(&mut self, dir: &std::path::Path, args: Vec<String>) {
        use std::os::unix::process::CommandExt;
        let _ = std::fs::create_dir_all(dir);
        // (one saved as the shell went down: kept, under its own name)
        // (not while one is being saved: that one is still being cut and named)
        if let Some(up) = dir.parent().filter(|_| !self.clips.saving) { for e in std::fs::read_dir(dir).ok().into_iter().flatten().flatten() { let p = e.path(); if p.extension().is_some_and(|x| x == "mp4") { if let Some(n) = p.file_stem().map(|n| n.to_string_lossy().into_owned()) { let _ = std::fs::rename(&p, clips::free_path(up, &clips::clean_name(&n), "mp4")); } } } }
        let _ = std::fs::remove_file(clips::socket());
        self.clips.since = Some(Instant::now());
        (self.clips.tx, self.clips.dir) = (Some(self.clips_tx.clone()), dir.parent().unwrap_or(dir).to_path_buf());
        let err = std::fs::File::create(clips::log()).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
        let mut c = std::process::Command::new("gpu-screen-recorder");
        c.args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(err);
        // (it goes with the shell)
        unsafe { c.pre_exec(|| { #[cfg(target_os = "linux")] libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGINT); Ok(()) }); }
        match c.spawn() {
            Ok(mut k) => {
                if let Some(o) = k.stdout.take() {
                    let tx = self.clips_tx.clone();
                    std::thread::spawn(move || { use std::io::BufRead; for l in std::io::BufReader::new(o).lines().map_while(Result::ok) { if l.starts_with('/') && tx.send(Msg::Line(l)).is_err() { return; } } });
                }
                self.clips.child = Some(k);
            }
            Err(e) => { self.clips.why = e.to_string(); self.clips.fails += 1; self.clips.later = Some(Instant::now() + Duration::from_secs(60)); }
        }
    }

    /// what the overlays would show, written down for the clips that get them (the ones that are on
    /// the screen are in the picture already)
    fn clips_diary(&mut self, o: &Opts, v: &serde_json::Value, now: Instant) {
        let game = self.game.is_some();
        let seen = |k: &str| gamehud::shown(v, k, game);
        let (hud, pad) = ((o.hud && !seen("overlay")).then(|| gamehud::Hud::of(v)), (o.pad && !seen("keys")).then(|| gamehud::Pad::of(v)));
        let want = hud.as_ref().is_some_and(|h| h.wants(&["fps", "frametime", "graph"]));
        if want != self.clips.frames.is_some() { self.clips.fps = None; self.clips.frames = want.then(|| keyfeed::frames(self.clips_keys_tx.clone())); }
        let codes: Vec<u32> = pad.as_ref().map(|d| d.codes()).unwrap_or_default();
        if self.clips.keys.as_ref().map(|k| &k.0[..]).unwrap_or(&[]) != &codes[..] {
            self.clips.diary.keys.clear();
            self.clips.keys = None;
            if !codes.is_empty() { self.clips.keys = Some((codes.clone(), keyfeed::keys(codes, self.clips_keys_tx.clone()))); }
        }
        if let Some(h) = &hud { let n = self.clips.extra.read(h, &self.stats, self.clips.fps.clone()); self.clips.diary.nums.push_back((now, n)); } else { self.clips.diary.nums.clear(); }
        self.clips.diary.forget(o.secs, now);
    }
    pub fn clips_key(&mut self, m: keyfeed::Msg) {
        match m {
            keyfeed::Msg::Key(c, down) => if self.lock.is_none() { self.clips.diary.keys.push_back((Instant::now(), c, down)); },
            keyfeed::Msg::LetGo => { let now = Instant::now(); let l: Vec<u32> = self.clips.keys.iter().flat_map(|k| k.0.iter().copied()).collect(); for c in l { self.clips.diary.keys.push_back((now, c, false)); } }
            keyfeed::Msg::At(..) | keyfeed::Msg::By(..) => {}
            keyfeed::Msg::Fps(f) => self.clips.fps = f,
        }
    }

    /// `monolith clip [seconds]`: the last seconds saved
    pub fn clip_save(&mut self, secs: Option<u32>) {
        let v = settings::raw();
        let o = Opts::of(&v);
        let place = i18n::tr("Settings → Gaming → Clips");
        if !o.on { tell(i18n::tr("Clips are off"), &i18n::trf("Switch them on in {}: the last minute is kept from then on", &[&place])); return; }
        if self.clips.can() != Can::Yes { tell(i18n::tr("Clips can't be kept"), &i18n::trf("{} says what's missing", &[&place])); return; }
        if self.clips.saving { return; }
        let up = self.clips.since.filter(|_| self.clips.child.is_some()).map(|t| t.elapsed());
        let Some(up) = up else { tell(i18n::tr("Nothing is kept right now"), &if o.games { i18n::tr("Clips are set to be kept only in games").to_string() } else { self.clips.why.clone() }); return };
        if up.as_secs() < 2 { tell(i18n::tr("Nothing is kept yet"), i18n::tr("It only just started: again in a moment")); return; }
        // (heard at once: it's what was just seen that's saved, however long the writing takes)
        sounds::play("shutter");
        self.clips.saving = true;
        self.clips_status();
        let n = secs.map(|n| n.clamp(2, o.secs));
        if clips::knows().ipc {
            let after = self.clips_after(&o, &v, None);
            let tx = self.clips_tx.clone();
            std::thread::spawn(move || {
                let r = clips::ask_save(&clips::socket(), n).and_then(|raw| self::after(After { raw, ..after }));
                let _ = tx.send(Msg::Saved(r));
            });
        } else if let Some(c) = &self.clips.child {
            unsafe { libc::kill(c.id() as i32, libc::SIGUSR1); }
            self.clips.asked = Some((Instant::now(), n));
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_secs(60)), |_, _, app: &mut App| { if app.clips.asked.take().is_some() { app.clips_msg(Msg::Saved(Err(i18n::tr("The recorder didn't answer").into()))); } TimeoutAction::Drop });
        }
    }
    /// `monolith clip mark`: this moment, to be found again in the clip or the recording it's in
    pub fn clip_mark(&mut self) {
        if self.clips.child.is_none() { tell(i18n::tr("Nothing is kept right now"), i18n::tr("A moment is marked in what's being kept: switch Clips on first")); return; }
        let now = Instant::now();
        if self.clips.marks.last().is_some_and(|m| now.duration_since(*m).as_millis() < 300) { return; }
        self.clips.marks.push(now);
        if self.clips.marks.len() > 200 { self.clips.marks.remove(0); }
        sounds::play("toggle");
    }
    /// `monolith clip record`: everything from now on, until it's asked again
    pub fn clip_record(&mut self) {
        let v = settings::raw();
        let o = Opts::of(&v);
        if let Some((_, game)) = self.clips.rec.take() {
            sounds::play("shutter");
            let tx = self.clips_tx.clone();
            let a = After { raw: Default::default(), dir: clips::folder(&v), name: clips::now_name(&game), only: None, over: None, game, marks: self.clips.marks.clone(), end: Instant::now(), whole: true };
            self.clips.saving = true;
            std::thread::spawn(move || {
                let r = clips::ask(&clips::socket(), "stop-replay-recording", None).and_then(|f| f.ok_or_else(|| "no file".to_string())).and_then(|raw| self::after(After { raw, ..a }));
                let _ = tx.send(Msg::Saved(r));
            });
            self.clips_status();
            return;
        }
        if !o.on || self.clips.child.is_none() { tell(i18n::tr("Nothing is kept right now"), &i18n::trf("Switch Clips on in {} first: it does the recording", &[&i18n::tr("Settings → Gaming → Clips")])); return; }
        let k = clips::knows();
        if !k.ipc || !k.session { tell(i18n::tr("This recorder can't do that"), i18n::tr("Recording a whole session needs a newer gpu-screen-recorder")); return; }
        let app = self.niri.apps().1.map(|a| self.app_name(&a)).unwrap_or_default();
        self.clips.rec = Some((Instant::now(), app));
        let tx = self.clips_tx.clone();
        std::thread::spawn(move || { let _ = tx.send(Msg::Rec(clips::ask(&clips::socket(), "start-replay-recording", None).map(|_| ()))); });
    }
    /// over the limit set: the oldest to the trash, never a favourite, never a video that isn't Clips' own
    fn clips_trim(&self) {
        let v = settings::raw();
        let o = Opts::of(&v);
        if o.most == 0 { return; }
        let (dir, tx) = (clips::folder(&v), self.clips_tx.clone());
        std::thread::spawn(move || {
            let l = clips::too_much(&clips::list(&dir), o.most as u64 * 1_000_000_000);
            if l.is_empty() { return; }
            let mut ok = true;
            for f in l.into_iter().filter(|f| clips::may_go(f)) { eprintln!("clips: over {} GB: {} goes to the trash", o.most, f.display()); ok &= clips::trash(&f); }
            let _ = tx.send(Msg::Trashed(ok));
        });
    }
    fn clips_after(&mut self, o: &Opts, v: &serde_json::Value, only: Option<u32>) -> After {
        let app = self.niri.apps().1.map(|a| self.app_name(&a)).unwrap_or_default();
        let game = self.game.is_some();
        let seen = |k: &str| gamehud::shown(v, k, game);
        let hud = (o.hud && !seen("overlay") && !self.clips.diary.nums.is_empty()).then(|| gamehud::Hud::of(v));
        let pad = (o.pad && !seen("keys")).then(|| gamehud::Pad::of(v)).filter(|p| !p.keys.is_empty() || p.real.is_some());
        let over = (hud.is_some() || pad.is_some()).then(|| {
            let s = self.clips_screen(o).map_or((1920.0, 1080.0), |s| (s.3.0 as f64, s.3.1 as f64));
            let at = |k: &str, d: (f64, f64)| { let a = &v["gaming"][k]["at"]; (a[0].as_f64().map_or(d.0, |x| x.clamp(0.0, 1.0)), a[1].as_f64().map_or(d.1, |x| x.clamp(0.0, 1.0))) };
            Over { hud, pad, diary: self.clips.diary.clone(), end: Instant::now(), screen: s, at: [at("hud", (0.006, 0.012)), at("pad", (0.012, 0.975))], colors: self.painter.colors.clone() }
        });
        After { raw: Default::default(), dir: clips::folder(v), name: clips::now_name(&app), only, over, game: app, marks: self.clips.marks.clone(), end: Instant::now(), whole: false }
    }

    pub fn clips_msg(&mut self, m: Msg) {
        match m {
            Msg::Key(k) => { self.clips_key(k); return; }
            Msg::Line(l) => {
                let Some((_, only)) = self.clips.asked.take() else { return };
                let v = settings::raw();
                let a = After { raw: l.trim().into(), ..self.clips_after(&Opts::of(&v), &v, only) };
                let tx = self.clips_tx.clone();
                std::thread::spawn(move || { let _ = tx.send(Msg::Saved(after(a))); });
                return;
            }
            Msg::Saved(r) => {
                self.clips.saving = false;
                match r {
                    Ok((f, secs, whole)) => { self.clips_said(&f, secs, whole); self.clips_reload(); self.clips_trim(); }
                    Err(e) => tell(i18n::tr("The clip couldn't be saved"), &e),
                }
                self.clips_status();
            }
            Msg::Open(f) => { if let Some(o) = self.focused_output() { self.open_clips(&o, Some(f)); } return; }
            Msg::Ask(f) => {
                if let Some(o) = self.focused_output() { self.open_clips(&o, Some(f)); }
                if self.clip_win.as_ref().is_some_and(|w| w.st.open.is_some()) { self.clip_press(Hit::Link); }
                return;
            }
            Msg::Rec(r) => {
                match r {
                    Ok(()) => tell(i18n::tr("Recording"), i18n::tr("Everything from now on, until you press the key again")),
                    Err(e) => { self.clips.rec = None; tell(i18n::tr("The recording couldn't start"), &e); }
                }
                self.clips_status();
            }
            Msg::Grabbed(r) => {
                if r.is_ok() { sounds::play("shutter"); }
                let Some(w) = &mut self.clip_win else { return };
                w.st.note = Some(match r { Ok(f) => (i18n::trf("Picture saved: {}", &[&near_home(&f)]), false), Err(e) => (e, true) });
                w.st.stale();
            }
            Msg::Look(f, i, pic) => {
                let Some(w) = &mut self.clip_win else { return };
                if let Some(c) = w.st.clips.iter_mut().find(|c| c.path == f) { c.info = i; }
                // (opened before its length was known)
                if let (true, true, Some(i)) = (w.st.open.as_ref() == Some(&f), w.st.long <= 0.0, i) { (w.st.long, w.st.to) = (i.secs, i.secs); }
                if w.st.order == 2 { w.st.arrange(); }
                if let Some(p) = pic { w.st.put_pic(f, p, false); }
                w.st.stale();
            }
            Msg::Strip(f, pic) => { let Some(w) = &mut self.clip_win else { return }; w.peeking = None; match pic { Some(p) => w.st.put_pic(f, p, true), None => { w.no_strip.insert(f); } } if let Some((i, _)) = w.st.peek { self.clip_peek(i); } }
            Msg::Play(turn, s) => {
                let Some(w) = self.clip_win.as_mut().filter(|w| w.turn == turn && w.p.closing.is_none()) else { return };
                match s {
                    Said::Pic(p, a, b) => if let Some(q) = &mut w.player { if w.st.open.is_some() { q.pic = Some((p, a, b)); } },
                    Said::At { t, long, paused, ended, n } => {
                        if w.st.open.is_none() { return; }
                        if long > 0.0 && (long - w.st.long).abs() > 0.01 { let all = w.st.whole() || w.st.long <= 0.0; w.st.long = long; if all { (w.st.from, w.st.to) = (0.0, long); } w.st.stale(); }
                        // (while the place is in hand it's where the hand is; and while a jump is on its
                        // way it's where the jump goes: the player says its old place until it's there)
                        // (#128: the wheel's next notch went on from that old place, so the head jumped back
                        // and forth and sometimes stayed. The player numbers the jump it speaks of; one
                        // that never gets there, a player started again, is believed after a while)
                        if w.going.is_some_and(|g| n >= g.0 || g.1.elapsed().as_millis() > 2500) { w.going = None; }
                        if w.st.held.is_none() && w.going.is_none() { w.st.t = t; }
                        if w.st.paused != (paused || ended) { w.st.paused = paused || ended; w.st.stale(); }
                        // (a part is chosen: it's played round and round)
                        if !paused && !w.st.whole() && w.st.sheet == Sheet::None && w.st.held.is_none() && (ended || t >= w.st.to) && w.seek.is_none_or(|s| s.elapsed().as_millis() > 200) { w.seek = Some(Instant::now()); let from = w.st.from; if let Some(q) = &mut w.player { q.say(&format!("seek {from:.3}")); q.say("pause 0"); } }
                    }
                    Said::Err(_) | Said::Gone => { w.st.broken = Some(i18n::tr("It can't be played here (is mpv installed?). Everything else works").into()); w.player = None; w.st.stale(); }
                }
            }
            Msg::Trashed(ok) => {
                if !ok { if let Some(w) = &mut self.clip_win { w.st.note = Some((i18n::tr("It couldn't be put in the trash").into(), true)); w.st.stale(); } }
                self.clips_reload();
            }
            Msg::Far(k) => { let Some(w) = &mut self.clip_win else { return }; if let Some(j) = &mut w.st.job { j.1 = k; } w.st.stale(); }
            Msg::Made(r) => {
                let here = self.clip_win.is_some();
                match &r { Ok(_) => sounds::play("open"), Err(e) if !here => tell(i18n::tr("The clip couldn't be cut"), e), _ => {} }
                self.clips_reload();
                if let Some(w) = &mut self.clip_win {
                    w.st.job = None;
                    match r { Ok(f) => { w.st.chosen.clear(); self.clip_open(f); if let Some(w) = &mut self.clip_win { w.st.note = Some((i18n::tr("Saved as a clip of its own: the whole one is still there").into(), false)); w.st.stale(); } } Err(e) => { w.st.note = Some((e, true)); w.st.stale(); } }
                }
            }
            Msg::Link(f, lasts, r) => {
                if let Ok(l) = &r {
                    let l = Some((l.clone(), clips::now() + lasts));
                    clips::note(&f, |n| n.link = l.clone());
                    if let Some(c) = self.clip_win.as_mut().and_then(|w| w.st.clips.iter_mut().find(|c| c.path == f)) { c.note.link = l; }
                }
                if let Ok(l) = &r { let l = l.clone(); std::thread::spawn(move || clips::copy_text(&l)); }
                match (&mut self.clip_win, r) {
                    (Some(w), Ok(l)) if w.st.open.as_ref() == Some(&f) => { w.st.job = None; w.st.linked = true; w.st.sheet = Sheet::Done(l); w.st.stale(); }
                    (Some(w), Ok(_)) => { w.st.job = None; w.st.note = Some((i18n::tr("Your link is on the clipboard").into(), false)); w.st.stale(); }
                    (Some(w), Err(e)) => { w.st.job = None; w.st.note = Some((e, true)); w.st.stale(); }
                    (None, Ok(l)) => tell(i18n::tr("Your link is on the clipboard"), &l),
                    (None, Err(e)) => tell(i18n::tr("No link"), &e),
                }
            }
        }
        self.draw_clips();
    }

    /// saved: said with its picture, a click on it opens it
    fn clips_said(&mut self, f: &std::path::Path, secs: u32, whole: bool) {
        let (f, tx) = (f.to_path_buf(), self.clips_tx.clone());
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        std::thread::spawn(move || {
            // (it waits for an answer as long as the notification is there: the last few do)
            static WAITING: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());
            let k = std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "video-x-generic", "-A", &format!("default={}", i18n::tr("Watch it")), "-A", &format!("copy={}", i18n::tr("Copy it")), "-A", &format!("link={}", i18n::tr("Get a link")), "--", &(if whole { i18n::trf("Recording saved: {}", &[&clips::clock(secs as f64, false)]) } else { i18n::trf("Clip saved: the last {}", &[&span(secs)]) }), &name]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn();
            let o = k.and_then(|k| {
                let id = k.id() as i32;
                if let Ok(mut w) = WAITING.lock() { w.push(id); if w.len() > 5 { unsafe { libc::kill(w.remove(0), libc::SIGTERM); } } }
                let o = k.wait_with_output();
                if let Ok(mut w) = WAITING.lock() { w.retain(|x| *x != id); }
                o
            });
            // (a link is only ever sent from its own box: that's what opens)
            match o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).as_deref() { Ok("default") => { let _ = tx.send(Msg::Open(f)); } Ok("copy") => { clips::copy_file(&f); } Ok("link") => { let _ = tx.send(Msg::Ask(f)); } _ => {} }
        });
    }

    /// the words under the window's title: what's kept, or why nothing is
    fn clips_status(&mut self) {
        let v = settings::raw();
        let o = Opts::of(&v);
        let can = self.clips.can();
        let on = self.clips.child.is_some();
        let screen = self.clips_screen(&o);
        let (said, fix) = if !o.on { (i18n::tr("Off: nothing is recorded").to_string(), false) }
            else if can != Can::Yes { (i18n::tr(if can == Can::NoRecorder { "On, but gpu-screen-recorder isn't installed" } else { "On, but the recorder may not look at the screen yet" }).to_string(), true) }
            else if let Some((t, _)) = &self.clips.rec { (i18n::trf("Recording: {}. Press the key again to stop", &[&clips::clock(t.elapsed().as_secs_f64(), false)]), false) }
            else if self.clips.saving { (i18n::tr("Saving…").to_string(), false) }
            else if on { let (n, px) = screen.map_or((String::new(), (1920, 1080)), |s| (s.0, s.2)); (i18n::trf(if o.disk { "Keeping the last {} of {} on the drive, about {} MB" } else { "Keeping the last {} of {} in memory, about {} MB" }, &[&span(o.secs), &n, &o.holds(px).to_string()]), false) }
            else if self.clips.fails > 0 { (if self.clips.why.is_empty() { i18n::tr("The recorder stopped").to_string() } else { self.clips.why.clone() }, true) }
            else if o.games { (i18n::tr("On: it starts with a game or anything fullscreen").to_string(), false) } else { (i18n::tr("Starting…").to_string(), false) };
        if let Some(w) = &mut self.clip_win { if (&w.st.status, w.st.on, w.st.fix) != (&said, o.on, fix) { (w.st.status, w.st.on, w.st.fix) = (said, o.on, fix); w.st.stale(); self.draw_clips(); } }
    }

    // ── the window ──

    pub fn toggle_clips(&mut self, output: &wl_output::WlOutput) {
        if self.clip_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { self.close_clips(); return; }
        self.open_clips(output, None);
    }
    pub fn open_clips(&mut self, output: &wl_output::WlOutput, which: Option<std::path::PathBuf>) {
        if self.lock.is_some() { return; }
        if self.clip_win.as_ref().is_none_or(|w| w.p.closing.is_some()) {
            if let Some(w) = &mut self.clip_win { w.p.gone(); }
            self.clip_win = None;
            self.close_others("clips");
            let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0));
            let size = self.size_open("clips", screen);
            let p = self.make_panel(output, "monolith-native-clips", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::OnDemand);
            p.layer.set_exclusive_zone(-1);
            let (top, left) = menu_place(screen, size, "clips", (0, 0), p.framed);
            let mut p = p; p.join_to(join_page("clips", p.framed), draw::menu_anim_for("appimages"));
            p.layer.set_margin(top, 0, 0, left);
            self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
            p.layer.commit();
            let st = State::new(Vec::new());
            self.clip_win = Some(ClipWin { p, st, hits: Vec::new(), player: None, asked: (0, 0), seek: None, jumps: 0, going: None, turn: 0, peeking: None, no_strip: Default::default() });
            self.clips_status();
            self.clips_reload();
            sounds::play("open");
        }
        if let Some(f) = which { self.clip_open(f); }
    }
    pub fn close_clips(&mut self) {
        let Some(w) = self.clip_win.as_mut().filter(|w| w.p.closing.is_none()) else { return };
        w.player = None;
        w.p.closing = Some(Instant::now());
        self.draw_clips();
    }

    /// the folder read again: what's new gets its length and picture, on a thread
    fn clips_reload(&mut self) {
        let Some(w) = self.clip_win.as_mut().filter(|w| w.p.closing.is_none()) else { return };
        let mut l = clips::list(&clips::folder(&settings::raw()));
        for c in &mut l { c.info = w.st.clips.iter().find(|o| o.path == c.path && o.at == c.at).and_then(|o| o.info); }
        let new: Vec<Clip> = l.iter().filter(|c| c.info.is_none() || !w.st.has_pic(&c.path)).cloned().collect();
        w.st.clips = l;
        w.st.arrange();
        w.st.tidy();
        if w.st.open.is_some() && w.st.clip().is_none() { w.player = None; w.st.open = None; }
        w.st.stale();
        let (tx, all) = (self.clips_tx.clone(), w.st.clips.clone());
        std::thread::spawn(move || { clips::tidy(&all); for c in new { let (i, p) = clips::look(&c); if tx.send(Msg::Look(c.path, i, p)).is_err() { return; } } });
    }

    fn clip_open(&mut self, f: std::path::PathBuf) {
        let Some(w) = &mut self.clip_win else { return };
        let Some(c) = w.st.clips.iter().find(|c| c.path == f).cloned() else { return };
        w.st.open = Some(f.clone());
        (w.st.t, w.st.from, w.st.long, w.st.to) = (0.0, 0.0, c.info.map_or(0.0, |i| i.secs), c.info.map_or(0.0, |i| i.secs));
        (w.st.broken, w.st.typing, w.st.note, w.st.sure, w.st.held, w.st.hover, w.st.sheet) = (None, None, None, None, None, None, Sheet::None);
        (w.st.finding, w.st.wording, w.st.peek, w.st.speed) = (false, false, None, 2);
        w.st.make = Default::default();
        w.asked = (0, 0);
        w.st.tidy();
        w.st.stale();
        let tx = self.clips_tx.clone();
        if w.player.is_none() {
            w.turn += 1;
            let turn = w.turn;
            w.player = Player::start(move |s| { let _ = tx.send(Msg::Play(turn, s)); });
        }
        if let Some(q) = &mut w.player { q.pic = None; q.say(&format!("load {}", f.display())); q.say("speed 1"); q.say(&format!("volume {}", if w.st.muted { 0 } else { 100 })); q.say("pause 0"); } else { w.st.broken = Some(i18n::tr("It can't be played here (is mpv installed?). Everything else works").into()); }
        let tx = self.clips_tx.clone();
        if w.st.has_strip(&f) { self.draw_clips(); return; }
        std::thread::spawn(move || { let Some(i) = c.info.or_else(|| clips::info(&c.path)) else { return }; let p = clips::strip(&c, &i); let _ = tx.send(Msg::Strip(c.path, p)); });
        self.draw_clips();
    }

    pub fn draw_clips(&mut self) {
        let _prof = prof::Span::new("draw_clips");
        let _lines_at = finish::scan_rest();
        if let Some(s) = self.clip_win.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        self.size_apply(5);
        let _glass = match self.clip_win.as_ref() { Some(x) => self.glass_panel(&x.p), None => finish::GlassCtx };
        let sizing = self.sizing.is_some();
        let Some(w) = &mut self.clip_win else { return };
        if !w.p.configured { return; }
        w.p.first_draw();
        let progress = w.p.progress(150.0, 110.0);
        if w.p.closing.is_some() && progress <= 0.0 { w.p.gone(); self.clip_win = None; #[cfg(target_env = "gnu")] unsafe { libc::malloc_trim(0); } return; }
        let sc = w.p.scale;
        let (pw, ph) = (w.p.size.0 as i32 * sc, w.p.size.1 as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize * 2).ok(); }
        let fx_anim = w.p.anim.or_fade(); let fade_a = w.p.alpha(); blur_follow(&mut w.p, &self.compositor, progress, fade_a, fx_anim);
        let jd = w.p.join_now(&self.painter.colors, progress, None);
        let _card = joined::card(jd);
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&w.p.still, canvas.len(), progress, self.in_frame);
        w.p.more = false;
        if still_mode == draw::Still::Use { if let Some(v) = &w.p.still { draw::still_apply(v, canvas, pw as u32, ph as u32, progress, fade_a, fx_anim, 1.0); } } else {
            let pic = w.player.as_ref().and_then(|q| q.picture());
            if let Some(h) = clippage::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, &mut w.st, pic) { w.hits = h; }
            if still_mode == draw::Still::Make { let v = canvas.to_vec(); if w.p.fresh == 2 { w.p.fresh = 0; w.p.opened = Instant::now(); } draw::still_apply(&v, canvas, pw as u32, ph as u32, progress, fade_a, fx_anim, 1.0); w.p.still = Some(v); }
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() && w.st.held.is_none() && (w.st.paused || w.st.open.is_none()) { for q in &w.hits { eprintln!("cz {:?} @ {:.0} {:.0}", q.4, q.0 + q.2 / 2.0, q.1 + q.3 / 2.0); } }
        }
        if let Some(d) = &jd { d.finish(canvas, pw, ph, None); }
        // (the video as big as its place, once that's known; while the window's dragged bigger, once it's let go)
        if w.st.open.is_some() && !sizing {
            let want = clippage::fitted(w.st.video, sc as f32, w.st.clip().and_then(|c| c.info));
            if want != w.asked && want.0 > 0 { w.asked = want; if let Some(q) = &mut w.player { q.say(&format!("size {} {}", want.0, want.1)); } }
        }
        let s = w.p.layer.wl_surface().clone();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        w.p.there.set(progress >= 1.0 && w.p.closing.is_none());
        if w.p.more || w.st.glide.moving() || w.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(&s).is_ok() { w.p.layer.commit(); }
    }

    // ── its pointer and keys ──

    pub fn clips_is(&self, s: &wl_surface::WlSurface) -> bool { self.clip_win.as_ref().is_some_and(|w| w.p.layer.wl_surface() == s) }
    fn clips_hit(&self, x: f64, y: f64) -> Option<Hit> {
        let w = self.clip_win.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        w.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4)
    }
    /// something to click is there
    pub fn clips_at(&self, x: f64, y: f64) -> bool { self.clip_win.as_ref().is_some_and(|w| w.st.held.is_some()) || self.clips_hit(x, y).is_some() }
    pub fn clips_cursor(&self, x: f64, y: f64) -> CursorShape {
        match self.clip_win.as_ref().and_then(|w| w.st.held).or_else(|| self.clips_hit(x, y)) { Some(Hit::From | Hit::To) => CursorShape::EwResize, Some(Hit::Sheet) | None => CursorShape::Default, Some(Hit::Title) if self.clip_win.as_ref().is_some_and(|w| w.st.typing.is_some()) => CursorShape::Text, Some(_) => CursorShape::Pointer }
    }
    pub fn clips_pointer(&mut self, e: &PointerEvent) {
        let (x, y) = e.position;
        match e.kind {
            P::Enter { .. } | P::Motion { .. } => {
                if self.clip_win.as_ref().is_some_and(|w| w.st.held.is_some()) { self.clip_drag(x as f32); return; }
                let h = self.clips_hit(x, y);
                let Some(w) = &mut self.clip_win else { return };
                // (across a card: the clip's pictures in turn)
                let on = match h { Some(Hit::Card(i) | Hit::StarOf(i) | Hit::Choose(i)) => Some(i), _ => None };
                let peek = on.and_then(|i| { let c = w.st.cards.iter().find(|c| c.2 == i)?; Some((i, (((x as f32 - c.0) / c.1).clamp(0.0, 0.999) * clips::STRIP as f32) as u32)) });
                if w.st.hover == h && w.st.peek == peek { return; }
                let fresh = peek.map(|q| q.0) != w.st.peek.map(|q| q.0);
                (w.st.hover, w.st.peek) = (h, peek);
                w.st.stale();
                if let Some((i, _)) = peek.filter(|_| fresh) { self.clip_peek(i); }
            }
            P::Leave { .. } => { let Some(w) = &mut self.clip_win else { return }; w.st.peek = None; if w.st.hover.take().is_none() { return; } w.st.stale(); }
            P::Press { button: 0x110, .. } => {
                let Some(h) = self.clips_hit(x, y) else { self.clip_unwrite(); self.clip_type_end(true); return };
                if matches!(h, Hit::Line | Hit::From | Hit::To) { if let Some(w) = &mut self.clip_win { w.st.held = Some(h); w.st.note = None; w.st.stale(); } self.clip_drag(x as f32); return; }
                self.clip_press(h);
                return;
            }
            P::Release { button: 0x110, .. } => {
                let Some(w) = &mut self.clip_win else { return };
                let Some(h) = w.st.held.take() else { return };
                // (a handle let go: played from where the part starts, or its last moments)
                if h == Hit::To && !w.st.paused { let to = (w.st.to - 1.5).max(w.st.from); if let Some(q) = &mut w.player { q.say(&format!("seek {to:.3}")); } }
                w.st.stale();
            }
            P::Axis { vertical, .. } => {
                let (d, notch) = draw::wheel_px(&vertical);
                let Some(w) = &mut self.clip_win else { return };
                // (a second a notch; a touchpad says many small steps, and a last one of none)
                if w.st.open.is_some() {
                    if d == 0.0 { return; }
                    let t = (w.st.t + f64::from(if notch { d.signum() } else { d / 40.0 })).clamp(0.0, w.st.long);
                    self.clip_seek(t);
                    return;
                }
                w.st.glide.to = w.st.scroll; w.st.glide.by(d, notch, 0.0, w.st.max_scroll); w.st.scroll = w.st.glide.to;
                w.st.stale();
            }
            _ => return,
        }
        self.draw_clips();
    }
    /// the pointer rests on a clip a moment: its pictures are fetched (one clip at a time)
    fn clip_peek(&mut self, i: usize) {
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(180)), move |_, _, app: &mut App| {
            let tx = app.clips_tx.clone();
            let Some(w) = app.clip_win.as_mut().filter(|w| w.p.closing.is_none() && w.st.open.is_none() && w.peeking.is_none()) else { return TimeoutAction::Drop };
            if w.st.peek.map(|q| q.0) != Some(i) { return TimeoutAction::Drop; }
            let Some(c) = w.st.clips.get(i).cloned().filter(|c| !w.st.has_strip(&c.path) && !w.no_strip.contains(&c.path)) else { return TimeoutAction::Drop };
            let Some(info) = c.info else { return TimeoutAction::Drop };
            w.peeking = Some(c.path.clone());
            std::thread::spawn(move || { let p = clips::strip(&c, &info); let _ = tx.send(Msg::Strip(c.path, p)); });
            TimeoutAction::Drop
        });
    }
    /// no longer writing in the finding place or the version's words
    fn clip_unwrite(&mut self) { if let Some(w) = &mut self.clip_win { if w.st.finding || w.st.wording { (w.st.finding, w.st.wording) = (false, false); w.st.stale(); self.draw_clips(); } } }
    fn clip_drag(&mut self, x: f32) {
        let Some(w) = &mut self.clip_win else { return };
        let t = w.st.at_x(x);
        // (at least a third of a second between them)
        let least = 0.3f64.min(w.st.long);
        match w.st.held { Some(Hit::From) => w.st.from = t.min(w.st.to - least).max(0.0), Some(Hit::To) => w.st.to = t.max(w.st.from + least).min(w.st.long), _ => {} }
        let at = match w.st.held { Some(Hit::From) => w.st.from, Some(Hit::To) => w.st.to, _ => t };
        w.st.stale();
        self.clip_seek(at);
    }
    fn clip_seek(&mut self, t: f64) {
        let Some(w) = &mut self.clip_win else { return };
        w.st.t = t;
        w.seek = Some(Instant::now());
        w.jumps += 1;
        w.going = w.player.is_some().then(|| (w.jumps, Instant::now()));
        let n = w.jumps;
        if let Some(q) = &mut w.player { q.say(&format!("seek {t:.3} {n}")); }
        self.draw_clips();
    }

    fn clip_press(&mut self, h: Hit) {
        if h != Hit::Title { self.clip_type_end(true); }
        if !matches!(h, Hit::Words | Hit::Find | Hit::Top) { self.clip_unwrite(); }
        let Some(w) = &mut self.clip_win else { return };
        w.st.stale();
        w.st.note = None;
        if !matches!(h, Hit::Delete | Hit::Bin) { w.st.sure = None; }
        sounds::play("click");
        let clip = w.st.clip().cloned();
        match h {
            Hit::Close => { self.close_clips(); return; }
            Hit::Back => { w.player = None; w.st.open = None; w.st.sheet = Sheet::None; (w.st.hover, w.st.peek) = (None, None); w.st.tidy(); }
            Hit::Folder => { let f = clips::folder(&settings::raw()); let _ = std::fs::create_dir_all(&f); crate::reap::bg(std::process::Command::new("xdg-open").arg(&f).spawn()); }
            Hit::Prefs | Hit::Fix => { let o = w.p.output.clone(); self.close_clips(); self.open_settings(&o, "clips"); return; }
            Hit::On => { let on = !w.st.on; settings::write("clips.on", on.into()); let v = settings::raw(); self.clips_sync(&v); self.clips_status(); }
            // (some are chosen: a press on another chooses it as well)
            Hit::Card(i) if !w.st.chosen.is_empty() || self.ctrl => { self.clip_choose(i); }
            Hit::Choose(i) => self.clip_choose(i),
            Hit::Unchoose => w.st.chosen.clear(),
            Hit::Tab(i) => if let Some(q) = w.st.tabs().get(i) { w.st.show = q.0.clone(); w.st.scroll = 0.0; w.st.glide = Default::default(); w.st.arrange(); },
            Hit::Order => { w.st.order = (w.st.order + 1) % clips::ORDERS.len(); w.st.scroll = 0.0; w.st.glide = Default::default(); w.st.arrange(); }
            Hit::Find => w.st.finding = true,
            Hit::StarOf(_) | Hit::Star => {
                let f = match h { Hit::StarOf(i) => w.st.clips.get(i).map(|c| c.path.clone()), _ => w.st.open.clone() };
                if let Some(c) = f.and_then(|f| w.st.clips.iter_mut().find(|c| c.path == f)) { let v = !c.note.fav; if clips::note(&c.path, |n| n.fav = v) { c.note.fav = v; } else { w.st.note = Some((i18n::tr("It couldn't be saved").into(), true)); } }
                w.st.arrange();
            }
            Hit::Join => if w.st.job.is_none() && w.st.chosen.len() > 1 {
                let mut l: Vec<Clip> = w.st.clips.iter().filter(|c| w.st.chosen.contains(&c.path)).cloned().collect();
                l.sort_by_key(|c| c.at);
                w.st.job = Some(("Joining them…", 0.0));
                let tx = self.clips_tx.clone();
                std::thread::spawn(move || { let t = tx.clone(); let r = clips::join(&l, &mut |k| { let _ = t.send(Msg::Far(k)); }); let _ = tx.send(Msg::Made(r)); });
            },
            Hit::Bin => {
                if w.st.sure.is_some_and(|t| t.elapsed().as_secs() < 4) {
                    let (l, tx) = (std::mem::take(&mut w.st.chosen), self.clips_tx.clone());
                    w.st.sure = None;
                    std::thread::spawn(move || { let mut ok = true; for f in &l { ok &= clips::trash(f); } let _ = tx.send(Msg::Trashed(ok)); });
                } else { w.st.sure = Some(Instant::now()); self.clip_sure_ends(); }
            }
            Hit::Prev | Hit::Next => { if let Some(f) = w.st.beside(h == Hit::Next) { self.clip_open(f); } return; }
            Hit::Speed => { w.st.speed = match w.st.speed { 2 => 1, 1 => 0, 0 => 4, 4 => 3, _ => 2 }; let v = clippage::SLOWS[w.st.speed].0; if let Some(q) = &mut w.player { q.say(&format!("speed {v}")); } }
            Hit::Mark(i) => { if let Some(t) = clip.and_then(|c| c.note.marks.get(i).copied()) { self.clip_seek(t); } return; }
            Hit::Grab => if let Some(c) = clip { let (t, tx) = (w.st.t, self.clips_tx.clone()); std::thread::spawn(move || { let _ = tx.send(Msg::Grabbed(clips::picture_at(&c, t))); }); },
            Hit::Version => w.st.sheet = if w.st.sheet == Sheet::Version { Sheet::None } else { Sheet::Version },
            Hit::Shape(i) => if let Some(q) = clippage::SHAPES.get(i as usize) { w.st.make.shape = q.0; },
            Hit::Fits(i) => if let Some(q) = clippage::FITS.get(i as usize) { w.st.make.fit = q.0; },
            Hit::Slow(i) => if let Some(q) = clippage::SLOWS.get(i as usize) { w.st.make.speed = q.0; },
            Hit::Heard(i) => if let Some(q) = clippage::HEARDS.get(i as usize) { w.st.make.heard = q.0; },
            Hit::Words => w.st.wording = true,
            Hit::Top => w.st.make.top = !w.st.make.top,
            Hit::Make => self.clip_make(),
            Hit::Anew => w.st.sheet = Sheet::Ask,
            Hit::Card(i) => { if let Some(f) = w.st.clips.get(i).map(|c| c.path.clone()) { self.clip_open(f); } }
            Hit::Title => { if w.st.typing.is_none() { w.st.typing = clip.map(|c| c.name); if let Some(t) = &w.st.typing { typed::select_all(t); } } }
            Hit::Play => { if matches!(w.st.sheet, Sheet::Ask | Sheet::Done(_)) { w.st.sheet = Sheet::None; } else { self.clip_play(); } }
            Hit::Mute => { w.st.muted = !w.st.muted; let m = w.st.muted; if let Some(q) = &mut w.player { q.say(if m { "volume 0" } else { "volume 100" }); } }
            Hit::Cut(what) => self.clip_cut(what),
            Hit::File => if let Some(c) = clip { w.st.note = Some((i18n::tr("Copied: paste it into a chat or a folder").into(), false)); std::thread::spawn(move || clips::copy_file(&c.path)); },
            Hit::Show => if let Some(c) = clip { let u = clips::uri(&c.path); crate::reap::bg(std::process::Command::new("sh").args(["-c", "gdbus call --session --dest org.freedesktop.FileManager1 --object-path /org/freedesktop/FileManager1 --method org.freedesktop.FileManager1.ShowItems \"['$1']\" '' >/dev/null 2>&1 || xdg-open \"$2\"", "_", &u]).arg(c.path.parent().unwrap_or(&c.path)).spawn()); },
            Hit::Link => {
                // (one that still works is shown, not sent again)
                let old = clip.and_then(|c| c.note.link).filter(|l| l.1 > clips::now()).map(|l| l.0);
                w.st.linked = false;
                w.st.sheet = match (&w.st.sheet, old) { (Sheet::Ask | Sheet::Done(_), _) => Sheet::None, (_, Some(l)) => Sheet::Done(l), _ => Sheet::Ask };
            }
            Hit::Last(i) => w.st.lasts = i,
            Hit::No => w.st.sheet = Sheet::None,
            Hit::Go => if let Some(c) = clip {
                w.st.sheet = Sheet::None;
                w.st.job = Some(("Sending it…", 0.0));
                let (tx, lasts) = (self.clips_tx.clone(), clips::LASTS.get(w.st.lasts).map_or("72h", |l| l.0));
                std::thread::spawn(move || { let t = tx.clone(); let r = clips::share(&c, lasts, &mut |k| { let _ = t.send(Msg::Far(k)); }); let _ = tx.send(Msg::Link(c.path, clips::lasts_secs(lasts), r)); });
            },
            Hit::Again => if let Sheet::Done(l) = w.st.sheet.clone() { std::thread::spawn(move || clips::copy_text(&l)); },
            Hit::Browse => if let Sheet::Done(l) = &w.st.sheet { crate::reap::bg(std::process::Command::new("xdg-open").arg(l).spawn()); },
            Hit::Delete => {
                if w.st.sure.is_some_and(|t| t.elapsed().as_secs() < 4) {
                    if let Some(c) = clip {
                        w.player = None;
                        w.st.sure = None;
                        let tx = self.clips_tx.clone();
                        std::thread::spawn(move || { let _ = tx.send(Msg::Trashed(clips::trash(&c.path))); });
                    }
                } else {
                    w.st.sure = Some(Instant::now());
                    self.clip_sure_ends();
                }
            }
            Hit::Sheet | Hit::Line | Hit::From | Hit::To => {}
        }
        self.draw_clips();
    }
    /// "Delete it?" goes back to what it was when it isn't pressed again
    fn clip_sure_ends(&self) { let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(4050)), |_, _, app: &mut App| { if let Some(w) = &mut app.clip_win { w.st.stale(); } app.draw_clips(); TimeoutAction::Drop }); }
    fn clip_choose(&mut self, i: usize) {
        let Some(w) = &mut self.clip_win else { return };
        let Some(f) = w.st.clips.get(i).map(|c| c.path.clone()) else { return };
        if w.st.chosen.contains(&f) { w.st.chosen.retain(|q| *q != f); } else { w.st.chosen.push(f); }
        w.st.stale();
    }
    /// the version asked for made, on a thread
    fn clip_make(&mut self) {
        let Some(w) = &mut self.clip_win else { return };
        if w.st.job.is_some() { return; }
        let Some(c) = w.st.clip().cloned() else { return };
        let Some(i) = c.info else { return };
        let (a, b, m, tx) = (w.st.from, w.st.to, w.st.make.clone(), self.clips_tx.clone());
        w.st.sheet = Sheet::None;
        w.st.job = Some(("Making it…", 0.0));
        w.st.stale();
        std::thread::spawn(move || {
            let t = tx.clone();
            let (text, top) = (m.text.clone(), m.top);
            let words: Box<dyn Fn(u32, u32) -> Option<Vec<u8>>> = Box::new(move |w, h| {
                let mut px = tiny_skia::Pixmap::new(w, h)?;
                clippage::words(&mut draw::Painter::new(), &mut px.as_mut(), [0.0, 0.0, w as f32, h as f32], &text, top);
                px.encode_png().ok()
            });
            let r = clips::make(&c, &i, a, b, &m, Some(words), &mut |k| { let _ = t.send(Msg::Far(k)); });
            let _ = tx.send(Msg::Made(r));
        });
    }
    fn clip_play(&mut self) {
        let Some(w) = &mut self.clip_win else { return };
        let end = w.st.to.min(w.st.long) - 0.05;
        let back = w.st.paused && (w.st.t >= end || w.st.t < w.st.from - 0.05);
        let (from, go) = (w.st.from, w.st.paused);
        if let Some(q) = &mut w.player { if back { q.say(&format!("seek {from:.3}")); } q.say(if go { "pause 0" } else { "pause 1" }); }
    }
    fn clip_cut(&mut self, what: Cut) {
        let Some(w) = &mut self.clip_win else { return };
        if w.st.job.is_some() || w.st.whole() { return; }
        let Some(c) = w.st.clip().cloned() else { return };
        let (a, b, tx) = (w.st.from, w.st.to, self.clips_tx.clone());
        w.st.job = Some(("Cutting it…", 0.0));
        w.st.stale();
        std::thread::spawn(move || {
            let t = tx.clone();
            let r = c.info.or_else(|| clips::info(&c.path)).ok_or_else(|| i18n::tr("It couldn't be read").to_string()).and_then(|i| clips::cut(&c, &i, a, b, what, &mut |k| { let _ = t.send(Msg::Far(k)); }));
            let _ = tx.send(Msg::Made(r));
        });
        self.draw_clips();
    }
    /// the name being written: kept, or left as it was
    fn clip_type_end(&mut self, keep: bool) {
        let Some(w) = &mut self.clip_win else { return };
        let Some(t) = w.st.typing.take() else { return };
        w.st.stale();
        let name = clips::clean_name(&t);
        if let Some(c) = w.st.clip().cloned().filter(|c| keep && !name.is_empty() && name != c.name) {
            let ext = c.path.extension().unwrap_or_default().to_string_lossy().into_owned();
            let to = clips::free_path(c.path.parent().unwrap_or(std::path::Path::new("/")), &name, &ext);
            match std::fs::rename(&c.path, &to) {
                Ok(()) => { if let Some(q) = w.st.clips.iter_mut().find(|q| q.path == c.path) { q.name = to.file_stem().unwrap_or_default().to_string_lossy().into_owned(); q.path = to.clone(); } w.st.moved(&c.path, &to); w.st.open = Some(to); clips::note_moved(&c.path, &w.st.open.clone().unwrap_or_default()); self.clips_reload(); }
                Err(e) => w.st.note = Some((e.to_string(), true)),
            }
        }
        self.draw_clips();
    }
    /// what's written in it is drawn again (its caret put elsewhere)
    pub fn clips_stale(&mut self) { if let Some(w) = &mut self.clip_win { w.st.stale(); } }
    pub fn clips_typing(&self) -> bool { self.clip_win.as_ref().is_some_and(|w| w.st.typing.is_some() || w.st.wording || w.st.finding && w.st.open.is_none()) }
    pub fn clips_keyed(&mut self, e: &KeyEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(w) = self.clip_win.as_mut().filter(|w| w.p.closing.is_none()) else { return };
        // (in the list what's typed is looked for, no press needed first)
        if w.st.open.is_none() && !w.st.finding && !ctrl && w.st.chosen.is_empty() && !w.st.clips.is_empty() && e.utf8.as_deref().is_some_and(|u| u.chars().all(|c| !c.is_control() && !c.is_whitespace()) && !u.is_empty()) { w.st.finding = true; }
        let naming = w.st.typing.is_some();
        if let Some(t) = w.st.written().filter(|_| !naming) {
            match e.keysym {
                Keysym::Return | Keysym::KP_Enter => { self.clip_unwrite(); return; }
                // (Escape: what was looked for is gone, then the window)
                Keysym::Escape => { let find = w.st.finding; if find { w.st.find.clear(); w.st.arrange(); } self.clip_unwrite(); return; }
                _ => { typed::edit(t, e.keysym, e.utf8.as_deref(), ctrl, shift, None, 160); }
            }
            if w.st.finding { w.st.scroll = 0.0; w.st.glide = Default::default(); w.st.arrange(); }
            w.st.stale();
            self.draw_clips();
            return;
        }
        if let Some(t) = &mut w.st.typing {
            match e.keysym {
                Keysym::Return | Keysym::KP_Enter => { self.clip_type_end(true); return; }
                Keysym::Escape => { self.clip_type_end(false); return; }
                _ => { typed::edit(t, e.keysym, e.utf8.as_deref(), ctrl, shift, None, 120); }
            }
            w.st.stale();
            self.draw_clips();
            return;
        }
        let open = w.st.open.is_some();
        match crate::typed::latin(e.keysym) {
            Keysym::Escape => if !open && !w.st.chosen.is_empty() { w.st.chosen.clear(); w.st.stale(); } else if w.st.sheet != Sheet::None { w.st.sheet = Sheet::None; w.st.stale(); } else if open { self.clip_press(Hit::Back); return; } else { self.close_clips(); return; },
            Keysym::a if !open && ctrl => { w.st.chosen = w.st.shown.iter().map(|i| w.st.clips[*i].path.clone()).collect(); w.st.stale(); }
            Keysym::f if !open && ctrl => { w.st.finding = true; w.st.stale(); }
            Keysym::v | Keysym::V if !open && ctrl => { w.st.finding = true; typed::paste_ask(); w.st.stale(); }
            Keysym::Delete if !open && !w.st.chosen.is_empty() => { self.clip_press(Hit::Bin); return; }
            Keysym::f if open => { self.clip_press(Hit::Star); return; }
            Keysym::s if open => { self.clip_press(Hit::Speed); return; }
            Keysym::p if open => { self.clip_press(Hit::Grab); return; }
            Keysym::Page_Up | Keysym::Page_Down if open => { self.clip_press(if e.keysym == Keysym::Page_Up { Hit::Prev } else { Hit::Next }); return; }
            // (a picture at a time)
            k @ (Keysym::comma | Keysym::period) if open => { if let Some(q) = &mut w.player { q.say("pause 1"); q.say(if k == Keysym::comma { "step back" } else { "step on" }); } }
            Keysym::BackSpace if open => { self.clip_press(Hit::Back); return; }
            Keysym::space | Keysym::k if open => self.clip_play(),
            k @ (Keysym::Left | Keysym::Right) if open => { let d = if shift { 0.1 } else if ctrl { 5.0 } else { 1.0 }; let t = (w.st.t + if k == Keysym::Right { d } else { -d }).clamp(0.0, w.st.long); self.clip_seek(t); return; }
            Keysym::i if open => { w.st.from = w.st.t.min(w.st.to - 0.3).max(0.0); w.st.stale(); }
            Keysym::o if open => { w.st.to = w.st.t.max(w.st.from + 0.3).min(w.st.long); w.st.stale(); }
            Keysym::m if open => { self.clip_press(Hit::Mute); return; }
            Keysym::F2 if open => { self.clip_press(Hit::Title); return; }
            Keysym::c if open && ctrl => { self.clip_press(Hit::File); return; }
            Keysym::Delete if open => { self.clip_press(Hit::Delete); return; }
            _ => return,
        }
        self.draw_clips();
    }
}
