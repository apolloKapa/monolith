//! The Download widget: a link put on it (pasted, or dropped from a browser) is saved from its
//! page as sound or video, in the format and at the quality picked on it: MP3 at 128 to 320 kbps,
//! MP4 at 360p to 4K, and the others. YouTube, TikTok, X, Instagram and whatever else yt-dlp
//! takes. What it saves goes to Downloads; nothing is ever written over.
//!
//! The link waits on the widget until Download is pressed, so the format can be picked first. The
//! work itself is the Convert widget's (wconvert.rs: one job at a time, yt-dlp, the rows of jobs).

use std::sync::{Mutex, MutexGuard};

use crate::draw::Painter;
use crate::faces::{alpha, plate, Buttons, Now};
use crate::wconvert::{self as cv, Fmt};
use crate::wfaces::{elide, icon, sub};
use serde_json::Value;
use tiny_skia::PixmapMut;

// its buttons (main.rs hands them to `press`); a job's are the Convert widget's ROW + its row
pub const PASTE: u8 = 200;
pub const FOLDER: u8 = 201;
pub const CLEAR: u8 = 202;
pub const GO: u8 = 203;
/// sound or video: TAB + 0, TAB + 1
pub const TAB: u8 = 204;
/// the link taken off again
pub const DROP: u8 = 206;
/// a format's chip: CHIP + its place in its list
pub const CHIP: u8 = 210;
/// a quality's chip: QUAL + its place in its list
pub const QUAL: u8 = 224;

/// what it makes, sound then video (ids as wconvert's)
pub const SOUND: [&str; 6] = ["mp3", "m4a", "opus", "ogg", "flac", "wav"];
pub const VIDEO: [&str; 4] = ["mp4", "webm", "mkv", "mov"];
/// a sound's bitrates in kbps and a video's heights; 0: the best the page has
pub const RATES: [u32; 6] = [0, 320, 256, 192, 128, 96];
pub const HEIGHTS: [u32; 7] = [0, 2160, 1440, 1080, 720, 480, 360];
/// a new widget's (a song off a video's page is the usual wish)
pub const DEFAULT: &str = "mp3";

/// each widget's link, the one that waits (its id, the link), and how many times that was changed or
/// a paste asked for it
static HELD: Mutex<Vec<(String, Option<String>, u64)>> = Mutex::new(Vec::new());
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

fn held(widget: &str) -> Option<String> { lock(&HELD).iter().find(|x| x.0 == widget).and_then(|x| x.1.clone()) }
/// something done with a widget's link (`change`), and its count after it
fn touch(widget: &str, change: impl FnOnce(&mut Option<String>)) -> u64 {
    let mut h = lock(&HELD);
    if !h.iter().any(|x| x.0 == widget) { h.push((widget.into(), None, 0)); }
    let x = h.iter_mut().find(|x| x.0 == widget).expect("just put there");
    change(&mut x.1);
    x.2 += 1;
    x.2
}
fn hold(widget: &str, link: Option<&str>) { touch(widget, |l| *l = link.map(String::from)); }
/// A paste's link (None: there was none), asked for at count `asked`: taken only if nothing was
/// done since. The clipboard can be slow to answer, and a link pasted first took the place of one
/// dropped after it, or came back after × (#768). Whether it counted
fn pasted(widget: &str, asked: u64, link: Option<String>) -> bool {
    let mut h = lock(&HELD);
    let Some(x) = h.iter_mut().find(|x| x.0 == widget && x.2 == asked) else { return false };
    if link.is_some() { x.1 = link; }
    true
}

