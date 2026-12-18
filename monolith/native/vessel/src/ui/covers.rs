//! Searching the Steam store (and SteamGridDB) for covers, and picking one.

use super::pics::Still;
use super::{Btn, Theme, field};
use crate::imaging::{self, Overlay};
use crate::net::{self, CoverCandidate};
use egui::{Id, Key, Rect, Sense, Stroke, StrokeKind, vec2};
use image::RgbaImage;
use std::sync::mpsc::{Receiver, channel};

enum Msg {
    /// one that can be shown: where it came from, its file and its picture as it's shown
    Found(CoverCandidate, String, Vec<u8>, RgbaImage),
    /// how many there were to load, and what to say about a place that couldn't be asked
    Done(Result<(usize, String), String>),
    Full(Vec<u8>),
}

pub struct CoverSearch {
    term: String,
    note: String,
    results: Vec<(CoverCandidate, String, Vec<u8>, Still)>,
    rx: Option<Receiver<Msg>>,
    fetching: bool,
    /// the picked cover's bytes, once it's chosen
    pub picked: Option<Vec<u8>>,
    focus: bool,
}

/// gets the covers' pictures. One that can't be read is the same as one that isn't there: its other address is
/// tried, and it isn't shown. `found` says whether to go on
fn load(cands: Vec<CoverCandidate>, get: impl Fn(&str) -> Result<Vec<u8>, String>, mut found: impl FnMut(Msg) -> bool) {
    for c in cands {
        for url in [c.thumb.clone(), c.fallback.clone()] {
            if url.is_empty() {
                continue;
            }
            let Ok(data) = get(&url) else { continue };
            let Some(img) = imaging::decode(&data) else { continue };
            let img = imaging::cover(&img, 272, 412);
            if !found(Msg::Found(c, url, data, img)) {
                return;
            }
            break;
        }
    }
}

impl CoverSearch {
    pub fn new(ctx: &egui::Context, term: &str) -> Self {
        let key = crate::store::settings().sgdb_key;
        let mut c = CoverSearch {
            term: term.to_string(),
            note: if key.is_empty() {
                "Covers from the Steam store. Add a SteamGridDB key in Settings for games that aren't on Steam.".into()
            } else {
                "Covers from the Steam store and SteamGridDB".into()
            },
            results: vec![],
            rx: None,
            fetching: false,
            picked: None,
            focus: true,
        };
        if !term.trim().is_empty() {
            c.search(ctx);
        }
        c
    }

    /// nothing found yet. (A full-size cover still on its way was one of the results that go: nobody waits for it)
    fn start_over(&mut self, note: &str) {
        self.results.clear();
        self.fetching = false;
        self.note = note.into();
    }

