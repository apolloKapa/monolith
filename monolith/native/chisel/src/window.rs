//! The window: everything it can do on one page.

use crate::engine::{self, COUNT, Conf, DELAYS, Kind, LEFT, MOST, Msg, Pace, Run, STATE};
use crate::keys::{self, Held, Key, Way};
use crate::{Order, from_window, keep, listen, read_key, spot, why};
use egui::{Align, Align2, Button, Color32, ComboBox, CornerRadius, DragValue, FontId, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, Vec2, vec2};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const GROUND: Color32 = Color32::from_rgb(0x14, 0x12, 0x18);
const CARD: Color32 = Color32::from_rgb(0x1f, 0x1d, 0x24);
const FIELD: Color32 = Color32::from_rgb(0x2e, 0x2b, 0x35);
const LIT: Color32 = Color32::from_rgb(0x3b, 0x37, 0x45);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xe2, 0xf0);
const SUB: Color32 = Color32::from_rgb(0xa9, 0xa3, 0xb5);
const ACCENT: Color32 = Color32::from_rgb(0xd0, 0xbc, 0xff);
const ON_ACCENT: Color32 = Color32::from_rgb(0x2a, 0x17, 0x57);
const STOP: Color32 = Color32::from_rgb(0xff, 0xb4, 0xab);
const ON_STOP: Color32 = Color32::from_rgb(0x56, 0x10, 0x10);
const SIZE: [f32; 2] = [580.0, 548.0];

/// what it does, apart from its window: a window that can't be seen isn't drawn, and orders (its
/// key, `chisel toggle`) are followed there too
struct Core {
    c: Conf,
    screen: String,
    run: Option<Run>,
    msgs: Option<Receiver<Msg>>,
    /// what there's to say when it stands still, and whether that's something wrong
    said: Option<(String, bool)>,
}
struct Window {
    core: Arc<Mutex<Core>>,
    screens: Vec<(String, (i32, i32))>,
    logo: egui::TextureHandle,
    tell: Sender<Order>,
    /// how the desktop gives it a key, the key set, and the one it has now
    way: Option<Way>,
    key: Option<Key>,
    held: Option<Held>,
    /// what was asked for last (not again every frame when the desktop said no)
    asked: Option<Key>,
    keying: bool,
    /// Monolith's Desktop mode gives it no title bar
    bare: bool,
}
fn lock(c: &Mutex<Core>) -> MutexGuard<'_, Core> { c.lock().unwrap_or_else(|e| e.into_inner()) }
/// Monolith's Desktop mode is on, with title bars off
fn no_title_bar() -> bool {
    let v: serde_json::Value = std::env::var_os("HOME").and_then(|h| std::fs::read_to_string(std::path::Path::new(&h).join(".config/monolith/next.json")).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    v["desktop"]["enabled"].as_bool() == Some(true) && v["desktop"]["titlebars"].as_bool() == Some(false)
}

fn icon() -> Option<egui::IconData> {
    let p = image::load_from_memory(include_bytes!("icon.png")).ok()?.into_rgba8();
    Some(egui::IconData { width: p.width(), height: p.height(), rgba: p.into_raw() })
}

pub fn open(c: Conf, screen: String) -> i32 {
    let mut vp = egui::ViewportBuilder::default().with_title("Chisel").with_app_id("chisel").with_inner_size(SIZE).with_min_inner_size(SIZE).with_max_inner_size(SIZE).with_resizable(false);
    if let Some(i) = icon() { vp = vp.with_icon(i); }
    let o = eframe::NativeOptions { viewport: vp, persist_window: false, ..Default::default() };
    let r = eframe::run_native("chisel", o, Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        dress(&ctx);
        let (tell, orders) = channel();
        listen(tell.clone(), || {});
        let screens = engine::screens();
        let screen = if screen.is_empty() { screens.first().map(|s| s.0.clone()).unwrap_or_default() } else { screen };
        let core = Arc::new(Mutex::new(Core { c, screen, run: None, msgs: None, said: None }));
        let (core2, ctx2) = (core.clone(), ctx.clone());
        std::thread::spawn(move || while let Ok(o) = orders.recv() {
            if o == Order::Show { ctx2.send_viewport_cmd(egui::ViewportCommand::Minimized(false)); ctx2.send_viewport_cmd(egui::ViewportCommand::Focus); }
            lock(&core2).order(o);
            ctx2.request_repaint();
        });
        let i = icon().unwrap_or(egui::IconData { rgba: vec![0; 4], width: 1, height: 1 });
        let logo = ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
        Ok(Box::new(Window { core, screens, logo, tell, way: keys::way(), key: read_key(), held: None, asked: None, keying: false, bare: no_title_bar() }))
    }));
    match r { Ok(()) => 0, Err(e) => { eprintln!("chisel: {e}"); 1 } }
}

