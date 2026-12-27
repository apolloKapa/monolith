//! Monolith's colours as the shell shows them (your style or colour theme included): the shell
//! writes them to ~/.local/state/monolith/shell-palette.json; read again whenever that changes.

use std::time::SystemTime;

use tiny_skia::Color;

use crate::draw::c;

#[derive(Clone)]
pub struct Colors {
    pub panel: Color,   // a panel's glass tint
    pub edge: Color,    // a panel's thin edge
    pub soft: Color,    // a card or a tile on a panel
    pub softer: Color,  // the same, hovered or held
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub accent: Color,
    pub ink: Color,     // text on the accent
    pub text_hex: String,
    /// every colour role of the palette (Material's names: "primary_container" …)
    pub roles: std::collections::HashMap<String, (u8, u8, u8)>,
    /// the shell's own fills (frame: the bars and island; card: the hub, popups), opaque, and how
    /// see-through panels are
    pub frame: (u8, u8, u8),
    pub card: (u8, u8, u8),
    pub see: f32,
    /// thin lines (dividers, a list's rail, a tooltip's edge): Theme.hairline
    pub hair: Color,
}

impl Colors {
    /// only the colours are others (not how see-through things are: a slider, followed at once)
    pub fn other_colours(&self, b: &Colors) -> bool {
        self.see == b.see && (self.frame != b.frame || self.card != b.card || self.text_hex != b.text_hex || self.accent != b.accent || self.hair != b.hair || self.roles != b.roles)
    }
    /// `k` of the way from these to `b`
    pub fn towards(&self, b: &Colors, k: f32) -> Colors {
        let l = |a: Color, b: Color| crate::draw::lerp(a, b, k);
        let text = mix((of(self.text.red()), of(self.text.green()), of(self.text.blue())), (of(b.text.red()), of(b.text.green()), of(b.text.blue())), k);
        Colors {
            panel: l(self.panel, b.panel), edge: l(self.edge, b.edge), soft: l(self.soft, b.soft), softer: l(self.softer, b.softer), text: l(self.text, b.text), dim: l(self.dim, b.dim),
            faint: l(self.faint, b.faint), accent: l(self.accent, b.accent), ink: l(self.ink, b.ink), hair: l(self.hair, b.hair), text_hex: format!("#{:02x}{:02x}{:02x}", text.0, text.1, text.2),
            frame: mix(self.frame, b.frame, k), card: mix(self.card, b.card, k), see: b.see,
            roles: b.roles.iter().map(|(n, c)| (n.clone(), self.roles.get(n).map_or(*c, |a| mix(*a, *c, k)))).collect(),
        }
    }
    /// the bars' and island's fill at the panel opacity
    pub fn frame(&self) -> Color { c(self.frame.0, self.frame.1, self.frame.2, (self.see * 255.0).round() as u8) }
    /// the hub's and popups' card at the panel opacity
    /// a drop-down's fill: the bar's (frame) colour, or with Menus → Hanging from the bar →
    /// Darker a shade darker under a solid or full bar, as if it hung from behind it
    pub fn drop_fill(&self) -> Color {
        let f = self.frame();
        let v = crate::settings::current();
        let hangs = matches!(v["bar"]["style"].as_str().unwrap_or("island"), "solid" | "fill");
        if hangs && v["menus"]["hangLook"].as_str() == Some("under") {
            Color::from_rgba(f.red() * 0.72, f.green() * 0.72, f.blue() * 0.72, f.alpha()).unwrap_or(f)
        } else { f }
    }
    pub fn card(&self) -> Color { c(self.card.0, self.card.1, self.card.2, (self.see * 255.0).round() as u8) }
    /// a role's colour at `a` (0–1), else `d`
    pub fn m(&self, name: &str, d: (u8, u8, u8), a: f32) -> Color {
        let (r, g, b) = self.roles.get(name).copied().unwrap_or(d);
        // (danger stays red: a black and white theme's error colour is a grey, and Remove, Close,
        // End task… looked greyed out, as if they couldn't be pressed)
        let (r, g, b) = if name == "error" { reddened((r, g, b)) } else { (r, g, b) };
        c(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// a colour with next to no colour in it (a grey) made a red as light as it; any other kept
fn reddened((r, g, b): (u8, u8, u8)) -> (u8, u8, u8) {
    let (mx, mn) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
    if mx - mn > 40.0 { return (r, g, b); }
    // (its lightness, kept where a red still reads as red on dark or light)
    let l = ((mx + mn) / 2.0 / 255.0).clamp(0.42, 0.78);
    let sat = 0.85f32;
    let q = if l < 0.5 { l * (1.0 + sat) } else { l + sat - l * sat };
    let p = 2.0 * l - q;
    let ch = |t: f32| { let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t } else if t < 0.5 { q } else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 } else { p };
        (v * 255.0).round() as u8 };
    (ch(1.0 / 3.0), ch(0.0), ch(-1.0 / 3.0))
}

#[cfg(test)]
mod danger_tests {
    /// colours on their way: from the old ones, through the middle, to exactly the new ones
    #[test]
    fn colours_go_from_the_old_to_the_new() {
        let (mut a, mut b) = (super::load(), super::load());
        assert!(!a.other_colours(&b));
        (a.frame, b.frame) = ((0, 0, 0), (200, 100, 50));
        (a.text, a.text_hex) = (super::c(0, 0, 0, 255), "#000000".into());
        (b.text, b.text_hex) = (super::c(200, 200, 200, 255), "#c8c8c8".into());
        b.roles.insert("only_here".into(), (1, 2, 3));
        assert!(a.other_colours(&b));
        let m = a.towards(&b, 0.5);
        assert_eq!((m.frame, m.text_hex.as_str(), m.roles["only_here"]), ((100, 50, 25), "#646464", (1, 2, 3)));
        assert!(!a.towards(&b, 1.0).other_colours(&b) && a.towards(&b, 0.0).frame == a.frame);
        // (how see-through the panels are isn't a colour on its way: a slider)
        b.see = a.see * 0.5;
        assert!(!a.other_colours(&b));
    }

