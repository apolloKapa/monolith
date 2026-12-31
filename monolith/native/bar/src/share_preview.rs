//! Offscreen rendering only. Never request a screen grab, lock the session or read the clipboard.
use crate::{desk, dock, draw::Painter, island, lock, wall, widgets};
use serde_json::{Value, json};
use std::process::Command;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

pub(crate) fn png(mut pic: Pixmap) -> Result<Vec<u8>, String> {
    // Native surfaces use BGRA. PNG wants RGBA.
    for px in pic.data_mut().chunks_exact_mut(4) {
        px.swap(0, 2)
    }
    pic.encode_png().map_err(|e| e.to_string())
}

/// what's under see-through panels: the picture blurred, as the compositor does it (Blur behind
/// panels), and how solid a panel is there
struct Under {
    soft: Pixmap,
    solid: f32,
}
fn under(p: &Painter, out: &Pixmap, s: f32) -> Option<Under> {
    if !crate::draw::blur_on() {
        return None;
    }
    let small = |w: u32, h: u32, src: &Pixmap| {
        let mut to = Pixmap::new(w, h)?;
        to.draw_pixmap(
            0,
            0,
            src.as_ref(),
            &PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            },
            Transform::from_scale(w as f32 / src.width() as f32, h as f32 / src.height() as f32),
            None,
        );
        Some(to)
    };
    let (w, h) = (out.width(), out.height());
    let mut half = small((w / 2).max(1), (h / 2).max(1), out)?;
    half = small((w / 4).max(1), (h / 4).max(1), &half)?;
    let r = (6. * s).round().max(1.) as usize;
    let (hw, hh) = (half.width() as usize, half.height() as usize);
    lock::blur(half.data_mut(), hw, hh, r, 2);
    Some(Under {
        soft: small(w, h, &half)?,
        solid: p.colors.panel.alpha().clamp(0.1, 1.),
    })
}
/// a panel laid on the picture, what's behind it blurred
fn panel(out: &mut Pixmap, src: &Pixmap, x: f32, y: f32, soft: Option<&Under>) {
    if let Some(u) = soft {
        let (w, h) = (out.width() as i32, out.height() as i32);
        let (x, y) = (x.round() as i32, y.round() as i32);
        for sy in 0..src.height() as i32 {
            for sx in 0..src.width() as i32 {
                let (dx, dy) = (x + sx, y + sy);
                if dx < 0 || dy < 0 || dx >= w || dy >= h {
                    continue;
                }
                let a = src.data()[((sy * src.width() as i32 + sx) * 4 + 3) as usize];
                if a == 0 || a == 255 {
                    continue;
                }
                let k = (a as f32 / 255. / u.solid).min(1.);
                let at = ((dy * w + dx) * 4) as usize;
                for c in at..at + 3 {
                    let (from, to) = (out.data()[c] as f32, u.soft.data()[c] as f32);
                    out.data_mut()[c] = (from + (to - from) * k).round() as u8;
                }
            }
        }
    }
    overlay(out, src, x, y);
}