/// the colours and the round corners
fn dress(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = GROUND;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0, LIT);
        v.extreme_bg_color = FIELD;
        v.selection.bg_fill = Color32::from_rgb(0x5b, 0x45, 0x92);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        let w = &mut v.widgets;
        for (x, fill) in [(&mut w.inactive, FIELD), (&mut w.hovered, LIT), (&mut w.active, LIT), (&mut w.open, LIT)] {
            (x.bg_fill, x.weak_bg_fill, x.bg_stroke, x.corner_radius, x.expansion) = (fill, fill, Stroke::NONE, CornerRadius::same(9), 0.0);
            x.fg_stroke = Stroke::new(1.5, TEXT);
        }
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.animation_time = 0.16;
        for (_, f) in s.text_styles.iter_mut() { f.size = f.size.max(13.5); }
    });
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t) }
fn card(ui: &mut Ui, h: f32, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARD).corner_radius(14).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| { ui.set_min_width(ui.available_width()); ui.set_height(h); add(ui); });
}
fn head(ui: &mut Ui, t: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| { ui.set_height(26.0); ui.add_space(4.0); ui.label(RichText::new(t).strong()); ui.with_layout(Layout::right_to_left(Align::Center), right); });
}
/// a number typed or dragged; whether it changed
fn number(ui: &mut Ui, v: &mut u64, most: u64, w: f32) -> bool { ui.add_sized(vec2(w, 32.0), DragValue::new(v).range(0..=most).speed(0.25)).changed() }
/// one of several choices
fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, now: &mut T, all: &[(T, &str)], w: f32) -> bool {
    let said = all.iter().find(|a| a.0 == *now).map_or("", |a| a.1);
    let mut changed = false;
    ComboBox::from_id_salt(id).width(w).selected_text(said).show_ui(ui, |ui| for (v, t) in all { changed |= ui.selectable_value(now, *v, *t).changed(); });
    changed
}
/// one of the two big buttons: `k` how much it's the one to press now
fn big(ui: &mut Ui, size: Vec2, t: &str, k: f32, fill: Color32, ink: Color32) -> bool {
    let (r, resp) = ui.allocate_exact_size(size, if k > 0.5 { Sense::click() } else { Sense::hover() });
    let over = ui.ctx().animate_bool(resp.id.with("over"), resp.hovered() && k > 0.5);
    let down = ui.ctx().animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), 0.08);
    let r2 = r.shrink2(vec2(r.width() * 0.012, r.height() * 0.05) * down);
    ui.painter().rect_filled(r2, 14.0, mix(mix(CARD, fill, k), TEXT, 0.12 * over));
    ui.painter().text(r2.center(), Align2::CENTER_CENTER, t, FontId::proportional(16.0), mix(mix(SUB, CARD, 0.35), ink, k));
    resp.clicked()
}

