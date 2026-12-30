//! The player card (#62): a click on the cover or the song of the bar's Now playing or of the dock's
//! player brings it out of the bar or the dock. The cover big, the title, artist and album, a seek
//! line to drag (wavy with Wavy lines on), the times, shuffle / back / play / next / repeat, the
//! player's own volume, and "Media page" for the whole page (the equaliser, the lyrics…). Always
//! one height: a new song never makes it jump.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::Painter;
use crate::songroll::{self, Roll, Step};
use crate::widgets::DockPlay;

pub const W: u32 = 340;
const COVER: f32 = 104.0;
const R: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Shuffle, Prev, Play, Next, Repeat, Seek, Volume, Page, Art }

/// where its parts are (logical): the margin (more as Roundness cuts the corners in), the seek
/// line's (x, middle, width), the buttons' middle, the volume line's (x, middle, width)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay { pub pad: f32, pub seek: (f32, f32, f32), pub ctl: f32, pub vol: (f32, f32, f32), pub h: f32 }

pub fn lay() -> Lay { lay_for(look(), crate::draw::pad_in(R, W as f32, 300.0, 16.0).min(30.0)) }

/// the look it opens in: the one the bar's Now playing has (Bar → Now playing → Look)
pub fn look() -> &'static str {
    #[cfg(test)]
    if let Some(l) = LOOK_AT.with(|l| l.get()) { return l; }
    match crate::settings::get("bar.media.look").as_str() { Some("segments") => "segments", Some("record") => "record", _ => "classic" }
}
#[cfg(test)]
thread_local! { /// a test's own look, on its thread only (and it moves, whatever the settings)
    static LOOK_AT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) }; }
/// the Record look: how far the disc comes out of the sleeve, and how far the text is from it
const DISC_OUT: f32 = 50.0;
/// the Segments look: between its pieces, and the seek, buttons and volume pieces' heights
const SEG_GAP: f32 = 3.0;
const SEG_ROWS: [f32; 3] = [38.0, 48.0, 38.0];

/// where its parts are in a look (`pad`: today's margin, by Roundness). Segments: the same height,
/// its margin 4 less, the pieces under each other; `pad` in what it gives is that margin
fn lay_for(look: &str, pad: f32) -> Lay {
    let classic = lay_with(pad);
    if look != "segments" { return classic; }
    let (w, m) = (W as f32, (pad - 4.0).max(8.0));
    let rows: f32 = SEG_ROWS.iter().sum::<f32>() + 3.0 * SEG_GAP;
    let y1 = classic.h - m - rows + SEG_GAP;
    let y2 = y1 + SEG_ROWS[0] + SEG_GAP;
    let y3 = y2 + SEG_ROWS[1] + SEG_GAP;
    Lay { pad: m, seek: (m + 58.0, y1 + SEG_ROWS[0] / 2.0, w - 2.0 * m - 58.0 - 58.0), ctl: y2 + SEG_ROWS[1] / 2.0, vol: (m + 42.0, y3 + SEG_ROWS[2] / 2.0, w - 2.0 * m - 42.0 - 58.0), h: classic.h }
}
/// the Segments look's song piece: its top and its height (the rest of the card over the rows)
fn seg_song(l: &Lay) -> (f32, f32) { (l.pad, l.seek.1 - SEG_ROWS[0] / 2.0 - SEG_GAP - l.pad) }

fn lay_with(pad: f32) -> Lay {
    let w = W as f32;
    let seek_mid = pad + COVER + 22.0;
    let ctl = seek_mid + 54.0;
    let vol_mid = ctl + 46.0;
    Lay { pad, seek: (pad, seek_mid, w - 2.0 * pad), ctl, vol: (pad + 30.0, vol_mid, w - 2.0 * pad - 30.0 - 44.0), h: (vol_mid + 14.0 + pad).ceil() }
}

/// its height (logical): one, whatever plays
pub fn h() -> u32 { lay().h as u32 }

/// how far along a line (x, _, w) a pointer at `px` is (0..1)
pub fn frac_at(px: f32, line: (f32, f32, f32)) -> f32 { ((px - line.0) / line.2.max(1.0)).clamp(0.0, 1.0) }

/// the repeat after this one (None → Playlist → Track → None, as the Media page goes round)
pub fn next_loop(now: &str) -> &'static str { match now { "None" => "Playlist", "Playlist" => "Track", _ => "None" } }

/// what it shows: the player, where the song is (s), its cover, the part under the pointer, and the
/// seek or volume line being dragged (where to)
/// `song`: the song its top row shows, when that isn't `d`'s (a moment with no title between two songs)
pub struct View<'a> { pub d: &'a DockPlay, pub pos: f64, pub art: Option<&'a Pixmap>, pub hover: Option<Hit>, pub seek: Option<f32>, pub vol: Option<f32>, pub song: Option<(&'a DockPlay, Option<&'a Pixmap>)> }