/// Liquid glass bends the wallpaper behind where it's shown: held while a piece at (x, y) is
/// drawn. The wallpaper's copy for it is made on a thread: waited for here (3 s at most)
fn glass(screen: &str, out: &Pixmap, s: f32, x: f32, y: f32) -> crate::finish::GlassCtx {
    let size = (
        (out.width() as f32 / s).round() as u32,
        (out.height() as f32 / s).round() as u32,
    );
    let at = ((x / s).round() as i32, (y / s).round() as i32);
    let ctx = || crate::finish::glass_ctx(screen, wall::path_for(screen), size, at, s);
    if !crate::draw::look().liquid {
        return crate::finish::GlassCtx;
    }
    if !crate::finish::glass_copy_ready() {
        drop(ctx());
        for _ in 0..60 {
            if crate::finish::glass_copy_ready() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    ctx()
}

fn overlay(out: &mut Pixmap, src: &Pixmap, x: f32, y: f32) {
    let (w, h) = (out.width(), out.height());
    lock::blit(
        out.data_mut(),
        w as usize,
        h as usize,
        src,
        x.round() as i32,
        y.round() as i32,
    );
}

fn faces(
    out: &mut Pixmap,
    p: &mut Painter,
    v: &Value,
    locked: bool,
    screen: &str,
    s: f32,
    weather: &desk::Weather,
    own: bool,
) {
    let me = own.then(lock::user).filter(|u| !u.is_empty());
    let avatar = if own { crate::avatar() } else { None };
    let soft = if locked { None } else { under(p, out, s) };
    let media = widgets::Media {
        title: "Monolith".into(),
        artist: "Now playing".into(),
        playing: true,
        pos: 64.,
        len: 180.,
        ..Default::default()
    };
    let song = crate::lyrics::Lyrics {
        state: crate::lyrics::State::Ok,
        lines: vec![(0., "\u{266a}  \u{266a}  \u{266a}".into())],
        ..Default::default()
    };
    let levels: Vec<f32> = (0..64)
        .map(|i| 0.2 + 0.65 * ((i as f32) * 0.4).sin().abs())
        .collect();
    let ctx = widgets::Ctx {
        sys: widgets::Sys {
            cpu: 0.19,
            mem: 0.42,
            gpu: 0.12,
            temp: 45.,
            mem_used: 6 << 30,
            mem_total: 16 << 30,
            ..Default::default()
        },
        weather: Some(weather),
        feed: &[],
        editing: false,
        frost: false,
        media: &media,
        art: None,
        hover: None,
        notes: 0,
        volume: 0.5,
        avatar: avatar.as_ref(),
        lyrics: Some((&song, Some(0))),
        levels: &levels,
        hold: None,
        fp: Default::default(),
    };
    let group = if locked { "lock" } else { "widgets" };
    let (width, height) = (out.width() as f32, out.height() as f32);
    for mut item in widgets::from_items(&v[group]["items"], locked) {
        if (!locked || v["lock"]["perScreen"] == true)
            && !item.screen.is_empty()
            && item.screen != screen
        {
            continue;
        }
        let mut named = false;
        // (your own profile's picture, only for you: everything on it)
        if !own && !matches!(
            item.kind.as_str(),
            "clock"
                | "date"
                | "greeting"
                | "weather"
                | "usage"
                | "media"
                | "visualizer"
                | "cpu"
                | "ram"
                | "temp"
                | "calendar"
        ) {
            let Some(k) = crate::wspec::kind(&item.kind) else { continue };
            if let Some(shown) = super::content::drawn(&item.kind, &item.opts, v) {
                // (words and pictures that go with the theme: public with it, so shown)
                let mut opts = super::project(&super::catalog()["widgets.items"]["items"]["opts"], &item.opts).unwrap_or_else(|| json!({}));
                for (k, x) in shown.as_object().into_iter().flatten() { opts[k.as_str()] = x.clone(); }
                item.opts = opts;
            } else {
                // (what's on it is yours: its card where it stands, with only its name)
                let back = item.opts["background"].as_str().filter(|b| b.len() < 16).unwrap_or("").to_string();
                item.kind = "notes".into();
                item.face = "default".into();
                item.opts = json!({"_name": crate::i18n::tr(k.name), "_icon": k.icon});
                if !back.is_empty() { item.opts["background"] = back.into(); }
            }
            named = true;
        }
        if locked && item.kind == "media" && v["lock"]["media"] == false {
            continue;
        }
        if !own && !named {
            item.opts = super::project(
                &super::catalog()["widgets.items"]["items"]["opts"],
                &item.opts,
            )
            .unwrap_or_default();
        }
        let k = if item.dh > 0.0 {
            s.min(height / item.dh as f32)
        } else {
            s
        };
        let w = (item.w as f32 * k).round().clamp(1., width) as u32;
        let h = (item.h as f32 * k).round().clamp(1., height) as u32;
        let Some(mut pic) = Pixmap::new(w, h) else {
            continue;
        };
        let pose = crate::wshape::Pose::of(&item.opts);
        let a = pose.a;
        let l = pose.lay(w as f32, h as f32);
        let (bw, bh) = (l.bw, l.bh);
        let x = (item.x as f32 * width).clamp(0., (width - bw).max(0.));
        let y = (item.y as f32 * height).clamp(0., (height - bh).max(0.));
        let frosted = soft.as_ref().filter(|_| widgets::glass(&item));
        {
            let _glass = (!locked).then(|| glass(screen, out, s, x, y));
            let ctx = widgets::Ctx {
                frost: frosted.is_some(),
                ..ctx
            };
            let who = me.as_deref().unwrap_or("Guest");
            widgets::paint_as(p, pic.data_mut(), w, h, s, &item, &ctx, who);
        }
        if let Some(m) = &l.map {
            crate::wshape::blit(&mut out.as_mut(), &pic, m, 1., 0., -x, -y);
            continue;
        }
        if a == 0. {
            panel(out, &pic, x, y, frosted);
            continue;
        }
        let t = Transform::from_translate(-(w as f32) / 2., -(h as f32) / 2.)
            .post_rotate(a)
            .post_translate(x + bw / 2., y + bh / 2.);
        out.draw_pixmap(
            0,
            0,
            pic.as_ref(),
            &PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            },
            t,
            None,
        );
    }
}

fn desktop(
    out: &mut Pixmap,
    p: &mut Painter,
    v: &Value,
    screen: &str,
    s: f32,
    weather: &desk::Weather,
    own: bool,
) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let soft = under(p, out, s);
    let mut bar = island::Spec::of(v);
    let here = |hidden: &[String]| !own || !hidden.iter().any(|n| n == screen);
    // (a shared picture never tells which apps you have)
    let pins = if own { crate::bar_settings().0 } else { Vec::new() };
    let apps: Vec<_> = if !pins.is_empty() {
        pins
            .into_iter()
            .map(|(id, icon)| desk::App {
                id,
                icon,
                ..Default::default()
            })
            .collect()
    } else {
        [
            "utilities-terminal",
            "system-file-manager",
            "web-browser",
            "accessories-text-editor",
            "preferences-system",
        ]
        .iter()
        .map(|id| desk::App {
            id: id.to_string(),
            icon: id.to_string(),
            ..Default::default()
        })
        .collect()
    };
    let (fw, _) = bar.frame_wr();
    bar.opts = json!({"frameWidth":fw});
    let data = island::Data {
        cpu: 19,
        mem: 42,
        hms: crate::stats::clock_parts().0,
        weather: Some(weather.clone()),
        volume: Some((0.5, false)),
        battery: Some((0.82, false)),
        ws: (1..=4)
            .map(|idx| crate::niri::Workspace {
                id: idx,
                idx,
                active: idx == 1,
                focused: idx == 1,
                ..Default::default()
            })
            .collect(),
        apps: if bar.desk { apps.clone() } else { Vec::new() },
        ..Default::default()
    };
    if bar.style == "frame" && here(&bar.hidden) {
        let col = p.colors.frame();
        let t = fw * s;
        for (x, y, a, b) in [
            (0., 0., w, t),
            (0., h - t, w, t),
            (0., 0., t, h),
            (w - t, 0., t, h),
        ] {
            Painter::pill(&mut out.as_mut(), x, y, a, b, 0., col);
        }
    }
    let len = if bar.side == 0 {
        bar.width((w / s) as f64, island::content_width(p, &bar, &data, &[]))
            + (2. * island::ear(&bar)).round() as u32
    } else {
        island::side_len(p, &bar, &data, &[], (h / s) as f64)
    };
    let [x, y, a, b] = bar.place(w / s, h / s, len as f32);
    let (a, b) = ((a * s).round() as u32, (b * s).round() as u32);
    if let Some(mut pic) = Pixmap::new(a, b).filter(|_| here(&bar.hidden)) {
        {
            let _glass = glass(screen, out, s, x * s, y * s);
            if bar.side == 0 {
                island::paint(p, pic.data_mut(), a, b, s, &bar, &data, &[], &[]);
            } else {
                island::paint_side(p, pic.data_mut(), a, b, s, &bar, &data, &[], &[]);
            }
        }
        panel(out, &pic, x * s, y * s, soft.as_ref());
    }
    let d = dock::Spec::load();
    if d.enabled && !bar.desk && here(&d.hidden) {
        let (a, b) = d.size(apps.len());
        let (a, b) = ((a as f32 * s).ceil() as u32, (b as f32 * s).ceil() as u32);
        if let Some(mut pic) = Pixmap::new(a, b) {
            let gap = d.margin as f32 * s;
            let x = match d.edge.as_str() {
                "left" => gap,
                "right" => w - a as f32 - gap,
                _ => (w - a as f32) / 2.,
            };
            let y = if d.vert() {
                (h - b as f32) / 2.
            } else if d.top {
                gap
            } else {
                h - b as f32 - gap
            };
            {
                let _glass = glass(screen, out, s, x, y);
                dock::paint(
                    p,
                    pic.data_mut(),
                    a,
                    b,
                    s,
                    &d,
                    &apps,
                    None,
                    Default::default(),
                    &[],
                    &mut Default::default(),
                    0.,
                    None,
                    None,
                    &mut Vec::new(),
                );
            }
            panel(out, &pic, x, y, soft.as_ref());
        }
    }
}