    #[test]
    fn a_grey_error_colour_is_made_red_and_a_red_one_is_kept() {
        let (r, g, b) = super::reddened((160, 160, 160));
        assert!(r > 200 && g < 120 && b < 120, "{r} {g} {b}");
        assert_eq!(super::reddened((255, 180, 171)), (255, 180, 171));
        assert_eq!(super::reddened((186, 26, 26)), (186, 26, 26));
    }
}

fn hex(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim_start_matches('#');
    if s.len() < 6 || !s.is_ascii() { return None; }
    Some((u8::from_str_radix(&s[0..2], 16).ok()?, u8::from_str_radix(&s[2..4], 16).ok()?, u8::from_str_radix(&s[4..6], 16).ok()?))
}

fn of(v: f32) -> u8 { (v * 255.0).round() as u8 }
fn mix(a: (u8, u8, u8), b: (u8, u8, u8), k: f32) -> (u8, u8, u8) {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

pub fn path() -> String {
    // (where makepal writes it: under XDG_STATE_HOME when that is set. ~/.local/state was read
    // whatever it said, and there no colour change ever reached the shell)
    format!("{}/shell-palette.json", crate::makepal::state_dir())
}

pub fn stamp() -> Option<SystemTime> { std::fs::metadata(path()).ok()?.modified().ok() }

/// the colours (Monolith's dark look when there's no palette)
pub fn load() -> Colors {
    let v: serde_json::Value = std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let light = v["mode"].as_str() == Some("light");
    let role = |name: &str, d: (u8, u8, u8)| v["colors"][name]["default"]["color"].as_str().and_then(hex).unwrap_or(d);
    let surface = role("surface", (19, 19, 24));
    let on = role("on_surface", (229, 225, 233));
    let var = role("on_surface_variant", (200, 196, 208));
    let primary = role("primary", (198, 191, 255));
    let on_primary = role("on_primary", (29, 26, 46));
    let rgba = |(r, g, b): (u8, u8, u8), a: u8| c(r, g, b, a);
    // (how see-through panels are: Transparency and Panel opacity, as the style has it. The lists'
    // and menus' fill was a fixed 80 %: see-through, unblurred, with transparency off)
    // (Accessibility → Reduce transparency: panels solid; Increase contrast: the dimmer text as
    // strong as the main text, outlines stronger)
    let a11y = crate::settings::current()["theme"]["a11y"].clone();
    let solid = a11y["solid"].as_bool() == Some(true);
    let more = a11y["contrast"].as_bool() == Some(true);
    let see = v["shell"]["see"].as_f64().unwrap_or(0.75).clamp(0.0, 1.0) as f32;
    let _ = solid;
    let var = if more { on } else { var };
    let _ = light;
    // (one-colour icons are drawn in the text's colour: icons.rs retone)
    crate::icons::set_inks(on, primary);
    Colors {
        panel: rgba(surface, (see * 255.0).round() as u8),
        edge: rgba(on, 26),
        soft: rgba(on, 16),
        softer: rgba(on, 30),
        text: rgba(on, 255),
        dim: rgba(var, 230),
        faint: rgba(on, 70),
        accent: rgba(primary, 255),
        ink: rgba(on_primary, 255),
        text_hex: format!("#{:02x}{:02x}{:02x}", on.0, on.1, on.2),
        // (written by the shell; an older one: mixed as a picked palette does)
        frame: v["shell"]["frame"].as_str().and_then(hex).unwrap_or_else(|| mix(surface, role("surface_container_high", (26, 26, 26)), 0.35)),
        card: v["shell"]["card"].as_str().and_then(hex).unwrap_or_else(|| mix(surface, role("surface_container_high", (26, 26, 26)), 0.55)),
        see,
        hair: match v["shell"]["hairline"].as_str().and_then(hex) {
            Some((r, g, b)) => c(r, g, b, ((v["shell"]["hairlineAlpha"].as_f64().unwrap_or(0.55) * if more { 1.8 } else { 1.0 }).clamp(0.0, 1.0) * 255.0).round() as u8),
            None => match v["colors"]["outline_variant"]["default"]["color"].as_str().and_then(hex) { Some((r, g, b)) => c(r, g, b, 140), None => c(255, 255, 255, 20) },
        },
        roles: {
            let mut r: std::collections::HashMap<String, (u8, u8, u8)> = v["colors"].as_object().map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), hex(x["default"]["color"].as_str()?)?))).collect()).unwrap_or_default();
            if more {
                r.insert("on_surface_variant".into(), on);
                if let Some(o) = r.get("outline").copied() { r.insert("outline_variant".into(), o); }
            }
            r
        },
    }
}
