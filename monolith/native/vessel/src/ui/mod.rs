//! The look: themes, fonts, and the few widgets Vessel draws its own way.

pub mod app;
pub mod covers;
pub mod dialogs;
pub mod edit;
pub mod menu;
pub mod pics;
pub mod quickrun;
pub mod settings;
pub mod shell;

use crate::store::Settings;
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::f32::consts::PI;

// ---- themes ------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// the window
    pub bg: Color32,
    /// cards and panels on it
    pub surface: Color32,
    /// what is raised: buttons, fields
    pub surface2: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_hover: Color32,
    pub light: bool,
    /// the red of Stop and Remove, the same pointed at, and what is written on it
    pub danger: Color32,
    pub danger_hover: Color32,
    pub on_danger: Color32,
    /// the colours are Monolith's (shell.rs): things are drawn the way its menus are
    pub shell: bool,
    /// the corners follow Monolith's Roundness (`radius` is the shell's own Theme.radius: its
    /// setting times its style's scale, 0 square as Terminal and Concrete); else they are
    /// Vessel's own, and `radius` at shell::ROUND_OWN leaves each as Vessel has always drawn it
    pub round_shell: bool,
    pub radius: f32,
    /// the style's frame round cards, menus and dialogs (Terminal's thin accent line, Concrete's
    /// heavy ink): its width (0: none) and colour
    pub frame: f32,
    pub frame_colour: Color32,
    /// the style's hard shadow (Concrete, Doodle): how far it falls, solid ink (0: a soft one)
    pub hard_shadow: f32,
}

/// about how tall the shell's own rows and buttons are: its Roundness is their corner
const SHELL_ROW: f32 = 40.0;

impl Theme {
    pub fn square(&self) -> bool {
        self.radius < 0.5
    }

    /// how much rounder than Vessel's usual its own corners are (1: as always)
    fn own_k(&self) -> f32 {
        self.radius / shell::ROUND_OWN
    }

    /// a button's, a row's, a field's corner, the thing `h` tall; `own` is what Vessel draws there
    /// by itself. Following the shell it is as round for its height as the shell's rows are: a
    /// pill only where the shell's are (as Strata's)
    pub fn corner(&self, own: f32, h: f32) -> f32 {
        if self.square() {
            0.0
        } else if self.round_shell {
            (self.radius * (h / SHELL_ROW).min(1.0)).max(2.0).min(h / 2.0).min(28.0)
        } else {
            (own * self.own_k()).min(h / 2.0)
        }
    }

    /// a card's (the shell's: Roundness and a little, never a blob)
    pub fn card(&self, own: f32) -> f32 {
        if self.square() {
            0.0
        } else if self.round_shell {
            (self.radius + 6.0).min(28.0)
        } else {
            (own * self.own_k()).min(28.0)
        }
    }

    /// a dialog's, as the shell's menus: Roundness and as much again, up to 12 more
    pub fn panel(&self, own: f32) -> f32 {
        if self.square() {
            0.0
        } else if self.round_shell {
            (self.radius + self.radius.min(12.0)).clamp(4.0, 40.0)
        } else {
            (own * self.own_k()).min(40.0)
        }
    }

    /// what is round by its make (the play button, a progress bar): round whatever the
    /// Roundness, square in a square style
    pub fn pill(&self, h: f32) -> f32 {
        if self.square() { 0.0 } else { h / 2.0 }
    }

    /// a small fixed corner (a tick box's, a badge's): kept as it is, square in a square style
    pub fn small(&self, r: f32) -> f32 {
        if self.square() {
            0.0
        } else if self.round_shell {
            r
        } else {
            r * self.own_k().min(1.6)
        }
    }

    /// a card's edge: the style's frame (Terminal's thin accent line, Concrete's heavy ink), a
    /// faint line in the shell's other styles, Vessel's own border else
    pub fn card_stroke(&self) -> Stroke {
        if self.frame > 0.0 {
            Stroke::new(self.frame, self.frame_colour)
        } else if self.shell {
            Stroke::new(1.0, alpha(self.border, 0.45))
        } else {
            Stroke::new(1.0, self.border)
        }
    }

    /// a button's or a field's edge
    pub fn control_stroke(&self) -> Stroke {
        if self.frame > 0.0 {
            Stroke::new(self.frame.min(2.0), self.frame_colour)
        } else if self.shell {
            Stroke::NONE
        } else {
            Stroke::new(1.0, self.border)
        }
    }

    /// a floating thing's shadow (dialogs, menus): soft, or the style's hard one
    pub fn float_shadow(&self, soft: egui::Shadow) -> egui::Shadow {
        if self.hard_shadow > 0.0 {
            let h = self.hard_shadow.round().clamp(1.0, 12.0) as i8;
            egui::Shadow { offset: [h, h], blur: 0, spread: 0, color: self.text }
        } else {
            soft
        }
    }

    /// the style's hard shadow under a card (Concrete, Doodle): solid ink, down and to the right
    pub fn hard_shadow_under(&self, p: &egui::Painter, rect: Rect, r: f32) {
        if self.hard_shadow > 0.0 {
            p.rect_filled(rect.translate(vec2(self.hard_shadow, self.hard_shadow)), r, self.text);
        }
    }

