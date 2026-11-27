//! The volume pop-up: shown a moment whenever the volume or mute changes (the keys, an app, the
//! hub), from one `pactl subscribe` (PipeWire's PulseAudio side) that says when something changed.
//! (A prototype: the real thing would listen to PipeWire itself.)

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::PixmapMut;

use crate::draw::Painter;

pub const W: u32 = 300;
pub const H: u32 = 56;
pub const SHOW_MS: u64 = 1400;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Level { pub volume: f32, pub muted: bool, pub brightness: bool }

fn read() -> Option<Level> {
    let o = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    Some(Level { volume: s.split_whitespace().nth(1)?.parse().ok()?, muted: s.contains("MUTED"), brightness: false })
}

/// a Level each time the output's volume or mute changes (not at the start: that's no change)
pub fn watch(tx: Sender<Level>) {
    std::thread::spawn(move || {
        let mut last = read();
        loop {
            if let Ok(mut child) = Command::new("pactl").arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                if let Some(out) = child.stdout.take() {
                    for line in BufReader::new(out).lines() {
                        let Ok(line) = line else { break };
                        if !(line.contains("'change'") && line.contains(" sink ")) { continue; }
                        // (a key held down sends a run of these: one look a little after)
                        std::thread::sleep(Duration::from_millis(25));
                        let now = read();
                        if now.is_some() && now != last {
                            last = now;
                            if tx.send(now.unwrap()).is_err() { let _ = child.kill(); return; }
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, l: Level) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32, h as f32);
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, hf / 2.0, p.colors.edge);
    Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, hf / 2.0 - s, p.colors.panel);
    let mid = hf / 2.0;
    let icon = if l.brightness { if l.volume < 0.5 { '\u{e1ad}' } else { '\u{e1ac}' } }   // brightness_low / brightness_high
        else if l.muted || l.volume <= 0.001 { '\u{e04f}' } else if l.volume < 0.5 { '\u{e04d}' } else { '\u{e050}' };
    p.text(&mut pm, &icon.to_string(), 18.0 * s, mid, 22.0 * s, if l.muted { p.colors.dim } else { p.colors.text }, true);
    let (bx, bw) = (54.0 * s, wf - 54.0 * s - 66.0 * s);
    let v = l.volume.clamp(0.0, 1.0);
    Painter::pill(&mut pm, bx, mid - 4.0 * s, bw, 8.0 * s, 4.0 * s, p.colors.softer);
    if v > 0.0 { Painter::pill(&mut pm, bx, mid - 4.0 * s, (bw * v).max(8.0 * s), 8.0 * s, 4.0 * s, if l.muted { p.colors.dim } else { p.colors.accent }); }
    let label = if l.muted { "Muted".to_string() } else { format!("{}%", (l.volume * 100.0).round()) };
    p.text(&mut pm, &label, bx + bw + 14.0 * s, mid, 13.5 * s, p.colors.dim, false);
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}
