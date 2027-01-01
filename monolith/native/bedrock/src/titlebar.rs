//! Desktop mode's title bars, Bedrock's own (KDE's way: the window's name in the middle, minimise,
//! maximise and close on the right). Drawn on the CPU into a picture, only when something on it
//! changed (its width, the name, focus, the button under the pointer), in Monolith's colours
//! (its palette file) and font (its Settings, found with fc-match).

use std::sync::{Arc, Mutex};

/// the bar's height (logical px)
pub const HEIGHT: i32 = 34;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Min,
    Max,
    Close,
}

/// how the buttons look (Settings → Desktop mode → Title bar style)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Style {
    /// a soft round under the hovered button, Close's in the error colour
    #[default]
    Monolith,
    /// wide buttons the bar's whole height, the hovered one filled (Close: red)
    Square,
    /// three coloured dots on the left, their signs shown while pointed at
    Dots,
    /// each button in a round of its own, always there; Close's in the error colour
    Round,
    /// the three in one pill
    Pill,
    /// the signs alone, lit while pointed at
    Minimal,
}

impl Style {
    pub fn parse(s: &str) -> Style {
        match s {
            "square" => Style::Square,
            "dots" => Style::Dots,
            "round" => Style::Round,
            "pill" => Style::Pill,
            "minimal" => Style::Minimal,
            _ => Style::Monolith,
        }
    }
}

/// the part of a bar the buttons always leave free (logical): there the window is held to move
/// it, and pressed twice to maximise it
pub const HOLD: f64 = 40.0;

/// the buttons' places on a bar this wide (logical, from the bar's left): each one's span. On a
/// narrow bar the ones there's no room for beside HOLD are left out (a span of nothing, at the
/// others' inner edge): Minimise first, then Maximise, Close last. Three buttons filled a
/// 120 px bar from end to end, and the window could only be closed (#986). Drawing and presses
/// both go by this
pub fn slots(style: Style, width: f64) -> [(Btn, f64, f64); 3] {
    let (pad, w) = match style {
        Style::Dots => (8.0, 22.0),
        Style::Monolith => (0.0, 40.0),
        Style::Square => (0.0, 46.0),
        Style::Pill => (8.0, 30.0),
        _ => (4.0, 34.0),
    };
    let n = (((width - pad - HOLD) / w).floor().max(0.0) as usize).min(3);
    if style == Style::Dots {
        // (from the left: Close, Minimise, Maximise; fewer: the ones left move up)
        let at = |i: usize| (pad + i.min(n) as f64 * w, pad + (i + 1).min(n) as f64 * w);
        let (c, mi, ma) = match n {
            3 => (at(0), at(1), at(2)),
            2 => (at(0), at(2), at(1)),
            _ => (at(0), at(n), at(n)),
        };
        return [(Btn::Close, c.0, c.1), (Btn::Min, mi.0, mi.1), (Btn::Max, ma.0, ma.1)];
    }
    let r = width - pad;
    // (from the right: Close, Maximise, Minimise)
    let at = |i: usize| (r - (i + 1).min(n) as f64 * w, r - i.min(n) as f64 * w);
    let (c, ma, mi) = (at(0), at(1), at(2));
    [(Btn::Close, c.0, c.1), (Btn::Max, ma.0, ma.1), (Btn::Min, mi.0, mi.1)]
}

/// the room the buttons keep at the bar's left and right (logical), the title kept out of it
fn kept(style: Style, width: f64) -> (f64, f64) {
    let sl = slots(style, width);
    if style == Style::Dots { (sl[2].2 + 8.0, 0.0) } else { (0.0, width - sl[2].1 + 8.0) }
}

/// the style the bars are drawn in now
pub fn style() -> Style {
    look().map_or(Style::Monolith, |l| l.style)
}

/// which button a point on the bar is over (`x` from the bar's left, logical)
pub fn button_at(width: i32, x: f64) -> Option<Btn> {
    slots(style(), width as f64).into_iter().find(|(_, a, b)| x >= *a && x < *b).map(|s| s.0)
}

/// the colours and font the bars are drawn in
#[derive(Debug)]
pub struct Look {
    pub bg: [f32; 4],
    pub bg_inactive: [f32; 4],
    pub text: [f32; 4],
    pub text_inactive: [f32; 4],
    pub close: [f32; 4],
    pub on_close: [f32; 4],
    /// Monolith's accent (the snap preview)
    pub accent: [f32; 4],
    pub font: Option<Face>,
    /// the font file's bytes: titles are shaped from them (joined Arabic letters, ligatures)
    pub font_bytes: Option<Arc<Vec<u8>>>,
    pub style: Style,
    /// the bar in the window's own colour (its top edge's), not the theme's
    pub window_colour: bool,
    /// how solid the bar is (the theme's Transparency and Opacity: 1 when see-through is off)
    pub opacity: f32,
    /// what's behind it blurred, this far (logical px; 0: not blurred)
    pub blur: f32,
    /// how far behind a window that asks for blur (the theme's Blur strength; logical px)
    pub behind: f32,
    /// a number that changes with the look: bars drawn in an older one are drawn again
    pub generation: u64,
}

/// The titles' font, left in its file's bytes, a letter's outline read when it's drawn: with
/// fontdue's own arithmetic (Whole: onefont, the same picture to the bit as when fontdue read
/// the whole font, 3.5 MB for as long as Desktop mode was on), or, a font with more than
/// LAZY_GLYPHS letters, with swash (Lazy: read whole, a CJK font's 65,000 letters were 340 MB)
#[derive(Clone, Debug)]
pub enum Face {
    Whole(Arc<crate::onefont::Font>),
    Lazy,
}
const LAZY_GLYPHS: usize = 4000;

/// how many letters a font file has (its `maxp` table), 0 if it can't be read
fn glyph_count(bytes: &[u8]) -> usize {
    let Some(f) = swash::FontRef::from_index(bytes, 0) else { return 0 };
    let n = swash::TableProvider::table_by_tag(&f, swash::tag_from_bytes(b"maxp")).and_then(|t| Some(u16::from_be_bytes([*t.get(4)?, *t.get(5)?]) as usize));
    n.unwrap_or(0)
}

/// the font of a file's bytes (shared, not copied)
fn face_of(bytes: &Arc<Vec<u8>>) -> Option<Face> {
    if glyph_count(bytes) > LAZY_GLYPHS {
        return Some(Face::Lazy);
    }
    crate::onefont::Font::from_shared(bytes.clone()).map(|f| Face::Whole(Arc::new(f)))
}

/// a letter's picture as it's drawn: where its box lies from the pen and the baseline, its size
#[derive(Clone, Copy, Default)]
struct Met { xmin: i32, ymin: i32, width: usize, height: usize, advance_width: f32 }