    /// what is under a cover or a card: the style's hard shadow where it has one, else a soft one
    /// that grows as the thing is lifted (`lift` 0 resting .. 1 pointed at)
    pub fn lift_shadow(&self, p: &egui::Painter, rect: Rect, r: f32, lift: f32) {
        if self.hard_shadow > 0.0 {
            self.hard_shadow_under(p, rect, r);
            return;
        }
        let a = if self.light { 26.0 + 30.0 * lift } else { 70.0 + 60.0 * lift };
        let shadow = egui::Shadow {
            offset: [0, (3.0 + 7.0 * lift).round() as i8],
            blur: (10.0 + 16.0 * lift).round() as u8,
            spread: 0,
            color: Color32::from_black_alpha(a.round() as u8),
        };
        p.add(shadow.as_shape(rect, CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)));
    }
}

pub const THEMES: &[(&str, [&str; 7])] = &[
    ("Midnight", ["#101014", "#18181e", "#22222a", "#2c2c36", "#e8e8ef", "#8a8a99", "#7c8cff"]),
    ("Gold", ["#121216", "#1b1b21", "#24242c", "#30303a", "#e8e8ef", "#8a8a99", "#c9a96e"]),
    ("Tokyo Night", ["#16161e", "#1a1b26", "#24283b", "#2f3549", "#c0caf5", "#7f88b3", "#7aa2f7"]),
    ("Catppuccin", ["#181825", "#1e1e2e", "#313244", "#45475a", "#cdd6f4", "#9399b2", "#cba6f7"]),
    ("Dracula", ["#1e1f29", "#282a36", "#343746", "#44475a", "#f8f8f2", "#9ea1b8", "#bd93f9"]),
    ("Rosé Pine", ["#191724", "#1f1d2e", "#26233a", "#403d52", "#e0def4", "#908caa", "#ebbcba"]),
    ("Nord", ["#2e3440", "#3b4252", "#434c5e", "#4c566a", "#eceff4", "#a7b0c0", "#88c0d0"]),
    ("Gruvbox", ["#1d2021", "#282828", "#32302f", "#45403d", "#ebdbb2", "#a89984", "#fabd2f"]),
    ("Emerald", ["#0e1311", "#151c19", "#1d2622", "#29342f", "#e4efe9", "#86998f", "#4ade80"]),
    ("Crimson", ["#141012", "#1d1619", "#271d21", "#36282e", "#f0e6e9", "#9c8a90", "#f43f5e"]),
    ("OLED", ["#000000", "#0b0b0d", "#151518", "#24242a", "#ededf2", "#85858f", "#e8e8ef"]),
    ("Light", ["#f3f3f6", "#ffffff", "#ececf1", "#d9d9e1", "#1d1d24", "#6b6b78", "#4f5bd5"]),
];

pub const RED: Color32 = Color32::from_rgb(0xe5, 0x53, 0x4b);
pub const RED_HOVER: Color32 = Color32::from_rgb(0xee, 0x6a, 0x62);

/// "#rgb", "#rrggbb" or "#aarrggbb" (Qt's forms)
pub fn parse_color(s: &str) -> Option<Color32> {
    let h = s.trim().strip_prefix('#')?;
    let v = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
    match h.len() {
        3 => Some(Color32::from_rgb(v(0, 1)? * 17, v(1, 1)? * 17, v(2, 1)? * 17)),
        6 => Some(Color32::from_rgb(v(0, 2)?, v(2, 2)?, v(4, 2)?)),
        8 => Some(Color32::from_rgb(v(2, 2)?, v(4, 2)?, v(6, 2)?)),
        _ => None,
    }
}

pub fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// HSL lightness, 0..1 (QColor.lightnessF)
fn lightness(c: Color32) -> f32 {
    let mx = c.r().max(c.g()).max(c.b()) as f32;
    let mn = c.r().min(c.g()).min(c.b()) as f32;
    (mx + mn) / 2.0 / 255.0
}

