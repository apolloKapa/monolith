//! Every widget there is (the shell's core/WidgetLayout.qml): each kind's name, icon, sizes and
//! looks, each look's limits and shape, and the settings the editor shows for one. The editor
//! (widedit.rs) arranges them, widgets.rs draws them.

use serde_json::Value;

pub struct Face { pub id: &'static str, pub name: &'static str, pub aspect: Option<(f32, f32)>, pub size: Option<(u32, u32)> }
const fn f(id: &'static str, name: &'static str) -> Face { Face { id, name, aspect: None, size: None } }
const fn fa(id: &'static str, name: &'static str, a: (f32, f32)) -> Face { Face { id, name, aspect: Some(a), size: None } }
const fn fs(id: &'static str, name: &'static str, a: (f32, f32), s: (u32, u32)) -> Face { Face { id, name, aspect: Some(a), size: Some(s) } }

/// a kind: its name, icon, default size, limits (min w, min h, max w, max h), shape (w/h from, to)
pub struct Kind { pub id: &'static str, pub name: &'static str, pub icon: &'static str, pub size: (u32, u32), pub lim: [f32; 4], pub aspect: (f32, f32), pub faces: &'static [Face] }

const METRIC: &[Face] = &[f("default", "Card"), fs("circle", "Circle", (1.0, 1.0), (150, 150)), fs("dot", "Dot", (1.0, 1.0), (170, 170)), fs("cyber", "Cyberpunk", (1.0, 2.0), (200, 170)), fs("manga", "Manga", (0.8, 2.4), (180, 130)), fs("aero", "Frutiger Aero", (0.8, 2.4), (180, 130)), fs("aqua", "Aqua Aero", (0.8, 2.4), (180, 130)), fs("darkaero", "Dark Aero", (0.8, 2.4), (180, 130)), fs("paper", "Paper", (0.8, 2.4), (180, 130))];

