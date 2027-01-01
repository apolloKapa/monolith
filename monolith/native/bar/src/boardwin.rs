//! The whiteboard's window (board.rs draws it and knows what's pressed): a layer over the screen
//! in use, its keys and its pointer, coming in and going, and what it copies, pastes and saves.

use super::*;
use crate::board::{Act, Board, Cursor, Paper};
use crate::quickdraw::{self as qd, Line};

pub struct BoardWin {
    pub layer: LayerSurface, out: wl_output::WlOutput, name: String,
    pool: Option<SlotPool>, size: (u32, u32), pub scale: i32, configured: bool,
    pub b: Board,
    opened: Instant, pub closing: Option<Instant>,
    /// the screen is being read for a picture of it: the bars are away meanwhile
    shooting: bool,
    /// the drawing in hand is the one over the apps
    over: bool,
}

/// what's on the clipboard for a drawing
enum Clip { Lines(Vec<Line>), Pictures(Vec<String>), Text(String), TooMuch, Nothing }
/// the most taken from a drawing at once, by Copy and Cut as by Paste: a bigger one cut came back in part (#861)
const MOST: (usize, usize) = (20_000, 32 << 20);
/// a drawing's own things on the clipboard: taken by another board only
const KIND: &str = "application/x-monolith-board";

fn say(title: &str, body: &str) { crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-t", "3000", title, body]).spawn()); }

/// read on a thread: the clipboard's app may take its time to answer
fn read_clip() -> Clip {
    let run = |args: &[&str]| std::process::Command::new("wl-paste").args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| o.stdout);
    let types = run(&["--list-types"]).map(|o| String::from_utf8_lossy(&o).to_string()).unwrap_or_default();
    if types.lines().any(|l| l.trim() == KIND) {
        let t = run(&["-n", "-t", KIND]).unwrap_or_default();
        if t.len() > MOST.1 { return Clip::TooMuch; }
        let v: serde_json::Value = serde_json::from_slice(&t).unwrap_or_default();
        if v.as_array().is_some_and(|a| a.len() > MOST.0) { return Clip::TooMuch; }
        let dir = format!("{}/", qd::pics_dir());
        // (any app can put this on the clipboard: only pictures kept for drawings are taken from it)
        let own = |l: &Line| l.t != "img" || (l.c.starts_with(&dir) && !l.c.contains("/../"));
        let l: Vec<Line> = v.as_array().into_iter().flatten().filter_map(qd::read_line).filter(own).collect();
        return if l.is_empty() { Clip::Nothing } else { Clip::Lines(l) };
    }
    let pics = clip_pictures();
    if !pics.is_empty() { return Clip::Pictures(pics); }
    match run(&["-n", "-t", "text"]).map(|o| String::from_utf8_lossy(&o).replace("\r\n", "\n").chars().take(4000).collect::<String>()).filter(|t| !t.trim().is_empty()) { Some(t) => Clip::Text(t), None => Clip::Nothing }
}

impl BoardWin {
    /// it's over all of that screen, the bar too (on Glass you go on seeing what's under it)
    pub fn covers(&self, out: &wl_output::WlOutput) -> bool { &self.out == out && self.configured && self.closing.is_none() && !self.b.glass() }
}

impl App {
    /// opened on the screen in use, or put away when it's open (`over`: over your apps this time,
    /// whatever the background is set to)
    pub fn toggle_board(&mut self, over: bool) {
        if self.board.as_ref().is_some_and(|b| b.closing.is_none()) { self.close_board(); return; }
        self.board = None;
        let Some(out) = self.focused_output().or_else(|| self.bars.first().map(|b| b.output.clone())) else { return };
        let Some((name, scale)) = self.bars.iter().find(|b| b.output == out).map(|b| (b.name.clone(), b.scale)) else { return };
        self.close_hub(); self.close_launcher(); self.close_settings();
        // (the same drawing is on Quick access's pad: one of them at a time)
        for qi in 0..self.quick.len() { if self.quick[qi].bar.is_some() { self.quick_hide(qi); } }
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-whiteboard"), Some(&out));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        let mut b = Board::new();
        if over { b.paper = Paper::Glass; }
        self.quick_tools.draw.load();
        self.board_ink.loose = true;
        self.board = Some(BoardWin { layer, out, name, pool: None, size: (0, 0), scale, configured: false, b, opened: Instant::now(), closing: None, shooting: false, over: false });
        self.board_take_up();
        sounds::play("open");
    }