impl Face {
    /// a glyph's picture at `px` (by its number in the font)
    fn glyph(&self, bytes: Option<&[u8]>, id: u16, px: f32) -> (Met, Vec<u8>) {
        match self {
            Face::Whole(f) => {
                let (m, b) = f.rasterize_indexed(id, px);
                (Met { xmin: m.xmin, ymin: m.ymin, width: m.width, height: m.height, advance_width: m.advance_width }, b)
            }
            Face::Lazy => {
                use swash::scale::{Render, ScaleContext, Source};
                let Some(fr) = bytes.and_then(|b| swash::FontRef::from_index(b, 0)) else { return (Met::default(), Vec::new()) };
                let adv = fr.glyph_metrics(&[]).scale(px).advance_width(id);
                let mut cx = ScaleContext::new();
                let mut sc = cx.builder(fr).size(px).hint(false).build();
                match Render::new(&[Source::Outline]).format(swash::zeno::Format::Alpha).render(&mut sc, id) {
                    Some(img) => {
                        let p = img.placement;
                        (Met { xmin: p.left, ymin: p.top - p.height as i32, width: p.width as usize, height: p.height as usize, advance_width: adv }, img.data)
                    }
                    None => (Met { advance_width: adv, ..Default::default() }, Vec::new()),
                }
            }
        }
    }
    /// a character's picture at `px`
    fn letter(&self, bytes: Option<&[u8]>, c: char, px: f32) -> (Met, Vec<u8>) {
        match self {
            Face::Whole(f) => self.glyph(bytes, f.lookup_glyph_index(c), px),
            Face::Lazy => {
                let id = bytes.and_then(|b| swash::FontRef::from_index(b, 0)).map_or(0, |f| f.charmap().map(c));
                self.glyph(bytes, id, px)
            }
        }
    }
    /// a line's ascent and descent (negative) at `px`
    fn line(&self, bytes: Option<&[u8]>, px: f32) -> Option<(f32, f32)> {
        match self {
            Face::Whole(f) => f.horizontal_line_metrics(px).map(|m| (m.ascent, m.descent)),
            Face::Lazy => {
                let m = bytes.and_then(|b| swash::FontRef::from_index(b, 0))?.metrics(&[]).scale(px);
                Some((m.ascent, -m.descent))
            }
        }
    }
}

static LOOK: Mutex<Option<Arc<Look>>> = Mutex::new(None);
/// what the look was made from last (palette file's time, theme mode, font name)
static MADE_FROM: Mutex<Option<(Option<std::time::SystemTime>, String, String, Style, (bool, u32, u32, u32))>> = Mutex::new(None);

pub fn look() -> Option<Arc<Look>> {
    LOOK.lock().ok()?.clone()
}

fn hex(s: &str) -> Option<[f32; 4]> {
    let s = s.trim().trim_start_matches('#');
    // (letters of more than one byte: cut in the middle of one, the session ended)
    if s.len() < 6 || !s.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([p(0)?, p(2)?, p(4)?, 1.0])
}

fn state_dir() -> std::path::PathBuf {
    // (set but empty counts as not set (#1004))
    crate::config::xdg_home("XDG_STATE_HOME", ".local/state").unwrap_or_default()
}

/// what fc-match says, waited for two seconds at most: it runs where the whole desktop waits for it,
/// and one that hangs (fonts on a network drive, a font cache being made anew) froze every screen
fn fc_match(pat: &str) -> Option<String> {
    use std::io::Read;
    use std::process::Stdio;
    // (one that hung isn't asked again for ten minutes: a font not found is looked for every half
    // minute, which was two seconds of nothing moving each time)
    static HUNG: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if HUNG.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed().as_secs() < 600) {
        return None;
    }
    let mut ch = std::process::Command::new("fc-match").args(["-f", "%{file}", pat]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match ch.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => {
                let _ = ch.kill();
                std::thread::spawn(move || ch.wait());
                *HUNG.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
                return None;
            }
        }
    }
    // (a file's name: far under what the pipe holds, so it was never waiting to write)
    let mut out = String::new();
    ch.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out.trim().to_string())
}

/// the font file for a family name (fc-match: the medium weight, else the family's regular)
fn font_file(family: &str) -> Option<String> {
    for pat in [format!("{family}:weight=medium"), family.to_string(), "sans-serif:weight=medium".to_string()] {
        let f = fc_match(&pat)?;
        if !f.is_empty() && std::path::Path::new(&f).exists() {
            return Some(f);
        }
    }
    None
}

/// when the look was last made with a font or palette that couldn't be read (#624)
static FAILED_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// the look made again when Monolith's palette, its light or dark mode, or its font changed
/// (called about once a second while Desktop mode is on; cheap when nothing changed)
pub fn refresh(settings: &serde_json::Value) {
    let palette = state_dir().join("monolith/shell-palette.json");
    let mtime = std::fs::metadata(&palette).and_then(|m| m.modified()).ok();
    let mode = settings["theme"]["mode"].as_str().unwrap_or("dark").to_string();
    let family = settings["theme"]["font"].as_str().filter(|f| !f.is_empty()).unwrap_or("sans-serif").to_string();
    let style = Style::parse(settings["desktop"]["titlebarStyle"].as_str().unwrap_or(""));
    // (as the shell's panels: see-through when the theme is (Liquid Glass always), blurred when
    // Blur is on too)
    let th = &settings["theme"];
    let see_through = th["style"].as_str() == Some("liquid") || (th["transparency"].as_bool() != Some(false) && th["a11y"]["solid"].as_bool() != Some(true));
    let opacity = if see_through { th["panelOpacity"].as_f64().unwrap_or(0.75).clamp(0.2, 1.0) as f32 } else { 1.0 };
    let blur = if see_through && opacity < 0.995 && th["blur"].as_bool() == Some(true) { (th["blurStrength"].as_f64().unwrap_or(3.0).clamp(1.0, 10.0) * 6.0) as f32 } else { 0.0 };
    let window_colour = settings["desktop"]["titlebarColor"].as_str() != Some("theme");
    let behind = (th["blurStrength"].as_f64().unwrap_or(3.0).clamp(1.0, 10.0) * 8.0) as f32;
    let key = (mtime, mode.clone(), family.clone(), style, (window_colour, opacity.to_bits(), blur.to_bits(), behind.to_bits()));
    {
        let mut made = MADE_FROM.lock().unwrap_or_else(|e| e.into_inner());
        let retry = FAILED_AT.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed().as_secs() >= 30);
        if made.as_ref() == Some(&key) && !retry {
            return;
        }
        // (the font is kept when only the colours changed)
        let same_font = made.as_ref().is_some_and(|m| m.2 == family);
        *made = Some(key);
        drop(made);
        let old_font = if same_font { look().and_then(|l| l.font.clone().zip(l.font_bytes.clone())) } else { None };
        let pair = old_font.or_else(|| {
            let f = font_file(&family)?;
            let bytes = Arc::new(std::fs::read(f).ok()?);
            Some((face_of(&bytes)?, bytes))
        });
        let (font, font_bytes) = match pair { Some((f, b)) => (Some(f), Some(b)), None => (None, None) };
        // (a font or palette that can't be read right now: the look made, but not marked as made,
        // so it's tried again at the next refresh (a fallback was kept till something else
        // changed, #624). A palette that isn't there at all is no failure: the colours of its own)
        let pal_read: Option<serde_json::Value> = std::fs::read_to_string(&palette).ok().and_then(|t| serde_json::from_str(&t).ok());
        let failed = font.is_none() || (pal_read.is_none() && palette.exists());
        // (every half minute, not each second: fc-match isn't run all the time for a font that
        // isn't there)
        *FAILED_AT.lock().unwrap_or_else(|e| e.into_inner()) = failed.then(std::time::Instant::now);
        let pal = pal_read.unwrap_or_default();
        let light = mode == "light";
        let pick = |name: &str, dark: &str, lightc: &str| -> [f32; 4] {
            let c = &pal["colors"][name];
            let v = c[if light { "light" } else { "dark" }]["color"].as_str().or_else(|| c["default"]["color"].as_str());
            v.and_then(hex).or_else(|| hex(if light { lightc } else { dark })).unwrap_or([0.5, 0.5, 0.5, 1.0])
        };
        let generation = look().map_or(1, |l| l.generation + 1);
        let new = Look {
            bg: pick("surface_container_high", "#2a2a2a", "#e8e8e8"),
            bg_inactive: pick("surface_container", "#1f1f1f", "#f0f0f0"),
            text: pick("on_surface", "#e2e2e2", "#1b1b1b"),
            text_inactive: pick("on_surface_variant", "#9a9a9a", "#5a5a5a"),
            close: pick("error", "#ffb4ab", "#ba1a1a"),
            on_close: pick("on_error", "#690005", "#ffffff"),
            accent: pick("primary", "#a8c7fa", "#3d5f90"),
            font,
            font_bytes,
            style,
            window_colour,
            opacity,
            blur,
            behind,
            generation,
        };
        if let Ok(mut l) = LOOK.lock() {
            *l = Some(Arc::new(new));
        }
    }
}

