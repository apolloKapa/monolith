//! Helpers started and left to run (notify-send, xdg-open, wl-copy, an app, a sound): each is kept
//! here until it ends, then collected. A child that ends is a zombie in the process table until its
//! parent asks how it went; started and forgotten, they piled up for as long as the shell ran
//! (setsid, pw-play, hyprctl, sh, a restarted cava's old one).

use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static KIDS: Mutex<Vec<Child>> = Mutex::new(Vec::new());
static WATCHING: AtomicBool = AtomicBool::new(false);

/// a helper just started, collected once it ends
pub fn bg(c: std::io::Result<Child>) { let _ = ok(c); }

/// as `bg`, saying whether it could be started
pub fn ok(c: std::io::Result<Child>) -> bool {
    let Ok(c) = c else { return false };
    keep(c);
    true
}

/// a child the shell is done with (it may still be running): collected once it ends
pub fn keep(c: Child) {
    if let Ok(mut k) = KIDS.lock() { k.push(c); }
    // (one thread looks every second while there are some; none while there are none)
    if !WATCHING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("reap".into()).spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let mut k = KIDS.lock().unwrap_or_else(|e| e.into_inner());
            k.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
            if k.is_empty() { WATCHING.store(false, Ordering::Release); return; }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_helper_left_to_run_is_collected() {
        let c = std::process::Command::new("true").spawn().unwrap();
        let pid = c.id();
        super::keep(c);
        std::thread::sleep(std::time::Duration::from_millis(2500));
        // (collected: no entry for it any more, not even a zombie's)
        let st = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        assert!(st.is_empty() || !st.contains(") Z "), "{st}");
    }
}

/// a helper whose words the shell reads (pactl subscribe's "Event 'change' on sink", nmcli's
/// "connected"): its messages in English whatever the session's language, its text still UTF-8
/// (SSIDs, device names). Under es_BO, pactl printed "Evento 'cambiar' en destino" and the volume
/// and balance pop-ups never came (#22). LC_ALL would win over LC_MESSAGES, so it goes; gettext's
/// LANGUAGE is ignored once messages are "C"
pub fn plain_words(c: &mut std::process::Command) -> &mut std::process::Command {
    c.env_remove("LC_ALL").env("LC_MESSAGES", "C")
}

#[cfg(test)]
mod plain_words_test {
    #[test]
    fn messages_come_in_english() {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", "echo \"$LC_ALL|$LC_MESSAGES\""]).env("LC_ALL", "es_BO.UTF-8");
        let out = super::plain_words(&mut c).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "|C");
    }
}
