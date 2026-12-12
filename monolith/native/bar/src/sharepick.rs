//! Screen sharing: what to share, picked (as niri's dialog, GNOME's portal: a tab of screens and a
//! tab of windows, each a card with its picture). The screen-sharing portal (xdg-desktop-portal-wlr)
//! runs `monolith share-pick`, which writes the choices to a folder (`list`, one per line as the
//! portal gave them, and `N.png` a picture of each screen) and asks the shell to show this; the
//! line picked goes back in `answer` (empty: nothing shared).

use tiny_skia::{Color, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::{mid as id, Motion, Painter, OUT_CUBIC};

pub const W: u32 = 760;
pub const H: u32 = 560;
const COLS: usize = 2;
const CARD_H: f32 = 196.0;
const GRID_Y: f32 = 132.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit { Tab(usize), Item(usize), Share, Cancel }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Screen, Window }

pub struct Item {
    /// the portal's own line: given back as it came
    pub line: String,
    pub kind: Kind,
    pub name: String,
    pub sub: String,
    pub pic: Option<Pixmap>,
    /// a screen's place in the layout (logical x, y, width, height), as the compositor has it
    pub at: Option<(i32, i32, i32, i32)>,
}

pub struct State {
    pub dir: std::path::PathBuf,
    pub items: Vec<Item>,
    pub tab: usize,
    pub chosen: Option<usize>,
    pub hover: Option<Hit>,
    pub last_click: Option<(usize, std::time::Instant)>,
    /// the portal told already (else, gone some other way: told nothing is shared)
    answered: bool,
    mo: Motion,
}

impl Drop for State {
    fn drop(&mut self) {
        if !self.answered { self.answer(false); }
    }
}

/// "Monitor: DP-1 Dell Inc. U2720Q" / "Window: Firefox (firefox)": what it is, a name, a second line
fn parse(line: &str) -> Option<(Kind, String, String)> {
    if let Some(r) = line.strip_prefix("Monitor: ") {
        let mut it = r.splitn(2, ' ');
        let name = it.next()?.to_string();
        return Some((Kind::Screen, name, it.next().unwrap_or("").trim().to_string()));
    }
    if let Some(r) = line.strip_prefix("Window: ") {
        // (the app's id in brackets at the end)
        if let Some(k) = r.rfind(" (").filter(|_| r.ends_with(')')) {
            return Some((Kind::Window, r[..k].to_string(), r[k + 2..r.len() - 1].to_string()));
        }
        return Some((Kind::Window, r.to_string(), String::new()));
    }
    None
}