/// what a bar is drawn from: drawn again only when this changed
#[derive(Clone, PartialEq, Debug)]
pub struct Key {
    pub width: i32,
    pub scale: f64,
    pub title: String,
    pub active: bool,
    pub maxed: bool,
    pub hover: Option<Btn>,
    pub pressed: Option<Btn>,
    pub radius: f64,
    /// the window's own colour along its top (straight RGBA), when the bar takes it
    pub tint: Option<[u8; 4]>,
    pub generation: u64,
}

/// the ink for text and signs on a bar this colour: the theme's when it reads well on it, else
/// near black or near white
fn ink_on(bg: [f32; 4], theme_ink: [f32; 4]) -> [f32; 4] {
    let lum = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (b, t) = (lum(bg), lum(theme_ink));
    if (b - t).abs() >= 0.4 {
        return theme_ink;
    }
    if b > 0.5 { [0.08, 0.08, 0.09, theme_ink[3]] } else { [0.94, 0.94, 0.95, theme_ink[3]] }
}

fn paint(c: [f32; 4], a: f32) -> tiny_skia::Paint<'static> {
    let mut p = tiny_skia::Paint::default();
    p.set_color(tiny_skia::Color::from_rgba(c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), (c[3] * a).clamp(0.0, 1.0)).unwrap_or(tiny_skia::Color::BLACK));
    p.anti_alias = true;
    p
}