fn to_hsv(c: Color32) -> (f32, f32, f32) {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

fn from_hsv(h: f32, s: f32, v: f32) -> Color32 {
    let c = v * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let f = |x: f32| ((x + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(r), f(g), f(b))
}

/// QColor.lighter(factor): brighter, then less saturated once it's as bright as it gets
fn lighter(c: Color32, factor: f32) -> Color32 {
    let (h, mut s, mut v) = to_hsv(c);
    v *= factor;
    if v > 1.0 {
        s = (s - (v - 1.0)).max(0.0);
        v = 1.0;
    }
    from_hsv(h, s, v)
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

pub fn theme_named(name: &str, accent: &str) -> Theme {
    let cols = THEMES.iter().find(|(n, _)| *n == name).unwrap_or(&THEMES[0]).1;
    let p = |i: usize| parse_color(cols[i]).unwrap();
    let acc = if accent.is_empty() { None } else { parse_color(accent) }.unwrap_or(p(6));
    Theme {
        bg: p(0),
        surface: p(1),
        surface2: p(2),
        border: p(3),
        text: p(4),
        muted: p(5),
        accent: acc,
        on_accent: if lightness(acc) > 0.55 { Color32::from_rgb(0x11, 0x11, 0x16) } else { Color32::WHITE },
        accent_hover: if lightness(acc) < 0.8 { lighter(acc, 1.12) } else { lighter(acc, 1.0 / 1.08) },
        light: lightness(p(0)) > 0.5,
        danger: RED,
        danger_hover: RED_HOVER,
        on_danger: Color32::WHITE,
        shell: false,
        round_shell: false,
        radius: shell::ROUND_OWN,
        frame: 0.0,
        frame_colour: Color32::TRANSPARENT,
        hard_shadow: 0.0,
    }
}

/// what Vessel is drawn with now: Monolith's look where it is followed, else the theme picked
pub fn current_look(s: &Settings) -> shell::Look {
    shell::load(s)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// the egui style of a theme
pub fn apply_theme(ctx: &egui::Context, t: &Theme) {
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    let mut v = if t.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    // (buttons and fields, 30 tall; menus and windows rounder, around what is in them)
    let r = CornerRadius::same(t.corner(9.0, 30.0).round() as u8);
    v.panel_fill = t.bg;
    v.hyperlink_color = t.accent;
    v.weak_text_color = Some(t.muted);
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.window_corner_radius = CornerRadius::same(t.panel(14.0).round() as u8);
    v.window_shadow = t.float_shadow(egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.shell && t.light { 40 } else { 90 }) });
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.shell && t.light { 30 } else { 70 }) };
    // (the style's hard shadow: solid ink, down and to the right, as the shell's menus have)
    if t.hard_shadow > 0.0 {
        let h = t.hard_shadow.round().clamp(1.0, 12.0) as i8;
        v.popup_shadow = egui::Shadow { offset: [h / 2 + 1, h / 2 + 1], blur: 0, spread: 0, color: t.text };
    }
    if t.shell {
        // (as the shell's menus, the way Strata has them: floating things are the panels' colour
        // with the style's frame, what is raised has no edge of its own unless the style frames it)
        v.window_fill = t.bg;
        v.extreme_bg_color = t.surface2;
        v.text_edit_bg_color = Some(t.surface2);
        v.faint_bg_color = t.bg;
        v.code_bg_color = t.surface2;
        v.window_stroke = if t.frame > 0.0 { Stroke::new(t.frame, t.frame_colour) } else { Stroke::new(1.0, t.border) };
        v.menu_corner_radius = CornerRadius::same(if t.square() { 0 } else { r.nw.saturating_add(6) });
        v.override_text_color = Some(t.text);
        v.selection.bg_fill = alpha(t.accent, 0.38);
        let w = &mut v.widgets;
        for (wv, fill, stroke) in [
            (&mut w.noninteractive, t.bg, t.border),
            (&mut w.inactive, t.surface2, Color32::TRANSPARENT),
            (&mut w.hovered, shell::mix(t.surface2, t.text, 0.08), Color32::TRANSPARENT),
            (&mut w.active, shell::mix(t.surface2, t.accent, 0.3), t.accent),
            (&mut w.open, shell::mix(t.surface2, t.text, 0.08), Color32::TRANSPARENT),
        ] {
            wv.bg_fill = fill;
            wv.weak_bg_fill = fill;
            wv.bg_stroke = Stroke::new(1.0, stroke);
            wv.fg_stroke = Stroke::new(1.2, t.text);
            wv.corner_radius = r;
            wv.expansion = 0.0;
        }
        w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
        // (a style with frame lines frames its buttons and fields too)
        if t.frame > 0.0 {
            let line = t.control_stroke();
            w.inactive.bg_stroke = line;
            w.hovered.bg_stroke = line;
            w.open.bg_stroke = line;
        }
    } else {
        v.window_fill = t.surface;
        v.extreme_bg_color = t.surface;
        v.text_edit_bg_color = Some(t.surface);
        v.faint_bg_color = t.surface2;
        v.code_bg_color = t.surface2;
        v.window_stroke = Stroke::new(1.0, t.border);
        v.menu_corner_radius = CornerRadius::same(t.corner(10.0, 40.0).round() as u8);
        v.selection.bg_fill = alpha(t.accent, 0.45);
        let w = &mut v.widgets;
        for (wv, fill, stroke) in [
            (&mut w.noninteractive, t.surface, t.border),
            (&mut w.inactive, t.surface2, t.border),
            (&mut w.hovered, t.surface2, alpha(t.accent, 0.35)),
            (&mut w.active, t.surface2, t.accent),
            (&mut w.open, t.surface2, t.accent),
        ] {
            wv.bg_fill = fill;
            wv.weak_bg_fill = t.surface;
            wv.bg_stroke = Stroke::new(1.0, stroke);
            wv.fg_stroke = Stroke::new(1.5, t.text);
            wv.corner_radius = r;
            wv.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    }
    // (in Monolith's look: the hand over a button, as over the shell's own)
    if t.shell {
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    }
    style.visuals = v;
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size = vec2(40.0, 30.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.combo_height = 320.0;
    // (Monolith's No animations: menus, windows, checkboxes and scrolling are there at once)
    if still() {
        style.animation_time = 0.0;
        style.scroll_animation = egui::style::ScrollAnimation::none();
    } else {
        let usual = egui::Style::default();
        (style.animation_time, style.scroll_animation) = (usual.animation_time, usual.scroll_animation);
    }
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 8.0;
    style.text_styles.insert(egui::TextStyle::Body, body(13.5));
    style.text_styles.insert(egui::TextStyle::Button, body(13.5));
    style.text_styles.insert(egui::TextStyle::Small, body(11.0));
    style.text_styles.insert(egui::TextStyle::Heading, bold(15.0));
    style.text_styles.insert(egui::TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace));
    style.interaction.tooltip_delay = 0.5;
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style);
}