/// the home and lock screens as drawn, and the wallpaper alone (none: it couldn't be read). In the
/// buffers' order (BGRA)
pub(crate) struct Drawn {
    pub home: Pixmap,
    pub lock: Pixmap,
    pub wallpaper: Option<Pixmap>,
}

/// (the first format's file, for the gallery's own tests: community_share.rs makes today's)
#[cfg(test)]
pub(crate) fn render(screen: &str, lw: i32, lh: i32) -> Result<Vec<u8>, String> {
    let mut v = crate::prefs::load();
    // Export the same display shown in the preview, without its connector name.
    for group in ["widgets", "lock"] {
        if group == "lock" && v["lock"]["perScreen"] != true {
            continue;
        }
        if let Some(items) = v[group]["items"].as_array_mut() {
            if items.iter().any(|i| i["screen"] == screen) {
                items.retain(|i| {
                    i["screen"]
                        .as_str()
                        .is_none_or(|s| s.is_empty() || s == screen)
                });
            }
        }
    }
    let fields = super::portable_settings(&json!({"data":v}))
        .map_err(|_| "Choose a theme in Settings before sharing.")?;
    let made = pictures(screen, lw, lh, &v, false, 1920.)?;
    let wallpaper = made.wallpaper.map(png).transpose()?.unwrap_or_default();
    let images = [png(made.home)?, png(made.lock)?, wallpaper];
    let mut out=json!({"format":"monolith-share-v1","settings":fields,"sizes":images.each_ref().map(Vec::len)}).to_string().into_bytes();
    out.push(b'\n');
    for image in images {
        out.extend(image);
    }
    Ok(out)
}