/// in the order they're offered
pub static KINDS: &[Kind] = &[
    Kind { id: "clock", name: "Clock", icon: "schedule", size: (300, 140), lim: [80.0, 40.0, 1400.0, 900.0], aspect: (0.7, 5.0), faces: &[
        fa("digital", "Digital", (1.2, 5.0)), fa("minimal", "Minimal", (1.2, 5.0)), fs("analog", "Analog", (1.0, 1.0), (220, 220)),
        fs("material", "Material", (0.7, 1.3), (230, 230)), fs("materialAnalog", "Material analog", (1.0, 1.0), (230, 230)),
        fs("lumen", "Lumen", (1.0, 1.0), (240, 240)), fs("lockscreen", "Lock screen", (0.6, 4.0), (520, 260)),
        fs("stretched", "Stretched", (0.3, 2.5), (300, 280)), fs("stacked", "Stacked", (0.5, 1.2), (180, 260)), fs("dot", "Dot", (1.0, 2.6), (320, 180)), fs("cyber", "Cyberpunk", (1.4, 4.0), (440, 190)),
        fs("words", "Word clock", (0.9, 1.4), (300, 280)), fs("flip", "Flip", (1.6, 4.0), (420, 180)), fs("orbit", "Orbit", (1.0, 1.0), (240, 240)),
        fs("binary", "Binary", (1.0, 3.0), (300, 170)), fs("day", "Day", (2.2, 6.0), (440, 140)),
        fs("segments", "Segments", (1.8, 4.0), (340, 128)), fs("tuner", "Tuner", (2.0, 4.5), (360, 130)), fs("outline", "Outline", (1.4, 3.2), (300, 150)), fs("manga", "Manga", (1.4, 4.0), (330, 160)), fs("aero", "Frutiger Aero", (1.4, 4.0), (330, 160)), fs("aqua", "Aqua Aero", (1.4, 4.0), (330, 160)), fs("darkaero", "Dark Aero", (1.4, 4.0), (330, 160)), fs("paper", "Paper", (1.4, 4.0), (330, 160))] },
    Kind { id: "date", name: "Date", icon: "today", size: (300, 100), lim: [100.0, 40.0, 900.0, 400.0], aspect: (1.0, 6.0), faces: &[
        f("full", "Full"), f("compact", "Compact"), fs("dot", "Dot", (1.2, 3.5), (320, 140)), fs("cyber", "Cyberpunk", (1.6, 4.0), (380, 150)), fs("manga", "Manga", (1.5, 5.0), (310, 125)), fs("aero", "Frutiger Aero", (1.5, 5.0), (310, 125)), fs("aqua", "Aqua Aero", (1.5, 5.0), (310, 125)), fs("darkaero", "Dark Aero", (1.5, 5.0), (310, 125)), fs("paper", "Paper", (1.5, 5.0), (310, 125))] },
    Kind { id: "weather", name: "Weather", icon: "partly_cloudy_day", size: (250, 120), lim: [90.0, 70.0, 800.0, 500.0], aspect: (0.8, 4.0), faces: &[
        fa("compact", "Compact", (0.8, 3.5)), fs("full", "Full", (1.6, 3.5), (400, 170)), fs("round", "Round", (1.0, 1.0), (200, 200)), fs("dot", "Dot", (0.9, 2.2), (260, 170)), fs("cyber", "Cyberpunk", (1.2, 3.0), (320, 190)), fs("manga", "Manga", (1.2, 3.0), (290, 150)), fs("aero", "Frutiger Aero", (1.2, 3.0), (290, 150)), fs("aqua", "Aqua Aero", (1.2, 3.0), (290, 150)), fs("darkaero", "Dark Aero", (1.2, 3.0), (290, 150)), fs("paper", "Paper", (1.2, 3.0), (290, 150))] },
    Kind { id: "media", name: "Music", icon: "music_note", size: (360, 130), lim: [120.0, 60.0, 1200.0, 700.0], aspect: (0.8, 6.0), faces: &[
        fs("full", "Full", (0.75, 4.4), (400, 140)), fs("round", "Round", (0.8, 1.25), (300, 300)), fs("lyrics", "Lyrics", (0.8, 4.0), (460, 240)),
        fs("simpleLyrics", "Simple lyrics", (1.0, 8.0), (600, 130)), fs("karaoke", "Karaoke", (1.4, 8.0), (620, 160)), fs("cover", "Cover", (0.8, 1.25), (220, 220)), fs("controls", "Controls", (1.6, 8.0), (420, 110)),
        fs("card", "Player card", (2.0, 4.0), (380, 160)), fs("cassette", "Cassette", (1.3, 2.0), (320, 200)), fs("dot", "Dot", (1.8, 3.6), (400, 150)), fs("cyber", "Cyberpunk", (1.4, 3.4), (400, 200)), fs("manga", "Manga", (1.9, 3.4), (400, 176)), fs("aero", "Frutiger Aero", (1.9, 3.4), (400, 176)), fs("aqua", "Aqua Aero", (1.9, 3.4), (400, 176)), fs("darkaero", "Dark Aero", (1.9, 3.4), (400, 176)), fs("paper", "Paper", (1.9, 3.4), (400, 176))] },
    Kind { id: "visualizer", name: "Visualiser", icon: "graphic_eq", size: (900, 180), lim: [160.0, 40.0, 3840.0, 600.0], aspect: (1.0, 20.0), faces: &[
        f("bars", "Bars"), f("continuous", "Continuous"), fs("mirror", "Mirror", (1.0, 20.0), (520, 120)), fs("dots", "Dots", (1.0, 20.0), (520, 117)), f("cyber", "Cyberpunk"), f("manga", "Manga"), f("aero", "Frutiger Aero"), f("aqua", "Aqua Aero"), f("darkaero", "Dark Aero"), f("paper", "Paper")] },
    Kind { id: "calendar", name: "Calendar", icon: "calendar_month", size: (270, 250), lim: [200.0, 190.0, 600.0, 560.0], aspect: (0.8, 1.6), faces: &[
        f("month", "Month"), fs("cyber", "Cyberpunk", (0.9, 1.6), (300, 280)), fs("manga", "Manga", (0.8, 1.6), (270, 250)), fs("aero", "Frutiger Aero", (0.8, 1.6), (270, 250)), fs("aqua", "Aqua Aero", (0.8, 1.6), (270, 250)), fs("darkaero", "Dark Aero", (0.8, 1.6), (270, 250)), fs("paper", "Paper", (0.8, 1.6), (270, 250))] },
    Kind { id: "usage", name: "System usage", icon: "monitoring", size: (330, 120), lim: [200.0, 90.0, 900.0, 400.0], aspect: (1.2, 4.0), faces: &[
        f("rings", "Rings"), fs("bars", "Bars", (1.0, 3.0), (300, 170)), fs("segments", "Segments", (1.6, 4.0), (330, 130)), fs("cyber", "Cyberpunk", (1.2, 3.0), (320, 200)), fs("manga", "Manga", (2.0, 4.0), (310, 100)), fs("aero", "Frutiger Aero", (2.0, 4.0), (310, 100)), fs("aqua", "Aqua Aero", (2.0, 4.0), (310, 100)), fs("darkaero", "Dark Aero", (2.0, 4.0), (310, 100)), fs("paper", "Paper", (2.0, 4.0), (310, 100))] },
    Kind { id: "cpu", name: "CPU", icon: "developer_board", size: (180, 130), lim: [90.0, 70.0, 600.0, 600.0], aspect: (0.6, 2.5), faces: METRIC },
    Kind { id: "ram", name: "Memory", icon: "memory_alt", size: (180, 130), lim: [90.0, 70.0, 600.0, 600.0], aspect: (0.6, 2.5), faces: METRIC },
    Kind { id: "temp", name: "Temperature", icon: "device_thermostat", size: (180, 130), lim: [90.0, 70.0, 600.0, 600.0], aspect: (0.6, 2.5), faces: METRIC },
    Kind { id: "disk", name: "Disk", icon: "hard_drive", size: (180, 130), lim: [90.0, 70.0, 600.0, 600.0], aspect: (0.6, 2.5), faces: METRIC },
    Kind { id: "battery", name: "Battery", icon: "battery_full", size: (260, 90), lim: [90.0, 60.0, 600.0, 600.0], aspect: (0.6, 4.5), faces: &[
        fa("default", "Bar", (1.5, 4.5)), fs("circle", "Circle", (1.0, 1.0), (150, 150)), fs("dot", "Dot", (1.0, 1.0), (170, 170)), fs("cyber", "Cyberpunk", (1.0, 2.0), (200, 170)),
        fs("cell", "Cell", (1.6, 3.2), (240, 110)), fs("tall", "Tall", (0.4, 0.9), (120, 230)), fs("minimal", "Minimal", (1.2, 5.0), (240, 100)), fs("manga", "Manga", (0.8, 2.4), (180, 130)), fs("aero", "Frutiger Aero", (0.8, 2.4), (180, 130)), fs("aqua", "Aqua Aero", (0.8, 2.4), (180, 130)), fs("darkaero", "Dark Aero", (0.8, 2.4), (180, 130)), fs("paper", "Paper", (0.8, 2.4), (180, 130))] },
    Kind { id: "github", name: "GitHub", icon: "commit", size: (560, 190), lim: [320.0, 150.0, 1100.0, 320.0], aspect: (2.0, 5.0), faces: &[
        f("default", "Contributions"), fs("cyber", "Cyberpunk", (1.6, 4.0), (420, 200)), fs("manga", "Manga", (2.0, 5.5), (560, 180)), fs("aero", "Frutiger Aero", (2.0, 5.5), (560, 180)), fs("aqua", "Aqua Aero", (2.0, 5.5), (560, 180)), fs("darkaero", "Dark Aero", (2.0, 5.5), (560, 180)), fs("paper", "Paper", (2.0, 5.5), (560, 180))] },
    Kind { id: "notes", name: "Notes", icon: "sticky_note_2", size: (300, 280), lim: [200.0, 160.0, 700.0, 700.0], aspect: (0.5, 2.5), faces: &[f("default", "Card"), f("cyber", "Cyberpunk"), f("manga", "Manga"), f("aero", "Frutiger Aero"), f("aqua", "Aqua Aero"), f("darkaero", "Dark Aero"), f("paper", "Paper")] },
    Kind { id: "text", name: "Text", icon: "text_fields", size: (320, 90), lim: [60.0, 30.0, 1600.0, 600.0], aspect: (0.3, 12.0), faces: &[f("default", "Text"), fs("cyber", "Cyberpunk", (1.4, 6.0), (420, 140)), fs("manga", "Manga", (1.2, 6.0), (320, 130)), fs("aero", "Frutiger Aero", (1.2, 6.0), (320, 130)), fs("aqua", "Aqua Aero", (1.2, 6.0), (320, 130)), fs("darkaero", "Dark Aero", (1.2, 6.0), (320, 130)), fs("paper", "Paper", (1.2, 6.0), (320, 130))] },
    Kind { id: "image", name: "Picture", icon: "image", size: (300, 200), lim: [60.0, 60.0, 1600.0, 1200.0], aspect: (0.25, 4.0), faces: &[
        f("rounded", "Rounded"), f("rect", "Square corners"), fs("round", "Round", (1.0, 1.0), (200, 200)), f("cyber", "Cyberpunk"), f("manga", "Manga"), f("aero", "Frutiger Aero"), f("aqua", "Aqua Aero"), f("darkaero", "Dark Aero"), f("paper", "Paper")] },
    Kind { id: "custom", name: "Your own", icon: "dashboard_customize", size: (320, 150), lim: [50.0, 40.0, 1800.0, 1200.0], aspect: (0.05, 30.0), faces: &[
        f("clock", "Clock and weather"), fs("player", "Player", (0.05, 30.0), (400, 140)), fs("computer", "Computer", (0.05, 30.0), (340, 170)), fs("countdown", "Countdown", (0.05, 30.0), (240, 170)), fs("buttons", "Buttons", (0.05, 30.0), (340, 110)), fs("empty", "Empty", (0.05, 30.0), (300, 180))] },
    Kind { id: "user", name: "You", icon: "account_circle", size: (280, 150), lim: [220.0, 120.0, 600.0, 300.0], aspect: (1.4, 3.0), faces: &[f("default", "Card"), fs("segments", "Segments", (1.5, 2.8), (300, 150)), fs("cyber", "Cyberpunk", (1.6, 4.0), (380, 160)), fs("manga", "Manga", (1.6, 2.6), (290, 150)), fs("aero", "Frutiger Aero", (1.6, 2.6), (290, 150)), fs("aqua", "Aqua Aero", (1.6, 2.6), (290, 150)), fs("darkaero", "Dark Aero", (1.6, 2.6), (290, 150)), fs("paper", "Paper", (1.6, 2.6), (290, 150))] },
    Kind { id: "greeting", name: "Greeting", icon: "waving_hand", size: (460, 100), lim: [160.0, 50.0, 1400.0, 400.0], aspect: (1.5, 8.0), faces: &[f("text", "Text"), fs("cyber", "Cyberpunk", (1.8, 6.0), (460, 150)), fs("manga", "Manga", (1.8, 6.0), (400, 130)), fs("aero", "Frutiger Aero", (1.8, 6.0), (400, 130)), fs("aqua", "Aqua Aero", (1.8, 6.0), (400, 130)), fs("darkaero", "Dark Aero", (1.8, 6.0), (400, 130)), fs("paper", "Paper", (1.8, 6.0), (400, 130))] },
    Kind { id: "notifications", name: "Notifications", icon: "notifications", size: (360, 190), lim: [240.0, 80.0, 700.0, 600.0], aspect: (0.8, 5.0), faces: &[f("list", "List"), f("cyber", "Cyberpunk"), f("manga", "Manga"), f("aero", "Frutiger Aero"), f("aqua", "Aqua Aero"), f("darkaero", "Dark Aero"), f("paper", "Paper")] },
    Kind { id: "wellbeing", name: "Wellbeing", icon: "self_improvement", size: (340, 220), lim: [180.0, 100.0, 1000.0, 800.0], aspect: (0.8, 3.2), faces: &[
        fs("card", "Card", (1.1, 2.6), (340, 240)), fs("ring", "Ring", (1.0, 1.0), (200, 200)), fs("week", "Week", (1.2, 3.2), (360, 200)), fs("apps", "Top apps", (0.8, 2.2), (320, 240)),
        fs("dot", "Dot", (1.1, 2.6), (340, 220)), fs("cyber", "Cyberpunk", (1.1, 2.4), (320, 240)), fs("manga", "Manga", (0.9, 2.4), (300, 230)), fs("aero", "Frutiger Aero", (0.9, 2.4), (300, 230)), fs("aqua", "Aqua Aero", (0.9, 2.4), (300, 230)), fs("darkaero", "Dark Aero", (0.9, 2.4), (300, 230)), fs("paper", "Paper", (0.9, 2.4), (300, 230))] },
    Kind { id: "apps", name: "Apps", icon: "apps", size: (300, 220), lim: [60.0, 60.0, 2400.0, 2400.0], aspect: (0.1, 12.0), faces: &[
        fs("grid", "Grid", (0.1, 12.0), (300, 220)), fs("staggered", "Staggered", (0.1, 12.0), (300, 250)), fs("honeycomb", "Honeycomb", (0.1, 12.0), (320, 260)),
        fs("circle", "Circle", (0.5, 2.0), (260, 260)), fs("diamond", "Diamond", (0.5, 2.0), (260, 260)), fs("pyramid", "Pyramid", (0.5, 2.5), (320, 240)),
        fs("wave", "Wave", (0.3, 12.0), (520, 170)), fs("zigzag", "Zigzag", (0.3, 12.0), (480, 190))] },
    // (files or links dropped on it made into another format: wconvert.rs)
    Kind { id: "convert", name: "Convert", icon: "swap_horiz", size: (340, 280), lim: [250.0, 180.0, 900.0, 900.0], aspect: (0.6, 3.5), faces: &[f("default", "Card")] },
    // (a link saved from its page as sound or video, at the quality picked: wdownload.rs)
    Kind { id: "download", name: "Download", icon: "download", size: (340, 380), lim: [280.0, 250.0, 900.0, 900.0], aspect: (0.6, 3.0), faces: &[f("default", "Card")] },
    // (a command of yours always running in a terminal: wterm.rs)
    Kind { id: "terminal", name: "Terminal", icon: "terminal", size: (680, 450), lim: [180.0, 90.0, 2600.0, 1800.0], aspect: (0.3, 8.0), faces: &[f("default", "Card")] },
    Kind { id: "fingerprint", name: "Fingerprint", icon: "fingerprint", size: (150, 150), lim: [70.0, 70.0, 500.0, 500.0], aspect: (1.0, 1.0), faces: &[
        f("default", "Normal"), fs("dot", "Dot", (1.0, 1.0), (170, 170)), fs("cyber", "Cyberpunk", (0.8, 1.3), (190, 220)), fs("manga", "Manga", (0.8, 1.3), (180, 200)), fs("aero", "Frutiger Aero", (0.8, 1.3), (180, 200)), fs("aqua", "Aqua Aero", (0.8, 1.3), (180, 200)), fs("darkaero", "Dark Aero", (0.8, 1.3), (180, 200)), fs("paper", "Paper", (0.8, 1.3), (180, 200))] },
];

pub fn kind(t: &str) -> Option<&'static Kind> { KINDS.iter().find(|k| k.id == t) }
pub fn type_name(t: &str) -> (&'static str, &'static str) { kind(t).map_or(("Widget", "widgets"), |k| (k.name, k.icon)) }

/// looks kept by earlier versions, under their names now
fn renamed(t: &str, face: &str) -> Option<&'static str> {
    Some(match (t, face) {
        ("clock", "big") => "lockscreen", ("weather", "pill") => "compact", ("media", "lyricLine") => "simpleLyrics", ("visualizer", "wave") => "continuous",
        ("cpu" | "ram" | "temp" | "disk", "number" | "card") => "default", ("battery", "card") => "default", ("github", "grid") => "default",
        ("notes", "card") => "default", ("user", "card") => "default", ("image", "circle") => "round",
        _ => return None,
    })
}

