//! The shell's style on Strata's window: its background painted as the shell paints a menu's
//! (Settings), with the shell's own painters (copied from it: finish.rs, aero.rs, aqua.rs): the
//! panels' material (paper, concrete, steel, black lacquer), film grain and the edge light,
//! Cyberpunk's marks and moving lines, Christmas's knit and snow, Frutiger Aero's gloss and Aqua's
//! sea, the Fluid style's waves, Liquid glass's lit rim, the lava lamp. Kept as a picture and drawn
//! again only when what it shows changes, or ~20 times a second while something on it moves.

mod aero;
mod aqua;
pub mod draw;
mod finish;
mod manga;
mod settings;

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use tiny_skia::{Color, Pixmap};

/// the shell's look, from its settings (next.json) and its style (core/styles.js), as its
/// draw::look() makes it
pub fn look_of(conf: &serde_json::Value, style: &serde_json::Value) -> draw::Look {
    let th = &conf["theme"];
    let setting = th["radius"].as_f64().unwrap_or(12.0) as f32;
    let square = style["square"].as_bool() == Some(true) || setting <= 0.0;
    let name = |t: &str, list: &[&'static str]| -> &'static str { list.iter().find(|x| **x == t).copied().unwrap_or("") };
    let picked = th["material"].as_str().unwrap_or("");
    let m = if picked == "none" || style["liquid"].as_bool() == Some(true) { "" } else if !picked.is_empty() { picked } else { style["material"].as_str().unwrap_or("") };
    let anim = th["animations"].as_bool() != Some(false) && th["a11y"]["motion"].as_bool() != Some(true);
    // (Settings → Animations → No animations: the same picture, not moving)
    let still = th["still"].as_bool() == Some(true);
    draw::Look {
        round: setting * style["radiusScale"].as_f64().unwrap_or(1.0) as f32 - 10.0,
        square,
        chamfer: style["chamfer"].as_bool() == Some(true),
        material: name(m, &["concrete", "paper", "steel", "lacquer"]),
        mat_strength: th["materialStrength"].as_f64().unwrap_or(1.0).clamp(0.0, 1.5) as f32,
        grain: th["effects"]["grain"].as_bool() == Some(true),
        edge_light: th["effects"]["edge"].as_bool() == Some(true),
        smooth: if square || th["continuousCorners"].as_bool() == Some(false) { 0.0 } else { th["cornerSmoothing"].as_f64().unwrap_or(0.6).clamp(0.0, 1.0) as f32 },
        blobs: style["blobs"].as_bool() == Some(true),
        liquid: style["liquid"].as_bool() == Some(true),
        festive: style["festive"].as_bool() == Some(true),
        aero: style["aero"].as_bool() == Some(true),
        aqua: style["aqua"].as_bool() == Some(true),
        noir: style["noir"].as_bool() == Some(true),
        charcoal: style["noir"].as_bool() == Some(true) && th["mode"].as_str() == Some("light"),
        manga: style["manga"].as_bool() == Some(true),
        animations: anim && !still,
        still: anim && still,
    }
}

/// what the window's background is painted from
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub conf: Arc<serde_json::Value>,
    pub style: Arc<serde_json::Value>,
    /// the shell's panel fill (its frame colour, at Panel opacity)
    pub fill: Color32,
    pub accent: Color32,
    /// what's behind the window shows through it (glass.rs): no frost of its own then
    pub glass: bool,
}

impl Source {
    pub fn look(&self) -> draw::Look { look_of(&self.conf, &self.style) }
    /// whether anything is painted over the plain fill (else the fill alone is drawn, as before)
    pub fn plain(&self) -> bool {
        let l = self.look();
        let lava = self.conf["theme"]["lava"]["on"].as_bool() == Some(true);
        l.material.is_empty() && !l.grain && !l.edge_light && !l.chamfer && !l.festive && !l.aero && !l.aqua && !l.manga && !l.liquid && !l.blobs && !lava
    }
}