    /// the drawing on the board: the pad's, or the one over your apps
    fn board_take_up(&mut self) {
        let Some(w) = &mut self.board else { return };
        w.over = w.b.glass();
        let sk = if w.over { &mut self.board_ink } else { &mut self.quick_tools.draw };
        w.b.take_up(sk);
        if !w.b.glass() {
            let v = settings::current();
            sk.grid = v["quick"]["drawGrid"].as_str().unwrap_or("dots").to_string();
            sk.snap = v["quick"]["drawSnap"].as_bool() == Some(true);
        }
    }
    fn board_put_away(&mut self) {
        let Some(w) = &mut self.board else { return };
        let sk = if w.b.glass() { &mut self.board_ink } else { &mut self.quick_tools.draw };
        // (closed with the button still down: what was being drawn, moved or erased ends as let go)
        let _ = w.b.release(sk);
        w.b.put_away(sk);
    }

    pub fn close_board(&mut self) {
        if self.board.as_ref().is_none_or(|w| w.closing.is_some()) { return; }
        self.board_put_away();
        let Some(w) = &mut self.board else { return };
        w.closing = Some(Instant::now());
        w.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        if let Ok(r) = Region::new(&self.compositor) { w.layer.wl_surface().set_input_region(Some(r.wl_region())); }
        sounds::play("close");
        self.draw_board();
        // (a screen that shows no frames, switched off: gone anyway)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_secs_f32(draw::ms(160.0) + 0.4)), |_, _, app: &mut App| { if app.board.as_ref().is_some_and(|w| w.closing.is_some()) { app.board_gone(); } TimeoutAction::Drop });
    }
    pub fn board_gone(&mut self) {
        let glass = self.board.as_ref().is_some_and(|w| w.b.glass());
        self.board = None;
        // (what was drawn over the apps goes with it, unless it's to stay for the next time. Closed by
        // mistake: undo has it, when it's opened again)
        if glass && !board::opts().keep_ink { self.board_ink.clear(); self.board_ink.clear_armed = None; }
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
    pub fn board_is(&self, s: &wl_surface::WlSurface) -> bool { self.board.as_ref().is_some_and(|w| w.layer.wl_surface() == s) }
    pub fn board_size(&mut self, layer: &LayerSurface, size: (u32, u32)) -> bool {
        let Some(w) = self.board.as_mut().filter(|w| &w.layer == layer) else { return false };
        w.size = size;
        if !w.configured { w.configured = true; w.opened = Instant::now(); }
        self.draw_board();
        true
    }

    pub fn draw_board(&mut self) {
        let _prof = prof::Span::new("draw_board");
        let Some(s) = self.board.as_ref().filter(|w| w.configured && w.size.0 > 0).map(|w| w.layer.wl_surface().clone()) else { return };
        if self.hold(&s) { return; }
        let Some(wb) = &mut self.board else { return };
        let t0 = Instant::now();
        // (in a little slower than out)
        let part = |at: Instant, ms: f32| { let d = draw::ms(ms); if d <= 0.0 { 1.0 } else { (at.elapsed().as_secs_f32() / d).min(1.0) } };
        let k = match wb.closing { Some(t) => 1.0 - part(t, 150.0), None => ease_out(part(wb.opened, 220.0)) };
        if wb.closing.is_some() && k <= 0.0 { self.board_gone(); return; }
        let (w, h) = (wb.size.0 as i32 * wb.scale, wb.size.1 as i32 * wb.scale);
        let need = (w * h * 4) as usize;
        if wb.pool.as_ref().is_none_or(|p| p.len() < need) { wb.pool = SlotPool::new(need * 2, &self.shm).ok(); }
        let Some(pool) = &mut wb.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let sk = if wb.b.glass() { &mut self.board_ink } else { &mut self.quick_tools.draw };
        wb.b.paint(&mut self.painter, canvas, w as u32, h as u32, wb.scale as f32, sk, k);
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() {
            // (the test session: where each thing to press is, said in the log)
            if !wb.b.more { for q in &wb.b.hits { eprintln!("bz {:?} @ {:.0} {:.0}", q.4, q.0 + q.2 / 2.0, q.1 + q.3 / 2.0); } }
            eprintln!("board frame {:.2} ms, {} lines", t0.elapsed().as_secs_f64() * 1000.0, sk.lines.len());
        }
        if wb.closing.is_none() {
            // (the apps under the drawing in use: only the bars are the board's to press)
            let region = wb.b.through.then(|| Region::new(&self.compositor).ok()).flatten();
            if let Some(r) = &region { for g in wb.b.grounds() { r.add(g.0 as i32, g.1 as i32, g.2.ceil() as i32, g.3.ceil() as i32); } }
            s.set_input_region(region.as_ref().map(|r| r.wl_region()));
        }
        s.set_buffer_scale(wb.scale);
        // (while a line's drawn: only where it is, for the desktop to take over)
        match wb.b.dirty { Some(d) if d[2] > d[0] && d[3] > d[1] => s.damage_buffer(d[0], d[1], d[2] - d[0], d[3] - d[1]), _ => s.damage_buffer(0, 0, w, h) }
        if wb.b.more || wb.closing.is_some() { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(&s).is_ok() { wb.layer.commit(); }
    }

    fn board_do(&mut self, act: Act) {
        match act {
            Act::None => {}
            Act::Close => { self.close_board(); return; }
            Act::Prefs => {
                let out = self.board.as_ref().map(|w| w.out.clone());
                self.close_board();
                if let Some(o) = out { self.open_settings(&o, "whiteboard"); }
                return;
            }
            Act::Input => {
                // (the background changed, or the apps under it are used: whose keys, which drawing)
                let glass = self.board.as_ref().is_some_and(|w| w.b.glass());
                // (theme, white and black paper: one and the same drawing)
                if self.board.as_mut().is_some_and(|w| std::mem::replace(&mut w.over, glass) != glass) {
                let (from, to) = if glass { (&mut self.quick_tools.draw, &mut self.board_ink) } else { (&mut self.board_ink, &mut self.quick_tools.draw) };
                from.write_end();
                to.load_view();
                // (the same tool in hand on the other drawing)
                to.take_tools(from, glass);
                }
                if let Some(w) = &self.board { w.layer.set_keyboard_interactivity(if w.b.through { KeyboardInteractivity::None } else { KeyboardInteractivity::Exclusive }); }
            }
            Act::Copy | Act::Save => {
                let Some(w) = &self.board else { return };
                if act == Act::Save && w.b.glass() { self.board_shot(); return; }
                let (tn, bg) = (board::tones(&self.painter, w.b.paper), board::paper_rgb(&self.painter, w.b.paper));
                let o = board::opts();
                let sk = if w.b.glass() { &self.board_ink } else { &self.quick_tools.draw };
                sk.png_ready(&mut self.painter, tn);
                if let Some(png) = sk.png(tn.0, tn.1, tn.2, bg.filter(|_| o.paper_saved)) { drawing_out(png, act == Act::Save, o.folder); }
            }
            Act::CopyPicked | Act::CutPicked => {
                let Some(w) = &self.board else { return };
                let sk = if w.b.glass() { &mut self.board_ink } else { &mut self.quick_tools.draw };
                let picked = sk.picked();
                let t = serde_json::Value::Array(picked.iter().map(qd::write_line).collect()).to_string();
                if picked.len() > MOST.0 || t.len() > MOST.1 { say(i18n::tr("Too much at once"), i18n::tr("Select a smaller part of the drawing to copy or cut")); return; }
                // (cut: taken off the drawing once the clipboard has it, and only if the drawing is
                // still the same. Deleted first, it was gone when the copy failed (#860))
                let cut = (act == Act::CutPicked).then(|| (sk.sel.clone(), sk.lines.clone()));
                let glass = w.b.glass();
                let (tx, rx) = calloop::channel::channel::<bool>();
                std::thread::spawn(move || {
                    use std::io::Write;
                    let took = std::process::Command::new("wl-copy").args(["-t", KIND]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok_and(|mut c| {
                        let put = c.stdin.take().is_some_and(|mut i| i.write_all(t.as_bytes()).is_ok());
                        c.wait().is_ok_and(|s| s.success()) && put
                    });
                    let _ = tx.send(took);
                });
                let _ = self.handle.insert_source(rx, move |e, _, app: &mut App| {
                    let calloop::channel::Event::Msg(took) = e else { return };
                    if !took { say(i18n::tr("Couldn't copy"), i18n::tr("The clipboard didn't take it (is wl-clipboard installed?)")); return; }
                    sounds::play("click");
                    let Some((sel, lines)) = &cut else { return };
                    let sk = if glass { &mut app.board_ink } else { &mut app.quick_tools.draw };
                    if !sk.cut_out(sel, lines) { say(i18n::tr("Copied, not cut"), i18n::tr("The drawing changed meanwhile, so nothing was taken off it")); }
                    app.draw_board();
                });
            }
            Act::Paste => self.board_paste(),
        }
        self.draw_board();
    }

    /// the screen as it is, the drawing on it and the bars away: saved as screenshots are
    fn board_shot(&mut self) {
        let Some(w) = self.board.as_mut().filter(|w| !w.shooting) else { return };
        let Some(i) = self.outputs.info(&w.out) else { return };
        w.shooting = true;
        w.b.bare = true;
        let (lw, lh) = i.logical_size.unwrap_or((0, 0));
        let screen = vec![(w.name.clone(), (lw as u32, lh as u32), i.logical_position.unwrap_or((0, 0)))];
        self.draw_board();
        let (tx, rx) = calloop::channel::channel::<()>();
        // (a moment for the picture without the bars to be on the screen)
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(140));
            let got = capture::freeze(&screen).into_iter().next();
            let _ = tx.send(());
            match got { Some(f) => capture::finish_to(f.px, capture::Hit::Save, f.name, None), None => say("Couldn't take a screenshot", "The screen couldn't be read (grim didn't answer)") }
        });
        let _ = self.handle.insert_source(rx, |e, _, app: &mut App| {
            if let calloop::channel::Event::Msg(()) = e { if let Some(w) = &mut app.board { w.shooting = false; w.b.bare = false; } app.draw_board(); }
        });
    }