/// `t` on at most two lines of `room` (as `width` measures): whole words on the first while they
/// fit (letters, a word longer than the line), the rest on the second, cut there by the caller
pub fn wrap2(t: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> (String, Option<String>) {
    if width(t) <= room { return (t.to_string(), None); }
    let mut first = String::new();
    for w in t.split_inclusive(' ') {
        let next = format!("{first}{w}");
        if width(next.trim_end()) > room { break; }
        first = next;
    }
    if first.trim().is_empty() {
        // (one long word: as many letters as fit)
        for ch in t.chars() { let next = format!("{first}{ch}"); if width(&next) > room { break; } first = next; }
    }
    let rest = t[first.len()..].trim_start().to_string();
    let first = first.trim_end().to_string();
    if rest.is_empty() { (first, None) } else { (first, Some(rest)) }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the card; returns its parts' boxes (logical: x, y, w, h, what). `roll`: another song rolling in
/// (Record look), and how far that is
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, v: &View, roll: Option<(&mut Rolling, Step)>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    // (out of the Frame's frame: in its colour, square where they meet; else a card of its own)
    let (ow, oc) = crate::draw::outline(text, accent);
    if !crate::joined::lay(&mut pm) { crate::cc::edged(&mut pm, 0.0, 0.0, wf, hf, R, s, c.drop_fill(), if ow > 0.0 { oc } else { c.hair }); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, (R - 1.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, (R - 1.0) * s);
    let l = lay();
    let pad = l.pad;
    let m = &v.d.m;
    let look = look();
    if look == "segments" { return segments(p, &mut pm, wf, s, v, &l); }
    let rec = look == "record";
    // the song's row: its cover, its words and the Media page
    // (Record: the cover a sleeve, the disc out of its right side while the song plays)
    let here = Row { s, wf, pad, rec, hover: v.hover };
    let (out, turned) = if rec { (crate::songline::out(crate::songline::Of::Dock), crate::songline::record(crate::songline::Of::Dock)) } else { (0.0, 0.0) };
    let (sd, sart) = v.song.unwrap_or((v.d, v.art));
    match roll {
        Some((k, step)) if rec => rolled(p, &mut pm, &here, k, &step, (sd, sart), (out, turned), (bx, by, bw, bh), &mut hits),
        _ => row(p, &mut pm, &here, (sd, sart), None, (out, turned), (sd, 0.0, 1.0), &mut hits),
    }
    // the seek line (wavy with Wavy lines on), the times under its ends
    let (sx, smid, sw) = l.seek;
    let frac = v.seek.unwrap_or(if m.len > 0.0 { (v.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 });
    let grow = if v.seek.is_some() { 1.25 } else if v.hover == Some(Hit::Seek) { 1.15 } else { 1.0 };
    // (Record: the thin line with its knob, a wave with Wavy lines on)
    if rec { crate::songline::thin(&mut pm, crate::songline::Of::Dock, sx, smid, sw, frac, 3.0, 3.0, 18.0, 6.0 * grow, s, accent, highest); }
    else { crate::songline::slider(&mut pm, crate::songline::Of::Dock, sx, smid, sw, frac, s, accent, highest, grow); }
    if m.len > 0.0 {
        hits.push((sx, smid - 12.0, sw, 24.0, Hit::Seek));
        let at = m.len * frac as f64;
        let lt = crate::mediapage::fmt(at);
        let rt = format!("-{}", crate::mediapage::fmt(m.len - at));
        p.text_k(&mut pm, &lt, sx * s, (smid + 18.0) * s, 11.0 * s, sub, 0);
        let rw = p.width_k(&rt, 11.0 * s, 0) / s;
        p.text_k(&mut pm, &rt, (sx + sw - rw) * s, (smid + 18.0) * s, 11.0 * s, sub, 0);
    }
    // shuffle, back, play or pause, next, repeat
    let row = [("shuffle", 34.0, Hit::Shuffle), ("skip_previous", 40.0, Hit::Prev), (if m.playing { "pause" } else { "play_arrow" }, 52.0, Hit::Play), ("skip_next", 40.0, Hit::Next),
        (if v.d.looping == "Track" { "repeat_one" } else { "repeat" }, 34.0, Hit::Repeat)];
    let gap = 12.0;
    let row_w: f32 = row.iter().map(|r| r.1).sum::<f32>() + gap * 4.0;
    let mut bx = (wf - row_w) / 2.0;
    let mid = l.ctl;
    for (ic, d, hit) in row {
        let c0 = bx + d / 2.0;
        let lit = v.hover == Some(hit);
        match hit {
            Hit::Shuffle | Hit::Repeat => {
                let on = match hit { Hit::Shuffle => v.d.shuffle == Some(true), _ => !v.d.looping.is_empty() && v.d.looping != "None" };
                let usable = match hit { Hit::Shuffle => v.d.shuffle.is_some(), _ => !v.d.looping.is_empty() };
                if lit && usable { Painter::pill(&mut pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, high); }
                crate::cc::glyph_f(p, &mut pm, ic, c0, mid, 20.0, if on { accent } else if usable { sub } else { alpha(sub, 0.4) }, s, false);
                if on { Painter::pill(&mut pm, (c0 - 2.0) * s, (mid + d / 2.0 - 4.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, accent); }
                if usable { hits.push((bx, mid - d / 2.0, d, d, hit)); }
            }
            Hit::Play => {
                // (Record: a rounded square while it plays, round when it doesn't)
                let r = if rec && m.playing { 17.0 } else { d / 2.0 };
                Painter::pill(&mut pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, r * s, accent);
                crate::cc::glyph_f(p, &mut pm, ic, c0, mid, 28.0, on_accent, s, true);
                hits.push((bx, mid - d / 2.0, d, d, hit));
            }
            _ => {
                Painter::pill(&mut pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if lit { highest } else { high });
                crate::cc::glyph_f(p, &mut pm, ic, c0, mid, 22.0, text, s, true);
                hits.push((bx, mid - d / 2.0, d, d, hit));
            }
        }
        bx += d + gap;
    }
    // the player's own volume (none: the line greyed, nothing to drag)
    let (vx, vmid, vw) = l.vol;
    let vol = v.vol.or(v.d.vol);
    crate::cc::glyph_f(p, &mut pm, if vol == Some(0.0) { "volume_off" } else { "volume_up" }, pad + 11.0, vmid, 18.0, if vol.is_some() { sub } else { alpha(sub, 0.4) }, s, false);
    match vol {
        Some(f) => {
            crate::mediapage::line_slider(&mut pm, vx, vmid, vw, f, s, accent, highest, if v.vol.is_some() { 1.25 } else if v.hover == Some(Hit::Volume) { 1.15 } else { 1.0 });
            let t = format!("{} %", (f * 100.0).round());
            let tw = p.width_k(&t, 11.0 * s, 0) / s;
            p.text_k(&mut pm, &t, (wf - pad - tw) * s, vmid * s, 11.0 * s, sub, 0);
            hits.push((vx, vmid - 12.0, vw, 24.0, Hit::Volume));
        }
        None => Painter::pill_plain(&mut pm, vx * s, (vmid - 2.0) * s, vw * s, 4.0 * s, 2.0 * s, alpha(highest, 0.6)),
    }
    hits
}

/// how a song's row is drawn: the px to its measure, the card's width, its margin, Record or not
struct Row { s: f32, wf: f32, pad: f32, rec: bool, hover: Option<Hit> }
type Song<'a> = (&'a DockPlay, Option<&'a Pixmap>);
type Hits = Vec<(f32, f32, f32, f32, Hit)>;

/// a song's row. `disc`: how far its record is out of the sleeve and how far that has turned.
/// `words`: whose they are, how far down they stand (px) and how solid they are. `before`: another
/// song's cover still under this one, and how solid this one is on it
#[allow(clippy::too_many_arguments)]
fn row(p: &mut Painter, pm: &mut PixmapMut, r: &Row, (_, art): Song, before: Option<(&Pixmap, f32)>, disc: (f32, f64), words: (&DockPlay, f32, f32), hits: &mut Hits) {
    let (s, wf, pad, rec) = (r.s, r.wf, r.pad, r.rec);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let cover_r = if rec { 6.0 } else { 14.0 };
    if rec && disc.0 > 0.01 { crate::island::record_disc(pm, (pad + COVER + DISC_OUT * disc.0 - 49.0) * s, (pad + COVER / 2.0) * s, 49.0 * s, disc.1, alpha(text, 0.22), accent, Some((pad + COVER - 4.0) * s)); }
    // the cover
    Painter::pill(pm, pad * s, pad * s, COVER * s, COVER * s, cover_r * s, highest);
    let solid = before.map_or(1.0, |b| b.1);
    let mask = art.or(before.map(|b| b.0)).and_then(|_| tiny_skia::Mask::new(pm.width(), pm.height())).map(|mut mk| { crate::draw::pill_mask(&mut mk, pad * s, pad * s, COVER * s, COVER * s, cover_r * s); mk });
    let lay_on = |pm: &mut PixmapMut, a: &Pixmap, opacity: f32| {
        let k = COVER * s / a.width().min(a.height()).max(1) as f32;
        let (ox, oy) = (pad * s - (a.width() as f32 * k - COVER * s) / 2.0, pad * s - (a.height() as f32 * k - COVER * s) / 2.0);
        pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, opacity, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, ox, oy), mask.as_ref());
    };
    if let Some((b, _)) = before { lay_on(pm, b, 1.0); }
    match art {
        Some(a) => lay_on(pm, a, solid),
        None => crate::cc::glyph_f(p, pm, "music_note", pad + COVER / 2.0, pad + COVER / 2.0, 40.0, sub, s, true),
    }
    hits.push((pad, pad, COVER, COVER, Hit::Art));
    // the title, the artist, the album (cut to fit), and the Media page under them
    let tx = pad + COVER + 14.0 + if rec { DISC_OUT } else { 0.0 };
    let room = wf - tx - pad;
    let (m, y0, a) = (&words.0.m, pad + words.1, words.2);
    if a > 0.0 {
        let faint = |c: Color| if a < 1.0 { alpha(c, a) } else { c };
        // (the title on two lines before it's cut; the artist and album under it)
        let title = if m.title.is_empty() { crate::i18n::tr("Nothing playing").to_string() } else { m.title.clone() };
        let (l1, l2) = wrap2(&title, room * s, |t| p.width_k(t, 15.0 * s, 5));
        let l1 = p.fit(&l1, 15.0 * s, 5, room * s);
        p.text_k(pm, &l1, tx * s, (y0 + 12.0) * s, 15.0 * s, faint(text), 5);
        let down = match l2 {
            Some(l2) => { let l2 = p.fit(&l2, 15.0 * s, 5, room * s); p.text_k(pm, &l2, tx * s, (y0 + 31.0) * s, 15.0 * s, faint(text), 5); 17.0 }
            None => 0.0,
        };
        for (line, at, px) in [(&m.artist, 34.0 + down, 13.0), (&m.album, 53.0 + down * 0.88, 12.0)] {
            if line.is_empty() { continue; }
            let t = p.fit(line, px * s, 0, room * s);
            p.text_k(pm, &t, tx * s, (y0 + at) * s, px * s, faint(sub), 0);
        }
    }
    let label = crate::i18n::tr("Media page");
    let lw = (p.width_k(&label, 12.0 * s, 0) / s + 40.0).min(room);
    let (cx0, cy0) = (tx, pad + COVER - 28.0);
    Painter::pill(pm, cx0 * s, cy0 * s, lw * s, 28.0 * s, 14.0 * s, if r.hover == Some(Hit::Page) { highest } else { high });
    crate::cc::glyph_f(p, pm, "equalizer", cx0 + 16.0, cy0 + 14.0, 15.0, text, s, false);
    let lt = p.fit(&label, 12.0 * s, 0, (lw - 36.0) * s);
    p.text_k(pm, &lt, (cx0 + 28.0) * s, (cy0 + 14.0) * s, 12.0 * s, text, 0);
    hits.push((cx0, cy0, lw, 28.0, Hit::Page));
}

/// a song the card showed: what the player said of it, its cover and that cover's key
struct Heard { d: DockPlay, key: String, art: Option<Pixmap> }
impl Heard { fn song(&self) -> Song<'_> { (&self.d, self.art.as_ref()) } }

/// Roll over (songroll.rs): the big record, the song now and the one before it, and the pictures
/// it's put together from. Those are kept from picture to picture, and let go when it's done
pub struct Rolling {
    roll: Roll,
    last: Option<Heard>,
    from: Option<Heard>,
    /// no title since (ms): between two songs, or nothing plays any more
    gap: Option<f64>,
    /// the card's ground, the song before's row, and the row as last drawn (without the big record)
    bare: Vec<u8>, old: Vec<u8>, row: Vec<u8>,
    /// the card's shape there, and what it was made for
    mask: Option<([f32; 5], tiny_skia::Mask)>,
}
/// how long a song without a title is taken for the gap between two (ms)
pub const GAP: f64 = 1200.0;
/// the ms its times are in
pub fn now() -> f64 { crate::draw::clock() * 1000.0 }
/// whether another song rolls in: the Record look, with animations
pub fn moves() -> bool {
    #[cfg(test)]
    if let Some(l) = LOOK_AT.with(|l| l.get()) { return l == "record"; }
    look() == "record" && crate::draw::animations_on() && !crate::draw::reduced_motion() && !crate::draw::still()
}

impl Rolling {
    pub fn new() -> Rolling {
        Rolling { roll: Roll::new(W as f32, lay().pad + COVER / 2.0), last: None, from: None, gap: None, bare: Vec::new(), old: Vec::new(), row: Vec::new(), mask: None }
    }
    fn done(&mut self) { self.from = None; self.mask = None; (self.bare, self.old, self.row) = (Vec::new(), Vec::new(), Vec::new()); }
    /// Next or Back pressed
    pub fn press(&mut self, back: bool, now: f64) { if moves() { self.roll.speed = crate::draw::anim_speed(); self.roll.press(back, now); } }
    /// the player says what plays (and its cover, with its key): another song than the card showed
    /// rolls in. True: no title just now, so the card is to be drawn again after GAP
    pub fn heard(&mut self, d: &DockPlay, art: Option<&(String, Pixmap)>, now: f64) -> bool {
        if !moves() { self.last = None; self.gap = None; return false; }
        if d.m.title.is_empty() { let first = self.last.is_some() && self.gap.is_none(); self.gap = self.gap.or(Some(now)); return first; }
        self.gap = None;
        self.roll.speed = crate::draw::anim_speed();
        let key = art.map_or("", |a| a.0.as_str());
        let new = self.last.as_ref().is_some_and(|o| songroll::another((&o.d.m.title, &o.d.m.artist), (&d.m.title, &d.m.artist), !self.roll.going()));
        match &mut self.last {
            // (each time the player is read: the same cover isn't copied again)
            Some(o) if !new => { o.d = d.clone(); if o.key != key { o.key = key.to_string(); o.art = art.map(|a| a.1.clone()); } }
            _ => {
                let was = self.last.replace(Heard { d: d.clone(), key: key.to_string(), art: art.map(|a| a.1.clone()) });
                if new { self.from = was; self.roll.song(now); }
            }
        }
        false
    }
    /// before each picture: how far it is now. None: nothing rolls
    pub fn step(&mut self, now: f64) -> Option<Step> {
        if self.roll.going() && !moves() { self.roll = Roll::new(W as f32, self.roll.sleeve); }
        (self.roll.speed, self.roll.sleeve) = (crate::draw::anim_speed(), lay().pad + COVER / 2.0);
        self.roll.tick(now);
        if !self.roll.going() { if self.from.is_some() || !self.row.is_empty() { self.done(); } return None; }
        Some(self.roll.step(now))
    }
    /// the song to show in place of one with no title: the last one, for a moment
    pub fn held(&self, now: f64) -> Option<Song<'_>> {
        self.gap.filter(|at| self.roll.going() || now - at < GAP)?;
        self.last.as_ref().map(|l| l.song())
    }
}

/// the row while another song rolls in. `disc`: how far out the song's record is and how far it
/// has turned; `card`: the card's box (px)
#[allow(clippy::too_many_arguments)]
fn rolled(p: &mut Painter, pm: &mut PixmapMut, r: &Row, k: &mut Rolling, step: &Step, now: Song, disc: (f32, f64), card: (f32, f32, f32, f32), hits: &mut Hits) {
    let s = r.s;
    let w = pm.width() as usize;
    let mid = r.pad + COVER / 2.0;
    let rows = (((mid + songroll::WHEEL) * s).ceil() as usize + 1).min(pm.height() as usize);
    let band = rows * w * 4;
    let keep = |to: &mut Vec<u8>, from: &[u8]| { to.clear(); to.extend_from_slice(from); };
    let from = k.from.as_ref().map(|f| f.song());
    if step.split || step.fade > 0.0 { keep(&mut k.bare, &pm.data_mut()[..band]); }
    let mut aside = Vec::new();
    // (spun from rest: the row as it was then, to fade)
    if step.fade > 0.0 && k.row.len() != band {
        // (its song told already, before a picture was drawn: the one it was)
        let was = from.filter(|_| step.words < 1.0).unwrap_or(now);
        row(p, pm, r, was, None, disc, (was.0, 0.0, 1.0), &mut aside);
        keep(&mut k.row, &pm.data_mut()[..band]);
        pm.data_mut()[..band].copy_from_slice(&k.bare);
    }
    // (one press: the song before is still there on its far side)
    let split = step.split && from.is_some();
    if let Some(f) = from.filter(|_| split) {
        row(p, pm, r, f, None, disc, (f.0, 0.0, 1.0), &mut aside);
        keep(&mut k.old, &pm.data_mut()[..band]);
        pm.data_mut()[..band].copy_from_slice(&k.bare);
    }
    // (skipped on: the words before go up or down and are gone before the new ones come)
    let way = if step.back { 14.0 } else { -14.0 };
    let words = match from {
        Some(f) if step.words < 0.5 => (f.0, way * out_of(step.words * 2.0), 1.0 - step.words * 2.0),
        Some(_) if step.words < 1.0 => { let x = step.words * 2.0 - 1.0; (now.0, -way * (1.0 - out_of(x)), x) }
        _ => (now.0, 0.0, 1.0),
    };
    // (and its cover comes in over the one before)
    let before = from.and_then(|f| f.1).filter(|_| step.words < 0.85).map(|a| (a, step.words / 0.85));
    row(p, pm, r, now, before, (disc.0 * step.out, disc.1 - step.unwind as f64 * 1.8), words, hits);
    let all = pm.data_mut();
    if split { songroll::put_old(&mut all[..band], &k.old, w, step.edge.unwrap_or(0.0) * s, step.back); }
    if step.fade > 0.0 {
        // (the words changing just then: only the cover and its record fade, or they'd be there twice)
        let f = (step.fade * 256.0) as u32;
        let cols = if step.words < 1.0 { ((r.pad + COVER + DISC_OUT + 8.0) * s) as usize } else { w }.min(w) * 4;
        // (a second press while the first record was still on its way in: the song before's words are
        // gone before the new one's come here too, both lay on each other for a tenth of a second)
        let turn = ((r.pad + COVER + DISC_OUT + 8.0) * s) as usize * 4;
        let (old, new) = if f > 128 { (f * 2 - 256, 0) } else { (0, 256 - f * 2) };
        for ((d, o), b) in all[..band].chunks_exact_mut(w * 4).zip(k.row.chunks_exact(w * 4)).zip(k.bare.chunks_exact(w * 4)) {
            for (i, ((d, o), b)) in d[..cols].iter_mut().zip(o).zip(b).enumerate() {
                if d == o { continue; }
                *d = if i < turn { (*d as u32 * (256 - f) + *o as u32 * f) >> 8 } else { (*b as u32 * (256 - old - new) + *o as u32 * old + *d as u32 * new) >> 8 } as u8;
            }
        }
    } else { keep(&mut k.row, &all[..band]); }
    let Some(edge) = step.edge else { return };
    // the big record, inside the card's shape and its outline
    let line = crate::draw::outline(p.colors.text, p.colors.accent).0.max(1.0) * s - s;
    let shape = [card.0 + line, card.1 + line, card.2 - 2.0 * line, card.3 - 2.0 * line, (R - 1.0) * s - line];
    if !k.mask.as_ref().is_some_and(|m| m.0 == shape && (m.1.width() as usize, m.1.height() as usize) == (w, rows)) {
        k.mask = tiny_skia::Mask::new(w as u32, rows as u32).map(|mut m| { crate::draw::pill_mask(&mut m, shape[0], shape[1], shape[2], shape[3], shape[4]); (shape, m) });
    }
    let Some((_, mask)) = &k.mask else { return };
    let rad = step.radius * s;
    let side = (rad * 2.0).ceil() as u32 + 4;
    let Some(mut big) = Pixmap::new(side, side) else { return };
    let (ox, oy) = ((edge * s - rad).floor() - 2.0, (mid * s - rad).floor() - 2.0);
    let (cx, cy) = (edge * s - ox, mid * s - oy);
    crate::island::record_disc(&mut big.as_mut(), cx, cy, rad, step.turn as f64 * 1.8, alpha(p.colors.text, 0.22), p.colors.accent, None);
    // (the song's cover round in its middle, upright, a line round it)
    if let Some(a) = now.1.filter(|_| step.label > 0.0) {
        let lr = rad * crate::draw::lerp_f(0.31, 0.64, step.label);
        let come = out_of(step.words);
        label(&mut big, a, cx, cy, lr, 2.0 * s * step.radius / songroll::WHEEL, 1.25 - 0.25 * come, step.label, 0.3 + 0.7 * come, p.colors.accent);
    }
    if let Some(mut top) = PixmapMut::from_bytes(&mut all[..band], w as u32, rows as u32) {
        top.draw_pixmap(ox as i32, oy as i32, big.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), Some(mask));
    }
}
/// eased out
fn out_of(x: f32) -> f32 { 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(2) }

/// a cover round on the record's label: `r` with its line (`line` wide), `zoom` how much closer it
/// is, `a` how solid all of it is and `pic` the cover on it
#[allow(clippy::too_many_arguments)]
fn label(big: &mut Pixmap, art: &Pixmap, cx: f32, cy: f32, r: f32, line: f32, zoom: f32, a: f32, pic: f32, col: Color) {
    let inner = (r - line).max(1.0);
    let k = inner * 2.0 * zoom / art.width().min(art.height()).max(1) as f32;
    let at = tiny_skia::Transform::from_row(k, 0.0, 0.0, k, cx - art.width() as f32 * k / 2.0, cy - art.height() as f32 * k / 2.0);
    let Some(path) = tiny_skia::PathBuilder::from_circle(cx, cy, inner) else { return };
    let paint = tiny_skia::Paint { shader: tiny_skia::Pattern::new(art.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bilinear, a * pic, at), anti_alias: true, ..Default::default() };
    big.as_mut().fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    crate::faces::ring(&mut big.as_mut(), cx, cy, r, line + 0.5, alpha(col, a));
}

/// the Segments look: the song, the seek line, the buttons and the volume a piece each, a hair
/// apart; round where they meet the card's corners, nearly square where they meet each other
fn segments(p: &mut Painter, pm: &mut PixmapMut, wf: f32, s: f32, v: &View, l: &Lay) -> Vec<(f32, f32, f32, f32, Hit)> {
    use crate::wsegs::seg;
    let mut hits = Vec::new();
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let on_box = c.m("primary_container", (68, 68, 68), 1.0);
    let m = &v.d.m;
    let pad = l.pad;
    // (a piece's own shade on the card: the ink, faint; it follows the card, solid or see-through)
    let tile = |lit: bool| alpha(text, if lit { 0.13 } else { 0.07 });
    let (ro, ri) = { let (o, i) = crate::wsegs::corners(crate::draw::drawn_corner(R, W as f32, l.h) * s, pad * s, s); if crate::draw::look().square { (0.0, 0.0) } else { (o.max(8.0 * s), i) } };
    let inner = wf - 2.0 * pad;
    // the song: its cover, the title, the artist and the album, the Media page under them
    let (sy, sh) = seg_song(l);
    seg(pm, pad * s, sy * s, inner * s, sh * s, [ro, ro, ri, ri], tile(false));
    let cover = (sh - 16.0).min(96.0);
    let (cx, cy) = (pad + 8.0, sy + (sh - cover) / 2.0);
    let cr = if crate::draw::look().square { 0.0 } else { 10.0 };
    crate::draw::exact(|| Painter::pill_plain(pm, cx * s, cy * s, cover * s, cover * s, cr * s, alpha(text, 0.1)));
    match v.art {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let Some(mk) = &mut mask { crate::faces::round_mask(mk, cx * s, cy * s, cover * s, cover * s, cr * s); }
            let k = cover * s / a.width().min(a.height()).max(1) as f32;
            let (ox, oy) = (cx * s - (a.width() as f32 * k - cover * s) / 2.0, cy * s - (a.height() as f32 * k - cover * s) / 2.0);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, ox, oy), mask.as_ref());
        }
        None => crate::cc::glyph_f(p, pm, "music_note", cx + cover / 2.0, cy + cover / 2.0, 40.0, sub, s, true),
    }
    hits.push((cx, cy, cover, cover, Hit::Art));
    let tx = cx + cover + 14.0;
    let room = pad + inner - 10.0 - tx;
    let title = if m.title.is_empty() { crate::i18n::tr("Nothing playing").to_string() } else { m.title.clone() };
    let (l1, l2) = wrap2(&title, room * s, |t| p.width_k(t, 15.0 * s, 5));
    let l1 = p.fit(&l1, 15.0 * s, 5, room * s);
    p.text_k(pm, &l1, tx * s, (cy + 10.0) * s, 15.0 * s, text, 5);
    let down = match l2 {
        Some(l2) => { let l2 = p.fit(&l2, 15.0 * s, 5, room * s); p.text_k(pm, &l2, tx * s, (cy + 28.0) * s, 15.0 * s, text, 5); 16.0 }
        None => 0.0,
    };
    for (line, at, px) in [(&m.artist, 30.0 + down, 13.0), (&m.album, 48.0 + down * 0.6, 12.0)] {
        if line.is_empty() || cy + at + 8.0 > cy + cover - 30.0 { continue; }
        let t = p.fit(line, px * s, 0, room * s);
        p.text_k(pm, &t, tx * s, (cy + at) * s, px * s, sub, 0);
    }
    {
        let label = crate::i18n::tr("Media page");
        let lw = (p.width_k(label, 12.0 * s, 0) / s + 40.0).min(room);
        let (x0, y0) = (tx, cy + cover - 26.0);
        crate::draw::exact(|| Painter::pill_plain(pm, x0 * s, y0 * s, lw * s, 26.0 * s, if crate::draw::look().square { 0.0 } else { 13.0 * s }, alpha(text, if v.hover == Some(Hit::Page) { 0.18 } else { 0.1 })));
        crate::cc::glyph_f(p, pm, "equalizer", x0 + 16.0, y0 + 13.0, 15.0, text, s, false);
        let lt = p.fit(label, 12.0 * s, 0, (lw - 36.0) * s);
        p.text_k(pm, &lt, (x0 + 28.0) * s, (y0 + 13.0) * s, 12.0 * s, text, 0);
        hits.push((x0, y0, lw, 26.0, Hit::Page));
    }
    // the seek line, its times at its ends, in one row
    let (sx, smid, sw) = l.seek;
    seg(pm, pad * s, (smid - SEG_ROWS[0] / 2.0) * s, inner * s, SEG_ROWS[0] * s, [ri; 4], tile(false));
    let frac = v.seek.unwrap_or(if m.len > 0.0 { (v.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 });
    let grow = if v.seek.is_some() { 1.25 } else if v.hover == Some(Hit::Seek) { 1.15 } else { 1.0 };
    crate::songline::thin(pm, crate::songline::Of::Dock, sx, smid, sw, frac, 3.0, 3.0, 18.0, 6.0 * grow, s, accent, alpha(text, 0.2));
    if m.len > 0.0 {
        hits.push((sx, smid - 12.0, sw, 24.0, Hit::Seek));
        let at = m.len * frac as f64;
        let lt = crate::mediapage::fmt(at);
        let rt = format!("-{}", crate::mediapage::fmt(m.len - at));
        p.text_k(pm, &lt, (pad + 12.0) * s, smid * s, 11.0 * s, sub, 0);
        let rw = p.width_k(&rt, 11.0 * s, 0) / s;
        p.text_k(pm, &rt, (pad + inner - 12.0 - rw) * s, smid * s, 11.0 * s, sub, 0);
    }
    // shuffle, back, play or pause (half as wide again), next, repeat
    let row = [("shuffle", 1.0, Hit::Shuffle), ("skip_previous", 1.0, Hit::Prev), (if m.playing { "pause" } else { "play_arrow" }, 1.5, Hit::Play), ("skip_next", 1.0, Hit::Next),
        (if v.d.looping == "Track" { "repeat_one" } else { "repeat" }, 1.0, Hit::Repeat)];
    let unit = (inner - 4.0 * SEG_GAP) / 5.5;
    let (mid, bh) = (l.ctl, SEG_ROWS[1]);
    let mut bx = pad;
    for (ic, part, hit) in row {
        let bw = unit * part;
        let lit = v.hover == Some(hit);
        let (on, usable) = match hit {
            Hit::Shuffle => (v.d.shuffle == Some(true), v.d.shuffle.is_some()),
            Hit::Repeat => (!v.d.looping.is_empty() && v.d.looping != "None", !v.d.looping.is_empty()),
            _ => (false, true),
        };
        let fill = if hit == Hit::Play { if lit { crate::draw::lerp(accent, on_accent, 0.12) } else { accent } } else if on { on_box } else { tile(lit && usable) };
        seg(pm, bx * s, (mid - bh / 2.0) * s, bw * s, bh * s, [ri; 4], fill);
        let ink = if hit == Hit::Play { on_accent } else if on { accent } else if usable { text } else { alpha(sub, 0.4) };
        crate::cc::glyph_f(p, pm, ic, bx + bw / 2.0, mid, if hit == Hit::Play { 26.0 } else { 21.0 }, ink, s, hit == Hit::Play || matches!(hit, Hit::Prev | Hit::Next));
        if on { Painter::pill_plain(pm, (bx + bw / 2.0 - 2.0) * s, (mid + bh / 2.0 - 9.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, accent); }
        if usable { hits.push((bx, mid - bh / 2.0, bw, bh, hit)); }
        bx += bw + SEG_GAP;
    }
    // the player's own volume
    let (vx, vmid, vw) = l.vol;
    seg(pm, pad * s, (vmid - SEG_ROWS[2] / 2.0) * s, inner * s, SEG_ROWS[2] * s, [ri, ri, ro, ro], tile(false));
    let vol = v.vol.or(v.d.vol);
    crate::cc::glyph_f(p, pm, if vol == Some(0.0) { "volume_off" } else { "volume_up" }, pad + 21.0, vmid, 18.0, if vol.is_some() { sub } else { alpha(sub, 0.4) }, s, false);
    match vol {
        Some(f) => {
            crate::mediapage::line_slider(pm, vx, vmid, vw, f, s, accent, alpha(text, 0.2), if v.vol.is_some() { 1.25 } else if v.hover == Some(Hit::Volume) { 1.15 } else { 1.0 });
            let t = format!("{} %", (f * 100.0).round());
            let tw = p.width_k(&t, 11.0 * s, 0) / s;
            p.text_k(pm, &t, (pad + inner - 12.0 - tw) * s, vmid * s, 11.0 * s, sub, 0);
            hits.push((vx, vmid - 12.0, vw, 24.0, Hit::Volume));
        }
        None => Painter::pill_plain(pm, vx * s, (vmid - 2.0) * s, vw * s, 4.0 * s, 2.0 * s, alpha(text, 0.12)),
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    // (Bar → Now playing → Look: the card keeps its height in every look, and everything is inside it)
    #[test]
    fn every_look_fits_the_same_card() {
        for pad in [16.0, 22.0, 30.0] {
            let classic = lay_with(pad);
            assert_eq!(lay_for("record", pad), classic, "Record: everything where it is");
            let l = lay_for("segments", pad);
            assert_eq!(l.h, classic.h, "one height");
            let (sy, sh) = seg_song(&l);
            assert!(sy == l.pad && sh >= 100.0, "room for the cover: {sh}");
            // (the pieces under each other, a hair apart, the last one a margin from the foot)
            assert!((l.seek.1 - SEG_ROWS[0] / 2.0 - (sy + sh) - SEG_GAP).abs() < 0.01);
            assert!((l.ctl - SEG_ROWS[1] / 2.0 - (l.seek.1 + SEG_ROWS[0] / 2.0) - SEG_GAP).abs() < 0.01);
            assert!((l.vol.1 + SEG_ROWS[2] / 2.0 - (l.h - l.pad)).abs() < 0.01);
            // (the lines inside their pieces, with room for the times and the per cent)
            assert!(l.seek.0 > l.pad + 40.0 && l.seek.0 + l.seek.2 < W as f32 - l.pad - 40.0);
            assert!(l.vol.0 > l.pad + 30.0 && l.vol.0 + l.vol.2 < W as f32 - l.pad - 40.0);
        }
        // (Record: the text still has room beside the disc)
        assert!(W as f32 - (16.0 + COVER + DISC_OUT + 14.0) - 16.0 >= 130.0);
    }

    // (#62: one height whatever plays, everything inside it, the lines the card's width)
    #[test]
    fn parts_fit() {
        for pad in [16.0, 22.0, 30.0] {
            let l = lay_with(pad);
            assert!(l.vol.1 + 14.0 <= l.h - pad + 0.5, "the volume inside");
            assert!(l.seek.0 + l.seek.2 <= W as f32 - pad + 0.01);
            assert!(l.vol.0 + l.vol.2 < W as f32 - pad - 30.0, "room for the percent");
            assert!(l.seek.1 - 12.0 > pad + COVER, "the seek line under the cover");
            assert!(l.ctl - 26.0 > l.seek.1 + 18.0, "the buttons under the times");
        }
    }

    // (the title on two lines before it's cut, #62)
    #[test]
    fn titles_on_two_lines() {
        let w = |t: &str| t.chars().count() as f32;
        assert_eq!(wrap2("Short", 10.0, w), ("Short".into(), None));
        assert_eq!(wrap2("Watch Love Stage!! - AniWave", 20.0, w), ("Watch Love Stage!! -".into(), Some("AniWave".into())));
        assert_eq!(wrap2("Supercalifragilistic", 8.0, w), ("Supercal".into(), Some("ifragilistic".into())));
        let (a, b) = wrap2("one two three four five six seven", 9.0, w);
        assert_eq!(a, "one two");
        assert_eq!(b.as_deref(), Some("three four five six seven"), "the rest cut by the caller");
    }

    #[test]
    fn dragging_and_repeat() {
        let line = (20.0, 0.0, 200.0);
        assert_eq!(frac_at(20.0, line), 0.0);
        assert_eq!(frac_at(120.0, line), 0.5);
        assert_eq!(frac_at(500.0, line), 1.0);
        assert_eq!(frac_at(-5.0, line), 0.0);
        assert_eq!(next_loop("None"), "Playlist");
        assert_eq!(next_loop("Playlist"), "Track");
        assert_eq!(next_loop("Track"), "None");
    }

    /// pictures of the card at rest into $CARD_OUT (the look and the style from the settings of $HOME)
    #[test]
    #[ignore]
    fn cards_at_rest() {
        let out = std::env::var("CARD_OUT").expect("CARD_OUT");
        let art = std::env::var("CARD_ART").ok().and_then(|a| crate::widgets::art(&a, 160));
        let d = |title: &str, playing: bool| DockPlay { inst: "x.1".into(), name: "x".into(), m: crate::widgets::Media { title: title.into(), artist: "The Afternoons".into(), album: "Kitchen Sun".into(), playing, pos: 61.0, len: 158.0, ..Default::default() }, vol: Some(0.8), shuffle: Some(false), looping: "None".into() };
        for sc in [1u32, 2] {
            for playing in [false, true] {
                for (n, title) in ["Lemon Hour", "Paper Lanterns on the Canal at Night", ""].iter().enumerate() {
                    for (hn, hover) in [None, Some(Hit::Page)].into_iter().enumerate() {
                        crate::draw::CLOCK_AT.with(|c| c.set(Some(100.0)));
                        crate::songline::set(crate::songline::Of::Dock, !playing);
                        crate::draw::CLOCK_AT.with(|c| c.set(Some(200.0)));
                        crate::songline::set(crate::songline::Of::Dock, playing);
                        crate::draw::CLOCK_AT.with(|c| c.set(Some(213.37)));
                        let mut p = Painter::new();
                        let (w, h) = (W * sc, h() * sc);
                        let mut c = vec![0u8; (w * h * 4) as usize];
                        let dp = d(title, playing);
                        let hits = paint(&mut p, &mut c, w, h, sc as f32, &View { d: &dp, pos: 61.0, art: art.as_ref().filter(|_| n < 2), hover, seek: None, vol: None, song: None }, None);
                        c.extend(format!("{hits:?}").bytes());
                        std::fs::write(format!("{out}/{sc}-{playing}-{n}-{hn}.bin"), &c).unwrap();
                    }
                }
            }
        }
        crate::draw::CLOCK_AT.with(|c| c.set(None));
    }

    fn song(title: &str, artist: &str) -> DockPlay { DockPlay { inst: "x.1".into(), name: "x".into(), m: crate::widgets::Media { title: title.into(), artist: artist.into(), album: "Kitchen Sun".into(), playing: true, pos: 61.0, len: 158.0, ..Default::default() }, vol: Some(0.8), shuffle: Some(false), looping: "None".into() } }
    fn cover(col: [u8; 3]) -> (String, Pixmap) { let mut p = Pixmap::new(160, 160).unwrap(); p.fill(Color::from_rgba8(col[0], col[1], col[2], 255)); (format!("{col:?}"), p) }
    fn at(ms: f64) { crate::draw::CLOCK_AT.with(|c| c.set(Some(ms / 1000.0))); }
    /// the card at `ms`, 1x, as draw_playpop does it
    fn card(p: &mut Painter, k: &mut Rolling, d: &DockPlay, art: Option<&(String, Pixmap)>, ms: f64) -> (Vec<u8>, Option<Step>) {
        at(ms);
        let step = k.step(ms);
        let mut c = vec![0u8; (W * h() * 4) as usize];
        let held = k.held(ms).filter(|_| d.m.title.is_empty()).map(|(d, a)| (d.clone(), a.cloned()));
        let v = View { d, pos: 61.0, art: art.map(|a| &a.1), hover: None, seek: None, vol: None, song: held.as_ref().map(|(d, a)| (d, a.as_ref())) };
        paint(p, &mut c, W, h(), 1.0, &v, step.map(|t| (k, t)));
        (c, step)
    }

    /// what the big record has passed is the new song, what it hasn't is the one before; nothing of
    /// it is outside the card; and once it's gone the card is as if it had never been
    #[test]
    fn a_song_rolls_over_the_one_before() {
        LOOK_AT.with(|l| l.set(Some("record")));
        let speed = crate::draw::anim_speed() as f64;
        if speed <= 0.0 { LOOK_AT.with(|l| l.set(None)); return; }
        let mut p = Painter::new();
        let (red, blue) = (cover([200, 0, 0]), cover([0, 0, 200]));
        let (a, b) = (song("One", "Ann"), song("Two", "Bob"));
        for back in [false, true] {
            let mut k = Rolling::new();
            k.heard(&a, Some(&red), 1000.0);
            assert!(k.step(1000.0).is_none(), "the first song is simply there");
            k.press(back, 1100.0);
            k.heard(&b, Some(&blue), 1200.0);
            // (told again, its artist and its cover late: still one roll)
            k.heard(&b, Some(&blue), 1300.0);
            let px = |c: &[u8], x: u32, y: u32| { let i = ((y * W + x) * 4) as usize; [c[i], c[i + 1], c[i + 2], c[i + 3]] };
            let y = lay().pad as u32 + 4;
            let (lx, rx) = (lay().pad as u32 + 8, (lay().pad + COVER) as u32 - 8);
            let is_red = |c: [u8; 4]| c[0] > 100 && c[2] < 100;
            let is_blue = |c: [u8; 4]| c[2] > 100 && c[0] < 100;
            let mut split = false;
            let mut t = 1200.0;
            while t < 1200.0 + 1300.0 / speed {
                let (c, st) = card(&mut p, &mut k, &b, Some(&blue), t);
                for (x, y) in [(0, 0), (W - 1, 0), (0, h() - 1), (W - 1, h() - 1)] { assert_eq!(px(&c, x, y)[3], 0, "outside the card at {t}"); }
                if let Some(e) = st.and_then(|s| s.edge) {
                    // (each end of the cover that the record isn't on)
                    for x in [lx, rx] {
                        if (x as f32 - e).abs() < songroll::WHEEL + 3.0 { continue; }
                        let new = if back { x as f32 > e } else { (x as f32) < e };
                        assert!(if new { is_blue(px(&c, x, y)) } else { is_red(px(&c, x, y)) }, "{back} {t}: {x} beside {e}: {:?}", px(&c, x, y));
                        split = true;
                    }
                }
                t += 1000.0 / 60.0 / speed;
            }
            assert!(split);
            let (c, st) = card(&mut p, &mut k, &b, Some(&blue), t);
            assert!(st.is_none() && k.from.is_none() && k.row.is_empty() && k.bare.is_empty() && k.old.is_empty() && k.mask.is_none(), "nothing kept");
            let (never, _) = card(&mut p, &mut Rolling::new(), &b, Some(&blue), t);
            assert!(c == never, "as it was");
        }
        LOOK_AT.with(|l| l.set(None));
        crate::draw::CLOCK_AT.with(|c| c.set(None));
    }

    /// no title between two songs: the last one stays on show, and the next rolls over it
    #[test]
    fn a_gap_between_songs_isnt_seen() {
        LOOK_AT.with(|l| l.set(Some("record")));
        let mut k = Rolling::new();
        let none = song("", "");
        assert!(!k.heard(&none, None, 0.0), "nothing before it");
        k.heard(&song("One", "Ann"), None, 10.0);
        assert!(k.heard(&none, None, 1000.0) && !k.heard(&none, None, 1100.0), "looked at again once");
        assert_eq!(k.held(1500.0).unwrap().0.m.title, "One");
        assert!(k.held(1000.0 + GAP).is_none(), "nothing plays any more");
        k.heard(&song("Two", "Bob"), None, 1600.0);
        assert!(k.roll.going() && k.held(1600.0).is_none());
        assert_eq!(k.from.as_ref().unwrap().d.m.title, "One");
        // (the artist a moment later: the same song)
        k.heard(&song("Two", "Cid"), None, 1700.0);
        assert_eq!(k.from.as_ref().unwrap().d.m.title, "One");
        LOOK_AT.with(|l| l.set(Some("classic")));
        assert!(k.step(1700.0).is_none() && k.from.is_none(), "another look: at once");
        k.heard(&song("Three", "Cid"), None, 1800.0);
        assert!(k.last.is_none(), "and nothing kept");
        LOOK_AT.with(|l| l.set(None));
    }

    /// pictures of it into $CARD_OUT at 2x: $CARD_DO is "next", "back" or "spam"
    #[test]
    #[ignore]
    fn roll_pictures() {
        let out = std::env::var("CARD_OUT").expect("CARD_OUT");
        let what = std::env::var("CARD_DO").unwrap_or_default();
        let arts: Vec<(String, Pixmap)> = "abc".chars().map(|c| { let f = std::env::var("CARD_ART").unwrap().replace("cover-a", &format!("cover-{c}")); (f.clone(), crate::widgets::art(&f, 160).unwrap()) }).collect();
        let songs = [song("Lemon Hour", "The Afternoons"), song("Paper Lanterns on the Canal", "Night Ferry"), song("Small Boats", "Harbour Kids")];
        let mut p = Painter::new();
        let mut k = Rolling::new();
        at(0.0);
        crate::songline::set(crate::songline::Of::Dock, std::env::var("CARD_PAUSED").is_err());
        let mut n = 0usize;
        k.heard(&songs[0], Some(&arts[0]), 5000.0);
        let mut took: Vec<f32> = Vec::new();
        let (sc, speed) = (2u32, crate::draw::anim_speed() as f64);
        let end = if what == "spam" { 3600.0 } else { 1250.0 };
        let mut next = 0.0;
        let mut t = 0.0;
        while t < end {
            let ms = 5000.0 + t / speed;
            at(ms);
            // (nine presses 150 ms apart, the player heard of at every third)
            if what == "spam" && t >= next && next < 9.0 * 150.0 { k.press(false, ms); next += 150.0; }
            if what == "spam" && t % 450.0 == 200.0 && t < 1500.0 { n += 1; k.heard(&songs[n % 3], Some(&arts[n % 3]), ms); }
            if what != "spam" && t == 0.0 { k.press(what == "back", ms); n = 1; k.heard(&songs[1], Some(&arts[1]), ms); }
            let (w, h) = (W * sc, h() * sc);
            let mut c = vec![0u8; (w * h * 4) as usize];
            let t0 = std::time::Instant::now();
            let step = k.step(ms);
            let v = View { d: &songs[n % 3], pos: 61.0, art: Some(&arts[n % 3].1), hover: None, seek: None, vol: None, song: None };
            paint(&mut p, &mut c, w, h, sc as f32, &v, step.map(|s| (&mut k, s)));
            took.push(t0.elapsed().as_secs_f32() * 1000.0);
            std::fs::write(format!("{out}/{sc}-{:04}.bin", t as u32), &c).unwrap();
            t += 25.0;
        }
        took.sort_by(f32::total_cmp);
        println!("\n{what}: a picture in {:.2} ms, the slowest {:.2}", took[took.len() / 2], took[took.len() - 1]);
    }
}