/// the format a widget makes (its own, else MP3) and whether that's video
pub fn format_of(o: &Value) -> (&'static Fmt, bool) {
    let id = o["format"].as_str().unwrap_or(DEFAULT);
    let id = if SOUND.contains(&id) || VIDEO.contains(&id) { id } else { DEFAULT };
    (cv::fmt(id), VIDEO.contains(&id))
}
/// FLAC and WAV keep everything: there's no bitrate to pick
fn lossless(id: &str) -> bool { matches!(id, "flac" | "wav") }
/// the quality picked for the kind in use (sound's and video's are kept apart)
pub fn quality_of(o: &Value) -> u32 {
    let (f, video) = format_of(o);
    let q = o[if video { "height" } else { "bitrate" }].as_u64().unwrap_or(0) as u32;
    if video { if HEIGHTS.contains(&q) { q } else { 0 } } else if lossless(f.id) || !RATES.contains(&q) { 0 } else { q }
}
fn quality_name(q: u32, video: bool) -> String {
    match (q, video) { (0, _) => "Best".into(), (2160, true) => "4K".into(), (h, true) => format!("{h}p"), (k, false) => format!("{k} kbps") }
}
/// the formats for the widget editor's list: (id, name)
pub fn choices() -> Vec<(String, String)> {
    SOUND.iter().map(|id| (id.to_string(), format!("{} (sound)", cv::fmt(id).name))).chain(VIDEO.iter().map(|id| (id.to_string(), format!("{} (video)", cv::fmt(id).name)))).collect()
}

/// the first link in a text (what was pasted, typed into another app, or dropped)
pub fn first_link(text: &str) -> Option<String> { cv::parse(text).1.into_iter().next() }

/// a link dropped on the widget (a browser's address, a link dragged off a page): it waits there.
/// false: nothing in it was a link
pub fn dropped(widget: &str, text: &str) -> bool {
    match first_link(text) {
        Some(l) => { hold(widget, Some(&l)); cv::say(widget, None); true }
        None => { touch(widget, |_| {}); cv::say(widget, Some("That isn't a link")); false }
    }
}

/// the clipboard's link taken (on a thread: wl-paste is asked)
fn paste(widget: String) {
    let asked = touch(&widget, |_| {});
    std::thread::spawn(move || {
        let text = cv::clipboard();
        let link = first_link(&text);
        let say = if link.is_some() { None } else if text.trim().is_empty() { Some("The clipboard is empty") } else { Some("No link in the clipboard") };
        if pasted(&widget, asked, link) { cv::say(&widget, say); }
    });
}

/// a button of widget `widget` pressed (`o`: its settings). Some((its setting, the value)): picked,
/// to be kept as the widget's own
pub fn press(widget: &str, o: &Value, b: u8) -> Option<(&'static str, Value)> {
    let (f, video) = format_of(o);
    match b {
        PASTE => paste(widget.into()),
        FOLDER => cv::folder(widget),
        CLEAR => cv::clear(widget),
        DROP => { hold(widget, None); cv::say(widget, None); }
        GO => match held(widget) {
            Some(l) => { cv::add_link(widget, f, quality_of(o), &l); hold(widget, None); }
            None => paste(widget.into()),
        },
        cv::BACK | cv::ON | cv::STOP => cv::pager_press(widget, b),
        b if b == TAB || b == TAB + 1 => {
            let to_video = b == TAB + 1;
            if to_video != video { return Some(("format", Value::from(if to_video { VIDEO[0] } else { SOUND[0] }))); }
        }
        b if (CHIP..QUAL).contains(&b) => {
            let list: &[&str] = if video { &VIDEO } else { &SOUND };
            if let Some(id) = list.get((b - CHIP) as usize) { return Some(("format", Value::from(*id))); }
        }
        b if (QUAL..cv::ROW).contains(&b) => {
            let i = (b - QUAL) as usize;
            if video { if let Some(h) = HEIGHTS.get(i) { return Some(("height", Value::from(*h))); } }
            else if let Some(k) = RATES.get(i) { return Some(("bitrate", Value::from(*k))); }
        }
        b if b >= cv::ROW => cv::row_press(widget, b),
        _ => {}
    }
    None
}

/// where a link is from, as its box says it: "youtube.com", "tiktok.com"…
fn site(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit('@').next().unwrap_or(host).split(':').next().unwrap_or(host);
    host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(host).to_lowercase()
}