    fn search(&mut self, ctx: &egui::Context) {
        let term = self.term.trim().to_string();
        if term.is_empty() {
            return;
        }
        self.start_over("Searching…");
        let key = crate::store::settings().sgdb_key;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = net::cover_candidates(&term, &key).map(|(cands, note)| {
                let n = cands.len();
                load(cands, |url| net::http_get(url, &[], 15), |m| {
                    let more = tx.send(m).is_ok();
                    ctx.request_repaint();
                    more
                });
                (n, note)
            });
            let _ = tx.send(Msg::Done(r));
            ctx.request_repaint();
        });
    }

    fn pick(&mut self, ctx: &egui::Context, i: usize) {
        let (c, got, data, _) = &self.results[i];
        if *got == c.url {
            self.picked = Some(data.clone());
            return;
        }
        // the search shows the small picture: get the big one (or keep the small one if that fails)
        let (url, data) = (c.url.clone(), data.clone());
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.fetching = true;
        self.note = "Getting the full-size cover…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let full = net::http_get(&url, &[], 30).ok().filter(|d| imaging::decode(d).is_some()).unwrap_or(data);
            let _ = tx.send(Msg::Full(full));
            ctx.request_repaint();
        });
    }

    /// takes in what the thread found; true once the picked cover is there
    fn take(&mut self, ctx: &egui::Context) -> bool {
        while let Some(Ok(m)) = self.rx.as_ref().map(|rx| rx.try_recv()) {
            match m {
                Msg::Found(c, url, data, img) => self.results.push((c, url, data, Still::new(ctx, "cover-result", &img, Overlay::None))),
                Msg::Done(Err(e)) => self.note = format!("Search failed: {e}"),
                Msg::Done(Ok((n, down))) => {
                    let said = if !self.results.is_empty() {
                        "Click a cover to use it."
                    } else if n > 0 {
                        "There are covers for that name, but their pictures couldn't be loaded. Try again later, or choose an image file."
                    } else {
                        "Nothing found. Try a shorter or different name, or choose an image file."
                    };
                    self.note = format!("{said} {down}").trim_end().to_string();
                }
                Msg::Full(data) => {
                    self.picked = Some(data);
                    return true;
                }
            }
        }
        false
    }

    /// draws it: Some(true) once a cover is picked, Some(false) when closed
    pub fn show(&mut self, ctx: &egui::Context, t: &Theme) -> Option<bool> {
        if self.take(ctx) {
            return Some(true);
        }
        let mut out = None;
        let size = ctx.content_rect().size();
        let w = 820f32.min(size.x - 40.0);
        let h = 600f32.min(size.y - 40.0);
        let mut search = false;
        let mut clicked = None;
        egui::Modal::new(Id::unique("cover-search"))
            .frame(super::float_frame(t, ctx, super::panel_frame(t).inner_margin(18)))
            .show(ctx, |ui| {
                ui.set_width(w - 36.0);
                ui.set_height(h - 36.0);
                super::h2(ui, t, "Find a cover");
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Btn::new("Close").show(ui, t).clicked() {
                            out = Some(false);
                        }
                        if Btn::new("Search").primary().show(ui, t).clicked() {
                            search = true;
                        }
                        let r = ui.add(field(&mut self.term, "Game name").desired_width(ui.available_width()));
                        if self.focus {
                            r.request_focus();
                            self.focus = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            search = true;
                        }
                    });
                });
                super::muted_wrap(ui, t, &self.note);
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let cols = (((ui.available_width() - 10.0) / 156.0) as usize).max(1);
                    for (row, chunk) in self.results.chunks(cols).enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for (col, (c, _, _, still)) in chunk.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(vec2(144.0, 214.0), Sense::click());
                                let inner = Rect::from_center_size(rect.center(), vec2(136.0, 206.0));
                                let r = t.corner(10.0, 206.0);
                                still.paint(ui, inner, r, "");
                                if resp.hovered() {
                                    ui.painter().rect_stroke(rect, if r > 0.0 { r + 2.0 } else { 0.0 }, Stroke::new(2.0, t.accent), StrokeKind::Inside);
                                }
                                let resp = resp.on_hover_text(&c.label).on_hover_cursor(egui::CursorIcon::PointingHand);
                                if resp.clicked() && !self.fetching {
                                    clicked = Some(row * cols + col);
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }
                });
            });
        if search {
            self.search(ctx);
        }
        if let Some(i) = clicked {
            self.pick(ctx, i);
            if self.picked.is_some() {
                return Some(true);
            }
        }
        if out.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            out = Some(false);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        RgbaImage::new(4, 6).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn cand(name: &str) -> CoverCandidate {
        CoverCandidate { label: name.into(), url: format!("{name}/full"), thumb: format!("{name}/small"), fallback: format!("{name}/other") }
    }

    fn search(ctx: &egui::Context) -> (CoverSearch, std::sync::mpsc::Sender<Msg>) {
        let _h = crate::util::scratch::home();
        let mut c = CoverSearch::new(ctx, "");
        let (tx, rx) = channel();
        c.rx = Some(rx);
        (c, tx)
    }

    #[test]
    fn only_pictures_that_can_be_shown_count() {
        let ctx = egui::Context::default();
        let (mut c, tx) = search(&ctx);
        let half = png()[..20].to_vec();
        // the small one of "a" is broken, its other one is fine; nothing of "b" can be used
        let get = |url: &str| match url {
            "a/small" | "b/small" => Ok(half.clone()),
            "a/other" => Ok(png()),
            _ => Err("gone".into()),
        };
        load(vec![cand("a"), cand("b")], get, |m| tx.send(m).is_ok());
        tx.send(Msg::Done(Ok((2, String::new())))).unwrap();
        assert!(!c.take(&ctx));
        assert_eq!(c.results.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["a/other"]);
        assert_eq!(c.note, "Click a cover to use it.");
        // none at all can be shown: nothing to click
        c.results.clear();
        load(vec![cand("b")], get, |m| tx.send(m).is_ok());
        tx.send(Msg::Done(Ok((1, "The Steam store couldn't be asked (x).".into())))).unwrap();
        assert!(!c.take(&ctx) && c.results.is_empty());
        assert!(c.note.contains("couldn't be loaded") && c.note.ends_with("The Steam store couldn't be asked (x)."), "{}", c.note);
    }

    #[test]
    fn a_new_search_can_be_clicked() {
        let ctx = egui::Context::default();
        let (mut c, tx) = search(&ctx);
        load(vec![cand("a")], |_| Ok(png()), |m| tx.send(m).is_ok());
        assert!(!c.take(&ctx));
        // the full-size one is being downloaded (as pick() leaves it) when another name is searched
        let (late, rx) = channel();
        c.rx = Some(rx);
        c.fetching = true;
        // (a name nobody is asked about: this test has no net)
        c.term = "  ".into();
        c.search(&ctx);
        assert!(c.fetching && c.results.len() == 1, "an empty name changes nothing");
        c.start_over("Searching…");
        assert!(!c.fetching && c.results.is_empty());
        let (tx, rx) = channel();
        c.rx = Some(rx);
        assert!(late.send(Msg::Full(png())).is_err(), "nobody waits for it any more");
        load(vec![cand("b")], |_| Ok(png()), |m| tx.send(m).is_ok());
        assert!(!c.take(&ctx) && c.results.len() == 1 && c.picked.is_none());
    }
}