/// the window's background, kept. Its pictures are made on a thread of their own (a moving
/// style's took 6–17 ms each at a maximised window's size, a material's still part 67 ms: on the
/// window's own thread that held every frame up, 20 times a second, and each frame of a resize):
/// the window draws the last one made meanwhile, stretched to the size it has now
#[derive(Default)]
pub struct Skin {
    tex: Option<TextureHandle>,
    /// what the kept picture shows (size, colours, settings)
    key: String,
    /// when the last picture was asked for
    asked: Option<Instant>,
    /// what is being made now (its key), if anything
    making: Option<String>,
    /// how long the last picture took to make
    cost: Duration,
    worker: Option<Worker>,
}

struct Worker {
    tx: std::sync::mpsc::Sender<Job>,
    rx: std::sync::mpsc::Receiver<(String, ColorImage, Duration)>,
}

/// a picture to make
struct Job {
    src: Source,
    pw: u32,
    ph: u32,
    scale: f32,
    key: String,
}

/// a moving style's pictures: at most this often (a screen's refresh at 60 Hz), and the thread
/// that makes them busy at most half the time: Cyberpunk's lines at 60 a second, the lava lamp
/// (17 ms a picture maximised) at ~30, not a whole core kept busy behind a file manager
const MOVING_EVERY: Duration = Duration::from_millis(16);

/// the canvas's colour (blue first, premultiplied by tiny-skia when drawn) for an egui colour
fn canvas(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    draw::c(r, g, b, a)
}

/// whether the style keeps moving (a new picture again and again), as the window's thread sees it
fn moving_now(src: &Source) -> bool {
    let look = src.look();
    draw::set_look(look);
    settings::set((*src.conf).clone());
    let lava = src.conf["theme"]["lava"]["on"].as_bool() == Some(true);
    look.animations && (lava || look.chamfer || finish::snow_on() || aqua::keeps())
}

/// frosted glass's soft light from above (Liquid glass on a window: nothing behind it to frost,
/// theme.rs gives it a frosted fill of its own): a white veil fading out by ~45 % down
fn frost_sheen(pm: &mut tiny_skia::PixmapMut, w: f32, h: f32) {
    use tiny_skia::{GradientStop, LinearGradient, Paint, Point, Rect, SpreadMode, Transform};
    let Some(rect) = Rect::from_xywh(0.0, 0.0, w, h) else { return };
    let top = Color::from_rgba8(255, 255, 255, 18);
    let clear = Color::from_rgba8(255, 255, 255, 0);
    let Some(shader) = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, (h * 0.45).max(1.0)), vec![GradientStop::new(0.0, top), GradientStop::new(1.0, clear)], SpreadMode::Pad, Transform::identity()) else { return };
    let mut paint = Paint::default();
    paint.shader = shader;
    // (only over the fill, never past it)
    paint.blend_mode = tiny_skia::BlendMode::SourceAtop;
    pm.fill_rect(rect, &paint, Transform::identity(), None);
}

/// one picture of the background (on the thread that makes them: its look and settings set there,
/// its still part kept in `still` for the next)
fn make(job: &Job, still: &mut Option<(String, Pixmap)>) -> Option<ColorImage> {
    let src = &job.src;
    let look = src.look();
    draw::set_look(look);
    settings::set((*src.conf).clone());
    let (pw, ph, s) = (job.pw, job.ph, job.scale);
    let (fw, fh) = (pw as f32, ph as f32);
    let accent = canvas(src.accent);
    // (Christmas's snow is the panel's own finish (finish::panel lays it): its still part made
    // again with each picture while it falls)
    let snowing = look.festive && look.animations && finish::snow_on();
    // the still part: the fill, its finish (material, grain, edge light, Cyberpunk's marks,
    // knit, Aero's gloss), Liquid glass's lit rim, the Fluid style's waves (as Settings draws them)
    if snowing || still.as_ref().is_none_or(|(k, _)| *k != job.key) {
        let mut pm = Pixmap::new(pw, ph)?;
        {
            let _later = (look.chamfer || look.aqua).then(finish::scan_later);
            let _menu = draw::bubbly();
            let mut m = pm.as_mut();
            draw::Painter::pill_plain(&mut m, 0.0, 0.0, fw, fh, 0.0, canvas(src.fill));
            finish::panel(&mut m, 0.0, 0.0, fw, fh, 0.0, s, accent);
            if look.liquid {
                if !src.glass { frost_sheen(&mut m, fw, fh); }
                finish::glass(&mut m, 0.0, 0.0, fw, fh, 0.0, 0.5);
            }
            finish::waves(&mut m, 0.0, 0.0, fw, fh, accent, 0.0, 0.5);
        }
        *still = Some((job.key.clone(), pm));
    }
    let (_, base) = still.as_ref()?;
    let mut pm = base.clone();
    {
        let _menu = draw::bubbly();
        let mut m = pm.as_mut();
        // the moving layers: the lava lamp, Cyberpunk's lines, Aqua's sea
        finish::lava(&mut m, 0.0, 0.0, fw, fh, accent, draw::clock_s());
        if look.chamfer && (look.animations || look.still) {
            finish::cyber_scan(&mut m, 0.0, 0.0, fw, fh, s, accent);
        }
        if look.aqua && (look.animations || look.still) {
            aqua::water(&mut m, 0.0, 0.0, fw, fh, draw::corner_now(0.0, fw, fh), s, accent);
        }
    }
    // (the canvas is blue first: egui wants red first)
    let mut px = pm.take();
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Some(ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], &px))
}