/// a kind's look by its id (an unknown or empty one: the kind's first that's drawn here)
pub fn face_of(t: &str, face: &str) -> Option<&'static Face> {
    let k = kind(t)?;
    // (one of your own, saved)
    if t == crate::wcustom::KIND { if let Some(f) = crate::ownlib::face(face) { return Some(f); } }
    let name = renamed(t, face).unwrap_or(face);
    k.faces.iter().find(|x| x.id == name && crate::widgets::drawn(t, x.id)).or_else(|| k.faces.iter().find(|x| crate::widgets::drawn(t, x.id))).or(k.faces.first())
}
pub fn face_id(t: &str, face: &str) -> &'static str { face_of(t, face).map_or("", |x| x.id) }
/// the looks of a kind this shell draws (id, name)
pub fn faces(t: &str) -> Vec<(&'static str, &'static str)> {
    let mut v = if t == crate::wcustom::KIND { crate::ownlib::faces() } else { Vec::new() };
    if let Some(k) = kind(t) { v.extend(k.faces.iter().filter(|x| crate::widgets::drawn(t, x.id)).map(|x| (x.id, x.name))); }
    v
}
/// the kinds that can be added (one of its looks is drawn here; the fingerprint only on the lock screen)
pub fn kinds(lock: bool) -> Vec<&'static Kind> {
    KINDS.iter().filter(|k| (lock || k.id != "fingerprint") && k.faces.iter().any(|x| crate::widgets::drawn(k.id, x.id)) && if lock { crate::widgets::on_lock(k.id) } else { crate::widgets::on_desktop(k.id) }).collect()
}