// ---- fonts: the desktop's own (fontconfig), with fallbacks for the symbols the buttons use --------

fn fc_match(pattern: &str) -> Option<(String, u32)> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}|%{index}", pattern]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let (file, index) = s.split_once('|')?;
    (!file.is_empty() && crate::util::isfile(file)).then(|| (file.to_string(), index.trim().parse().unwrap_or(0)))
}

/// a family's own face (fc-match always answers with something: only when that is the family
/// that came back), as Strata asks for the shell's font
fn fc_family(family: &str, more: &str) -> Option<(String, u32)> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{family}|%{file}|%{index}", &format!("{family}{more}")]).stderr(std::process::Stdio::null()).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let mut it = s.splitn(3, '|');
    let (fam, file, index) = (it.next()?, it.next()?, it.next()?);
    let ours = fam.to_lowercase().split(',').any(|f| f.trim() == family.to_lowercase());
    (ours && crate::util::isfile(file)).then(|| (file.to_string(), index.trim().parse().unwrap_or(0)))
}

/// The fonts: `family` first when it is installed (Monolith's font, where its look is followed;
/// "": none), then the desktop's own sans
pub fn install_fonts(ctx: &egui::Context, family: &str) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |fonts: &mut egui::FontDefinitions, key: &str, found: Option<(String, u32)>| -> bool {
        let Some((file, index)) = found else { return false };
        let Ok(bytes) = std::fs::read(&file) else { return false };
        let blob: egui::epaint::text::Blob = std::sync::Arc::new(bytes);
        fonts.font_data.insert(key.to_string(), std::sync::Arc::new(egui::FontData::from_blob(blob, index)));
        true
    };
    let mut fallbacks = Vec::new();
    // symbols in buttons and badges: ⟳ ⚙ ▦ ☰ ⋯ ⬆ ★ ▶ ■ 🔒 ✓ ▾
    let mut seen_files = Vec::new();
    for cp in ["27f3", "2699", "25a6", "2630", "22ef", "2b06", "2605", "25b6", "25a0", "1f512", "2713", "25be"] {
        if let Some(found) = fc_match(&format!("sans-serif:charset={cp}")) {
            if !seen_files.contains(&found.0) {
                seen_files.push(found.0.clone());
                let key = format!("sym-{cp}");
                if add(&mut fonts, &key, Some(found)) {
                    fallbacks.push(key);
                }
            }
        }
    }
    // (the shell's font, and its bold; a family with no bold face is drawn in its regular one)
    let family = family.trim();
    let has_own = !family.is_empty() && add(&mut fonts, "theme", fc_family(family, ""));
    let has_own_bold = has_own && add(&mut fonts, "theme-bold", fc_family(family, ":weight=bold"));
    let has_sans = add(&mut fonts, "sans", fc_match("sans-serif"));
    let has_bold = add(&mut fonts, "sans-bold", fc_match("sans-serif:weight=bold"));
    let has_mono = add(&mut fonts, "mono", fc_match("monospace"));
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = Vec::new();
    if has_own {
        prop.push("theme".to_string());
    }
    if has_sans {
        prop.push("sans".to_string());
    }
    prop.extend(fallbacks.iter().cloned());
    prop.extend(defaults.iter().cloned());
    let mut boldf = Vec::new();
    if has_own_bold {
        boldf.push("theme-bold".to_string());
    }
    if has_bold && !(has_own && !has_own_bold) {
        boldf.push("sans-bold".to_string());
    }
    boldf.extend(prop.iter().cloned());
    let mut mono = Vec::new();
    if has_mono {
        mono.push("mono".to_string());
    }
    mono.extend(fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    mono.extend(fallbacks);
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("bold".into()), boldf);
    fonts.families.insert(FontFamily::Monospace, mono);
    ctx.set_fonts(fonts);
}

// ---- widgets -----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Normal,
    Primary,
    Stop,
    Round,
    RoundStop,
    Seg(bool),
    Tool,
    Update,
}

/// a button drawn like the Qt Vessel's: rounded, the accent for the main action
pub struct Btn {
    text: String,
    kind: Kind,
    min_width: f32,
    enabled: bool,
    tip: Option<String>,
    spin: Option<f64>,
    size: f32,
}