/// the look in `v` (the settings this process works on) as it is on a screen `lw` x `lh`, at most
/// `most` pixels long. `own`: for yourself alone, so with every widget and your name; else only
/// what a shared theme may show
pub(crate) fn pictures(
    screen: &str,
    lw: i32,
    lh: i32,
    v: &Value,
    own: bool,
    most: f32,
) -> Result<Drawn, String> {
    let (lw, lh) = if lw >= 320 && lh >= 240 {
        (lw as f32, lh as f32)
    } else {
        (1920., 1080.)
    };
    let s = (most / lw.max(lh))
        .min(1.)
        .min((2073600. / (lw * lh)).sqrt());
    let (w, h) = ((lw * s).floor() as u32, (lh * s).floor() as u32);
    if w.min(h) < 100 {
        return Err(
            "Display aspect ratio is unsupported. Export a profile and use manual screenshots."
                .into(),
        );
    }
    let mut p = Painter::new();
    let path = wall::path_for(screen);
    let mut desk = Pixmap::new(w, h).ok_or("Invalid display size")?;
    desk.fill(p.colors.frame());
    let mut wallpaper = None;
    if let Some(bytes) = path.as_ref().and_then(|path| wall::render_big(path, w, h)) {
        desk.data_mut().copy_from_slice(&bytes);
        wallpaper = Some(desk.clone());
    }
    let weather = desk::Weather {
        temp: 19.,
        feels: 19.,
        day: true,
        ..Default::default()
    };
    faces(&mut desk, &mut p, v, false, screen, s, &weather, own);
    desktop(&mut desk, &mut p, v, screen, s, &weather, own);
    let mut locked =
        lock::backdrop(path.as_ref(), w, h, p.colors.frame).ok_or("Cannot render lock screen")?;
    let (me, face) = if own {
        (lock::user(), crate::avatar())
    } else {
        ("Guest".into(), None)
    };
    faces(&mut locked, &mut p, v, true, screen, s, &weather, own);
    let (iw, ih) = lock::island_size(&mut p, s, Some(&weather));
    if let Some(mut layer) = Pixmap::new((iw * s).ceil() as u32, (ih * s).ceil() as u32) {
        lock::island(&mut p, &mut layer.as_mut(), iw, s, Some(&weather));
        overlay(&mut locked, &layer, (w as f32 - iw * s) / 2., 0.);
    }
    let (pw, ph) = lock::WHO;
    if let Some(mut layer) = Pixmap::new((pw * s).ceil() as u32, (ph * s).ceil() as u32) {
        lock::who(
            &mut p,
            &mut layer.as_mut(),
            s,
            &lock::Who {
                user: &me,
                typed: 0,
                message: "",
                checking: false,
                wrong: false,
                avatar: face.as_ref(),
                hover: None,
                hold: None,
                layout: "",
            },
        );
        let own = &v["lock"]["passwordAt"][screen.replace('.', "_").as_str()];
        let pos = if v["lock"]["perScreen"] == true && own["x"].is_number() && own["y"].is_number()
        {
            own
        } else {
            &v["lock"]["password"]
        };
        let x = pos["x"].as_f64().unwrap_or(0.5) as f32 * w as f32 - pw * s / 2.;
        let y = pos["y"].as_f64().unwrap_or(0.86) as f32 * h as f32 - ph * s / 2.;
        overlay(
            &mut locked,
            &layer,
            x.clamp(0., (w as f32 - pw * s).max(0.)),
            y.clamp(0., (h as f32 - ph * s).max(0.)),
        );
    }
    Ok(Drawn {
        home: desk,
        lock: locked,
        wallpaper,
    })
}