/// the bar drawn: RGBA bytes (premultiplied, Abgr8888 in DRM's words) of its size in pixels
pub fn draw(k: &Key, look: &Look) -> (Vec<u8>, i32, i32) {
    use tiny_skia::{FillRule, LineCap, PathBuilder, Pixmap, Stroke, Transform};
    let s = k.scale.max(0.5);
    // (no wider than a picture the graphics card takes, whatever the window says it is)
    let pw = ((k.width as f64) * s).ceil().clamp(1.0, 16384.0) as u32;
    let ph = ((HEIGHT as f64) * s).ceil().max(1.0) as u32;
    let Some(mut pm) = Pixmap::new(pw, ph) else { return (vec![0; 4], 1, 1) };
    let (w, h) = (pw as f32, ph as f32);
    // (the band, its top corners rounded as the window's; maximised: square)
    // (the window's own radius whatever the bar's height: held to half of it, a rounder window had
    // the bar's tighter corner over its border)
    let r = if k.maxed { 0.0 } else { ((k.radius * s) as f32).min(w / 2.0) };
    let low = h.max(r);
    let mut pb = PathBuilder::new();
    if r > 0.5 {
        let c = r * 0.4477;
        pb.move_to(0.0, low);
        pb.line_to(0.0, r);
        pb.cubic_to(0.0, c, c, 0.0, r, 0.0);
        pb.line_to(w - r, 0.0);
        pb.cubic_to(w - c, 0.0, w, c, w, r);
        pb.line_to(w, low);
        pb.close();
    } else {
        pb.push_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, w, h).unwrap());
    }
    let Some(band) = pb.finish() else { return (pm.take(), pw as i32, ph as i32) };
    // (the window's colour, or the theme's; as solid as the theme's panels, and as the window
    // itself is: a see-through terminal's bar sees through as much)
    let (bg, window_a) = match k.tint {
        Some(t) => ([t[0] as f32 / 255.0, t[1] as f32 / 255.0, t[2] as f32 / 255.0, 1.0], t[3] as f32 / 255.0),
        None => (if k.active { look.bg } else { look.bg_inactive }, 1.0),
    };
    // (Transparency off (solid panels): solid, whatever the window's own see-through (#621))
    let band_a = if look.opacity >= 0.999 { 1.0 } else { look.opacity * window_a };
    pm.fill_path(&band, &paint(bg, band_a), FillRule::Winding, Transform::identity(), None);
    // (what's filled over the band stays inside it: its rounded corners too)
    let mut mask = tiny_skia::Mask::new(pw, ph);
    if let Some(m) = mask.as_mut() {
        m.fill_path(&band, FillRule::Winding, true, Transform::identity());
    }
    let mask = mask.as_ref();
    let ink = if k.tint.is_some() {
        let mut c = ink_on(bg, look.text);
        if !k.active {
            c[3] *= 0.6;
        }
        c
    } else if k.active {
        look.text
    } else {
        look.text_inactive
    };
    let sf = s as f32;
    let cy = h / 2.0;
    let style = look.style;
    let sl = slots(style, k.width as f64);
    let fill = |pm: &mut Pixmap, path: Option<tiny_skia::Path>, col: [f32; 4], a: f32| {
        if let Some(path) = path {
            pm.fill_path(&path, &paint(col, a), FillRule::Winding, Transform::identity(), mask);
        }
    };
    let rrect = |x: f32, y: f32, w: f32, h: f32, r: f32| tiny_skia::Rect::from_xywh(x, y, w, h).and_then(|rc| {
        let r = r.min(w / 2.0).min(h / 2.0);
        let c = r * 0.4477;
        let mut p = PathBuilder::new();
        p.move_to(rc.left() + r, rc.top());
        p.line_to(rc.right() - r, rc.top());
        p.cubic_to(rc.right() - c, rc.top(), rc.right(), rc.top() + c, rc.right(), rc.top() + r);
        p.line_to(rc.right(), rc.bottom() - r);
        p.cubic_to(rc.right(), rc.bottom() - c, rc.right() - c, rc.bottom(), rc.right() - r, rc.bottom());
        p.line_to(rc.left() + r, rc.bottom());
        p.cubic_to(rc.left() + c, rc.bottom(), rc.left(), rc.bottom() - c, rc.left(), rc.bottom() - r);
        p.line_to(rc.left(), rc.top() + r);
        p.cubic_to(rc.left(), rc.top() + c, rc.left() + c, rc.top(), rc.left() + r, rc.top());
        p.close();
        p.finish()
    });
    // (Pill: the three in one, under them)
    if style == Style::Pill {
        let (x0, x1) = (sl[2].1 as f32 * sf, sl[0].2 as f32 * sf);
        let ph_ = 24.0 * sf;
        // (round the buttons there are: none on a very narrow bar, #986)
        if x1 - x0 >= 1.0 {
            fill(&mut pm, rrect(x0, cy - ph_ / 2.0, x1 - x0, ph_, ph_ / 2.0), ink, 0.09);
        }
    }
    let any_hover = k.hover.is_some();
    const RED: [f32; 4] = [0.769, 0.169, 0.110, 1.0];
    const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
    for (b, a0, a1) in sl {
        // (left out on a narrow bar: not drawn, as it can't be pressed, #986)
        if a1 <= a0 {
            continue;
        }
        let (x0, x1) = (a0 as f32 * sf, a1 as f32 * sf);
        let cx = ((x0 + x1) / 2.0).round();
        let hovered = k.hover == Some(b);
        let pressed = hovered && k.pressed == Some(b);
        let mut fg = ink;
        let mut icon = 5.0 * sf;
        let mut line = 1.5 * sf;
        let mut sign = true;
        match style {
            Style::Monolith => {
                if hovered {
                    let (col, a) = match (b, pressed) {
                        (Btn::Close, _) => (look.close, 1.0),
                        (_, true) => (ink, 0.28),
                        _ => (ink, 0.16),
                    };
                    fill(&mut pm, PathBuilder::from_circle(cx, cy, 12.0 * sf), col, a);
                    if b == Btn::Close {
                        fg = look.on_close;
                    }
                }
            }
            Style::Square => {
                line = (1.0 * sf).max(1.0);
                if hovered {
                    let (col, a) = match (b, pressed) {
                        (Btn::Close, true) => (RED, 0.8),
                        (Btn::Close, false) => (RED, 1.0),
                        (_, true) => (ink, 0.2),
                        _ => (ink, 0.1),
                    };
                    fill(&mut pm, tiny_skia::Rect::from_xywh(x0, 0.0, x1 - x0, h).map(PathBuilder::from_rect), col, a);
                    if b == Btn::Close {
                        fg = WHITE;
                    }
                }
            }
            Style::Round => {
                icon = 3.5 * sf;
                let (col, a) = match b {
                    Btn::Close if k.active || hovered => (look.close, if pressed { 0.75 } else if hovered { 1.0 } else { 0.9 }),
                    _ => (ink, if pressed { 0.32 } else if hovered { 0.24 } else { 0.12 }),
                };
                fill(&mut pm, PathBuilder::from_circle(cx, cy, 9.5 * sf), col, a);
                if b == Btn::Close && (k.active || hovered) {
                    fg = look.on_close;
                }
            }
            Style::Pill => {
                icon = 4.0 * sf;
                if hovered {
                    let hh = 20.0 * sf;
                    let (col, a) = match (b, pressed) {
                        (Btn::Close, _) => (look.close, if pressed { 0.8 } else { 1.0 }),
                        (_, true) => (ink, 0.26),
                        _ => (ink, 0.15),
                    };
                    fill(&mut pm, rrect(x0 + 2.0 * sf, cy - hh / 2.0, x1 - x0 - 4.0 * sf, hh, hh / 2.0), col, a);
                    if b == Btn::Close {
                        fg = look.on_close;
                    }
                }
            }
            Style::Minimal => {
                icon = 4.5 * sf;
                fg = if hovered {
                    if b == Btn::Close { look.close } else { let mut c = ink; c[3] = 1.0; c }
                } else {
                    let mut c = ink;
                    c[3] *= 0.6;
                    c
                };
                if pressed {
                    fg[3] *= 0.7;
                }
            }
            Style::Dots => {
                // (grey while the window isn't the focused one, as long as none is pointed at)
                let col = if !k.active && !any_hover {
                    let mut c = ink;
                    c[3] = 0.35;
                    c
                } else {
                    match b {
                        Btn::Close => [1.0, 0.373, 0.341, 1.0],
                        Btn::Min => [0.996, 0.737, 0.180, 1.0],
                        Btn::Max => [0.157, 0.784, 0.251, 1.0],
                    }
                };
                let col = if pressed { [col[0] * 0.78, col[1] * 0.78, col[2] * 0.78, col[3]] } else { col };
                fill(&mut pm, PathBuilder::from_circle(cx, cy, 6.5 * sf), col, 1.0);
                sign = any_hover;
                fg = [0.0, 0.0, 0.0, 0.55];
                icon = 2.6 * sf;
                line = 1.3 * sf;
            }
        }
        if !sign {
            continue;
        }
        let mut st = Stroke::default();
        st.width = line;
        st.line_cap = LineCap::Round;
        let mut p = PathBuilder::new();
        match b {
            Btn::Close => {
                p.move_to(cx - icon, cy - icon);
                p.line_to(cx + icon, cy + icon);
                p.move_to(cx + icon, cy - icon);
                p.line_to(cx - icon, cy + icon);
            }
            // (Dots: a plus)
            Btn::Max if style == Style::Dots => {
                p.move_to(cx - icon, cy);
                p.line_to(cx + icon, cy);
                p.move_to(cx, cy - icon);
                p.line_to(cx, cy + icon);
            }
            Btn::Max if k.maxed => {
                // (two boxes: it goes back to its size)
                let o = (icon * 0.4).max(1.5 * sf);
                if let Some(r) = tiny_skia::Rect::from_xywh(cx - icon, cy - icon + o, 2.0 * icon - o, 2.0 * icon - o) {
                    p.push_rect(r);
                }
                p.move_to(cx - icon + o, cy - icon);
                p.line_to(cx + icon, cy - icon);
                p.line_to(cx + icon, cy + icon - o);
            }
            Btn::Max => {
                if let Some(r) = tiny_skia::Rect::from_xywh(cx - icon, cy - icon, 2.0 * icon, 2.0 * icon) {
                    p.push_rect(r);
                }
            }
            Btn::Min => {
                p.move_to(cx - icon, cy);
                p.line_to(cx + icon, cy);
            }
        }
        if let Some(path) = p.finish() {
            pm.stroke_path(&path, &paint(fg, 1.0), &st, Transform::identity(), None);
        }
    }
    // (the name, in the middle of the bar, shortened with … when it doesn't fit beside the buttons)
    if let Some(font) = &look.font {
        let px = 13.0 * s as f32;
        let (kl, kr) = kept(style, k.width as f64);
        let (kl, kr) = (kl as f32 * sf, kr as f32 * sf);
        // (the room there really is, between the buttons' side and a small margin on the other:
        // kept as wide on both sides, a narrow bar showed only "…" with room to spare (#622))
        let kl = kl.max(8.0 * sf);
        let room = (w - kl - kr).max(0.0);
        // (shaped and in display order: right-to-left words right to left, Arabic letters joined.
        // Each letter was drawn alone, left to right (#623))
        let clean: String = k.title.chars().filter(|c| !c.is_control()).collect();
        let bytes = look.font_bytes.as_deref().map(|b| b.as_slice());
        let (glyphs, rtl) = shape_line(font, bytes, &clean, px);
        let dots = { let (m, b) = font.letter(bytes, '…', px); Glyph { adv: m.advance_width, m, bmp: b, dx: 0.0, dy: 0.0 } };
        let all: f32 = glyphs.iter().map(|g| g.adv).sum();
        // (shortened from its end: the right for left-to-right titles, the left for right-to-left)
        let mut line: Vec<&Glyph> = glyphs.iter().collect();
        if all > room {
            let keep = (room - dots.adv).max(0.0);
            let mut w_ = 0.0;
            if rtl {
                let mut from = line.len();
                while from > 0 && w_ + line[from - 1].adv <= keep { from -= 1; w_ += line[from].adv; }
                line = std::iter::once(&dots).chain(line[from..].iter().copied()).collect();
            } else {
                let mut to = 0;
                while to < line.len() && w_ + line[to].adv <= keep { w_ += line[to].adv; to += 1; }
                line.truncate(to);
                line.push(&dots);
            }
        }
        let total: f32 = line.iter().map(|g| g.adv).sum();
        let (asc, desc) = font.line(bytes, px).unwrap_or((px * 0.8, -px * 0.2));
        let base = (h + asc + desc) / 2.0;
        // (centred on the whole bar, as KDE does, but kept clear of the buttons)
        let mut x = ((w - total) / 2.0).clamp(kl, (w - kr - total).max(kl)).round();
        let data = pm.data_mut();
        let col = ink;
        for g in line {
            let (m, bmp) = (&g.m, &g.bmp);
            let gx = (x + g.dx + m.xmin as f32) as i32;
            let gy = (base - g.dy - m.height as f32 - m.ymin as f32).round() as i32;
            for yy in 0..m.height as i32 {
                for xx in 0..m.width as i32 {
                    let cov = bmp[(yy * m.width as i32 + xx) as usize] as f32 / 255.0;
                    if cov <= 0.0 {
                        continue;
                    }
                    let (px_, py_) = (gx + xx, gy + yy);
                    if px_ < 0 || py_ < 0 || px_ >= pw as i32 || py_ >= ph as i32 {
                        continue;
                    }
                    let i = ((py_ as u32 * pw + px_ as u32) * 4) as usize;
                    let a = cov * col[3];
                    for ch in 0..3 {
                        let d = data[i + ch] as f32 / 255.0;
                        data[i + ch] = ((col[ch] * a + d * (1.0 - a)) * 255.0).round() as u8;
                    }
                    let d = data[i + 3] as f32 / 255.0;
                    data[i + 3] = ((a + d * (1.0 - a)) * 255.0).round() as u8;
                }
            }
            x += g.adv;
        }
    }
    (pm.take(), pw as i32, ph as i32)
}