impl Btn {
    pub fn new(text: impl Into<String>) -> Self {
        Btn { text: text.into(), kind: Kind::Normal, min_width: 0.0, enabled: true, tip: None, spin: None, size: 13.5 }
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn primary(self) -> Self {
        self.kind(Kind::Primary)
    }
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn tip(mut self, t: impl Into<String>) -> Self {
        self.tip = Some(t.into());
        self
    }
    /// a turning ring before the text (loading)
    pub fn spin(mut self, time: f64) -> Self {
        self.spin = Some(time);
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }

    pub fn show(self, ui: &mut Ui, t: &Theme) -> Response {
        let strong = matches!(self.kind, Kind::Primary | Kind::Stop | Kind::Update);
        let font = if strong { bold(self.size) } else { body(self.size) };
        let round = matches!(self.kind, Kind::Round | Kind::RoundStop);
        let galley = ui.painter().layout_no_wrap(self.text.clone(), font.clone(), Color32::WHITE);
        let pad = match self.kind {
            Kind::Tool => vec2(8.0, 4.0),
            Kind::Update => vec2(12.0, 5.0),
            Kind::Seg(_) => vec2(14.0, 6.0),
            _ => vec2(14.0, 7.0),
        };
        let spin_w = if self.spin.is_some() && !round { 21.0 } else { 0.0 };
        let mut size = galley.size() + pad * 2.0 + vec2(spin_w, 0.0);
        size.x = size.x.max(self.min_width);
        size.y = size.y.max(if matches!(self.kind, Kind::Tool) { 28.0 } else { 30.0 });
        if round {
            size = vec2(38.0, 38.0);
        }
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, mut resp) = ui.allocate_exact_size(size, sense);
        let (enabled, name) = (self.enabled, self.tip.clone().filter(|_| self.text.chars().count() <= 2).unwrap_or_else(|| self.text.clone()));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
        let hovered = self.enabled && resp.hovered();
        if hovered {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let h = rect.height();
            let none = Stroke::NONE;
            // (in Monolith's look: raised things have no edge unless the style frames them, the
            // one picked of a few is tinted with the accent, as the shell's and Strata's are)
            let (fill, stroke, fg, radius) = match self.kind {
                Kind::Normal if t.shell => (
                    if hovered { shell::mix(t.surface2, t.text, 0.10) } else { t.surface2 },
                    t.control_stroke(),
                    if self.enabled { t.text } else { t.muted },
                    t.corner(9.0, h),
                ),
                Kind::Normal => (
                    if hovered { alpha(t.accent, 0.10) } else { t.surface2 },
                    Stroke::new(1.0, if hovered { alpha(t.accent, 0.35) } else { t.border }),
                    if self.enabled { t.text } else { t.muted },
                    t.corner(9.0, h),
                ),
                Kind::Primary | Kind::Update => (
                    if !self.enabled { alpha(t.accent, 0.5) } else if hovered { t.accent_hover } else { t.accent },
                    none, t.on_accent, t.corner(9.0, h)),
                Kind::Stop => (if hovered { t.danger_hover } else { t.danger }, none, t.on_danger, t.corner(9.0, h)),
                Kind::Round => (if hovered { t.accent_hover } else { t.accent }, none, t.on_accent, t.pill(h)),
                Kind::RoundStop => (if hovered { t.danger_hover } else { t.danger }, none, t.on_danger, t.pill(h)),
                Kind::Seg(on) if t.shell => (
                    if on { alpha(t.accent, if t.light { 0.24 } else { 0.34 }) } else { Color32::TRANSPARENT },
                    none,
                    if on || hovered { t.text } else { t.muted },
                    t.corner(8.0, h),
                ),
                Kind::Seg(on) => (
                    if on { t.surface2 } else { Color32::TRANSPARENT },
                    Stroke::new(1.0, if on { t.border } else { Color32::TRANSPARENT }),
                    if on || hovered { t.text } else { t.muted },
                    t.corner(8.0, h),
                ),
                Kind::Tool => (if !hovered { Color32::TRANSPARENT } else if t.shell { alpha(t.text, 0.09) } else { t.surface2 }, none,
                               if hovered { t.text } else { t.muted }, t.corner(8.0, h)),
            };
            p.rect(rect, radius, fill, stroke, StrokeKind::Inside);
            let galley = ui.painter().layout_no_wrap(self.text, font, fg);
            let content_w = galley.size().x + spin_w;
            let mut x = rect.center().x - content_w / 2.0;
            if let Some(time) = self.spin {
                let side = if round { 16.0 } else { 15.0 };
                let c = if round { rect.center() } else { pos2(x + side / 2.0, rect.center().y) };
                ring(p, c, side, if still() { 0.0 } else { (time * 300.0) as f32 % 360.0 }, 110.0, fg, false);
                x += spin_w;
            }
            if !(round && self.spin.is_some()) {
                p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
            }
        }
        match self.tip {
            Some(tip) => resp.on_hover_text(tip),
            None => resp,
        }
    }
}

/// a row of exclusive buttons in a box: the key clicked, if one was
pub fn segments(ui: &mut Ui, t: &Theme, options: &[(&str, String)], current: &str) -> Option<String> {
    let mut picked = None;
    // (the box round them: 36 tall with a row of buttons in it)
    let (fill, stroke) = if t.shell { (shell::mix(t.bg, t.text, 0.07), t.control_stroke()) } else { (t.surface, Stroke::new(1.0, t.border)) };
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(t.corner(10.0, 36.0))
        .inner_margin(3)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (key, text) in options {
                    if Btn::new(text.clone()).kind(Kind::Seg(*key == current)).show(ui, t).clicked() {
                        picked = Some(key.to_string());
                    }
                }
            });
        });
    picked
}