    /// what's on the clipboard, put on the drawing it was asked for: read on a thread, it came a
    /// moment later onto whatever was open by then, another drawing or a text begun since (#862)
    fn board_paste(&mut self) {
        let Some(w) = &self.board else { return };
        let asked = (w.opened, w.b.glass());
        let sk = if w.b.glass() { &self.board_ink } else { &self.quick_tools.draw };
        let writing = sk.writing();
        let (pg, at) = (w.b.page(w.size.0 as f32, w.size.1 as f32), w.b.at);
        let (tx, rx) = calloop::channel::channel::<Clip>();
        // (pictures looked at there too, which keeps them for the drawing: a big photo held everything up)
        std::thread::spawn(move || { let c = read_clip(); if let Clip::Pictures(f) = &c { for f in f { qd::pic_size(f); } } let _ = tx.send(c); });
        let _ = self.handle.insert_source(rx, move |e, _, app: &mut App| {
            let calloop::channel::Event::Msg(c) = e else { return };
            let Some(w) = app.board.as_ref().filter(|w| w.closing.is_none() && w.opened == asked.0) else { return };
            let sk = if asked.1 { &mut app.board_ink } else { &mut app.quick_tools.draw };
            if w.b.glass() != asked.1 || sk.writing() != writing {
                if !matches!(c, Clip::Nothing) { say(i18n::tr("Not pasted"), i18n::tr("The board changed before the clipboard answered: paste again")); }
                return;
            }
            match c {
                // (writing: only words go into a text)
                Clip::Text(t) => {
                    if sk.typing.is_none() {
                        let (x, y) = (at.0 - pg.0, at.1 - pg.1);
                        let inside = x > 0.0 && y > 0.0 && x < pg.2 && y < pg.3;
                        sk.begin_text(if inside { x } else { pg.2 / 2.0 }, if inside { y } else { pg.3 / 2.0 });
                    }
                    sk.write(&t);
                }
                Clip::TooMuch => { say(i18n::tr("Too much at once"), i18n::tr("What was copied is too big for a drawing")); return; }
                Clip::Lines(l) => { sk.write_end(); sk.tool = "select"; sk.put(&l, Some((pg.2, pg.3))); }
                Clip::Pictures(f) => {
                    sk.write_end();
                    let n = sk.lines.len();
                    for f in &f { if let Some((iw, ih)) = qd::pic_size(f) { sk.add_picture(f, iw, ih, pg.2, pg.3); } }
                    sk.tool = "select";
                    sk.sel = (n..sk.lines.len()).collect();
                    app.quick_tools.draw.tidy_pictures(&app.board_ink);
                }
                Clip::Nothing => { say(i18n::tr("Nothing to paste"), i18n::tr("Copy a picture, some words or a part of a drawing first")); return; }
            }
            sounds::play("click");
            app.draw_board();
        });
    }