impl Worker {
    fn start(ctx: &Context) -> Option<Worker> {
        let (tx, jobs) = std::sync::mpsc::channel::<Job>();
        let (done, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("strata-skin".into())
            .spawn(move || {
                let mut still = None;
                while let Ok(mut job) = jobs.recv() {
                    // (asked again meanwhile: only the newest is made)
                    while let Ok(newer) = jobs.try_recv() {
                        job = newer;
                    }
                    let t = Instant::now();
                    if let Some(img) = make(&job, &mut still) {
                        if done.send((job.key, img, t.elapsed())).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            })
            .ok()?;
        Some(Worker { tx, rx })
    }
}

impl Skin {
    /// the background for a window `w` × `h` points at `scale` px a point: None when the style
    /// paints nothing over the fill (the caller fills it), or till its first picture is made.
    /// Asks for the next frame itself while something on it moves
    pub fn background(&mut self, ctx: &Context, src: &Source, w: f32, h: f32, scale: f32) -> Option<TextureHandle> {
        if src.plain() || w < 8.0 || h < 8.0 {
            self.tex = None;
            self.key.clear();
            return None;
        }
        let moving = moving_now(src);
        let (pw, ph) = ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32);
        let key = format!("{pw} {ph} {scale} {:?} {:?} {}", src.fill, src.accent, src.conf["theme"]);
        if self.worker.is_none() {
            self.worker = Worker::start(ctx);
        }
        let Some(worker) = &self.worker else { return None };
        // (a picture made: shown)
        while let Ok((k, img, cost)) = worker.rx.try_recv() {
            self.cost = cost;
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("strata-skin", img, TextureOptions::LINEAR)),
            }
            if self.making.as_ref() == Some(&k) {
                self.making = None;
            }
            self.key = k;
        }
        // (a new one asked for: the window's size or the style changed, or the style moves and it's
        // time. One at a time; a change while one is made is asked for when it's done)
        let stale = self.key != key && self.making.as_ref() != Some(&key);
        let every = MOVING_EVERY.max(self.cost * 2);
        let due = moving && self.asked.is_none_or(|t| t.elapsed() >= every);
        if self.making.is_none() && (stale || due) || stale && self.making.is_some() && self.asked.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) {
            if worker.tx.send(Job { src: src.clone(), pw, ph, scale, key: key.clone() }).is_ok() {
                self.making = Some(key);
                self.asked = Some(Instant::now());
            }
        }
        if moving {
            ctx.request_repaint_after(self.asked.map_or(every, |t| every.saturating_sub(t.elapsed())));
        }
        self.tex.clone()
    }
}