pub fn badge(ui: &mut Ui, t: &Theme, text: &str, bg: Color32, fg: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), body(11.0), fg);
    let size = galley.size() + vec2(16.0, 4.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, t.corner(7.0, size.y), bg);
    ui.painter().galley(rect.min + vec2(8.0, 2.0), galley, fg);
    resp
}

/// a badge's own colour, made to read on the theme: on Monolith's light colours the pale inks
/// Vessel has for its dark themes are darkened
fn badge_ink(t: &Theme, c: Color32) -> Color32 {
    if t.shell && t.light { shell::mix(c, Color32::BLACK, 0.55) } else { c }
}

pub fn badge_plain(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    badge(ui, t, text, t.surface2, t.muted)
}
pub fn badge_accent(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    badge(ui, t, text, alpha(t.accent, 0.16), t.accent)
}
pub fn badge_nsfw(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    badge(ui, t, text, Color32::from_rgba_unmultiplied(224, 108, 180, 41), badge_ink(t, Color32::from_rgb(0xee, 0x93, 0xc8)))
}
/// on a cover: its own dark plate under it, so it reads on any picture
pub fn badge_run(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    badge(ui, t, text, Color32::from_rgba_unmultiplied(120, 200, 140, 41), badge_ink(t, Color32::from_rgb(0x79, 0xd4, 0x94)))
}

/// a check box: the accent when ticked
pub fn check(ui: &mut Ui, t: &Theme, value: &mut bool, text: &str, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), body(13.5), if enabled { t.text } else { t.muted });
    let size = vec2(16.0 + 8.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, mut resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let v = *value;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, v, text));
    let boxr = Rect::from_center_size(pos2(rect.min.x + 8.0, rect.center().y), vec2(16.0, 16.0));
    let p = ui.painter();
    if *value {
        p.rect(boxr, t.small(5.0), if enabled { t.accent } else { alpha(t.accent, 0.5) }, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        let pts = vec![pos2(boxr.min.x + 4.0, boxr.center().y + 0.5), pos2(boxr.min.x + 7.0, boxr.max.y - 4.5),
                       pos2(boxr.max.x - 3.5, boxr.min.y + 4.5)];
        p.add(egui::Shape::line(pts, Stroke::new(1.8, t.on_accent)));
    } else {
        let border = if enabled && resp.hovered() { alpha(t.accent, 0.6) } else if t.frame > 0.0 { t.frame_colour } else if t.shell { shell::mix(t.border, t.text, 0.25) } else { t.border };
        p.rect(boxr, t.small(5.0), if t.shell { t.surface2 } else { t.surface }, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    p.galley(pos2(boxr.max.x + 8.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    if enabled && resp.hovered() {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp
}

/// a number picked along a line, none at the left: dragged, clicked, or the arrow keys; what it is
/// now said at the right (as Strata's)
pub fn slide(ui: &mut Ui, t: &Theme, id: egui::Id, title: &str, v: &mut f32, max: f32, said: &str) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let (said_w, grip) = (110.0, 18.0);
    let reach = Rect::from_min_max(rect.min, pos2(rect.right() - said_w, rect.bottom()));
    let track = Rect::from_min_max(pos2(reach.left() + grip / 2.0, rect.center().y - 3.0), pos2(reach.right() - grip / 2.0, rect.center().y + 3.0));
    let resp = ui.interact(reach, id, Sense::click_and_drag());
    let was = *v;
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on()) {
        *v = (((p.x - track.left()) / track.width()).clamp(0.0, 1.0) * max).round();
    }
    if resp.has_focus() {
        let step = ui.input(|i| i.key_pressed(egui::Key::ArrowRight) as i32 - i.key_pressed(egui::Key::ArrowLeft) as i32) as f32;
        *v = (*v + step).clamp(0.0, max);
    }
    let now = *v;
    resp.widget_info(|| egui::WidgetInfo::slider(true, now as f64, title));
    let x = egui::lerp(track.left()..=track.right(), (now / max).clamp(0.0, 1.0));
    let p = ui.painter();
    p.rect_filled(track, t.pill(track.height()), shell::mix(t.surface, t.text, if t.light { 0.22 } else { 0.18 }));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), t.pill(track.height()), t.accent);
    let knob = Rect::from_center_size(pos2(x, track.center().y), vec2(grip, grip));
    if resp.hovered() || resp.is_pointer_button_down_on() || resp.has_focus() {
        p.rect_filled(knob.expand(5.0), t.pill(grip + 10.0), alpha(t.accent, 0.18));
    }
    p.rect(knob, t.pill(grip), t.accent, Stroke::new(2.0, t.surface), StrokeKind::Inside);
    p.text(pos2(rect.right(), rect.center().y), Align2::RIGHT_CENTER, said, body(13.0), t.muted);
    *v != was
}

pub use shell::still;

/// how long an easing takes here: `secs`, or nothing with Monolith's No animations
pub fn takes(secs: f32) -> f32 { if still() { 0.0 } else { secs } }

/// a wheel's notch in pieces egui doesn't smooth (it eases anything 8 points or longer), with No
/// animations: the page is where it goes to at once
pub fn wheel_at_once(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !still() { return; }
    let line = ctx.options(|o| o.input_options.line_scroll_speed);
    let old = std::mem::take(&mut raw.events);
    for e in old {
        let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, phase, source, modifiers } = e else { raw.events.push(e); continue };
        let all = delta * line;
        let n = (all.length() / 6.0).ceil().clamp(1.0, 200.0);
        for _ in 0..n as usize {
            raw.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: all / n, phase, source, modifiers });
        }
    }
}