    pub fn board_pointer(&mut self, e: &PointerEvent) {
        let shift = self.mods4[3];
        let Some(w) = self.board.as_mut().filter(|w| w.closing.is_none()) else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        let screen = (w.size.0 as f32, w.size.1 as f32);
        let sk = if w.b.glass() { &mut self.board_ink } else { &mut self.quick_tools.draw };
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => { if !w.b.motion(sk, x, y, shift, screen) { return; } }
            PointerEventKind::Leave { .. } => { if !w.b.leave() { return; } }
            PointerEventKind::Press { button, .. } if matches!(button, 0x110..=0x112) => {
                let was = sk.clear_armed;
                let act = w.b.press(&mut self.painter, sk, x, y, if button == 0x110 { 0 } else { 1 }, shift, screen);
                if sk.clear_armed.is_some() && sk.clear_armed != was { let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(2550)), |_, _, app: &mut App| { app.draw_board(); TimeoutAction::Drop }); }
                self.board_do(act);
            }
            PointerEventKind::Release { button, .. } if matches!(button, 0x110..=0x112) => { if !w.b.release(sk) { return; } }
            PointerEventKind::Axis { vertical, horizontal, .. } => {
                let n = |a: smithay_client_toolkit::seat::pointer::AxisScroll| if a.discrete != 0 { a.discrete as f32 } else { (a.absolute / 15.0) as f32 };
                let (dx, dy) = (n(horizontal), n(vertical));
                if (dx == 0.0 && dy == 0.0) || !w.b.wheel(sk, x, y, dx, dy, shift) { return; }
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(600)), |_, _, app: &mut App| { app.quick_tools.draw.save_view(); TimeoutAction::Drop });
            }
            _ => return,
        }
        self.draw_board();
    }

    pub fn board_key(&mut self, e: &KeyEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(w) = self.board.as_mut().filter(|w| w.closing.is_none()) else { return };
        let sk = if w.b.glass() { &mut self.board_ink } else { &mut self.quick_tools.draw };
        let act = w.b.key(sk, e.keysym, e.utf8.as_deref(), ctrl, shift);
        self.board_do(act);
        self.draw_board();
    }

    pub fn board_cursor(&self, x: f32, y: f32) -> CursorShape {
        let Some(w) = &self.board else { return CursorShape::Default };
        let sk = if w.b.glass() { &self.board_ink } else { &self.quick_tools.draw };
        match w.b.pointer(sk, x, y) {
            Cursor::Plain => CursorShape::Default, Cursor::Hand => CursorShape::Pointer, Cursor::Cross => CursorShape::Crosshair, Cursor::Text => CursorShape::Text,
            Cursor::Grab => CursorShape::Grab, Cursor::Grabbing => CursorShape::Grabbing, Cursor::Move => CursorShape::Move, Cursor::Nwse => CursorShape::NwseResize, Cursor::Nesw => CursorShape::NeswResize,
        }
    }
}