/// one letter of a title, as drawn: its picture, how far on to the next, its shaped offset
struct Glyph { m: Met, bmp: Vec<u8>, adv: f32, dx: f32, dy: f32 }

/// a title laid out for drawing: runs put in display order (unicode-bidi), each shaped with the
/// font (swash), the letters' pictures from the font (Face). Whether it reads right to left as a
/// whole. No font bytes: letter by letter, as before
fn shape_line(font: &Face, bytes: Option<&[u8]>, text: &str, px: f32) -> (Vec<Glyph>, bool) {
    use swash::shape::{Direction, ShapeContext};
    let plain = || text.chars().map(|c| { let (m, b) = font.letter(bytes, c, px); Glyph { adv: m.advance_width, m, bmp: b, dx: 0.0, dy: 0.0 } }).collect::<Vec<_>>();
    let info = unicode_bidi::BidiInfo::new(text, None);
    let Some(para) = info.paragraphs.first() else { return (Vec::new(), false) };
    let rtl = para.level.is_rtl();
    let Some(fr) = bytes.and_then(|b| swash::FontRef::from_index(b, 0)) else { return (plain(), rtl) };
    let (levels, runs) = info.visual_runs(para, para.range.clone());
    let mut ctx = ShapeContext::new();
    let mut out = Vec::new();
    for run in runs {
        let run_rtl = levels[run.start].is_rtl();
        // (each script of the run shaped by its own rules: "Editor हिन्दी" is one left-to-right
        // run, and shaped as Latin all through, its Hindi lost its joined letters and the
        // places of its vowel signs (#987). In a right-to-left run the last part is drawn first)
        let mut parts = script_runs(&text[run.clone()]);
        if run_rtl { parts.reverse(); }
        for (part, script) in parts {
            let piece = &text[run.start + part.start..run.start + part.end];
            let mut sh = ctx.builder(fr).size(px).script(script).direction(if run_rtl { Direction::RightToLeft } else { Direction::LeftToRight }).build();
            sh.add_str(piece);
            // (swash gives letters in reading order: a right-to-left run's are put the other way
            // round, a letter's accents kept with it)
            let mut clusters: Vec<Vec<(u16, f32, f32, f32)>> = Vec::new();
            sh.shape_with(|c| clusters.push(c.glyphs.iter().map(|g| (g.id, g.advance, g.x, g.y)).collect()));
            if run_rtl { clusters.reverse(); }
            for (id, adv, dx, dy) in clusters.into_iter().flatten() {
                let (m, b) = font.glyph(bytes, id, px);
                out.push(Glyph { m, bmp: b, adv, dx, dy });
            }
        }
    }
    (out, rtl)
}