/// a thin progress bar; None runs back and forth (busy, no amount known)
pub fn progress(ui: &mut Ui, t: &Theme, frac: Option<f32>, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
    let p = ui.painter();
    let r = t.pill(10.0);
    p.rect_filled(rect, r, t.surface2);
    match frac {
        Some(f) => {
            let w = rect.width() * f.clamp(0.0, 1.0);
            if w > 0.5 {
                p.rect_filled(Rect::from_min_size(rect.min, vec2(w.max(10.0).min(rect.width()), rect.height())), r, t.accent);
            }
        }
        None => {
            // (No animations: in the middle, still)
            let time = if still() { 0.0 } else { ui.input(|i| i.time) as f32 };
            let chunk = rect.width() * 0.3;
            let x = ((time * 0.8).sin() * 0.5 + 0.5) * (rect.width() - chunk);
            p.rect_filled(Rect::from_min_size(pos2(rect.min.x + x, rect.min.y), vec2(chunk, rect.height())), r, t.accent);
            if !still() {
                ui.ctx().request_repaint();
            }
        }
    }
    resp
}

/// a loading ring: a faint full circle and a bright arc `span` degrees long, turned to `angle`; `full` closes it
pub fn ring(p: &egui::Painter, center: egui::Pos2, size: f32, angle: f32, span: f32, color: Color32, full: bool) {
    let w = (size / 9.0).max(2.0);
    let r = (size - w) / 2.0 - 0.5;
    p.circle_stroke(center, r, Stroke::new(w, alpha(color, 0.18)));
    if full {
        p.circle_stroke(center, r, Stroke::new(w, color));
        return;
    }
    arc(p, center, r, angle, span, Stroke::new(w, color));
}

/// an arc with round ends, clockwise from `start` degrees (0 = three o'clock)
pub fn arc(p: &egui::Painter, center: egui::Pos2, r: f32, start: f32, span: f32, stroke: Stroke) {
    let n = ((span / 6.0).ceil() as usize).max(2);
    let pts: Vec<egui::Pos2> = (0..=n)
        .map(|i| {
            let a = (start + span * i as f32 / n as f32) * PI / 180.0;
            pos2(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    p.circle_filled(pts[0], stroke.width / 2.0, stroke.color);
    p.circle_filled(*pts.last().unwrap(), stroke.width / 2.0, stroke.color);
    p.add(egui::Shape::line(pts, stroke));
}

/// text cut short with … to fit `width`
pub fn elided(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    ui.painter().layout_job(job)
}

/// a one-line label shortened with … (a tooltip shows all of it)
pub fn elided_label(ui: &mut Ui, text: &str, font: FontId, color: Color32, width: f32) -> Response {
    let g = elided(ui, text, font, color, width);
    let cut = g.elided;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    ui.painter().galley(rect.min, g, color);
    if cut { resp.on_hover_text(text) } else { resp }
}

pub fn label(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(color)).selectable(false))
}

pub fn muted(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    label(ui, text, body(13.0), t.muted)
}

pub fn muted_wrap(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(body(13.0)).color(t.muted)).wrap().selectable(false))
}

pub fn h2(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    label(ui, text, bold(15.0), t.text)
}

/// a panel: the surface with a border, rounded (a card, in Monolith's look: its style's frame
/// line and hard shadow)
pub fn panel_frame(t: &Theme) -> egui::Frame {
    let f = egui::Frame::new().fill(t.surface).stroke(t.card_stroke()).corner_radius(t.card(14.0)).inner_margin(egui::Margin::symmetric(16, 14));
    if t.hard_shadow > 0.0 { f.shadow(t.float_shadow(egui::Shadow::NONE)) } else { f }
}

/// a window over the main one (Edit, Settings, a question, the covers): `own` is how Vessel
/// frames it by itself. In Monolith's look it is the window's own colour with the style's frame
/// and shadow, rounder than what is in it, as the shell's menus and Strata's dialogs are
pub fn float_frame(t: &Theme, ctx: &egui::Context, own: egui::Frame) -> egui::Frame {
    if !t.shell {
        return own;
    }
    let edge = if t.frame > 0.0 { t.card_stroke() } else { Stroke::new(1.0, alpha(t.border, 0.8)) };
    egui::Frame::new().fill(t.bg).stroke(edge).corner_radius(t.panel(14.0)).inner_margin(own.inner_margin)
        .shadow(ctx.global_style().visuals.window_shadow)
}