/// a row of chips from `x0`, wrapped at the widget's edge: each (its name, its button, picked).
/// The y under the last row
#[allow(clippy::too_many_arguments)]
fn chips(p: &mut Painter, pm: &mut PixmapMut, items: &[(String, u8, bool)], x0: f32, y0: f32, right: f32, s: f32, n: &Now, out: &mut Buttons) -> f32 {
    let (text, accent, on) = (p.colors.text, p.colors.accent, p.colors.ink);
    let ch = 24.0;
    let (mut cx, mut cy) = (x0, y0);
    for (name, id, sel) in items {
        let px = 12.0 * s;
        let cw = p.width_k(name, px, 0) / s + 18.0;
        if cx + cw > right && cx > x0 { cx = x0; cy += ch + 6.0; }
        if *sel { Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, cv::rounded(ch / 2.0) * s, accent); }
        else { Painter::outlined(pm, cx * s, cy * s, cw * s, ch * s, cv::rounded(ch / 2.0) * s, alpha(text, if n.hover == Some(*id) { 0.12 } else { 0.03 }), s, alpha(text, 0.22)); }
        p.text_k(pm, name, (cx + 9.0) * s, (cy + ch / 2.0) * s, px, if *sel { on } else { text }, 0);
        out.push((cx, cy, cw, ch, *id));
        cx += cw + 6.0;
    }
    cy + ch
}

/// how high a row of chips with these names comes (as `chips` wraps them)
fn chips_high(p: &mut Painter, names: &[String], x0: f32, right: f32, s: f32) -> f32 {
    let ch = 24.0;
    let (mut cx, mut cy) = (x0, 0.0);
    for name in names {
        let cw = p.width_k(name, 12.0 * s, 0) / s + 18.0;
        if cx + cw > right && cx > x0 { cx = x0; cy += ch + 6.0; }
        cx += cw + 6.0;
    }
    cy + ch
}