/// a piece of text cut where its script changes (byte spans, in reading order): spaces, digits,
/// signs and accents belong to no script and stay with the letters before them (the ones at the
/// very start: with the first letters), so a letter keeps its accents. No letters at all: Latin
fn script_runs(piece: &str) -> Vec<(std::ops::Range<usize>, swash::text::Script)> {
    use swash::text::{Codepoint, Script};
    let mut out: Vec<(std::ops::Range<usize>, Script)> = Vec::new();
    let mut now: Option<Script> = None;
    for (i, c) in piece.char_indices() {
        let s = c.script();
        if matches!(s, Script::Common | Script::Inherited | Script::Unknown) || now == Some(s) {
            continue;
        }
        // (the first letters take what came before them; later ones start a new part)
        if now.is_some() {
            if let Some(last) = out.last_mut() { last.0.end = i; }
            out.push((i..piece.len(), s));
        } else {
            out.push((0..piece.len(), s));
        }
        now = Some(s);
    }
    if out.is_empty() && !piece.is_empty() {
        out.push((0..piece.len(), Script::Latin));
    }
    out
}

/// where a window dragged to a screen's edge would go: a soft box in the accent colour, `size`
/// logical big (RGBA premultiplied bytes, its size in pixels)
pub fn draw_snap(size: (i32, i32), scale: f64) -> (Vec<u8>, i32, i32) {
    use tiny_skia::{FillRule, PathBuilder, Pixmap, Stroke, Transform};
    let s = scale.max(0.5) as f32;
    let pw = ((size.0.max(1) as f32) * s).ceil() as u32;
    let ph = ((size.1.max(1) as f32) * s).ceil() as u32;
    let Some(mut pm) = Pixmap::new(pw, ph) else { return (vec![0; 4], 1, 1) };
    let accent = look().map_or([0.66, 0.78, 0.98, 1.0], |l| l.accent);
    let inset = 6.0 * s;
    let (w, h) = (pw as f32 - 2.0 * inset, ph as f32 - 2.0 * inset);
    if w <= 2.0 || h <= 2.0 {
        return (pm.take(), pw as i32, ph as i32);
    }
    let r = (14.0 * s).min(w / 2.0).min(h / 2.0);
    let c = r * 0.4477;
    let (x0, y0, x1, y1) = (inset, inset, inset + w, inset + h);
    let mut p = PathBuilder::new();
    p.move_to(x0 + r, y0);
    p.line_to(x1 - r, y0);
    p.cubic_to(x1 - c, y0, x1, y0 + c, x1, y0 + r);
    p.line_to(x1, y1 - r);
    p.cubic_to(x1, y1 - c, x1 - c, y1, x1 - r, y1);
    p.line_to(x0 + r, y1);
    p.cubic_to(x0 + c, y1, x0, y1 - c, x0, y1 - r);
    p.line_to(x0, y0 + r);
    p.cubic_to(x0, y0 + c, x0 + c, y0, x0 + r, y0);
    p.close();
    if let Some(path) = p.finish() {
        pm.fill_path(&path, &paint(accent, 0.2), FillRule::Winding, Transform::identity(), None);
        let mut st = Stroke::default();
        st.width = 2.0 * s;
        pm.stroke_path(&path, &paint(accent, 0.8), &st, Transform::identity(), None);
    }
    (pm.take(), pw as i32, ph as i32)
}

#[cfg(test)]
mod face_tests {
    use super::*;

    fn file(pat: &str) -> Option<Arc<Vec<u8>>> {
        let out = std::process::Command::new("fc-match").args(["-f", "%{file}", pat]).output().ok()?;
        std::fs::read(String::from_utf8_lossy(&out.stdout).trim()).ok().map(Arc::new)
    }

    // (a big font is read letter by letter, an ordinary one whole)
    #[test]
    fn a_big_font_is_read_lazily() {
        if let Some(b) = file("Noto Sans CJK JP") {
            if glyph_count(&b) > LAZY_GLYPHS {
                assert!(matches!(face_of(&b), Some(Face::Lazy)));
                // (its letters come out: a kanji and a Latin letter have pictures, a line has a height)
                let f = Face::Lazy;
                for c in ['水', 'A', '…'] {
                    let (m, bmp) = f.letter(Some(&b), c, 26.0);
                    assert!(m.width > 0 && m.height > 0 && m.advance_width > 1.0, "{c}: {} x {}", m.width, m.height);
                    assert_eq!(bmp.len(), m.width * m.height);
                    assert!(bmp.iter().any(|v| *v > 200), "{c} has ink");
                }
                let (asc, desc) = f.line(Some(&b), 26.0).unwrap();
                assert!(asc > 10.0 && desc < 0.0, "{asc} {desc}");
                let (gl, _) = shape_line(&f, Some(&b), "日本語 abc", 26.0);
                assert_eq!(gl.len(), 7);
            }
        }
        if let Some(b) = file("JetBrains Mono:weight=medium") {
            if (1..=LAZY_GLYPHS).contains(&glyph_count(&b)) {
                assert!(matches!(face_of(&b), Some(Face::Whole(_))));
            }
        }
        assert_eq!(glyph_count(b"not a font"), 0);
        assert!(face_of(&Arc::new(b"not a font".to_vec())).is_none());
    }

    // (the two ways of reading a letter draw it alike: the same box within a pixel, and nearly
    // the same ink)
    #[test]
    fn lazy_letters_look_like_whole_ones() {
        let Some(b) = file("sans-serif:weight=medium") else { return };
        let Some(one) = crate::onefont::Font::from_shared(b.clone()) else { return };
        let (w, l) = (Face::Whole(Arc::new(one)), Face::Lazy);
        let mut worst = 0.0f32;
        for px in [13.0f32, 19.5, 26.0] {
            for c in "Monolith Settings gjpqy 0189 — kitty …".chars() {
                let ((mw, bw), (ml, bl)) = (w.letter(Some(&b), c, px), l.letter(Some(&b), c, px));
                assert!((mw.advance_width - ml.advance_width).abs() < 0.05, "{c} at {px}: step {} / {}", mw.advance_width, ml.advance_width);
                if mw.width == 0 || ml.width == 0 {
                    assert_eq!(mw.width.max(mw.height), ml.width.max(ml.height), "{c}: both empty");
                    continue;
                }
                assert!((mw.xmin - ml.xmin).abs() <= 1 && (mw.ymin - ml.ymin).abs() <= 1, "{c} at {px}: box at {},{} / {},{}", mw.xmin, mw.ymin, ml.xmin, ml.ymin);
                assert!((mw.width as i32 - ml.width as i32).abs() <= 2 && (mw.height as i32 - ml.height as i32).abs() <= 2, "{c} at {px}: {}x{} / {}x{}", mw.width, mw.height, ml.width, ml.height);
                // (the ink in all: how much of the letter is covered)
                let (sw, sl): (f32, f32) = (bw.iter().map(|v| *v as f32).sum(), bl.iter().map(|v| *v as f32).sum());
                let d = (sw - sl).abs() / sw.max(1.0);
                worst = worst.max(d);
                assert!(d < 0.06, "{c} at {px}: ink {sw} / {sl}");
            }
        }
        eprintln!("worst ink difference {:.2} %", worst * 100.0);
    }
}