#[test]
fn offscreen_bundle() {
    let key = "MONOLITH_PREVIEW_FIXTURE";
    if std::env::var_os(key).is_none() {
        let dir = std::env::temp_dir().join(format!("gallery-render-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "profiles::community::preview::offscreen_bundle",
                "--nocapture",
            ])
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", dir.join(".config"))
            .env("USER", "PRIVATEUSER")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .env(key, "1")
            .status()
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(status.success());
        return;
    }
    let file = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join("PRIVATEWALL.png");
    let mut pic = Pixmap::new(480, 270).unwrap();
    pic.fill(tiny_skia::Color::from_rgba8(36, 67, 123, 255));
    pic.save_png(&file).unwrap();
    let v = json!({"wallpaper":{"path":file},"theme":{"radius":12},"weather":{"location":"PRIVATELOCATION"},
    "widgets":{"items":[{"type":"greeting","x":0.1,"y":0.1},{"type":"clock","face":"material","x":0.3,"y":0.4},{"type":"notes","opts":{"text":"PRIVATENOTE"}}]},
    "lock":{"items":[{"type":"clock","face":"stacked","x":0.2,"y":0.2},{"type":"weather","x":0.7,"y":0.3}]},
    "bar":{"height":40,"style":"frame"}});
    assert!(crate::settings::replace_all(&v));
    let bytes = render("", 1280, 720).unwrap();
    let split = bytes.iter().position(|b| *b == 10).unwrap();
    let head: Value = serde_json::from_slice(&bytes[..split]).unwrap();
    assert_eq!(head["format"], "monolith-share-v1");
    assert_eq!(
        head["settings"]["widgets.items"].as_array().unwrap().len(),
        3
    );
    assert_eq!(head["settings"]["lock.items"].as_array().unwrap().len(), 2);
    assert!(!head.to_string().contains("PRIVATE"));
    let mut rest = &bytes[split + 1..];
    let mut pics = Vec::new();
    for size in head["sizes"].as_array().unwrap() {
        let len = size.as_u64().unwrap() as usize;
        let pic = Pixmap::decode_png(&rest[..len]).unwrap();
        assert_eq!((pic.width(), pic.height()), (1280, 720));
        pics.push(pic);
        rest = &rest[len..];
    }
    assert!(rest.is_empty());
    assert_eq!(pics[2].data()[..4], [36, 67, 123, 255]);
    assert_ne!(pics[0].data(), pics[2].data());
    assert_ne!(pics[0].data(), pics[1].data());
    if let Some(path) = std::env::var_os("MONOLITH_SHARE_FIXTURE") {
        use std::io::Write;
        std::fs::File::create_new(path)
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
}