/// each look's own limits: min w, min h, max w, max h, w/h from, to (one missing: its kind's)
fn look(t: &str, id: &str) -> Option<[f32; 6]> {
    Some(match (t, id) {
        ("clock", "digital") => [120., 60., 1400., 700., 1.2, 5.], ("clock", "minimal") => [80., 40., 1200., 600., 1.2, 5.],
        ("clock", "analog" | "materialAnalog" | "lumen") => [100., 100., 800., 800., 1., 1.], ("clock", "material") => [100., 100., 900., 900., 0.7, 1.3],
        ("clock", "lockscreen") => [160., 80., 1600., 800., 0.8, 2.8], ("clock", "words") => [150., 140., 1000., 1000., 0.9, 1.4], ("clock", "flip") => [180., 70., 1600., 600., 1.6, 4.],
        ("clock", "orbit") => [110., 110., 900., 900., 1., 1.], ("clock", "binary") => [120., 70., 1200., 700., 1., 3.], ("clock", "day") => [220., 70., 1600., 500., 2.2, 6.],
        ("clock", "segments") => [200., 76., 1200., 460., 1.8, 4.], ("clock", "tuner") => [240., 88., 1400., 500., 2., 4.5], ("clock", "outline") => [150., 75., 1600., 800., 1.4, 3.2],
        ("media", "cassette") => [220., 138., 900., 560., 1.3, 2.], ("user", "segments") => [230., 115., 600., 300., 1.5, 2.8], ("usage", "segments") => [220., 90., 900., 360., 1.6, 4.], ("clock", "stretched") => [100., 120., 900., 1200., 0.3, 2.5],
        ("weather", "compact") => [90., 90., 600., 600., 0.7, 2.2], ("weather", "full") => [340., 160., 820., 500., 1.5, 2.2], ("weather", "round") => [90., 90., 600., 600., 1., 1.],
        ("media", "full") => [150., 64., 800., 800., 0.75, 4.4], ("media", "round") => [150., 150., 1000., 1000., 1., 1.],
        ("media", "lyrics") => [180., 60., 1200., 600., 1.2, 5.], ("media", "controls") => [200., 70., 1400., 260., 1.6, 8.], ("media", "simpleLyrics") => [180., 60., 2400., 1200., 0.5, 8.], ("media", "karaoke") => [220., 80., 2400., 900., 1.4, 8.],
        ("visualizer", "bars" | "continuous" | "mirror" | "dots") => [50., 50., 3840., 1200., 0.1, 80.],
        ("cpu" | "ram" | "temp" | "disk", "default") => [100., 70., 600., 400., 0.6, 3.],
        ("cpu" | "ram" | "temp" | "disk" | "battery", "circle") => [90., 90., 600., 600., 0.5, 2.],
        ("battery", "default") => [160., 60., 600., 200., 1.5, 4.5], ("battery", "cell") => [120., 60., 700., 320., 1.6, 3.2],
        ("battery", "tall") => [60., 110., 400., 700., 0.4, 0.9], ("battery", "minimal") => [120., 50., 800., 300., 1.2, 5.],
        ("fingerprint", "default") => [70., 70., 500., 500., 1., 1.], ("fingerprint", "dot") => [90., 90., 500., 500., 1., 1.], ("fingerprint", "cyber") => [110., 130., 500., 600., 0.8, 1.3],
        ("github", "default") => [520., 140., 1200., 380., 1.4, 8.5], ("notes", "default") => [240., 180., 700., 700., 0.5, 2.5],
        ("text", "default") => [60., 30., 2000., 800., 0.2, 20.], ("image", "rect" | "rounded") => [30., 30., 4000., 4000., 0.02, 50.], ("image", "round") => [40., 40., 3000., 3000., 1., 1.],
        ("user", "default") => [220., 130., 500., 300., 1.2, 2.8],
        ("clock", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [170., 80., 1600., 800., 1.4, 4.], ("weather", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [160., 90., 800., 500., 1.2, 3.], ("cpu" | "ram" | "temp" | "disk" | "battery", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [100., 80., 600., 500., 0.8, 2.4],
        ("text", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [120., 70., 1600., 800., 1.2, 6.], ("media", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [200., 90., 1200., 650., 1.8, 3.4], ("greeting", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [200., 80., 1400., 500., 1.8, 6.], ("fingerprint", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [100., 110., 500., 600., 0.8, 1.3], ("wellbeing", "manga" | "aero" | "aqua" | "darkaero" | "paper") => [180., 130., 900., 800., 0.9, 2.4],
        ("clock", "dot") => [140., 70., 1400., 900., 1., 2.6], ("clock", "cyber") => [180., 90., 1600., 700., 1.4, 4.], ("date", "dot") => [160., 70., 1200., 500., 1.2, 3.5],
        ("weather", "dot") => [140., 100., 800., 500., 0.9, 2.2], ("media", "dot") => [240., 100., 1000., 400., 1.8, 3.6],
        ("cpu" | "ram" | "temp" | "disk" | "battery", "dot") => [100., 100., 600., 600., 1., 1.],
        ("wellbeing", "card") => [240., 160., 900., 600., 1.1, 2.6], ("wellbeing", "ring") => [100., 100., 700., 700., 1., 1.], ("wellbeing", "week") => [240., 130., 1000., 560., 1.2, 3.2],
        ("wellbeing", "apps") => [220., 150., 800., 800., 0.8, 2.2], ("wellbeing", "dot") => [180., 100., 1000., 600., 1.1, 2.6],
        _ => return None,
    })
}
pub fn aspect_of(t: &str, face: &str) -> (f32, f32) {
    let id = face_id(t, face);
    if let Some(l) = look(t, id) { return (l[4], l[5]); }
    face_of(t, face).and_then(|x| x.aspect).or(kind(t).map(|k| k.aspect)).unwrap_or((0.2, 10.0))
}
pub fn lim_of(t: &str, face: &str) -> [f32; 4] {
    if let Some(l) = look(t, face_id(t, face)) { return [l[0], l[1], l[2], l[3]]; }
    kind(t).map_or([40.0, 40.0, 4000.0, 4000.0], |k| k.lim)
}
/// a size kept inside the look's limits and shape
pub fn clamp(t: &str, face: &str, w: f32, h: f32) -> (f32, f32) {
    if kind(t).is_none() { return (w, h); }
    let (a, lim) = (aspect_of(t, face), lim_of(t, face));
    let (mut w, mut h) = (w.clamp(lim[0], lim[2]), h.clamp(lim[1], lim[3]));
    if w / h > a.1 { w = h * a.1; }
    if w / h < a.0 { h = w / a.0; }
    (w.round(), h.round())
}
/// a look's size to start with
pub fn default_size(t: &str, face: &str) -> (f32, f32) {
    let Some(k) = kind(t) else { return (200.0, 100.0) };
    let base = face_of(t, face).and_then(|x| x.size).unwrap_or(k.size);
    let a = aspect_of(t, face);
    let (mut w, mut h) = (base.0 as f32, base.1 as f32);
    if w / h > a.1 { w = h * a.1; }
    if w / h < a.0 { h = w / a.0; }
    clamp(t, face, w, h)
}
/// an item's size: its own, else its look's
pub fn size(it: &Value) -> (f32, f32) {
    let (t, face) = (it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or(""));
    match (it["w"].as_f64(), it["h"].as_f64()) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => clamp(t, face, w as f32, h as f32),
        _ => default_size(t, face),
    }
}
/// its angle, clockwise, 0 to 360 (kept as a number or as text)
pub fn rot(opts: &Value) -> f32 {
    let a = opts["rotation"].as_f64().or_else(|| opts["rotation"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0) as f32;
    norm_angle(a)
}
pub fn norm_angle(a: f32) -> f32 { let a = (a * 10.0).round() / 10.0; ((a % 360.0) + 360.0) % 360.0 }
/// the box a w × h widget takes on screen turned by `a` degrees
pub fn turned_box(w: f32, h: f32, a: f32) -> (f32, f32) {
    if a == 0.0 { return (w, h); }
    let r = a.to_radians();
    let (c, s) = (r.cos().abs(), r.sin().abs());
    (w * c + h * s, w * s + h * c)
}

// ── each widget's own settings ──

#[derive(Clone, Debug, PartialEq)]
pub enum Ctl {
    Toggle(bool),
    Slider { def: f64, from: f64, to: f64, step: f64 },
    /// a list that drops down: the one it has when unset, then (value, name)
    Dropdown(String, Vec<(String, String)>),
    /// a few side by side
    Choice(String, Vec<(String, String)>),
    Colour,
    Text(String),
    Font,
    File,
    /// a list of apps (opts.apps: {id, name, icon}): each to move up or take out, and one to add
    Apps,
    Header,
    /// one of the shell's icons (its name), one app (its id), a button that opens the workbench
    Icon, App, Go(&'static str),
}
/// a setting: where it's kept (the item's opts; "store:a.b": the shell's own setting a.b), its name
#[derive(Clone, Debug, PartialEq)]
pub struct Opt { pub key: String, pub label: String, pub ctl: Ctl }

pub(crate) fn o(key: &str, label: &str, ctl: Ctl) -> Opt { Opt { key: key.into(), label: label.into(), ctl } }
pub(crate) fn tg(key: &str, label: &str, def: bool) -> Opt { o(key, label, Ctl::Toggle(def)) }
pub(crate) fn sl(key: &str, label: &str, def: f64, from: f64, to: f64, step: f64) -> Opt { o(key, label, Ctl::Slider { def, from, to, step }) }
fn list(l: &[(&str, &str)]) -> Vec<(String, String)> { l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
pub(crate) fn dd(key: &str, label: &str, def: &str, l: &[(&str, &str)]) -> Opt { o(key, label, Ctl::Dropdown(def.into(), list(l))) }
pub(crate) fn ddv(key: &str, label: &str, def: &str, l: Vec<(String, String)>) -> Opt { o(key, label, Ctl::Dropdown(def.into(), l)) }
pub(crate) fn ch(key: &str, label: &str, def: &str, l: &[(&str, &str)]) -> Opt { o(key, label, Ctl::Choice(def.into(), list(l))) }
pub(crate) fn col(key: &str, label: &str) -> Opt { o(key, label, Ctl::Colour) }
pub(crate) fn head(label: &str) -> Opt { o("", label, Ctl::Header) }
fn nums<T: std::fmt::Display>(l: &[T], unit: &str) -> Vec<(String, String)> { l.iter().map(|v| (v.to_string(), format!("{v}{unit}"))).collect() }

/// the colours a Colour setting offers before any #rrggbb: (value, name)
pub const COLOURS: &[(&str, &str)] = &[("", "Theme"), ("text", "Text"), ("accent", "Accent"), ("primary", "Primary"), ("secondary", "Secondary"), ("tertiary", "Tertiary"), ("white", "White"), ("black", "Black")];

/// the looks that sit on a card: they get Background (frosted, a card, none)
pub fn carded(t: &str, id: &str) -> bool {
    matches!((t, id), ("battery", "default") | ("media", "full" | "lyrics" | "controls" | "card" | "cassette") | ("notes", "default") | ("github", "default")
        | ("weather", "compact" | "full" | "round") | ("notifications", "list") | ("cpu" | "ram" | "temp" | "disk", "default")
        | ("calendar", "month") | ("convert", "default") | ("download", "default") | ("terminal", "default") | ("usage", "rings" | "bars" | "segments") | ("clock", "analog" | "words" | "orbit" | "binary" | "day" | "segments" | "tuner") | ("user", "default" | "segments") | ("wellbeing", "card" | "week" | "apps") | ("apps" | "custom", _))
}
fn background() -> Vec<Opt> {
    vec![dd("background", "Background", "blur", &[("blur", "Blur"), ("normal", "Opacity"), ("clear", "Clear")]),
        sl("bgOpacity", "Background opacity (with Opacity)", 1.0, 0.0, 1.0, 0.05)]
}

/// the settings of a widget (`opts`: its own, some show only with others set), in sections: its
/// own first (under its kind's name), then its card, its shadow, and opacity, angle and frame.
/// The shadow's distance and colour only while it has a shadow
pub fn options_for(t: &str, face: &str, opts: &Value) -> Vec<Opt> {
    let shadow = opts["shadow"].as_str().unwrap_or("");
    let shadow_off = shadow == "off" || (shadow.is_empty() && crate::settings::get("widgets.shadow").as_str().unwrap_or("off") == "off");
    let (mut own, mut card, mut shade, mut more) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for op in options_raw(t, face, opts) {
        match (op.key.as_str(), &op.ctl) {
            // (the Manga look has a shadow of its own)
            ("shadow" | "shadowDistance" | "shadowColor", _) if face == "manga" => {}
            ("opacity" | "rotation" | "tiltX" | "tiltY" | "flat", _) | ("frame", Ctl::Dropdown(..)) => more.push(op),
            ("shadow", _) => shade.push(op),
            ("shadowDistance" | "shadowColor", _) => if !shadow_off { shade.push(op) },
            ("background" | "bgOpacity" | "blurStrength" | "radius" | "dotTone", _) => card.push(op),
            _ => own.push(op),
        }
    }
    let mut v = Vec::new();
    if !own.is_empty() && own[0].ctl != Ctl::Header { v.push(head(type_name(t).0)); }
    v.extend(own);
    for (name, l) in [("Card", card), ("Shadow", shade), ("More", more)] {
        if !l.is_empty() { v.push(head(name)); v.extend(l); }
    }
    // (a heading with nothing under it, before another or at the end: left out)
    let mut out: Vec<Opt> = Vec::with_capacity(v.len());
    for (n, op) in v.iter().enumerate() {
        if op.ctl == Ctl::Header && v.get(n + 1).is_none_or(|x| x.ctl == Ctl::Header) { continue; }
        out.push(op.clone());
    }
    out
}

/// the widget styles the wall of looks can be kept to (Add widget, top right): (what's kept, name).
/// "": the plain looks, "all": every one, the rest: that style's look alone
/// the widget looks a shell style brings with it ("": none of its own)
pub fn style_face(style: &str) -> &'static str { match style { "cyberpunk" => "cyber", "manga" => "manga", "aero" => "aero", "aqua" => "aqua", "darkaero" => "darkaero", "paper" => "paper", _ => "" } }

/// a style was picked: the widgets that have the style's own look (`face`) take it, at their size
/// as far as the look allows, and what each had is kept in its "styleWas". One that took the last
/// style's look gets its own back, unless its look was changed by hand since. Of several of one
/// kind on a screen only the biggest takes it (three music widgets would all be the same player),
/// and one showing lyrics stays: the styles' players show none. true: something changed
pub fn restyle(items: &mut [Value], face: &str, lock: bool) -> bool {
    let mut changed = false;
    for it in items.iter_mut() {
        let now = it["face"].as_str().unwrap_or("").to_string();
        let Some(was) = it.get("styleWas").cloned() else { continue };
        let by = was["by"].as_str().unwrap_or("");
        if !face.is_empty() && by == face && now == face { continue; }
        if let Some(m) = it.as_object_mut() {
            m.remove("styleWas");
            if now == by { for k in ["face", "w", "h"] { match was.get(k) { Some(v) if !v.is_null() => { m.insert(k.into(), v.clone()); } _ => { m.remove(k); } } } }
        }
        changed = true;
    }
    if face.is_empty() { return changed; }
    let of = |it: &Value| (it["screen"].as_str().unwrap_or("").to_string(), it["type"].as_str().unwrap_or("").to_string());
    let shows = |it: &Value| face_id(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or("")) == face;
    let can = |it: &Value| {
        let t = it["type"].as_str().unwrap_or("");
        kind(t).is_some_and(|k| k.faces.iter().any(|x| x.id == face && crate::widgets::drawn(t, x.id))) && (!lock || crate::widgets::on_lock(t))
            && !(t == "media" && matches!(face_id(t, it["face"].as_str().unwrap_or("")), "lyrics" | "simpleLyrics" | "karaoke"))
    };
    let area = |it: &Value| { let (w, h) = size(it); w * h };
    let mut pick: Vec<usize> = Vec::new();
    for i in 0..items.len() {
        if !can(&items[i]) || shows(&items[i]) { continue; }
        let g = of(&items[i]);
        // (one of its kind there shows the style's look already, or a bigger one will)
        if items.iter().enumerate().any(|(j, o)| j != i && of(o) == g && (shows(o) || can(o) && (area(o) > area(&items[i]) || area(o) == area(&items[i]) && j < i))) { continue; }
        pick.push(i);
    }
    for i in pick {
        let it = &mut items[i];
        let t = it["type"].as_str().unwrap_or("").to_string();
        let (w, h) = size(it);
        let (nw, nh) = clamp(&t, face, w, h);
        it["styleWas"] = serde_json::json!({ "by": face, "face": it["face"].clone(), "w": it["w"].clone(), "h": it["h"].clone() });
        it["face"] = face.into(); it["w"] = (nw as u32).into(); it["h"] = (nh as u32).into();
        changed = true;
    }
    changed
}

pub const STYLES: &[(&str, &str)] = &[("", "Normal"), ("dot", "Dot"), ("cyber", "Cyberpunk"), ("manga", "Manga"), ("aero", "Frutiger Aero"), ("aqua", "Aqua Aero"), ("darkaero", "Dark Aero"), ("paper", "Paper"), ("all", "All styles")];
/// a look belongs to a style
pub fn in_style(style: &str, face: &str) -> bool {
    match style { "all" => true, "" => !STYLES.iter().any(|s| s.0 == face), s => s == face }
}

/// a kind's looks in groups, for the editor's gallery: (the group's name, "" for none; the looks)
pub fn face_groups(t: &str) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    let all = faces(t);
    let groups: &[(&str, &[&str])] = match t {
        "clock" => &[("Digital", &["digital", "minimal", "stacked", "lockscreen", "material", "stretched", "flip", "day", "segments", "tuner", "outline"]), ("Analog", &["analog", "materialAnalog", "lumen", "orbit"]), ("Playful", &["words", "binary"]), ("Themed", &["dot", "cyber", "manga", "aero", "aqua", "darkaero", "paper"])],
        "media" => &[("Player", &["full", "card", "controls", "cover", "round", "cassette"]), ("Lyrics", &["lyrics", "simpleLyrics", "karaoke"]), ("Themed", &["dot", "cyber", "manga", "aero", "aqua", "darkaero", "paper"])],
        _ => &[],
    };
    if groups.is_empty() { return vec![("", all)]; }
    let mut out: Vec<(&'static str, Vec<(&'static str, &'static str)>)> = groups.iter().map(|(n, ids)| (*n, all.iter().filter(|f| ids.contains(&f.0)).copied().collect())).collect();
    // (one in no group: with the last)
    let rest: Vec<_> = all.iter().filter(|f| !groups.iter().any(|(_, ids)| ids.contains(&f.0))).copied().collect();
    if let Some(l) = out.last_mut() { l.1.extend(rest); }
    out.retain(|g| !g.1.is_empty());
    out
}

fn options_raw(t: &str, face: &str, opts: &Value) -> Vec<Opt> {
    let id = face_id(t, face);
    let mut v = vec![sl("opacity", "Opacity", 1.0, 0.15, 1.0, 0.05), sl("rotation", "Angle (or twist it by its corner)", 0.0, 0.0, 359.0, 1.0),
        sl("tiltY", "3D: turned to the side", 0.0, -60.0, 60.0, 1.0), sl("tiltX", "3D: leaned back or forward", 0.0, -60.0, 60.0, 1.0),
        dd("shadow", "Shadow", "", &[("", "Like Settings"), ("off", "Off"), ("soft", "Soft"), ("strong", "Strong"), ("glow", "Glow")]),
        sl("shadowDistance", "Shadow distance", 6.0, 0.0, 30.0, 1.0), col("shadowColor", "Shadow or glow colour"),
        dd("frame", "Frame (Windows → Frame theme)", "", &[("", "Like Settings"), ("on", "On"), ("off", "Off")])];
    // (pulled out of its shape: one press and it's flat again)
    if crate::wshape::Pose::of(opts).shaped() { v.push(o("flat", "", Ctl::Go("Make it flat again"))); }
    if carded(t, id) {
        v.extend(background());
        v.push(sl("blurStrength", "Blur strength", 0.8, 0.1, 1.0, 0.05));
        v.push(sl("radius", "Rounding", -1.0, 0.0, 100.0, 1.0));
    }
    if id == "dot" {
        v.push(ch("dotTone", "Card colour", "dark", &[("dark", "Dark"), ("light", "Light")]));
        v.push(dd("background", "Background", "normal", &[("blur", "Blur"), ("normal", "Opacity"), ("clear", "Clear")]));
        v.push(sl("bgOpacity", "Background opacity (with Opacity)", 1.0, 0.0, 1.0, 0.05));
        v.push(sl("blurStrength", "Blur strength", 0.8, 0.1, 1.0, 0.05));
        v.push(col("accentColor", "Accent colour"));
        if t == "clock" { v.extend([tg("showDate", "Day and date", true), tg("showSeconds", "Seconds dot", true), tg("hour12", "12-hour", crate::settings::get("bar.clock.hour12").as_bool() == Some(true)), tg("offDots", "Show unlit dots", true)]); }
        if t == "wellbeing" { v.extend(wellbeing(id)); }
        return v;
    }
    if (t == "clock" && !matches!(id, "manga" | "aero" | "aqua" | "darkaero" | "paper")) || (t == "media" && id == "controls") { v.extend([col("mainColor", "Main colour"), col("accentColor", "Accent colour")]); }
    if matches!(t, "cpu" | "ram" | "temp" | "disk" | "battery") && id == "circle" { v.extend([tg("sineWave", "Wavy ring", true), sl("lineThickness", "Line thickness", 8.0, 3.0, 16.0, 1.0)]); }
    if t == "media" && id == "simpleLyrics" { v.push(dd("lyricsStyle", "How lines come in", "scroll", &[("scroll", "Scroll"), ("pop", "Pop"), ("slide", "Slide"), ("words", "Word by word"), ("typewriter", "Typed"), ("mask", "Mask")])); }
    // (karaoke's own two lines unless Mask is picked: one of Simple lyrics' other ways, left from before, counts as those)
    if t == "media" && id == "karaoke" { v.push(dd("lyricsStyle", "How lines come in", "karaoke", &[("karaoke", "Karaoke"), ("mask", "Mask")])); }
    let masked = t == "media" && crate::lyrmask::picked(id, opts);
    // (a translation under each line: where the words go is said right under its switch)
    if t == "media" && matches!(id, "lyrics" | "simpleLyrics" | "karaoke") {
        let note = if crate::lyrtrans::local(&crate::settings::current()) { "Into (by Ollama, on this PC)" } else { "Into (the words go to Google's translator)" };
        v.extend([tg("lyricsTranslate", "Translation under each line", false),
            ddv("lyricsTranslateTo", note, "", std::iter::once((String::new(), "The shell's language".to_string())).chain(crate::translate::TO.iter().map(|l| (l.0.to_string(), l.1.to_string()))).collect())]);
        if masked { v.push(tg("lyricsVignette", "Soft shade behind the words", false)); }
    }
    if t == "media" && matches!(id, "lyrics" | "simpleLyrics" | "karaoke") {
        if id != "karaoke" || masked { v.push(sl("lyricsLines", "Lines before and after", if id == "lyrics" { 2.0 } else { 1.0 }, 0.0, 4.0, 1.0)); }
        v.extend([ch("lyricsAlignment", "Alignment", if id == "karaoke" || masked { "center" } else { "left" }, &[("left", "Left"), ("center", "Centre"), ("right", "Right")]),
            tg("showNoLyrics", "Say when there are no lyrics", true),
            col("lyricsColor", "Lyrics colour"), col("lyricsSungColor", "Colour of the line being sung"),
            sl("lyricsOffset", "Timing: later (+) or earlier (−), seconds", 0.0, -3.0, 3.0, 0.1),
            // (the song's cover as the widget's background: the card's has it blurred, as it always did)
            ch("lyricsCover", "Song cover behind the lyrics", if id == "lyrics" { "blur" } else { "off" }, &[("off", "Off"), ("blur", "Blurred"), ("picture", "Picture")])]);
    }
    if t == "media" && id == "full" { v.extend([tg("showBars", "Visualiser behind it", true), tg("continuous", "Smooth visualiser", false)]); }
    if t == "clock" && matches!(id, "analog" | "materialAnalog" | "lumen") { v.push(tg("showSeconds", "Seconds hand", true)); }
    if t == crate::wcustom::KIND {
        v.extend([o("", "Put it together", Ctl::Go("Open the workbench")), o("name", "Its name", Ctl::Text(String::new()))]);
        v.extend([head("Its card's colour"), col("cardCol", "Card colour"), col("cardCol2", "Second colour (it blends into it)"), sl("gradTurn", "Which way it blends", 90.0, 0.0, 345.0, 15.0), sl("cardA", "How solid that colour is", 1.0, 0.0, 1.0, 0.05)]);
    }
    if t == "clock" && matches!(id, "orbit" | "binary" | "manga" | "aero" | "aqua" | "darkaero" | "paper") { v.push(tg("showSeconds", "Seconds", true)); }
    if t == "clock" && id == "binary" { v.push(tg("showDigits", "The digits under it", true)); }
    if t == "clock" && id == "outline" { v.extend([tg("showDate", "Day and date", true), o("font", "Font", Ctl::Font)]); }
    if t == "clock" && matches!(id, "digital" | "minimal" | "lockscreen" | "stacked" | "material" | "lumen" | "cyber") { v.push(o("font", "Font", Ctl::Font)); }
    // (12-hour for every clock with digits; the Dot and Cyberpunk ones have their own above/below)
    if t == "clock" && matches!(id, "digital" | "minimal" | "lockscreen" | "stacked" | "material" | "stretched" | "flip" | "orbit" | "binary" | "day" | "segments" | "tuner" | "outline" | "manga" | "aero" | "aqua" | "darkaero" | "paper") { v.push(tg("hour12", "12-hour", crate::settings::get("bar.clock.hour12").as_bool() == Some(true))); }
    // (the stretched clock: how thick its lines are)
    if t == "clock" && id == "stretched" { v.push(sl("penWidth", "Line thickness", 24.0, 8.0, 40.0, 1.0)); }
    if t == "clock" && matches!(id, "digital" | "minimal" | "lockscreen" | "stacked" | "material" | "cyber" | "stretched") {
        let mode = opts["colorMode"].as_str().unwrap_or("solid");
        v.push(dd("colorMode", "Colouring", "solid", &[("solid", "One colour"), ("gradient", "A gradient"), ("digits", "A colour for each digit")]));
        if mode == "gradient" {
            v.push(dd("gradDir", "The gradient goes", "down", &[("down", "Top to bottom"), ("up", "Bottom to top"), ("right", "Left to right"), ("left", "Right to left"),
                ("downRight", "Top left to bottom right"), ("upLeft", "Bottom right to top left"), ("upRight", "Bottom left to top right"), ("downLeft", "Top right to bottom left")]));
            v.extend([col("gradFrom", "Gradient from"), col("gradTo", "Gradient to")]);
        }
        if mode == "digits" { v.extend([col("digit1", "First digit (hours)"), col("digit2", "Second digit (hours)"), col("digit3", "Third digit (minutes)"), col("digit4", "Fourth digit (minutes)")]); }
    }
    // (the Manga sheet: how solid its paper is, how round its corners)
    if id == "manga" && t != "date" { v.extend([sl("bgOpacity", "Background opacity", 1.0, 0.0, 1.0, 0.05), sl("radius", "Rounding", -1.0, 0.0, 100.0, 1.0)]); }
    // (the Aero cards: the same, and whether there's a landscape behind the glass)
    if matches!(id, "aero" | "aqua" | "darkaero") {
        v.extend([sl("bgOpacity", "Background opacity", 1.0, 0.0, 1.0, 0.05), sl("radius", "Rounding", -1.0, 0.0, 100.0, 1.0)]);
        v.push(if id == "aqua" { tg("scenery", "Fish, seaweed and water light", true) } else if id == "darkaero" { tg("scenery", "Ripples", true) } else { tg("scenery", "Clouds and hills", true) });
    }
    if matches!(id, "manga" | "aero" | "aqua" | "darkaero") && t == "clock" { v.push(tg("showDate", "Day and date", true)); }
    // (the Paper sheet: the same, and whether its fibres show)
    if id == "paper" {
        v.extend([sl("bgOpacity", "Background opacity", 1.0, 0.0, 1.0, 0.05), sl("radius", "Rounding", -1.0, 0.0, 100.0, 1.0), tg("grain", "Paper grain", true)]);
        if t == "clock" { v.push(tg("showDate", "Day and date", true)); }
    }
    if id == "manga" && t == "image" { v.push(tg("blackWhite", "Black and white", true)); }
    // (the Cyberpunk panel: its two neon colours, whether it's there at all, how dark)
    if id == "cyber" {
        v.push(dd("store:theme.cyber.colours", "Colours (every Cyberpunk widget and the Cyberpunk style)", "hud", &[("hud", "HUD red"), ("yellow", "2077 yellow"), ("edgerunners", "Edgerunners")]));
        if t != "clock" { v.extend([col("mainColor", "Main colour"), col("accentColor", "Accent colour"), tg("frame", "The panel behind it", true), sl("bgOpacity", "Panel opacity", crate::wcyber::plate_alpha(), 0.0, 1.0, 0.05)]); }
        if t == "text" { v.push(o("cyberLabel", "Its tag", Ctl::Text("Transmission".into()))); }
    }
    if t == "clock" && id == "cyber" { v.extend([tg("frame", "The panel behind it", true), tg("glitch", "A glitch now and then", true), tg("hour12", "12-hour", crate::settings::get("bar.clock.hour12").as_bool() == Some(true))]); }
    if t == "text" { v.push(o("textContent", "Text", Ctl::Text(String::new()))); }
    // (the words-only widgets: a font and colours of their own; the Cyberpunk looks have their own)
    if !matches!(id, "cyber" | "manga" | "aero" | "aqua" | "darkaero" | "paper") && matches!(t, "greeting" | "date" | "text") {
        v.push(o("font", "Font", Ctl::Font));
        v.push(col("mainColor", if t == "text" || id == "compact" { "Colour" } else { "Main colour" }));
        if t != "text" && id != "compact" { v.push(col("accentColor", "Second line colour")); }
    }
    if t=="usage" && id=="bars" {
        v.extend([o("font", "Font", Ctl::Font),col("mainColor","Label colour"),col("accentColor","Bar colour")]);
    }
    if t == "usage" && id == "segments" { v.extend([col("mainColor", "Label colour"), col("accentColor", "Level colour")]); }
    if t == "image" { v.insert(0, o("imagePath", "Picture", Ctl::File)); }
    // (what it makes, first: also picked on the widget itself)
    if t == "convert" { v.insert(0, ddv("format", "Makes", crate::wconvert::DEFAULT, crate::wconvert::choices())); }
    if t == "download" { v.insert(0, ddv("format", "Makes", crate::wdownload::DEFAULT, crate::wdownload::choices())); }
    if t == crate::wterm::KIND { v.splice(0..0, crate::wterm::options(opts)); }
    if t == "github" { v.push(o("store:widgets.github.user", "GitHub username", Ctl::Text(String::new()))); }
    // (the Apps widget: its apps first, the reason it's there; the rest after the usual ones)
    if t == "apps" { v.splice(0..0, [head("Apps"), o("apps", "Apps (a click starts one)", Ctl::Apps), head("Widget")]); v.extend(apps(id, opts)); }
    if t == "visualizer" { v.extend(visualiser(id).into_iter().filter(|o| !matches!(id, "manga" | "aero" | "aqua" | "darkaero" | "paper") || !matches!(o.key.as_str(), "barColor" | "barColor2" | "edgeFade" | "dynamicOpacity"))); }
    if t == "media" && id == "round" { v.extend(record(opts)); }
    if t == "wellbeing" {
        if !matches!(id, "ring" | "manga" | "aero" | "aqua" | "darkaero" | "paper") { v.push(col("mainColor", "Main colour")); }
        if !matches!(id, "manga" | "aero" | "aqua" | "darkaero" | "paper") { v.push(col("accentColor", "Accent colour")); }
        v.extend(wellbeing(id));
    }
    v
}

/// the Apps widget: which apps (in order), then how their tiles look and sit
fn apps(id: &str, opts: &Value) -> Vec<Opt> {
    let shape = opts["tileShape"].as_str().unwrap_or("");
    let mut v = vec![head("Tiles"),
        dd("tileShape", "Shape", "", &[("", if id == "honeycomb" { "Hexagon (the pattern's own)" } else { "Squircle (the pattern's own)" }), ("squircle", "Squircle"), ("rounded", "Rounded square"),
            ("circle", "Circle"), ("hexagon", "Hexagon"), ("none", "None (only the icons)")])];
    let shape = if shape.is_empty() { if id == "honeycomb" { "hexagon" } else { "squircle" } } else { shape };
    // (a hexagon's: the slider spread over the corners it can have, its default the roundest, as
    // drawn before (#627))
    if matches!(shape, "squircle" | "rounded") { v.push(sl("tileRadius", "Corner size (% of the tile)", 28.0, 0.0, 50.0, 1.0)); }
    if shape == "hexagon" { v.push(sl("tileRadius", "Corner size", 50.0, 0.0, 50.0, 1.0)); }
    if shape == "squircle" { v.push(sl("cornerSmoothing", "Corner smoothing", 0.8, 0.0, 1.0, 0.05)); }
    if shape != "none" {
        v.extend([sl("tileOpacity", "Tile opacity (with Transparency)", 0.85, 0.0, 1.0, 0.05), col("tileColor", "Tile colour"), tg("tileBorder", "A thin edge", true)]);
    }
    v.push(sl("iconSize", "Icon size (% of the tile)", if shape == "none" { 100.0 } else { 62.0 }, 20.0, 100.0, 1.0));
    v.push(head("Layout"));
    if !matches!(id, "circle" | "diamond" | "pyramid") {
        let mut l = vec![("0".to_string(), "As many as fit best".to_string())];
        l.extend(nums(&[1, 2, 3, 4, 5, 6, 7, 8, 10, 12], ""));
        v.push(ddv("columns", if matches!(id, "wave" | "zigzag") { "Apps in a row" } else { "Columns" }, "0", l));
    }
    v.extend([sl("gap", "Gap (% of a tile)", 22.0, 0.0, 100.0, 1.0), sl("maxTile", "Biggest a tile gets", 160.0, 32.0, 400.0, 4.0),
        tg("labels", "Names under them", false), col("labelColor", "Name colour")]);
    v
}

/// the Wellbeing widget: what each look shows, the daily goal and whether a click opens the page
fn wellbeing(id: &str) -> Vec<Opt> {
    let hours: &[(&str, &str)] = &[("goal", "Your daily goal (else 8 h)"), ("2", "2 hours"), ("4", "4 hours"), ("6", "6 hours"), ("8", "8 hours"), ("10", "10 hours"), ("12", "12 hours")];
    let mut v = vec![head("What it shows")];
    match id {
        "card" | "dot" => v.extend([dd("apps", "Busiest apps", "3", &[("0", "None"), ("1", "1"), ("2", "2"), ("3", "3"), ("4", "4"), ("5", "5")]),
            tg("showDiff", "Against yesterday", true), tg("showGoal", "The goal as a bar", true), tg("showWeek", "This week as little bars", true)]),
        "ring" => v.extend([dd("fullAt", "The ring is full at", "goal", hours), tg("showTopApp", "The busiest app's icon", true),
            tg("sineWave", "Wavy ring", true), sl("lineThickness", "Line thickness", 8.0, 3.0, 16.0, 1.0), tg("ringCard", "On a card", false)]),
        "week" => v.extend([tg("showAverage", "Daily average", true), tg("goalLine", "The goal as a line", true), tg("showTimes", "Times over the bars", false)]),
        "apps" => v.extend([dd("apps", "How many apps", "5", &[("3", "3"), ("4", "4"), ("5", "5"), ("6", "6"), ("8", "8")]), tg("showIcons", "Icons", true)]),
        _ => {}
    }
    v.push(dd("store:wellbeing.goal", "Daily goal (every Wellbeing widget and the page)", "0",
        &[("0", "None"), ("60", "1 hour"), ("120", "2 hours"), ("180", "3 hours"), ("240", "4 hours"), ("300", "5 hours"), ("360", "6 hours"), ("480", "8 hours"), ("600", "10 hours")]));
    v.push(tg("clickOpens", "A click opens Wellbeing", true));
    v
}

/// the record (Music → Round): how it turns and what's on it, the bars around it (they are the
/// sound's levels, as a visualiser's), then cava's settings
fn record(opts: &Value) -> Vec<Opt> {
    let style = opts["ringStyle"].as_str().unwrap_or("bars");
    let mut v = vec![head("Vinyl"),
        dd("spinSpeed", "Turning speed", "1", &[("0", "Still"), ("0.5", "Slow"), ("1", "Normal"), ("2", "Fast"), ("4", "Faster"), ("13.33", "33 rpm, as a real LP"), ("18", "45 rpm, as a single")]),
        ch("spinDir", "Turns", "cw", &[("cw", "Clockwise"), ("ccw", "Anticlockwise")]),
        sl("discSize", "Size of the record (% of the widget)", 78.0, 40.0, 95.0, 1.0),
        tg("showCover", "The song's cover on it", true), tg("showGrooves", "Grooves", true), tg("showLabel", "Label in the middle", true),
        head("Sound around it"),
        dd("ringStyle", "Shape", "bars", &[("bars", "Bars"), ("dots", "Dots"), ("wave", "A wave"), ("none", "Nothing")])];
    if style == "none" { return v; }
    v.push(ddv("ringBars", if style == "wave" { "Detail" } else { "How many" }, "64", nums(&[16, 24, 32, 48, 64, 96, 128, 180], "")));
    if style != "wave" {
        v.push(dd("ringWidth", "Thickness", "0.6", &[("0.3", "Thin"), ("0.6", "Normal"), ("0.85", "Thick"), ("1", "Touching")]));
        if style == "bars" { v.push(tg("ringRound", "Round ends", false)); }
    } else { v.push(dd("fillOpacity", "Fill", "0.6", &[("0", "Only its outline"), ("0.3", "Faint"), ("0.6", "Soft"), ("0.9", "Strong"), ("1", "Solid")])); }
    v.extend([dd("heightScale", "Height", "1", &[("0.4", "40 %"), ("0.6", "60 %"), ("0.8", "80 %"), ("1", "100 %"), ("1.25", "125 %"), ("1.5", "150 %")]),
        ddv("restHeight", "Height when silent", "3", nums(&[0, 1, 2, 3, 4, 6, 8, 12], " px")),
        ddv("ringGap", "Gap to the record", "0", nums(&[0, 2, 4, 6, 8, 12, 16], " px")),
        tg("ringMirror", "Both halves the same (mirrored)", true),
        dd("ringStart", "The bass sits at", "top", &[("top", "The top"), ("right", "The right"), ("bottom", "The bottom"), ("left", "The left")]),
        tg("ringTurns", "Turns with the record", false),
        tg("ringAlways", "Moves to any sound, not only the song", false),
        tg("dynamicOpacity", "Quiet parts are dimmer", true),
        col("barColor", "Colour"), col("barColor2", "Blend into (the loud parts)")]);
    v.extend(cava_shared());
    v
}

/// the visualiser: its own look, then cava's settings (shared by every visualiser: "store:cava.*")
fn visualiser(id: &str) -> Vec<Opt> {
    let mut bars = vec![("0".to_string(), "As many as fit".to_string())];
    bars.extend(nums(&[8, 12, 16, 24, 32, 48, 64, 96, 128, 160], ""));
    // (where each look starts: wfaces::vis_start)
    let (width0, gap0, fade0, dim0) = crate::wfaces::vis_start(id);
    let dots = id == "dots";
    let mut v = vec![head("Look"), ddv("barCount", if dots { "Columns" } else { "Bars" }, if id == "continuous" { "64" } else { "0" }, bars),
        dd("anchor", "Grows from", if id == "mirror" { "middle" } else { "bottom" }, &[("bottom", "The bottom (up)"), ("top", "The top (down)"), ("middle", "The middle (mirrored)")])];
    if dots {
        v.extend([ddv("barWidth", "Dot size", &format!("{width0}"), nums(&[3, 4, 5, 6, 7, 8, 10, 12, 16, 20], " px")),
            ddv("barSpacing", "Gap between dots", &format!("{gap0}"), nums(&[1, 2, 3, 4, 6, 8, 10, 12, 16], " px")),
            dd("roundness", "Dots", "1", &[("0", "Square"), ("0.5", "Rounded"), ("1", "Round")]),
            dd("smoothing", "Movement", "70", &[("0", "Instant"), ("40", "Snappy"), ("70", "Smooth"), ("120", "Smoother"), ("200", "Slow")]),
            tg("dynamicOpacity", "Quiet columns are dimmer", dim0),
            dd("restHeight", "Lit when silent", "3", &[("0", "Nothing"), ("3", "The first row")])]);
    } else if id != "continuous" {
        v.extend([ddv("barWidth", "Bar width", &format!("{width0}"), nums(&[2, 3, 4, 6, 8, 10, 12, 16, 20, 24, 32, 40], " px")),
            ddv("barSpacing", "Gap between bars", &format!("{gap0}"), nums(&[0, 1, 2, 3, 4, 6, 8, 10, 12, 16, 20], " px")),
            dd("roundness", "Bar ends", "1", &[("0", "Square"), ("0.35", "Slightly round"), ("0.7", "Round"), ("1", "Fully round")]),
            dd("smoothing", "Movement", "70", &[("0", "Instant"), ("40", "Snappy"), ("70", "Smooth"), ("120", "Smoother"), ("200", "Slow")]),
            tg("dynamicOpacity", "Quiet bars are dimmer", dim0)]);
    } else { v.push(dd("fillOpacity", "Fill", "0.9", &[("0.4", "Faint"), ("0.6", "Soft"), ("0.9", "Strong"), ("1", "Solid")])); }
    if !dots { v.push(ddv("restHeight", "Height when silent", "3", nums(&[0, 1, 2, 3, 4, 6, 8, 12], " px"))); }
    v.extend([dd("heightScale", "Height", "1", &[("0.4", "40 %"), ("0.6", "60 %"), ("0.8", "80 %"), ("1", "100 %"), ("1.25", "125 %"), ("1.5", "150 %")]),
        tg("edgeFade", "Fade towards the edges", fade0), col("barColor", "Colour"), col("barColor2", "Blend into (across the widget)")]);
    v.extend(cava_shared());
    v
}

/// cava's own settings, the same for everything that shows the sound ("store:cava.*"): the
/// visualiser widgets, the record's bars, the bar's module
fn cava_shared() -> Vec<Opt> {
    let mut v = vec![
        head("Sound (cava, for every visualiser)"),
        dd("store:cava.method", "Input", "pipewire", &[("pipewire", "PipeWire"), ("pulse", "PulseAudio"), ("alsa", "ALSA"), ("jack", "JACK")]),
        o("store:cava.source", "Source (auto, or a device / monitor name)", Ctl::Text("auto".into())),
        dd("store:cava.channels", "Channels", "stereo", &[("stereo", "Stereo"), ("mono", "Mono")]),
        dd("store:cava.monoOption", "Mono from", "average", &[("average", "Both, averaged"), ("left", "Left"), ("right", "Right")]),
        tg("store:cava.reverse", "Reversed (high notes first)", false),
        ddv("store:cava.bars", "Detail (frequency bands)", "36", nums(&[12, 16, 24, 32, 36, 48, 64, 96, 128], "")),
        ddv("store:cava.framerate", "Frame rate", "60", nums(&[30, 60, 75, 120, 144, 165, 240], " fps")),
        tg("store:cava.autosens", "Automatic sensitivity", true),
        ddv("store:cava.sensitivity", "Sensitivity", "100", nums(&[25, 50, 75, 100, 150, 200, 300, 500], " %")),
        ddv("store:cava.overshoot", "Auto-sensitivity headroom", "20", nums(&[0, 5, 10, 20, 30, 50], " %")),
        ddv("store:cava.lowerCutoff", "Lowest frequency", "50", nums(&[20, 30, 40, 50, 60, 80, 100, 150, 200], " Hz")),
        ddv("store:cava.higherCutoff", "Highest frequency", "10000", nums(&[4000, 6000, 8000, 10000, 12000, 15000, 18000, 20000], " Hz")),
        dd("store:cava.noiseReduction", "Smoothing (noise reduction)", "77", &[("0", "Off (fast, jittery)"), ("20", "20"), ("40", "40"), ("60", "60"), ("77", "77 (cava's default)"), ("90", "90"), ("100", "100 (slow, smooth)")]),
        dd("store:cava.monstercat", "Monstercat smoothing", "0", &[("0", "Off"), ("1", "On"), ("1.5", "Strong"), ("2", "Stronger")]),
        tg("store:cava.waves", "Waves smoothing", false),
        dd("store:cava.sleepTimer", "Stop after silence", "0", &[("0", "Never"), ("1", "1 s"), ("3", "3 s"), ("5", "5 s"), ("10", "10 s"), ("30", "30 s")]),
        head("Equaliser (bass → treble)")];
    for (i, name) in ["Bass", "Low mids", "Mids", "High mids", "Treble"].iter().enumerate() {
        v.push(dd(&format!("store:cava.eq{}", i + 1), name, "1", &[("0", "Off"), ("0.25", "25 %"), ("0.5", "50 %"), ("0.75", "75 %"), ("1", "100 %"), ("1.5", "150 %"), ("2", "200 %"), ("3", "300 %")]));
    }
    v
}

/// the add strip's categories: id, name, the kinds in it (empty: all)
pub const CATEGORIES: &[(&str, &str, &[&str])] = &[
    ("all", "All", &[]),
    ("time", "Time", &["clock", "date", "calendar"]),
    ("media", "Media", &["media", "visualizer", "image", "convert", "download"]),
    ("system", "System", &["terminal", "usage", "cpu", "ram", "temp", "disk", "battery"]),
    ("info", "Info", &["weather", "notifications", "github"]),
    ("own", "Your own", &["custom"]),
    ("you", "Personal", &["user", "greeting", "notes", "text", "wellbeing", "apps", "fingerprint"]),
];

/// ready-made arrangements: id, name, icon, its widgets (kind, look, x, y, w, h)
#[allow(clippy::type_complexity)]
pub const PRESETS: &[(&str, &str, &str, &[(&str, &str, f32, f32, u32, u32)])] = &[
    ("dashboard", "Dashboard", "space_dashboard", &[("clock", "digital", 0.04, 0.06, 380, 160), ("weather", "full", 0.04, 0.30, 380, 150), ("calendar", "month", 0.80, 0.06, 280, 260),
        ("cpu", "circle", 0.04, 0.55, 150, 150), ("ram", "circle", 0.13, 0.55, 150, 150), ("disk", "circle", 0.22, 0.55, 150, 150), ("media", "full", 0.70, 0.80, 420, 140), ("github", "default", 0.33, 0.78, 560, 190)]),
    ("media", "Media station", "queue_music", &[("media", "round", 0.06, 0.28, 360, 360), ("media", "lyrics", 0.32, 0.30, 520, 300), ("visualizer", "bars", 0.06, 0.78, 1500, 160), ("clock", "minimal", 0.06, 0.06, 260, 100)]),
    ("minimal", "Minimal", "crop_free", &[("clock", "lockscreen", 0.33, 0.28, 600, 320)]),
    ("dot", "Dot", "grid_4x4", &[("clock", "dot", 0.04, 0.06, 420, 220), ("date", "dot", 0.04, 0.30, 420, 150), ("weather", "dot", 0.04, 0.46, 200, 170),
        ("battery", "dot", 0.155, 0.46, 170, 170), ("cpu", "dot", 0.80, 0.06, 170, 170), ("ram", "dot", 0.895, 0.06, 170, 170), ("media", "dot", 0.70, 0.82, 420, 150)]),
    ("cyber", "Cyberpunk", "memory", &[("clock", "cyber", 0.04, 0.06, 460, 190), ("date", "cyber", 0.04, 0.27, 380, 150), ("weather", "cyber", 0.04, 0.43, 320, 190),
        ("usage", "cyber", 0.78, 0.06, 340, 210), ("user", "cyber", 0.78, 0.28, 340, 150), ("media", "cyber", 0.70, 0.76, 420, 200), ("notifications", "cyber", 0.04, 0.74, 420, 200)]),
    ("manga", "Manga", "edit", &[("clock", "manga", 0.03, 0.07, 330, 160), ("weather", "manga", 0.03, 0.235, 330, 160), ("usage", "manga", 0.03, 0.40, 330, 110),
        ("user", "manga", 0.03, 0.74, 330, 170), ("greeting", "manga", 0.396, 0.07, 400, 130),
        ("calendar", "manga", 0.835, 0.07, 260, 250), ("notes", "manga", 0.835, 0.32, 260, 280), ("media", "manga", 0.762, 0.74, 400, 176)]),
    ("aero", "Frutiger Aero", "bubble_chart", &[("clock", "aero", 0.03, 0.07, 330, 160), ("weather", "aero", 0.03, 0.235, 330, 160), ("usage", "aero", 0.03, 0.40, 330, 110),
        ("user", "aero", 0.03, 0.74, 330, 170), ("greeting", "aero", 0.396, 0.07, 400, 130),
        ("calendar", "aero", 0.835, 0.07, 260, 250), ("notes", "aero", 0.835, 0.32, 260, 280), ("media", "aero", 0.762, 0.74, 400, 176)]),
    ("aqua", "Aqua Aero", "water", &[("clock", "aqua", 0.03, 0.07, 330, 160), ("weather", "aqua", 0.03, 0.235, 330, 160), ("usage", "aqua", 0.03, 0.40, 330, 110),
        ("user", "aqua", 0.03, 0.74, 330, 170), ("greeting", "aqua", 0.396, 0.07, 400, 130),
        ("calendar", "aqua", 0.835, 0.07, 260, 250), ("notes", "aqua", 0.835, 0.32, 260, 280), ("media", "aqua", 0.762, 0.74, 400, 176)]),
    ("darkaero", "Dark Aero", "flare", &[("clock", "darkaero", 0.03, 0.07, 330, 160), ("weather", "darkaero", 0.03, 0.235, 330, 160), ("usage", "darkaero", 0.03, 0.40, 330, 110),
        ("user", "darkaero", 0.03, 0.74, 330, 170), ("greeting", "darkaero", 0.396, 0.07, 400, 130),
        ("calendar", "darkaero", 0.835, 0.07, 260, 250), ("notes", "darkaero", 0.835, 0.32, 260, 280), ("media", "darkaero", 0.762, 0.74, 400, 176)]),
    ("paper", "Paper", "history_edu", &[("clock", "paper", 0.03, 0.07, 330, 160), ("weather", "paper", 0.03, 0.235, 330, 160), ("usage", "paper", 0.03, 0.40, 330, 110),
        ("user", "paper", 0.03, 0.74, 330, 170), ("greeting", "paper", 0.396, 0.07, 400, 130),
        ("calendar", "paper", 0.835, 0.07, 260, 250), ("notes", "paper", 0.835, 0.32, 260, 280), ("media", "paper", 0.762, 0.74, 400, 176)]),
    ("shadow", "Shadow", "dark_mode", &[("clock", "stretched", 0.05, 0.08, 620, 170), ("media", "simpleLyrics", 0.05, 0.80, 700, 120), ("weather", "round", 0.88, 0.08, 110, 220), ("battery", "circle", 0.86, 0.45, 150, 150)]),
];
/// a preset this shell can show whole (every look in it is drawn here)
pub fn preset_ready(p: &[(&str, &str, f32, f32, u32, u32)]) -> bool { p.iter().all(|w| crate::widgets::drawn(w.0, w.1)) }

#[cfg(test)]
mod spec_test {
    #[test]
    fn a_style_gives_widgets_its_look_and_takes_it_back() {
        use serde_json::json;
        let was = vec![json!({"type":"clock","face":"material","w":372,"h":470}), json!({"type":"media","face":"round","w":314,"h":314}),
            json!({"type":"visualizer","face":"bars","w":2508,"h":477}), json!({"type":"date"}), json!({"type":"nothing","face":"x"}),
            // (a second music widget, smaller; one showing lyrics; a clock on another screen)
            json!({"type":"media","face":"controls","w":420,"h":110}), json!({"type":"media","face":"simpleLyrics","w":1031,"h":368}), json!({"type":"clock","face":"digital","screen":"B","w":300,"h":100})];
        let took = [0usize, 1, 2, 3, 7];
        let mut items = was.clone();
        assert!(restyle(&mut items, "cyber", false));
        for (n, (it, w)) in items.iter().zip(&was).enumerate() {
            if !took.contains(&n) { assert_eq!(it, w, "{n}"); continue; }
            assert_eq!((it["face"].as_str(), it["styleWas"]["by"].as_str(), &it["styleWas"]["face"]), (Some("cyber"), Some("cyber"), &w["face"]), "{n}");
            // (a size the look allows)
            let (t, sz) = (it["type"].as_str().unwrap(), (it["w"].as_f64().unwrap() as f32, it["h"].as_f64().unwrap() as f32));
            assert_eq!(clamp(t, "cyber", sz.0, sz.1), sz);
        }
        // (the same style again: nothing to do)
        assert!(!restyle(&mut items, "cyber", false));
        // (another style with looks: from what they were, not from the last style's)
        assert!(restyle(&mut items, "manga", false));
        for n in took { assert_eq!((items[n]["face"].as_str(), &items[n]["styleWas"]["face"], &items[n]["styleWas"]["w"]), (Some("manga"), &was[n]["face"], &was[n]["w"]), "{n}"); }
        assert_eq!(items[5], was[5]);
        // (one given another look by hand keeps it; the rest are as they were)
        items[0]["face"] = "digital".into();
        assert!(restyle(&mut items, "", false));
        assert_eq!(items[0]["face"], "digital");
        assert_eq!(items[1..], was[1..]);
        assert!(items.iter().all(|i| i.get("styleWas").is_none()));
        assert!(!restyle(&mut items, "", false));
        // (one that shows the style's look already: no second one beside it)
        let mut two = vec![json!({"type":"clock","face":"cyber","w":200,"h":100}), json!({"type":"clock","face":"analog","w":400,"h":400})];
        assert!(!restyle(&mut two, "cyber", false));
        // (the lock screen: only what it shows)
        let mut lock = vec![json!({"type":"clock","face":"digital"}), json!({"type":"fingerprint","face":"default"})];
        assert!(restyle(&mut lock, "manga", true));
        assert!(lock.iter().all(|i| i["face"] == "manga"));
        assert_eq!((style_face("cyberpunk"), style_face("manga"), style_face("aero"), style_face("aqua"), style_face("darkaero"), style_face("paper"), style_face("material"), style_face("")), ("cyber", "manga", "aero", "aqua", "darkaero", "paper", "", ""));
    }

    use super::*;

    #[test]
    fn sizes_stay_inside_a_looks_shape() {
        // (a round look stays square, a wide one isn't made taller than its shape allows)
        assert_eq!(clamp("clock", "lumen", 300.0, 500.0), (300.0, 300.0));
        let (w, h) = clamp("media", "controls", 400.0, 400.0);
        assert!(w / h >= 1.59 && h <= 260.0, "{w} {h}");
        assert_eq!(turned_box(100.0, 40.0, 90.0).0.round(), 40.0);
        assert_eq!(norm_angle(-90.0), 270.0);
    }

    #[test]
    fn karaoke_can_have_the_mask_too() {
        // (#87: its lines as the Simple lyrics widget's Mask has them; karaoke itself unless it's picked)
        let keys = |o: &Value| options_for("media", "karaoke", o).into_iter().map(|x| x.key).collect::<Vec<_>>();
        let (plain, mask) = (serde_json::json!({}), serde_json::json!({ "lyricsStyle": "mask" }));
        assert!(keys(&plain).iter().any(|k| k == "lyricsStyle") && !keys(&plain).iter().any(|k| k == "lyricsLines"));
        assert!(keys(&mask).iter().any(|k| k == "lyricsLines"));
        // (the translation: every way the lines come in)
        for face in ["lyrics", "simpleLyrics", "karaoke"] { for st in ["scroll", "pop", "mask"] {
            assert!(options_for("media", face, &serde_json::json!({ "lyricsStyle": st })).iter().any(|k| k.key == "lyricsTranslate"), "{face} {st}");
        } }
        assert!(!options_for("media", "full", &plain).iter().any(|k| k.key == "lyricsTranslate"));
        assert!(!crate::lyrmask::picked("karaoke", &plain) && crate::lyrmask::picked("karaoke", &mask) && !crate::lyrmask::picked("vinyl", &mask));
    }

    #[test]
    fn every_look_is_in_one_group() {
        for t in ["clock", "media", "battery"] {
            let all = faces(t);
            let mut seen: Vec<&str> = face_groups(t).into_iter().flat_map(|g| g.1.into_iter().map(|f| f.0)).collect();
            seen.sort();
            let mut want: Vec<&str> = all.iter().map(|f| f.0).collect();
            want.sort();
            assert_eq!(seen, want, "{t}");
        }
    }

    #[test]
    fn settings_come_in_sections() {
        let v = options_for("clock", "analog", &Value::Null);
        assert_eq!(v[0].ctl, Ctl::Header);
        assert!(v.windows(2).all(|w| !(w[0].ctl == Ctl::Header && w[1].ctl == Ctl::Header)));
        assert!(v.last().is_some_and(|o| o.ctl != Ctl::Header));
        let off = options_for("clock", "analog", &serde_json::json!({ "shadow": "off" }));
        assert!(!off.iter().any(|o| o.key == "shadowColor"));
        let on = options_for("clock", "analog", &serde_json::json!({ "shadow": "soft" }));
        assert!(on.iter().any(|o| o.key == "shadowColor"));
    }

    #[test]
    fn every_option_has_a_name() {
        for k in KINDS { for fc in k.faces { for op in options_for(k.id, fc.id, &Value::Null) { assert!(!op.label.is_empty() || matches!(op.ctl, Ctl::Go(_)), "{} {}", k.id, fc.id); } } }
    }
}