#[cfg(test)]
mod exact_tests {
    use super::*;
    // (a title's letters come out as they did when fontdue read the whole font: every glyph of
    // the title font, by its number, at the sizes title bars are drawn in)
    #[test]
    fn titles_are_drawn_as_before() {
        for pat in ["JetBrains Mono:weight=medium", "sans-serif:weight=medium"] {
            let Ok(out) = std::process::Command::new("fc-match").args(["-f", "%{file}", pat]).output() else { continue };
            let Ok(bytes) = std::fs::read(String::from_utf8_lossy(&out.stdout).trim()) else { continue };
            let bytes = Arc::new(bytes);
            if glyph_count(&bytes) > LAZY_GLYPHS { continue; }
            let Ok(whole) = fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default()) else { continue };
            let Some(Face::Whole(one)) = face_of(&bytes) else { panic!("{pat}: not read") };
            for px in [12.0f32, 13.0, 14.0, 16.0, 19.5, 26.0, 39.0] {
                for id in 0..whole.glyph_count() {
                    let (a, b) = (whole.rasterize_indexed(id, px), one.rasterize_indexed(id, px));
                    // (a glyph no character names: fontdue never read its outline)
                    if a.1.is_empty() && a.0.advance_width == 0.0 { continue; }
                    assert!(a == b, "{pat}: glyph {id} at {px}");
                }
                let (l, w) = (Face::Whole(one.clone()).line(Some(&bytes), px).unwrap(), whole.horizontal_line_metrics(px).unwrap());
                assert!(l == (w.ascent, w.descent));
            }
        }
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;
    const STYLES: [Style; 6] = [Style::Monolith, Style::Square, Style::Dots, Style::Round, Style::Pill, Style::Minimal];

    // (however narrow the bar, the buttons leave room to hold it by: HOLD px, or all of a bar
    // narrower than that; they never lie over each other or off the bar (#986))
    #[test]
    fn a_narrow_bar_keeps_room_to_hold_it() {
        for style in STYLES {
            for width in 1..=420 {
                let sl = slots(style, width as f64);
                let taken: f64 = sl.iter().map(|(_, a, b)| b - a).sum();
                assert!(width as f64 - taken >= HOLD.min(width as f64) - 1e-9, "{style:?} at {width}: {taken} taken");
                let mut there: Vec<(f64, f64)> = sl.iter().filter(|(_, a, b)| b > a).map(|(_, a, b)| (*a, *b)).collect();
                there.sort_by(|x, y| x.0.total_cmp(&y.0));
                assert!(there.iter().all(|(a, b)| *a >= 0.0 && *b <= width as f64), "{style:?} at {width}: on the bar");
                assert!(there.windows(2).all(|p| p[0].1 <= p[1].0 + 1e-9), "{style:?} at {width}: side by side");
                // (a point in the free part is over no button: there the bar is dragged)
                let free = (0..width).map(|x| x as f64 + 0.5).filter(|x| !sl.iter().any(|(_, a, b)| x >= a && x < b)).count();
                assert!(free as f64 >= HOLD.min(width as f64) - 1.0, "{style:?} at {width}: {free} px free");
            }
        }
    }

    // (the report's case: a 120 px bar in the Monolith style was three buttons end to end)
    #[test]
    fn a_120_px_bar_is_not_all_buttons() {
        let sl = slots(Style::Monolith, 120.0);
        let has = |b: Btn| sl.iter().any(|(x, a, e)| *x == b && e > a);
        assert!(has(Btn::Close) && has(Btn::Max) && !has(Btn::Min));
        // (its left 40 px are free, and Close is still at the right end)
        assert!(!sl.iter().any(|(_, a, e)| 20.0 >= *a && 20.0 < *e));
        assert_eq!(sl[0], (Btn::Close, 80.0, 120.0));
    }

    // (Minimise goes first, then Maximise, Close last; a bar with room has all three where they
    // always were)
    #[test]
    fn buttons_go_one_by_one_and_a_wide_bar_is_as_before() {
        for style in STYLES {
            let mut last = 3;
            for width in (1..=420).rev() {
                let sl = slots(style, width as f64);
                let has = |b: Btn| sl.iter().any(|(x, a, e)| *x == b && e > a);
                let n = [Btn::Close, Btn::Max, Btn::Min].iter().filter(|b| has(**b)).count();
                assert!(n <= last, "{style:?} at {width}: fewer as it narrows");
                last = n;
                match n {
                    3 => {}
                    2 => assert!(has(Btn::Close) && has(Btn::Max), "{style:?} at {width}"),
                    1 => assert!(has(Btn::Close), "{style:?} at {width}"),
                    _ => {}
                }
            }
            assert_eq!(last, 0, "{style:?}: none on a bar a few px wide");
        }
        assert_eq!(slots(Style::Monolith, 800.0), [(Btn::Close, 760.0, 800.0), (Btn::Max, 720.0, 760.0), (Btn::Min, 680.0, 720.0)]);
        assert_eq!(slots(Style::Square, 800.0), [(Btn::Close, 754.0, 800.0), (Btn::Max, 708.0, 754.0), (Btn::Min, 662.0, 708.0)]);
        assert_eq!(slots(Style::Pill, 800.0), [(Btn::Close, 762.0, 792.0), (Btn::Max, 732.0, 762.0), (Btn::Min, 702.0, 732.0)]);
        assert_eq!(slots(Style::Round, 800.0), [(Btn::Close, 762.0, 796.0), (Btn::Max, 728.0, 762.0), (Btn::Min, 694.0, 728.0)]);
        assert_eq!(slots(Style::Dots, 800.0), [(Btn::Close, 8.0, 30.0), (Btn::Min, 30.0, 52.0), (Btn::Max, 52.0, 74.0)]);
    }