/// the widget (`w` × `h` px, `s` px to the logical px); its buttons' boxes (logical)
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, widget: &str) -> Buttons {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let (text, subc, accent, on) = (p.colors.text, sub(p), p.colors.accent, p.colors.ink);
    let (lw, lh) = (w / s, h / s);
    let pad = 14.0;
    let (to, video) = format_of(n.o);
    let quality = quality_of(n.o);
    let mut out: Buttons = Vec::new();
    let jobs = if n.editing { Vec::new() } else { cv::jobs_of(widget) };
    let link = if n.editing { None } else { held(widget) };
    let hov = |id: u8| n.hover == Some(id);
    let over = cv::is_over(widget);

    // the title; the folder and clear at its right
    let mid = 27.0;
    icon(p, pm, "download", (pad + 9.0) * s, mid * s, 20.0 * s, accent, true);
    p.text_k(pm, "Download", (pad + 26.0) * s, mid * s, 15.0 * s, text, 3);
    let mut bx = lw - pad - 28.0;
    let mut btns = vec![("folder_open", FOLDER)];
    if cv::any_finished(&jobs) { btns.push(("clear_all", CLEAR)); }
    for (g, id) in btns {
        if hov(id) { Painter::pill(pm, bx * s, (mid - 14.0) * s, 28.0 * s, 28.0 * s, cv::rounded(14.0) * s, alpha(text, 0.12)); }
        icon(p, pm, g, (bx + 14.0) * s, mid * s, 18.0 * s, alpha(text, 0.85), false);
        out.push((bx, mid - 14.0, 28.0, 28.0, id));
        bx -= 30.0;
    }

    // the link's box: the link that waits (with × to take it off), else "Paste a link"
    let (fy, fh) = (46.0, 34.0);
    let fw = lw - 2.0 * pad;
    let fr = cv::rounded(crate::draw::theme_corner(fh, 10.0));
    let (fill, line) = if over { (alpha(accent, 0.16), accent) } else if link.is_some() { (alpha(accent, 0.10), alpha(accent, 0.55)) } else { (alpha(text, if hov(PASTE) { 0.09 } else { 0.04 }), alpha(text, 0.22)) };
    Painter::outlined(pm, pad * s, fy * s, fw * s, fh * s, fr * s, fill, s, line);
    let fmid = fy + fh / 2.0;
    match &link {
        Some(l) => {
            icon(p, pm, "link", (pad + 15.0) * s, fmid * s, 17.0 * s, accent, false);
            let host = site(l);
            let hw = p.width_k(&host, 12.5 * s, 3) / s;
            let room = fw - 30.0 - 30.0;
            let shown = elide(p, &host, 12.5 * s, 3, room * s);
            p.text_k(pm, &shown, (pad + 28.0) * s, fmid * s, 12.5 * s, text, 3);
            // (the rest of it after its site, fainter, as far as there's room)
            let tail = l.split("://").nth(1).unwrap_or(l);
            let tail = tail.find('/').map(|i| &tail[i..]).unwrap_or("");
            if room - hw > 30.0 && tail.len() > 1 {
                let t = elide(p, tail, 11.5 * s, 0, (room - hw - 4.0) * s);
                p.text_k(pm, &t, (pad + 28.0 + hw + 2.0) * s, fmid * s, 11.5 * s, subc, 0);
            }
            let xx = pad + fw - 30.0;
            if hov(DROP) { Painter::pill(pm, xx * s, (fmid - 13.0) * s, 26.0 * s, 26.0 * s, cv::rounded(13.0) * s, alpha(text, 0.12)); }
            icon(p, pm, "close", (xx + 13.0) * s, fmid * s, 16.0 * s, alpha(text, 0.8), false);
            out.push((xx, fmid - 13.0, 26.0, 26.0, DROP));
        }
        None => {
            icon(p, pm, "content_paste", (pad + 15.0) * s, fmid * s, 17.0 * s, alpha(text, 0.7), false);
            let said = cv::said(widget);
            let (t, c) = match &said { Some(t) => (t.as_str(), cv::red(p)), None => (if over { "Drop the link here" } else { "Paste a link, or drop one here" }, subc) };
            let t = elide(p, crate::i18n::tr(t), 12.5 * s, 0, (fw - 40.0) * s);
            p.text_k(pm, &t, (pad + 28.0) * s, fmid * s, 12.5 * s, c, 0);
            out.push((pad, fy, fw, fh, PASTE));
        }
    }

    // sound or video; that kind's formats; then how good
    let (ty, th) = (fy + fh + 8.0, 26.0);
    let seg = (lw - 2.0 * pad - 4.0) / 2.0;
    for (g, name) in ["Sound", "Video"].iter().enumerate() {
        let (x, id, sel) = (pad + g as f32 * (seg + 4.0), TAB + g as u8, video == (g == 1));
        let fill = if sel { accent } else if hov(id) { alpha(text, 0.14) } else { alpha(text, 0.07) };
        Painter::pill(pm, x * s, ty * s, seg * s, th * s, cv::rounded(th / 2.0) * s, fill);
        let px = 12.0 * s;
        let t = elide(p, crate::i18n::tr(name), px, 3, (seg - 8.0) * s);
        let tw = p.width_k(&t, px, 3);
        p.text_k(pm, &t, x * s + (seg * s - tw) / 2.0, (ty + th / 2.0) * s, px, if sel { on } else { text }, 3);
        out.push((x, ty, seg, th, id));
    }
    let list: &[&str] = if video { &VIDEO } else { &SOUND };
    let formats: Vec<(String, u8, bool)> = list.iter().enumerate().map(|(i, id)| (cv::fmt(id).name.to_string(), CHIP + i as u8, *id == to.id)).collect();
    let mut y = chips(p, pm, &formats, pad, ty + th + 8.0, lw - pad, s, n, &mut out) + 6.0;
    if !video && lossless(to.id) {
        // (in the room the bitrates take, so the button under them stays where it is)
        let names: Vec<String> = RATES.iter().map(|k| quality_name(*k, false)).collect();
        let room = chips_high(p, &names, pad, lw - pad, s);
        let note = elide(p, &crate::i18n::trf("{} keeps everything: no bitrate to pick", &[&to.name]), 11.0 * s, 0, fw * s);
        p.text_k(pm, &note, pad * s, (y + 12.0) * s, 11.0 * s, subc, 0);
        y += room;
    } else {
        let qs: Vec<(String, u8, bool)> = if video { HEIGHTS.iter().enumerate().map(|(i, h)| (quality_name(*h, true), QUAL + i as u8, *h == quality)).collect() }
            else { RATES.iter().enumerate().map(|(i, k)| (quality_name(*k, false), QUAL + i as u8, *k == quality)).collect() };
        y = chips(p, pm, &qs, pad, y, lw - pad, s, n, &mut out);
    }

    // the button: the link saved as picked (none waiting: the clipboard's taken first)
    let (gy, gh) = (y + 10.0, 34.0);
    if gy + gh > lh - pad + 0.5 { cv::no_rows(widget); return out; }
    let label = match &link {
        Some(_) if video => crate::i18n::trf("Download {} · {}", &[&to.name, &quality_name(quality, true)]),
        Some(_) if lossless(to.id) => crate::i18n::trf("Download {}", &[&to.name]),
        Some(_) => crate::i18n::trf("Download {} · {}", &[&to.name, &quality_name(quality, false)]),
        None => crate::i18n::tr("Paste a link").to_string(),
    };
    let ready = link.is_some();
    let gfill = if ready { if hov(GO) { crate::draw::lerp(accent, text, 0.12) } else { accent } } else { alpha(text, if hov(GO) { 0.14 } else { 0.07 }) };
    Painter::pill(pm, pad * s, gy * s, fw * s, gh * s, cv::rounded(crate::draw::theme_corner(gh, 12.0)) * s, gfill);
    let gpx = 13.0 * s;
    let label = elide(p, &label, gpx, 3, (fw - 44.0) * s);
    let tw = p.width_k(&label, gpx, 3) / s;
    let gx = pad + (fw - tw - 24.0) / 2.0;
    let ink = if ready { on } else { text };
    icon(p, pm, if ready { "download" } else { "content_paste" }, (gx + 9.0) * s, (gy + gh / 2.0) * s, 18.0 * s, ink, false);
    p.text_k(pm, &label, (gx + 24.0) * s, (gy + gh / 2.0) * s, gpx, ink, 3);
    out.push((pad, gy, fw, gh, GO));

    // what it's saving and has saved
    let (ay, ah) = (gy + gh + 8.0, lh - (gy + gh + 8.0) - pad + 6.0);
    if jobs.is_empty() || ah < 40.0 { cv::no_rows(widget); return out; }
    cv::job_rows(p, pm, &jobs, (pad, ay, fw, ah), s, n, widget, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_picked_is_what_is_made() {
        // (nothing set: MP3, the best there is)
        assert_eq!(format_of(&json!({})).0.id, "mp3");
        assert_eq!(quality_of(&json!({})), 0);
        // (sound's bitrate and video's height are kept apart)
        let o = json!({ "format": "mp3", "bitrate": 192, "height": 720 });
        assert_eq!((format_of(&o).1, quality_of(&o)), (false, 192));
        let o = json!({ "format": "mp4", "bitrate": 192, "height": 720 });
        assert_eq!((format_of(&o).1, quality_of(&o)), (true, 720));
        // (FLAC has no bitrate; one that isn't offered, or a picture format, isn't taken)
        assert_eq!(quality_of(&json!({ "format": "flac", "bitrate": 192 })), 0);
        assert_eq!(quality_of(&json!({ "format": "mp3", "bitrate": 999 })), 0);
        assert_eq!(format_of(&json!({ "format": "png" })).0.id, "mp3");
    }

    #[test]
    fn the_buttons_set_the_widgets_own() {
        let o = json!({ "format": "mp3" });
        assert_eq!(press("t", &o, TAB + 1), Some(("format", json!("mp4"))));
        assert_eq!(press("t", &o, TAB), None);
        assert_eq!(press("t", &o, CHIP + 2), Some(("format", json!("opus"))));
        assert_eq!(press("t", &o, QUAL + 3), Some(("bitrate", json!(192))));
        let v = json!({ "format": "mp4" });
        assert_eq!(press("t", &v, QUAL + 4), Some(("height", json!(720))));
        assert_eq!(press("t", &v, CHIP + 1), Some(("format", json!("webm"))));
    }

    #[test]
    fn a_link_waits_until_download() {
        assert!(dropped("w1", "look at https://www.youtube.com/watch?v=abc please"));
        assert_eq!(held("w1").as_deref(), Some("https://www.youtube.com/watch?v=abc"));
        assert!(!dropped("w2", "no link here"));
        assert_eq!(held("w2"), None);
        press("w1", &json!({}), DROP);
        assert_eq!(held("w1"), None);
        assert_eq!(site("https://www.tiktok.com/@a/video/1"), "tiktok.com");
        assert_eq!(site("https://m.youtube.com:443/watch?v=1"), "youtube.com");
        assert_eq!(site("https://x.com"), "x.com");
    }

    #[test]
    fn a_slow_paste_doesnt_take_a_newer_links_place() {
        // (pasted, the clipboard slow; another link dropped before it answered (#768))
        let (old, new) = ("https://a.example/old", "https://a.example/new");
        let asked = touch("p1", |_| {});
        assert!(dropped("p1", new));
        assert!(!pasted("p1", asked, Some(old.into())));
        assert_eq!(held("p1").as_deref(), Some(new));
        // (taken off with × while a paste was out: it stays off; the same after Download)
        let asked = touch("p1", |_| {});
        press("p1", &json!({}), DROP);
        assert!(!pasted("p1", asked, Some(old.into())));
        assert_eq!(held("p1"), None);
        // (two pastes: the later one's; nothing done since: it's taken)
        let (first, second) = (touch("p1", |_| {}), touch("p1", |_| {}));
        assert!(!pasted("p1", first, Some(old.into())) && pasted("p1", second, Some(new.into())));
        assert_eq!(held("p1").as_deref(), Some(new));
        // (nothing in the clipboard: the link that waits stays)
        let asked = touch("p1", |_| {});
        assert!(pasted("p1", asked, None));
        assert_eq!(held("p1").as_deref(), Some(new));
    }

    #[test]
    fn quality_goes_to_yt_dlp() {
        use std::path::Path;
        let a = cv::ytdlp_args_q("https://youtu.be/x", Path::new("/d/w"), "mp3", Some(192));
        let at = a.iter().position(|x| x == "--audio-quality").unwrap();
        assert_eq!(a[at + 1], "192K");
        let a = cv::ytdlp_args_q("https://youtu.be/x", Path::new("/d/w"), "flac", Some(192));
        let at = a.iter().position(|x| x == "--audio-quality").unwrap();
        assert_eq!(a[at + 1], "0");
        let a = cv::ytdlp_args_q("https://youtu.be/x", Path::new("/d/w"), "mp4", Some(720));
        assert!(a.iter().any(|x| x == "res:720,vcodec:h264,acodec:aac"));
        let a = cv::ytdlp_args_q("https://youtu.be/x", Path::new("/d/w"), "mp4", Some(0));
        assert!(a.iter().any(|x| x == "res,vcodec:h264,acodec:aac"));
        // (the Convert widget's own stay as they were)
        let a = cv::ytdlp_args("https://youtu.be/x", Path::new("/d/w"), "mp4");
        assert!(a.iter().any(|x| x == "res:1080,vcodec:h264,acodec:aac"));
    }
}