#[cfg(test)]
mod tests {
    /// Liquid glass on Strata's window: frosted enough for words to read whatever Panel opacity
    /// is, still following it, and lit from above (it was an 8 % tint: the side bar clear)
    #[test]
    fn liquid_glass_skin_is_frosted() {
        let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        let see = |th: &str| crate::theme::glass_see(&j(th));
        assert!(see("{}") > 0.85 && see("{}") <= 1.0, "{}", see("{}"));
        assert!(see(r#"{"panelOpacity":0}"#) >= 0.6);
        assert!(see(r#"{"panelOpacity":0.5}"#) < see(r#"{"panelOpacity":1}"#), "follows Panel opacity");
        assert!(see(r#"{"panelOpacity":0,"a11y":{"solid":true}}"#) >= 0.95);
        let a = (see("{}") * 255.0).round() as u8;
        let src = super::Source {
            conf: std::sync::Arc::new(j(r#"{"theme":{"radius":12}}"#)),
            style: std::sync::Arc::new(j(r#"{"liquid":true,"radiusScale":1.4}"#)),
            fill: egui::Color32::from_rgb(30, 28, 36).gamma_multiply(see("{}")),
            accent: egui::Color32::from_rgb(200, 190, 255), glass: false,
        };
        let job = super::Job { src, pw: 400, ph: 600, scale: 1.0, key: "a".into() };
        let img = super::make(&job, &mut None).expect("a picture");
        let px = |x: usize, y: usize| img.pixels[y * 400 + x];
        // (the middle: the frosted fill as it is; near the top: the sheen's light over it)
        assert!(px(200, 400).a().abs_diff(a) <= 2, "middle alpha {} want {a}", px(200, 400).a());
        assert!(px(200, 60).r() > px(200, 400).r(), "lit from above");
    }

    /// a moving style's picture at a big window's size: how long one takes (it's made ~30 times a
    /// second while the style moves). Printed; fails only past 25 ms in a release build
    #[test]
    fn moving_pictures_are_quick() {
        let style = |j: &str| std::sync::Arc::new(serde_json::from_str::<serde_json::Value>(j).unwrap());
        for (name, conf, st) in [
            ("cyberpunk", r#"{"theme":{"radius":7}}"#, r#"{"chamfer":true,"radiusScale":1.5}"#),
            ("aqua", r#"{"theme":{"radius":7}}"#, r#"{"aero":true,"aqua":true,"radiusScale":1.4}"#),
            ("darkaero", r#"{"theme":{"radius":7,"mode":"dark"}}"#, r#"{"aero":true,"noir":true,"radiusScale":0.9}"#),
            ("christmas", r#"{"theme":{"radius":7}}"#, r#"{"festive":true,"radiusScale":1.5}"#),
            ("lava", r#"{"theme":{"radius":7,"lava":{"on":true}}}"#, r#"{"radiusScale":1.8}"#),
            ("concrete", r#"{"theme":{"radius":7}}"#, r#"{"square":true,"material":"concrete"}"#),
        ] {
            let src = super::Source { conf: style(conf), style: style(st), fill: egui::Color32::from_rgb(26, 17, 17), accent: egui::Color32::from_rgb(255, 180, 170), glass: false };
            let n = 10;
            let time = |w: u32, h: u32, scale: f32, resize: bool| {
                let mut still = None;
                let job = |k: u32| super::Job { src: src.clone(), pw: w + if resize { k } else { 0 }, ph: h, scale, key: format!("{}", if resize { k } else { 0 }) };
                let _ = super::make(&job(0), &mut still);
                let t = std::time::Instant::now();
                for k in 1..=n {
                    let _ = super::make(&job(k), &mut still);
                }
                t.elapsed().as_secs_f64() * 1000.0 / n as f64
            };
            let ms = time(1560, 1020, 1.5, false);
            // (a maximised window on a 2560 × 1440 screen, and its still part made again: a resize)
            let big = time(2520, 1365, 1.0, false);
            let resize = time(2500, 1365, 1.0, true);
            println!("{name}: {ms:.1} ms a picture, {big:.1} ms maximised, {resize:.1} ms each resized frame");
            if !cfg!(debug_assertions) { assert!(ms < 25.0, "{name}: {ms:.1} ms"); }
        }
    }
}

#[cfg(test)]
mod still_tests {
    /// No animations: nothing on the background moves, and what a style draws there stays (with the
    /// shell's own Animations off it isn't drawn, as it was)
    #[test]
    fn no_animations_stands_still_with_the_same_picture() {
        let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        let of = |th: &str| super::look_of(&j(th), &j("{}"));
        let (usual, still, off, both) = (of("{}"), of(r#"{"theme":{"still":true}}"#), of(r#"{"theme":{"animations":false}}"#), of(r#"{"theme":{"still":true,"animations":false}}"#));
        assert!(usual.animations && !usual.still);
        assert!(!still.animations && still.still);
        assert!(!off.animations && !off.still && !both.animations && !both.still);
    }
}