    // (the bar's corners are the window's, also rounder than half the bar, and than all of it)
    #[test]
    fn the_corners_follow_the_window() {
        let look = Look { bg: [0.1, 0.1, 0.1, 1.0], bg_inactive: [0.1, 0.1, 0.1, 1.0], text: [1.0; 4], text_inactive: [1.0; 4], close: [1.0, 0.0, 0.0, 1.0], on_close: [1.0; 4], accent: [0.5; 4], font: None, font_bytes: None, style: Style::Monolith, window_colour: false, opacity: 1.0, blur: 0.0, behind: 24.0, generation: 1 };
        for (radius, scale) in [(10.0, 1.0), (24.0, 1.0), (24.0, 1.5), (48.0, 1.0)] {
            let key = Key { width: 400, scale, title: String::new(), active: true, maxed: false, hover: None, pressed: None, radius, tint: None, generation: 1 };
            let (px, w, h) = draw(&key, &look);
            let r = radius * scale;
            for y in 0..h.min(r as i32) {
                let dy = r - (y as f64 + 0.5);
                let edge = r - (r * r - dy * dy).max(0.0).sqrt();
                let shown: f64 = (0..w / 2).map(|x| 1.0 - px[((y * w + x) * 4 + 3) as usize] as f64 / 255.0).sum();
                assert!((shown - edge).abs() < 1.0, "radius {radius} at {scale}, row {y}: starts at {shown:.1}, the window at {edge:.1}");
            }
        }
    }
    // (a narrow bar is drawn without a crash in every style, and the title keeps out of the
    // buttons that are left)
    #[test]
    fn a_narrow_bar_is_drawn() {
        for style in STYLES {
            let look = Look { bg: [0.1, 0.1, 0.1, 1.0], bg_inactive: [0.1, 0.1, 0.1, 1.0], text: [1.0; 4], text_inactive: [1.0; 4], close: [1.0, 0.0, 0.0, 1.0], on_close: [1.0; 4], accent: [0.5; 4], font: None, font_bytes: None, style, window_colour: false, opacity: 1.0, blur: 0.0, behind: 24.0, generation: 1 };
            for width in [1, 20, 60, 100, 120, 160, 300] {
                let key = Key { width, scale: 1.0, title: "A".into(), active: true, maxed: false, hover: Some(Btn::Close), pressed: None, radius: 10.0, tint: None, generation: 1 };
                let (px, w, h) = draw(&key, &look);
                assert_eq!((w, h), (width, HEIGHT));
                assert_eq!(px.len(), (w * h * 4) as usize);
                let (kl, kr) = kept(style, width as f64);
                assert!(kl >= 0.0 && kr >= 0.0 && kl + kr <= width as f64 + 16.0, "{style:?} at {width}: {kl} {kr}");
            }
        }
    }
}

#[cfg(test)]
mod shape_tests {
    // (a title is cut where its script changes; spaces, digits, signs and accents stay with the
    // letters before them, and every byte is in one part (#987))
    #[test]
    fn a_title_is_cut_where_its_script_changes() {
        use swash::text::Script;
        let cut = |t: &str| super::script_runs(t).into_iter().map(|(r, s)| (t[r].to_string(), s)).collect::<Vec<_>>();
        assert_eq!(cut("Editor हिन्दी"), vec![("Editor ".to_string(), Script::Latin), ("हिन्दी".to_string(), Script::Devanagari)]);
        assert_eq!(cut("हिन्दी - Editor 2"), vec![("हिन्दी - ".to_string(), Script::Devanagari), ("Editor 2".to_string(), Script::Latin)]);
        assert_eq!(cut("(1) notes.txt — kitty"), vec![("(1) notes.txt — kitty".to_string(), Script::Latin)]);
        assert_eq!(cut("12:30"), vec![("12:30".to_string(), Script::Latin)]);
        assert_eq!(cut("cafe\u{301} e\u{301}te\u{301}"), vec![("cafe\u{301} e\u{301}te\u{301}".to_string(), Script::Latin)]);
        assert!(cut("").is_empty());
        for t in ["Editor हिन्दी", "a б в d", "日本語 abc", " x", "х", "سلام abc سلام"] {
            let mut at = 0;
            for (r, _) in super::script_runs(t) {
                assert_eq!(r.start, at, "{t}");
                assert!(r.end > r.start && t.is_char_boundary(r.end), "{t}");
                at = r.end;
            }
            assert_eq!(at, t.len(), "{t}");
        }
    }

    // (Hindi after an English name is shaped as Hindi alone is: the same letters, joined and
    // placed the same. It was shaped by Latin's rules (#987))
    #[test]
    fn hindi_after_a_latin_name_is_shaped_as_alone() {
        let path = "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf";
        let Ok(bytes) = std::fs::read(path) else { return };
        let font = super::Face::Whole(std::sync::Arc::new(crate::onefont::Font::from_vec(bytes.clone()).unwrap()));
        let key = |g: &[super::Glyph]| g.iter().map(|g| (g.m.xmin, g.m.ymin, g.m.width, g.m.height, g.adv.to_bits(), g.dx.to_bits(), g.dy.to_bits(), g.bmp.clone())).collect::<Vec<_>>();
        let (alone, _) = super::shape_line(&font, Some(&bytes), "हिन्दी", 20.0);
        let (lead, _) = super::shape_line(&font, Some(&bytes), "Editor ", 20.0);
        let (mixed, rtl) = super::shape_line(&font, Some(&bytes), "Editor हिन्दी", 20.0);
        assert!(!rtl);
        assert_eq!(mixed.len(), lead.len() + alone.len());
        assert!(key(&mixed[..lead.len()]) == key(&lead), "the Latin part as alone");
        assert!(key(&mixed[lead.len()..]) == key(&alone), "the Hindi part as alone");
        // (and shaping does something to it: not the letters one by one as typed)
        let (typed, _) = super::shape_line(&font, None, "हिन्दी", 20.0);
        assert!(key(&typed) != key(&alone));
        // (nor what Latin's rules make of it, which is what the title bar drew before)
        let fr = swash::FontRef::from_index(&bytes, 0).unwrap();
        let mut ctx = swash::shape::ShapeContext::new();
        let mut ids = |script: swash::text::Script| {
            let mut sh = ctx.builder(fr).size(20.0).script(script).build();
            sh.add_str("हिन्दी");
            let mut v: Vec<u16> = Vec::new();
            sh.shape_with(|c| v.extend(c.glyphs.iter().map(|g| g.id)));
            v
        };
        assert_ne!(ids(swash::text::Script::Latin), ids(swash::text::Script::Devanagari));
    }


    // (Arabic shaped: letters joined (other glyphs than alone) and drawn right to left (#623))
    #[test]
    fn arabic_joined_and_reversed() {
        let path = "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf";
        let Ok(bytes) = std::fs::read(path) else { return };
        let whole = fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default()).unwrap();
        let font = super::Face::Whole(std::sync::Arc::new(crate::onefont::Font::from_vec(bytes.clone()).unwrap()));
        let (gl, rtl) = super::shape_line(&font, Some(&bytes), "سلام", 20.0);
        assert!(rtl);
        assert_eq!(gl.len(), 4, "a glyph for each letter (or a lam-alef ligature: 3)");
        // (the alone forms, left to right as typed)
        let alone: Vec<usize> = "سلام".chars().map(|c| whole.lookup_glyph_index(c) as usize).collect();
        let (lone, _) = super::shape_line(&font, None, "سلام", 20.0);
        assert_eq!(lone.len(), 4);
        let shaped_w: Vec<usize> = gl.iter().map(|g| g.m.width).collect();
        let lone_w: Vec<usize> = lone.iter().map(|g| g.m.width).collect();
        assert_ne!(shaped_w, lone_w, "joined forms differ from letters alone");
        let _ = alone;
        let (latin, r2) = super::shape_line(&font, Some(&bytes), "ab", 20.0);
        assert!(!r2);
        assert_eq!(latin.len(), 2);
    }
}