impl State {
    pub fn load(dir: &std::path::Path) -> State {
        let text = std::fs::read_to_string(dir.join("list")).unwrap_or_default();
        let items = text
            .lines()
            .enumerate()
            .filter_map(|(k, l)| {
                let (kind, name, sub) = parse(l)?;
                // (the shell's pixels are BGRA, as the screen's buffers: a PNG's red and blue
                // change places, as wall::render does, or the previews come out in other colours)
                let pic = Pixmap::load_png(dir.join(format!("{k}.png"))).ok().map(|mut p| {
                    for px in p.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
                    p
                });
                Some(Item { line: l.to_string(), kind, name, sub, pic, at: None })
            })
            .collect::<Vec<_>>();
        let mut st = State { dir: dir.to_path_buf(), items, tab: 0, chosen: None, hover: None, last_click: None, answered: false, mo: Motion::default() };
        if st.shown().is_empty() && !st.of(1).is_empty() { st.tab = 1; }
        st.chosen = st.shown().first().copied();
        st
    }
    /// where the screens are: (name, logical position, logical size) of each the shell knows
    pub fn place(&mut self, screens: &[(String, (i32, i32), (i32, i32))]) {
        for it in self.items.iter_mut().filter(|i| i.kind == Kind::Screen) {
            it.at = screens.iter().find(|s| s.0 == it.name).map(|s| (s.1 .0, s.1 .1, s.2 .0.max(1), s.2 .1.max(1)));
        }
    }
    /// the Screens tab as the screens are set out (two or more, each placed): each screen's box in
    /// an area gw×gh, the whole layout scaled to fit it and in its middle
    pub fn layout(&self, gw: f32, gh: f32) -> Option<Vec<(usize, f32, f32, f32, f32)>> {
        if self.tab != 0 { return None; }
        let list = self.shown();
        if list.len() < 2 || list.iter().any(|&i| self.items[i].at.is_none()) { return None; }
        let rects: Vec<(usize, (i32, i32, i32, i32))> = list.iter().map(|&i| (i, self.items[i].at.unwrap())).collect();
        let x0 = rects.iter().map(|r| r.1 .0).min()?;
        let y0 = rects.iter().map(|r| r.1 .1).min()?;
        let x1 = rects.iter().map(|r| r.1 .0 + r.1 .2).max()?;
        let y1 = rects.iter().map(|r| r.1 .1 + r.1 .3).max()?;
        let (bw, bh) = ((x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32);
        let k = (gw / bw).min(gh / bh);
        let (ox, oy) = ((gw - bw * k) / 2.0, (gh - bh * k) / 2.0);
        // (a little room between screens that touch)
        let g = 5.0;
        Some(rects.into_iter().map(|(i, (x, y, w, h))| {
            (i, ox + (x - x0) as f32 * k + g, oy + (y - y0) as f32 * k + g, (w as f32 * k - 2.0 * g).max(8.0), (h as f32 * k - 2.0 * g).max(8.0))
        }).collect())
    }
    /// the arrow keys with the screens set out: the nearest screen that way (dx, dy each -1, 0, 1)
    pub fn step_dir(&mut self, dx: i32, dy: i32) {
        let Some(l) = self.layout(1000.0, 1000.0) else { self.step(dx + 2 * dy); return };
        let Some(c) = self.chosen.and_then(|c| l.iter().find(|r| r.0 == c)) else { return };
        let mid = |r: &(usize, f32, f32, f32, f32)| (r.1 + r.3 / 2.0, r.2 + r.4 / 2.0);
        let (cx, cy) = mid(c);
        let best = l.iter().filter(|r| r.0 != c.0).filter_map(|r| {
            let (x, y) = mid(r);
            let (ax, ay) = (x - cx, y - cy);
            // (ahead that way, the straight-on ones first)
            let along = ax * dx as f32 + ay * dy as f32;
            if along <= 1.0 { return None; }
            let side = (ax * dy as f32).abs() + (ay * dx as f32).abs();
            Some((along + side * 2.0, r.0))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = best { self.chosen = Some(i); }
    }
    fn of(&self, tab: usize) -> Vec<usize> {
        let k = if tab == 0 { Kind::Screen } else { Kind::Window };
        self.items.iter().enumerate().filter(|(_, i)| i.kind == k).map(|(n, _)| n).collect()
    }
    /// the cards on the tab shown
    pub fn shown(&self) -> Vec<usize> { self.of(self.tab) }
    pub fn set_tab(&mut self, t: usize) {
        if t > 1 || t == self.tab { return; }
        self.tab = t;
        self.chosen = self.shown().first().copied();
    }
    /// the arrow keys: the next card that way
    pub fn step(&mut self, d: i32) {
        let s = self.shown();
        if s.is_empty() { return; }
        let at = self.chosen.and_then(|c| s.iter().position(|x| *x == c)).unwrap_or(0) as i32;
        self.chosen = Some(s[(at + d).clamp(0, s.len() as i32 - 1) as usize]);
    }
    /// the answer for the portal (nothing: cancelled)
    pub fn answer(&mut self, share: bool) {
        if self.answered { return; }
        self.answered = true;
        let line = if share { self.chosen.and_then(|c| self.items.get(c)).map(|i| i.line.clone()).unwrap_or_default() } else { String::new() };
        let tmp = self.dir.join("answer.tmp");
        if std::fs::write(&tmp, line + "\n").is_ok() { let _ = std::fs::rename(&tmp, self.dir.join("answer")); }
    }
    pub fn moving(&self) -> bool { self.mo.moving }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the window; where its buttons are (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    st.mo.begin();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    pm.fill(Color::TRANSPARENT);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = c.m("surface_container", (20, 20, 20), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let r = crate::draw::theme_corner(80.0, 14.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, wl, hl, r, c.frame(), ow.max(1.0), crate::draw::rim(if ow > 0.0 { oc } else { c.hair }, c.frame()), s);
    crate::finish::panel(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s);
    let e = (crate::draw::pad_in(r, wl, hl, 18.0) - 18.0).max(0.0);

    // the title
    glyph_f(p, &mut pm, "screen_share", 34.0 + e, 36.0 + e, 24.0, accent, s, false);
    p.text_k(&mut pm, "Share your screen", (56.0 + e) * s, (30.0 + e) * s, 17.0 * s, text, 5);
    p.text_k(&mut pm, "An app wants to see a screen or a window. Pick what it may see", (56.0 + e) * s, (52.0 + e) * s, 12.0 * s, sub, 0);

    // the tabs: Screens, Windows (as niri's dialog)
    let names = ["Screens", "Windows"];
    let (tx, ty, th) = (20.0 + e, 76.0 + e, 36.0);
    let tw = 130.0;
    Painter::pill(&mut pm, tx * s, ty * s, (tw * 2.0 + 8.0) * s, th * s, (th / 2.0).min(r) * s, container);
    let at = st.mo.to(id("sp-tab", 0), st.tab as f32, 220.0, OUT_CUBIC);
    Painter::pill(&mut pm, (tx + 4.0 + at * (tw)) * s, (ty + 4.0) * s, tw * s, (th - 8.0) * s, ((th - 8.0) / 2.0).min(r) * s, accent);
    for (k, n) in names.iter().enumerate() {
        let count = st.of(k).len();
        let label = if count > 0 { format!("{n}  {count}") } else { n.to_string() };
        let nw = p.width(&label, 13.0 * s) / s;
        let on = 1.0 - (at - k as f32).abs().min(1.0);
        p.text_k(&mut pm, &label, (tx + 4.0 + k as f32 * tw + (tw - nw) / 2.0) * s, (ty + th / 2.0) * s, 13.0 * s, crate::draw::lerp(sub, on_accent, on), 5);
        hits.push((tx + 4.0 + k as f32 * tw, ty, tw, th, Hit::Tab(k)));
    }

    // the cards
    let list = st.shown();
    let (gx, gy) = (20.0 + e, GRID_Y + e);
    let gw = wl - 2.0 * gx;
    let gh = hl - gy - 76.0 - e;
    let cw = (gw - 12.0 * (COLS as f32 - 1.0)) / COLS as f32;
    if list.is_empty() {
        let msg = if st.tab == 0 { "No screens to share" } else { "No windows can be shared here yet: share a screen instead" };
        let mw = p.width(msg, 13.0 * s) / s;
        p.text_k(&mut pm, msg, (wl / 2.0 - mw / 2.0) * s, (gy + gh / 2.0) * s, 13.0 * s, sub, 0);
    }
    let laid = st.layout(gw, gh);
    if let Some(mut layer) = Pixmap::new((gw * s).ceil() as u32, (gh * s).ceil() as u32) {
        {
            let mut lm = layer.as_mut();
            // (the screens as they're set out: each where it is next to the others)
            for (k, &(ii, x, y, bw, bh)) in laid.iter().flatten().enumerate() {
                let it = &st.items[ii];
                let arrive = st.mo.arrive(id(&format!("sp-a {}", it.line), st.tab), 0.0, 1.0, (k.min(12) * 35) as f32, 260.0, OUT_CUBIC);
                let y = y + 12.0 * (1.0 - arrive);
                let chosen = st.chosen == Some(ii);
                let hot = st.hover == Some(Hit::Item(ii));
                let hk = st.mo.to(id(&format!("sp-h {}", it.line), 0), hot as u8 as f32, 140.0, OUT_CUBIC);
                let ck = st.mo.to(id(&format!("sp-c {}", it.line), 0), chosen as u8 as f32, 180.0, OUT_CUBIC);
                let cr = 10.0_f32.min(r).min(bw / 4.0).min(bh / 4.0);
                Painter::pill(&mut lm, x * s, y * s, bw * s, bh * s, cr * s, alpha(crate::draw::lerp(high, highest, hk * 0.6), arrive));
                // its picture, the whole box (a screen's picture is the screen's shape)
                let (px, py, pw, ph) = (x + 4.0, y + 4.0, bw - 8.0, bh - 8.0);
                match &it.pic {
                    Some(pic) if pw > 4.0 && ph > 4.0 => {
                        let kk = (pw * s / pic.width() as f32).min(ph * s / pic.height() as f32);
                        let (dw, dh) = (pic.width() as f32 * kk, pic.height() as f32 * kk);
                        let paint = PixmapPaint { opacity: arrive * (0.75 + 0.25 * hk.max(ck)), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                        lm.draw_pixmap(0, 0, pic.as_ref(), &paint, Transform::from_row(kk, 0.0, 0.0, kk, px * s + (pw * s - dw) / 2.0, py * s + (ph * s - dh) / 2.0), None);
                    }
                    _ => glyph_f(p, &mut lm, "monitor", x + bw / 2.0, y + bh / 2.0 - 8.0, 32.0, alpha(sub, arrive), s, false),
                }
                // its name on a band along its bottom: the connector, then the maker
                let band = 24.0_f32.min(bh / 2.0);
                Painter::pill(&mut lm, (x + 4.0) * s, (y + bh - band - 4.0) * s, (bw - 8.0) * s, band * s, 6.0_f32.min(cr) * s, alpha(container, 0.85 * arrive));
                let label = if it.sub.is_empty() { it.name.clone() } else { format!("{}  ·  {}", it.name, it.sub) };
                let mut n = label.clone();
                while p.width(&n, 12.0 * s) / s > bw - 24.0 && n.chars().count() > 1 { n.pop(); }
                if n != label { n.push('…'); }
                let nw = p.width(&n, 12.0 * s) / s;
                p.text_k(&mut lm, &n, (x + (bw - nw) / 2.0) * s, (y + bh - band / 2.0 - 4.0) * s, 12.0 * s, alpha(text, arrive), 5);
                // (the one picked: ringed in the accent, over its picture)
                if ck > 0.01 {
                    crate::prefs::boxed(&mut lm, x, y, bw, bh, cr, Color::TRANSPARENT, 2.5, alpha(accent, ck * arrive), s);
                }
                hits.push((gx + x, gy + y, bw, bh, Hit::Item(ii)));
            }
            for (k, &ii) in list.iter().enumerate().filter(|_| laid.is_none()) {
                let it = &st.items[ii];
                let (x, y) = ((k % COLS) as f32 * (cw + 12.0), (k / COLS) as f32 * (CARD_H + 12.0));
                if y > gh { break; }
                let arrive = st.mo.arrive(id(&format!("sp-a {}", it.line), st.tab), 0.0, 1.0, (k.min(12) * 35) as f32, 260.0, OUT_CUBIC);
                let y = y + 12.0 * (1.0 - arrive);
                let chosen = st.chosen == Some(ii);
                let hot = st.hover == Some(Hit::Item(ii));
                let hk = st.mo.to(id(&format!("sp-h {}", it.line), 0), hot as u8 as f32, 140.0, OUT_CUBIC);
                let ck = st.mo.to(id(&format!("sp-c {}", it.line), 0), chosen as u8 as f32, 180.0, OUT_CUBIC);
                let cr = 12.0_f32.min(r);
                Painter::pill(&mut lm, x * s, y * s, cw * s, CARD_H * s, cr * s, alpha(crate::draw::lerp(high, highest, hk * 0.6), arrive));
                // (the one picked: ringed in the accent)
                if ck > 0.01 {
                    crate::prefs::boxed(&mut lm, x, y, cw, CARD_H, cr, Color::TRANSPARENT, 2.5, alpha(accent, ck * arrive), s);
                }
                // its picture, fitted in the card's top
                let (px, py, pw, ph) = (x + 10.0, y + 10.0, cw - 20.0, CARD_H - 58.0);
                Painter::pill(&mut lm, px * s, py * s, pw * s, ph * s, 8.0_f32.min(cr) * s, alpha(container, arrive));
                match &it.pic {
                    Some(pic) => {
                        let k = (pw * s / pic.width() as f32).min(ph * s / pic.height() as f32);
                        let (dw, dh) = (pic.width() as f32 * k, pic.height() as f32 * k);
                        let paint = PixmapPaint { opacity: arrive, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                        lm.draw_pixmap(0, 0, pic.as_ref(), &paint, Transform::from_row(k, 0.0, 0.0, k, px * s + (pw * s - dw) / 2.0, py * s + (ph * s - dh) / 2.0), None);
                    }
                    None => {
                        let icon = if it.kind == Kind::Screen { "monitor" } else { "web_asset" };
                        glyph_f(p, &mut lm, icon, px + pw / 2.0, py + ph / 2.0, 40.0, alpha(sub, arrive), s, false);
                    }
                }
                // its name, and what else is known (the screen's maker, the window's app)
                let fit = |p: &mut Painter, t: &str, size: f32| {
                    let mut n = t.to_string();
                    while p.width(&n, size * s) / s > cw - 24.0 && n.chars().count() > 1 { n.pop(); }
                    if n != t { n.push('…'); }
                    n
                };
                let name = fit(p, &it.name, 13.5);
                p.text_k(&mut lm, &name, (x + 12.0) * s, (y + CARD_H - 32.0) * s, 13.5 * s, alpha(text, arrive), 5);
                if !it.sub.is_empty() {
                    let sb = fit(p, &it.sub, 11.5);
                    p.text_k(&mut lm, &sb, (x + 12.0) * s, (y + CARD_H - 14.0) * s, 11.5 * s, alpha(sub, arrive), 0);
                }
                hits.push((gx + x, gy + y, cw, CARD_H, Hit::Item(ii)));
            }
        }
        pm.draw_pixmap((gx * s).round() as i32, (gy * s).round() as i32, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    // Cancel and Share
    let (bh, by) = (40.0, hl - 58.0 - e);
    let share_w = 120.0;
    let cancel_w = 110.0;
    let sx = wl - 20.0 - e - share_w;
    let cx = sx - 10.0 - cancel_w;
    let ch = st.mo.to(id("sp-cancel", 0), (st.hover == Some(Hit::Cancel)) as u8 as f32, 140.0, OUT_CUBIC);
    Painter::pill(&mut pm, cx * s, by * s, cancel_w * s, bh * s, (bh / 2.0).min(r) * s, crate::draw::lerp(container, highest, ch));
    let cw2 = p.width("Cancel", 13.5 * s) / s;
    p.text_k(&mut pm, "Cancel", (cx + (cancel_w - cw2) / 2.0) * s, (by + bh / 2.0) * s, 13.5 * s, text, 5);
    hits.push((cx, by, cancel_w, bh, Hit::Cancel));
    let can = st.chosen.is_some();
    let sh = st.mo.to(id("sp-share", 0), (st.hover == Some(Hit::Share)) as u8 as f32, 140.0, OUT_CUBIC);
    Painter::pill(&mut pm, sx * s, by * s, share_w * s, bh * s, (bh / 2.0).min(r) * s, alpha(crate::draw::lerp(accent, text, sh * 0.15), if can { 1.0 } else { 0.4 }));
    let sw2 = p.width("Share", 13.5 * s) / s;
    p.text_k(&mut pm, "Share", (sx + (share_w - sw2) / 2.0) * s, (by + bh / 2.0) * s, 13.5 * s, on_accent, 5);
    if can { hits.push((sx, by, share_w, bh, Hit::Share)); }
    p.text_k(&mut pm, "Enter shares · Esc cancels · arrows pick", (24.0 + e) * s, (by + bh / 2.0) * s, 11.5 * s, alpha(sub, 0.8), 0);
    hits
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_read() {
        assert_eq!(super::parse("Monitor: DP-1 Dell Inc. U2720Q").map(|x| (x.1, x.2)), Some(("DP-1".into(), "Dell Inc. U2720Q".into())));
        assert_eq!(super::parse("Window: Firefox (firefox)").map(|x| (x.1, x.2)), Some(("Firefox".into(), "firefox".into())));
        assert!(super::parse("nonsense").is_none());
    }

    /// (a look at it: drawn to $PICK_PNG from the folder $PICK_DIR)
    #[test]
    #[ignore]
    fn draw_the_picker() {
        let (Ok(out), Ok(dir)) = (std::env::var("PICK_PNG"), std::env::var("PICK_DIR")) else { return };
        let s = 2.0;
        let (w, h) = ((super::W as f32 * s) as u32, (super::H as f32 * s) as u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut p = crate::draw::Painter::new();
        let mut st = super::State::load(std::path::Path::new(&dir));
        // ($PICK_AT "DP-1:0,0,2560,1440;HDMI-A-1:320,-1080,1920,1080": where the screens are)
        let at: Vec<(String, (i32, i32), (i32, i32))> = std::env::var("PICK_AT").unwrap_or_default().split(';').filter_map(|x| {
            let (n, r) = x.split_once(':')?;
            let v: Vec<i32> = r.split(',').filter_map(|k| k.trim().parse().ok()).collect();
            (v.len() == 4).then(|| (n.to_string(), (v[0], v[1]), (v[2], v[3])))
        }).collect();
        st.place(&at);
        if let Ok(k) = std::env::var("PICK_STEP") { for c in k.chars() { match c { 'u' => st.step_dir(0, -1), 'd' => st.step_dir(0, 1), 'l' => st.step_dir(-1, 0), 'r' => st.step_dir(1, 0), _ => {} } } }
        for _ in 0..40 { super::paint(&mut p, &mut buf, w, h, s, &mut st); std::thread::sleep(std::time::Duration::from_millis(16)); }
        tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().to_owned().save_png(out).unwrap();
    }
}
