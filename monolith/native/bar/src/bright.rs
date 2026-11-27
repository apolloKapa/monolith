//! Screen brightness, as the shell does it: a laptop's backlight (brightnessctl), else each
//! monitor's own over DDC/CI (ddcutil, like its buttons). One worker thread owns it: DDC is slow
//! (a tenth of a second or so a write), so the monitors are written one after another and only
//! the newest wish is sent (a held key asks many times). The new level is told at once, for the
//! pop-up, before the slow writing.

use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use calloop::channel::Sender;

pub enum Ask { Up, Down, Set(u32) }

enum Mode { Backlight(u32), Ddc(Vec<(String, u32)>), None }

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn find() -> Mode {
    if let Some(v) = out("brightnessctl", &["-c", "backlight", "-m"]).and_then(|s| s.lines().next()?.split(',').nth(3)?.trim_end_matches('%').parse().ok()) {
        return Mode::Backlight(v);
    }
    let Some(detect) = out("ddcutil", &["detect", "--brief"]) else { return Mode::None };
    let mut list = Vec::new();
    for block in detect.split("\n\n") {
        if !block.lines().any(|l| l.starts_with("Display ")) { continue; }
        let Some(bus) = block.lines().find_map(|l| l.trim().strip_prefix("I2C bus:")).and_then(|b| b.trim().strip_prefix("/dev/i2c-")).map(String::from) else { continue };
        // its brightness now ("VCP 10 C 50 100")
        let v = out("ddcutil", &["--bus", &bus, "getvcp", "10", "--brief"]).and_then(|s| s.split_whitespace().nth(3)?.parse().ok()).unwrap_or(50);
        list.push((bus, v));
    }
    if list.is_empty() { Mode::None } else { Mode::Ddc(list) }
}

/// the worker: asks in, levels (0..1) out
pub fn run(asks: Receiver<Ask>, tx: Sender<f32>) {
    std::thread::spawn(move || {
        let mut mode = find();
        loop {
            let Ok(first) = asks.recv() else { return };
            // (a held key: all the asks waiting, as one)
            let mut wish: Vec<Ask> = vec![first];
            loop { match asks.recv_timeout(Duration::from_millis(15)) { Ok(a) => wish.push(a), Err(RecvTimeoutError::Timeout) => break, Err(_) => return } }
            let step = |v: u32, a: &Ask| -> u32 { match a { Ask::Up => (v + 5).min(100), Ask::Down => v.saturating_sub(5), Ask::Set(n) => (*n).min(100) } };
            match &mut mode {
                Mode::Backlight(v) => {
                    for a in &wish { *v = step(*v, a).max(1); }
                    let _ = tx.send(*v as f32 / 100.0);
                    let _ = Command::new("brightnessctl").args(["-c", "backlight", "set", &format!("{v}%")]).output();
                }
                Mode::Ddc(list) => {
                    for (_, v) in list.iter_mut() { for a in &wish { *v = step(*v, a); } }
                    let avg = list.iter().map(|(_, v)| *v).sum::<u32>() as f32 / list.len() as f32;
                    let _ = tx.send(avg / 100.0);
                    for (bus, v) in list.iter() {
                        let _ = Command::new("ddcutil").args(["--bus", bus, "--noverify", "setvcp", "10", &v.to_string()]).output();
                    }
                }
                Mode::None => { mode = find(); }
            }
        }
    });
}
