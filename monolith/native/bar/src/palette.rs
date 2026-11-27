//! Monolith's colours as the shell shows them (your style or colour theme included): the shell
//! writes them to ~/.local/state/monolith/shell-palette.json; read again whenever that changes.

use std::time::SystemTime;

use tiny_skia::Color;

use crate::draw::c;

#[derive(Clone)]
pub struct Colors {
    pub pill: Color,    // the bar's pills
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
}

fn hex(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim_start_matches('#');
    if s.len() < 6 { return None; }
    Some((u8::from_str_radix(&s[0..2], 16).ok()?, u8::from_str_radix(&s[2..4], 16).ok()?, u8::from_str_radix(&s[4..6], 16).ok()?))
}

pub fn path() -> String {
    format!("{}/.local/state/monolith/shell-palette.json", std::env::var("HOME").unwrap_or_default())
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
    Colors {
        pill: rgba(surface, 235),
        panel: rgba(surface, if light { 215 } else { 205 }),
        edge: rgba(on, 26),
        soft: rgba(on, 16),
        softer: rgba(on, 30),
        text: rgba(on, 255),
        dim: rgba(var, 230),
        faint: rgba(on, 70),
        accent: rgba(primary, 255),
        ink: rgba(on_primary, 255),
        text_hex: format!("#{:02x}{:02x}{:02x}", on.0, on.1, on.2),
    }
}
