//! Offscreen rendering only. Never request a screen grab, lock the session or read the clipboard.
use crate::{desk, dock, draw::Painter, island, lock, wall, widgets};
use serde_json::{Value, json};
use std::process::Command;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

pub fn choose(screen: (String, i32, i32)) {
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_busy) = BUSY.try_lock() else { return };
    let start = format!(
        "--filename={}/My look.monolith-share",
        std::env::var("HOME").unwrap_or_default()
    );
    let result = Command::new("zenity")
        .args([
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title=Save previews and wallpaper locally for review",
            &start,
        ])
        .output();
    let msg = match result {
        Ok(o) if !o.status.success() => return,
        Ok(o) => {
            let raw = String::from_utf8_lossy(&o.stdout);
            let path = std::path::Path::new(raw.trim_end_matches('\n'));
            if path.extension().and_then(|x| x.to_str()) != Some("monolith-share") {
                "Keep the .monolith-share extension.".to_owned()
            } else {
                match render(&screen.0, screen.1, screen.2) {
                    Ok(bytes) if crate::secure::write_private(path, &bytes) => {
                        crate::reap::bg(
                            Command::new("xdg-open")
                                .arg(
                                    "https://monolith-shell.apollonkapa.workers.dev/themes#publish",
                                )
                                .spawn(),
                        );
                        "Choose your .monolith-share file in the gallery. Check both images before publishing.".to_owned()
                    }
                    Ok(_) => "Could not save your previews.".to_owned(),
                    Err(e) => e,
                }
            }
        }
        Err(_) => "Sharing needs the Zenity file chooser.".to_owned(),
    };
    crate::reap::bg(
        Command::new("notify-send")
            .args(["-a", "Monolith", "Share your look", &msg])
            .spawn(),
    );
}

fn png(mut pic: Pixmap) -> Result<Vec<u8>, String> {
    // Native surfaces use BGRA. PNG wants RGBA.
    for px in pic.data_mut().chunks_exact_mut(4) {
        px.swap(0, 2)
    }
    pic.encode_png().map_err(|e| e.to_string())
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
) {
    let media = widgets::Media {
        title: "Monolith".into(),
        artist: "Now playing".into(),
        playing: true,
        pos: 64.,
        len: 180.,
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
        avatar: None,
        lyrics: None,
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
        if !matches!(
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
        ) {
            continue;
        }
        if locked && item.kind == "media" && v["lock"]["media"] == false {
            continue;
        }
        item.opts = super::project(
            &super::catalog()["widgets.items"]["items"]["opts"],
            &item.opts,
        )
        .unwrap_or_default();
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
        widgets::paint_as(p, pic.data_mut(), w, h, s, &item, &ctx, "Guest");
        let a = crate::wspec::rot(&item.opts);
        let (bw, bh) = crate::wspec::turned_box(w as f32, h as f32, a);
        let x = (item.x as f32 * width).clamp(0., (width - bw).max(0.));
        let y = (item.y as f32 * height).clamp(0., (height - bh).max(0.));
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

fn desktop(out: &mut Pixmap, p: &mut Painter, v: &Value, s: f32, weather: &desk::Weather) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let mut bar = island::Spec::of(v);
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
        ..Default::default()
    };
    if bar.style == "frame" {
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
    if let Some(mut pic) = Pixmap::new(a, b) {
        if bar.side == 0 {
            island::paint(p, pic.data_mut(), a, b, s, &bar, &data, &[], &[]);
        } else {
            island::paint_side(p, pic.data_mut(), a, b, s, &bar, &data, &[], &[]);
        }
        overlay(out, &pic, x * s, y * s);
    }
    let d = dock::Spec::load();
    if d.enabled && !bar.desk {
        let apps: Vec<_> = [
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
        .collect();
        let (a, b) = d.size(apps.len());
        let (a, b) = ((a as f32 * s).ceil() as u32, (b as f32 * s).ceil() as u32);
        if let Some(mut pic) = Pixmap::new(a, b) {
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
            );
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
            overlay(out, &pic, x, y);
        }
    }
}

fn render(screen: &str, lw: i32, lh: i32) -> Result<Vec<u8>, String> {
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
    let (lw, lh) = if lw >= 320 && lh >= 240 {
        (lw as f32, lh as f32)
    } else {
        (1920., 1080.)
    };
    let s = (1920. / lw.max(lh))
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
    let mut wallpaper = Vec::new();
    if let Some(bytes) = path.as_ref().and_then(|path| wall::render_big(path, w, h)) {
        desk.data_mut().copy_from_slice(&bytes);
        wallpaper = png(desk.clone())?;
    }
    let weather = desk::Weather {
        temp: 19.,
        feels: 19.,
        day: true,
        ..Default::default()
    };
    faces(&mut desk, &mut p, &v, false, screen, s, &weather);
    desktop(&mut desk, &mut p, &v, s, &weather);
    let mut locked =
        lock::backdrop(path.as_ref(), w, h, p.colors.frame).ok_or("Cannot render lock screen")?;
    faces(&mut locked, &mut p, &v, true, screen, s, &weather);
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
                user: "Guest",
                typed: 0,
                message: "",
                checking: false,
                wrong: false,
                avatar: None,
                hover: None,
                hold: None,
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
    let images = [png(desk)?, png(locked)?, wallpaper];
    let mut out=json!({"format":"monolith-share-v1","settings":fields,"sizes":images.each_ref().map(Vec::len)}).to_string().into_bytes();
    out.push(b'\n');
    for image in images {
        out.extend(image);
    }
    Ok(out)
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
        2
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