impl Core {
    fn start(&mut self, c: Conf) {
        self.stop();
        self.said = None;
        let place = match spot(&c, &self.screen) { Ok(s) => s, Err(w) => { self.said = Some((why(w).into(), true)); return; } };
        let (tx, rx) = channel();
        self.run = Some(engine::start(c, place, tx));
        self.msgs = Some(rx);
    }
    fn stop(&mut self) {
        if self.run.take().is_some() { self.said = Some((clicks("Stopped after", COUNT.load(Ordering::Relaxed)), false)); }
        self.msgs = None;
    }
    fn order(&mut self, o: Order) {
        self.hear();
        match o {
            Order::Stop => self.stop(),
            Order::Toggle if self.run.is_some() => self.stop(),
            Order::Toggle | Order::Start => if self.run.is_none() { self.start(self.c) },
            Order::Show => {}
        }
    }
    /// whether it's done, or couldn't go on
    fn hear(&mut self) {
        let mut ended = None;
        if let Some(rx) = &self.msgs { while let Ok(m) = rx.try_recv() { if let Msg::Ended(w) = m { ended = Some(w); } } }
        if let Some(w) = ended {
            self.stop();
            self.said = Some(match w { Some(w) => (why(w).into(), true), None => (clicks("Done:", COUNT.load(Ordering::Relaxed)), false) });
        }
    }
    fn line(&self) -> (String, Color32) {
        match STATE.load(Ordering::Relaxed) {
            1 if self.run.is_some() => {
                let n = LEFT.load(Ordering::Relaxed);
                (if self.c.fixed { format!("Starts in {n}") } else { format!("Starts in {n}: point where it should click") }, ACCENT)
            }
            2 if self.run.is_some() => (if self.c.kind == Kind::Hold { "Holding the button down".into() } else { clicks("", COUNT.load(Ordering::Relaxed)) }, ACCENT),
            _ => match &self.said {
                Some((t, bad)) => (t.clone(), if *bad { STOP } else { SUB }),
                None => (format!("{}, {}", if self.c.fixed { "Clicks at the place you set" } else { "Clicks where the pointer is" }, pace(self.c.every)), SUB),
            },
        }
    }
}
fn clicks(before: &str, n: u64) -> String { format!("{before} {n} click{}", if n == 1 { "" } else { "s" }).trim().to_string() }
fn pace(every: f64) -> String {
    match engine::pace(every) {
        Pace::ASecond(n) => format!("{n} a second"), Pace::Secs(n) => format!("one every {n} s"),
        Pace::Mins(n) => format!("one every {n} min"), Pace::Hours(n) => format!("one every {n} h"),
    }
}