/// The window's background: the shell's style painted as the shell paints its menus' (its
/// material, Cyberpunk's lines, Aero's gloss…: skin), else the plain fill. `clear`: the window
/// itself is see-through (main.rs), so the shell's Panel opacity shows what is behind it; on a
/// window that isn't, the colour goes under
pub fn paint_background(ui: &Ui, t: &Theme, src: Option<&crate::skin::Source>, skin: &mut crate::skin::Skin, rect: Rect, clear: bool) {
    let see = src.is_some_and(|s| s.fill.a() < 255);
    if !(see && clear) {
        ui.painter().rect_filled(rect, 0.0, t.bg);
    }
    let Some(src) = src else { return };
    let ppp = ui.ctx().pixels_per_point();
    match skin.background(ui.ctx(), src, rect.width(), rect.height(), ppp) {
        Some(tex) => {
            ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None if see && clear => {
            ui.painter().rect_filled(rect, 0.0, src.fill);
        }
        None => {}
    }
}

/// a row of buttons and notes in a form: in Monolith's look it goes on to a second line where the
/// shell's font is wider than Vessel's own (Vessel's own look: one line, as always)
pub fn flow<R>(ui: &mut Ui, t: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    if t.shell {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui)
        }).inner
    } else {
        ui.horizontal(add).inner
    }
}

/// a text field
pub fn field<'a>(text: &'a mut String, hint: &str) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text).hint_text(hint).margin(egui::Margin::symmetric(10, 6))
}

#[cfg(test)]
mod field_tests {
    use super::*;
    use egui_kittest::Harness;

    /// a long text's cursor stays in sight wherever it's put, in every way a field is laid out
    #[test]
    fn a_long_text_follows_its_cursor() {
        use egui::{Align, Layout, text::{CCursor, CCursorRange}};
        for (what, layout) in [("a column", Layout::top_down(Align::Min)), ("from the right", Layout::right_to_left(Align::Center)), ("centred", Layout::top_down(Align::Center))] {
            let seen = std::rc::Rc::new(std::cell::Cell::new((0.0f32, 0.0f32, 0.0f32)));
            let at = std::rc::Rc::new(std::cell::Cell::new(0usize));
            let (s, a) = (seen.clone(), at.clone());
            let mut text = "/mnt/somewhere/a folder with a long name/and one more in it/".repeat(3);
            let n = text.chars().count();
            let mut h = Harness::builder().with_accessibility_check(false).with_size(vec2(300.0, 60.0)).build_ui(move |ui| {
                ui.with_layout(layout, |ui| {
                    let id = egui::Id::unique("long");
                    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(a.get()))));
                    st.store(ui.ctx(), id);
                    ui.memory_mut(|m| m.request_focus(id));
                    let out = field(&mut text, "").id(id).desired_width(200.0).show(ui);
                    let x = out.galley_pos.x - out.galley.rect.left() + out.galley.pos_from_cursor(CCursor::new(a.get())).min.x;
                    s.set((x, out.text_clip_rect.left(), out.text_clip_rect.right()));
                });
            });
            for to in [0, n / 4, n / 2, n * 3 / 4, n, n / 3, 0] {
                at.set(to);
                (0..3).for_each(|_| h.step());
                let (x, l, r) = seen.get();
                assert!(x >= l - 1.5 && x <= r + 1.5, "{what}: the cursor at {to} of {n} is at {x}, the field from {l} to {r}");
            }
        }
    }
}

/// a magnifying glass, `size` tall, centred on `c` (drawn, so it needs no font of its own)
pub fn search_glyph(p: &egui::Painter, c: egui::Pos2, size: f32, color: Color32) {
    let r = size * 0.32;
    let o = c + vec2(-size * 0.08, -size * 0.08);
    let w = (size / 9.0).max(1.4);
    p.circle_stroke(o, r, Stroke::new(w, color));
    let d = std::f32::consts::FRAC_1_SQRT_2;
    let from = o + vec2(r * d, r * d);
    p.line_segment([from, from + vec2(size * 0.26, size * 0.26)], Stroke::new(w * 1.15, color));
}

/// a form row: the label right-aligned in a column `label_w` wide, then the contents (the label is centred
/// on the row's height, measured the frame before); with `label_w` 0 the label goes above them
pub fn form_row<R>(ui: &mut Ui, t: &Theme, label_w: f32, text: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if label_w <= 0.0 {
        // (a narrow window: the label above, so the row has all the width there is)
        return ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if !text.is_empty() {
                label(ui, text, body(12.5), t.muted);
            }
            add(ui)
        }).inner;
    }
    let id = ui.next_auto_id().with("form-row");
    let h: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(30.0);
    let (out, used) = ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(label_w, h.max(30.0)), Sense::hover());
        if !text.is_empty() {
            let y = rect.min.y + h.min(40.0).max(30.0) / 2.0;
            let wide = ui.painter().layout_no_wrap(text.to_string(), body(13.5), t.text).size().x;
            if wide <= label_w {
                ui.painter().text(pos2(rect.max.x, y), Align2::RIGHT_CENTER, text, body(13.5), t.text);
            } else {
                // (a wider font than Vessel's own, Monolith's: the label on two lines, smaller)
                let mut job = egui::text::LayoutJob::simple(text.to_string(), body(12.0), t.text, label_w);
                job.halign = egui::Align::RIGHT;
                job.wrap.max_rows = 2;
                job.wrap.overflow_character = Some('…');
                let g = ui.painter().layout_job(job);
                let top = (y - g.size().y / 2.0).max(rect.min.y);
                ui.painter().galley(pos2(rect.max.x, top), g, t.text);
            }
        }
        ui.add_space(4.0);
        let r = ui.vertical(|ui| add(ui));
        (r.inner, r.response.rect.height())
    })
    .inner;
    ui.data_mut(|d| d.insert_temp(id, used));
    out
}