impl Window {
    /// its key asked of the desktop, or given back: a single key is let go while a number is typed here
    fn key_sync(&mut self, core: &mut Core, ctx: &egui::Context) {
        let Some(way) = self.way else { return };
        let typing = ctx.egui_wants_keyboard_input();
        let want = self.key.clone().filter(|k| !self.keying && !(typing && k.types()));
        if want == self.asked { return; }
        self.held = None;
        self.asked = want;
        if let Some(k) = &self.asked { let c = ctx.clone(); match keys::hold(k, way, self.tell.clone(), move || c.request_repaint()) { Ok(h) => self.held = Some(h), Err(t) => core.said = Some((format!("{}: {t}", k.name()), true)) } }
    }
    /// the keys pressed while one is being set
    fn key_take(&mut self, core: &mut Core, ctx: &egui::Context) {
        let Some(way) = self.way.filter(|_| self.keying) else { return };
        let mut got = None;
        ctx.input_mut(|i| i.events.retain(|e| match e {
            egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                got = got.take().or_else(|| Some((*key, Key::of(*key, *modifiers).or_else(|| Key::of((*physical_key)?, *modifiers)))));
                false
            }
            egui::Event::Key { .. } | egui::Event::Text(_) => false,
            _ => true,
        }));
        let Some((pressed, key)) = got else { return };
        if pressed == egui::Key::Escape { self.keying = false; return; }
        let Some(k) = key else { core.said = Some(("That key can't be used".into(), true)); return };
        self.keying = false;
        self.held = None;
        let c = ctx.clone();
        match keys::hold(&k, way, self.tell.clone(), move || c.request_repaint()) {
            Ok(h) => {
                core.said = Some((format!("{} starts and stops it while Chisel is open{}", k.name(), if k.types() { ". Other apps don't get that key then" } else { "" }), false));
                (self.held, self.asked, self.key) = (Some(h), Some(k.clone()), Some(k));
                keep(core.c, &core.screen, self.key.as_ref());
            }
            // (the one it had is asked for again)
            Err(t) => { core.said = Some((format!("{}: {t}", k.name()), true)); self.asked = None; }
        }
    }
    /// minimise and close, where the desktop draws no title bar; its top moves the window then
    fn own_bar(&self, ui: &mut Ui, top: egui::Rect) {
        let ctx = ui.ctx().clone();
        // (not under its buttons: a press there moved the window and never was a click)
        let hold = top.with_max_x(top.right() - 76.0);
        if ui.interact(hold, ui.scope_id().with("top"), Sense::drag()).drag_started() { ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag); }
        // (niri minimises nothing)
        let mini = std::env::var_os("NIRI_SOCKET").is_none();
        for (i, name) in ["Close", "Minimise"].iter().enumerate().take(1 + mini as usize) {
            let c = egui::pos2(top.right() - 15.0 - 36.0 * i as f32, top.top() + 15.0);
            let r = ui.interact(egui::Rect::from_center_size(c, Vec2::splat(34.0)), ui.scope_id().with(*name), Sense::click());
            let over = ctx.animate_bool(r.id.with("over"), r.hovered());
            let ink = Stroke::new(1.6, TEXT);
            ui.painter().circle_filled(c, 14.0, mix(CARD, LIT, over));
            if i == 0 { for d in [vec2(4.5, 4.5), vec2(4.5, -4.5)] { ui.painter().line_segment([c - d, c + d], ink); } }
            else { ui.painter().line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], ink); }
            if r.on_hover_text(*name).clicked() { ctx.send_viewport_cmd(if i == 0 { egui::ViewportCommand::Close } else { egui::ViewportCommand::Minimized(true) }); }
        }
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let core = self.core.clone();
        let mut core = lock(&core);
        let core = &mut *core;
        core.hear();
        self.key_take(core, &ctx);
        let was = (core.c, core.screen.clone());
        let going = core.run.is_some();
        let bare = self.bare || frame.winit_window().is_some_and(|w| !w.is_decorated());
        egui::CentralPanel::default().frame(Frame::new().fill(GROUND).inner_margin(16)).show(ui, |ui| {
            // (a tiling desktop makes the window as big as it likes: the page stays as it is, in the middle)
            let all = ui.max_rect();
            let page = egui::Rect::from_center_size(all.center(), vec2(all.width().min(SIZE[0] - 32.0), all.height().min(SIZE[1] - 32.0)));
            ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
            // its name, and what it's doing
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
            let name = ui.painter().layout_no_wrap("Chisel".into(), FontId::proportional(20.0), TEXT);
            let x = r.center().x - (name.size().x + 38.0) / 2.0;
            ui.painter().image(self.logo.id(), egui::Rect::from_min_size(egui::pos2(x, r.top()), Vec2::splat(30.0)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            ui.painter().galley(egui::pos2(x + 38.0, r.top() + 15.0 - name.size().y / 2.0), name, TEXT);
            if bare { self.own_bar(ui, r); }
            let (t, col) = core.line();
            ui.painter().text(egui::pos2(r.center().x, r.top() + 44.0), Align2::CENTER_CENTER, t, FontId::proportional(13.0), col);

            // (nothing's changed while it clicks)
            ui.add_enabled_ui(!going, |ui| {
                let c = &mut core.c;
                head(ui, "Click interval", |ui| { ui.checkbox(&mut c.uneven, "Uneven timing").on_hover_text("Each gap a little shorter or longer, as a hand clicks"); });
                card(ui, 32.0, |ui| {
                    ui.horizontal(|ui| {
                        let mut p = c.parts();
                        let mut ch = false;
                        for (v, most, w, t) in p.iter_mut().zip([99, 99, 99, 9999]).zip([(50.0, "hours"), (50.0, "mins"), (50.0, "secs"), (62.0, "milliseconds")]).map(|((v, m), (w, t))| (v, m, w, t)) {
                            ch |= number(ui, v, most, w);
                            ui.label(t);
                        }
                        if ch { c.every = engine::gap_of(p); }
                    });
                });
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    head(ui, "Click options", |_| {});
                    card(ui, 72.0, |ui| {
                        let row = |ui: &mut Ui, t: &str, add: &mut dyn FnMut(&mut Ui)| { ui.horizontal(|ui| { ui.label(t); ui.with_layout(Layout::right_to_left(Align::Center), |ui| add(ui)); }); };
                        row(ui, "Mouse button", &mut |ui| { choice(ui, "button", &mut c.button, &[(0x110, "Left"), (0x112, "Middle"), (0x111, "Right")], 110.0); });
                        row(ui, "Each time", &mut |ui| { choice(ui, "kind", &mut c.kind, &[(Kind::Single, "Click"), (Kind::Double, "Double click"), (Kind::Hold, "Hold down")], 110.0); });
                    });
                    let ui = &mut cols[1];
                    head(ui, "Click repeat", |_| {});
                    card(ui, 72.0, |ui| {
                        ui.add_enabled_ui(c.kind != Kind::Hold, |ui| {
                            if ui.radio(c.after == 0, "Repeat until stopped").clicked() { c.after = 0; }
                            ui.horizontal(|ui| {
                                if ui.radio(c.after > 0, "Stop after").clicked() { c.after = c.times; }
                                let mut n = c.times;
                                if number(ui, &mut n, MOST, 64.0) { c.times = n.max(1); c.after = c.times; }
                                ui.label("clicks");
                            });
                        });
                    });
                });
                head(ui, "Cursor position", |ui| {
                    let all: Vec<(u32, String)> = DELAYS.iter().map(|d| (*d, if *d == 0 { "At once".to_string() } else { format!("{d} s") })).collect();
                    let all: Vec<(u32, &str)> = all.iter().map(|a| (a.0, a.1.as_str())).collect();
                    choice(ui, "delay", &mut c.delay, &all, 84.0);
                    ui.label("Start after");
                });
                card(ui, 32.0, |ui| {
                    ui.horizontal(|ui| {
                        if ui.radio(!c.fixed, "At the pointer").clicked() { c.fixed = false; }
                        let there = !self.screens.is_empty();
                        ui.add_enabled_ui(there, |ui| {
                            let r = ui.radio(c.fixed, "At a place");
                            if r.clicked() { c.fixed = true; }
                            if !there { r.on_disabled_hover_text("This desktop doesn't let a program put the pointer somewhere"); }
                            ComboBox::from_id_salt("screen").width(92.0).selected_text(&core.screen).show_ui(ui, |ui| for (n, _) in &self.screens { ui.selectable_value(&mut core.screen, n.clone(), n); });
                            let size = self.screens.iter().find(|s| s.0 == core.screen).map_or((99_999, 99_999), |s| s.1);
                            for (t, v, most) in [("X", &mut c.at.0, size.0), ("Y", &mut c.at.1, size.1)] {
                                ui.label(t);
                                if ui.add_sized(vec2(54.0, 32.0), DragValue::new(v).range(0..=(most - 1).max(0))).changed() { c.fixed = true; }
                            }
                        });
                    });
                });
            });

            ui.add_space(6.0);
            let k = ctx.animate_bool(ui.scope_id().with("going"), going);
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 8.0) / 2.0, 46.0);
                let with = |t: &str| match &self.key { Some(k) if self.way.is_some() => format!("{t} ({})", k.name()), _ => t.to_string() };
                if big(ui, size, &with("Start"), 1.0 - k, ACCENT, ON_ACCENT) && !going { core.start(from_window(core.c)); ctx.request_repaint(); }
                if big(ui, size, &with(if STATE.load(Ordering::Relaxed) == 1 { "Cancel" } else { "Stop" }), k, STOP, ON_STOP) && going { core.stop(); }
            });
            if self.way.is_some() { ui.horizontal(|ui| {
                let can = self.key.is_some() && !self.keying;
                let w = ui.available_width() - if can { 88.0 } else { 0.0 };
                let t = if self.keying { "Press a key, or keys together… (Esc: never mind)" } else { "Hotkey setting" };
                if ui.add_enabled(!going, Button::new(t).min_size(vec2(w, 34.0))).clicked() { self.keying = !self.keying; core.said = None; }
                if can && ui.add_enabled(!going, Button::new("No key").min_size(vec2(80.0, 34.0))).clicked() { self.key = None; core.said = None; keep(core.c, &core.screen, None); }
            }); } else { ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("A key for it: put this command on a shortcut of your desktop").color(SUB).size(12.5));
                if ui.add(Button::new(RichText::new("chisel toggle").monospace().size(12.5))).on_hover_text("Copy").clicked() { ctx.copy_text("chisel toggle".into()); core.said = Some(("Copied: chisel toggle".into(), false)); }
            }); }
            });
        });
        self.key_sync(core, &ctx);
        if (core.c, &core.screen) != (was.0, &was.1) { keep(core.c, &core.screen, self.key.as_ref()); if core.run.is_none() { core.said = None; } }
        if core.run.is_some() { ctx.request_repaint_after(Duration::from_millis(60)); }
    }
}
impl Drop for Window { fn drop(&mut self) { self.held = None; lock(&self.core).stop(); } }
