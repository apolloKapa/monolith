//! A command of yours, run by a button on your own widget: by itself, or in a terminal when it's a
//! program that lives in one (btop, fastfetch…), and said when it can't be run. They were all
//! started with no terminal and nowhere to write: btop ended at once, a typo did nothing, and
//! neither said a word.

use std::process::{Command, Stdio};

/// programs that fill a terminal and are left by a key: it shuts with them
const FULL: &[&str] = &["btop", "htop", "top", "atop", "gotop", "bpytop", "bashtop", "btm", "glances", "nvtop", "amdgpu_top", "radeontop", "iotop", "iftop", "nethogs", "bandwhich", "powertop", "s-tui", "nvim", "vim", "vi", "nano", "micro", "hx", "helix", "emacs",
    "kak", "less", "more", "most", "man", "ranger", "nnn", "lf", "yazi", "mc", "vifm", "ncdu", "gdu", "dua", "lazygit", "lazydocker", "tig", "gitui", "cava", "cmatrix", "unimatrix", "asciiquarium", "pipes.sh", "pipes", "cbonsai", "tty-clock", "peaclock", "ncmpcpp",
    "cmus", "moc", "mocp", "musikcube", "spotify_player", "ncspot", "termusic", "pulsemixer", "alsamixer", "nmtui", "bluetuith", "bluetui", "impala", "tmux", "screen", "zellij", "fish", "bash", "zsh", "nu", "python", "python3", "ipython", "node", "ssh", "mosh", "telnet",
    "weechat", "irssi", "neomutt", "mutt", "aerc", "newsboat", "links", "lynx", "w3m", "elinks", "tetris", "bastet", "nsnake", "nudoku", "watch", "k9s", "fzf"];
/// programs that write something to be read, then end: the terminal waits for Enter
const WRITES: &[&str] = &["fastfetch", "neofetch", "hyfetch", "neowofetch", "screenfetch", "pfetch", "onefetch", "cpufetch", "macchina", "nitch", "sudo", "doas", "su", "pacman", "yay", "paru", "apt", "apt-get", "dnf", "zypper", "emerge", "eix", "xbps-install", "apk", "pkg",
    "nix", "nixos-rebuild", "flatpak", "topgrade", "rkhunter", "ping", "traceroute", "mtr", "speedtest", "speedtest-cli", "dig", "nslookup", "whois", "journalctl", "dmesg", "ls", "eza", "exa", "lsd", "tree", "cat", "bat", "df", "duf", "du", "dust", "free", "uptime", "uname",
    "lsblk", "lspci", "lsusb", "lscpu", "sensors", "ip", "ps", "procs", "who", "w", "last", "cal", "date", "figlet", "toilet", "cowsay", "cowthink", "fortune", "krabby", "pokeget", "pokemon-colorscripts", "colorscript", "make", "cargo", "npm", "git", "systemctl", "rc-status",
    "rc-service", "tail", "head", "grep", "rg", "curl", "wget", "yt-dlp", "ffmpeg", "monolith"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way { Alone, Terminal { wait: bool } }

/// the shell you log in with
pub fn own_shell() -> String { std::env::var("SHELL").ok().filter(|s| std::path::Path::new(s).is_file()).unwrap_or_else(|| "/bin/sh".into()) }

/// `t` as one word of a shell's
pub fn quoted(t: &str) -> String { format!("'{}'", t.replace('\'', "'\\''")) }

/// a command's parts (`a && b; c | d`): each one's words, and whether what it writes goes on into
/// another or a file
fn parts(cmd: &str) -> Vec<(Vec<String>, bool)> {
    let mut out: Vec<(Vec<String>, bool)> = Vec::new();
    let (mut words, mut cur, mut any, mut gone) = (Vec::new(), String::new(), false, false);
    let mut q = None;
    let mut it = cmd.chars().peekable();
    while let Some(c) = it.next() {
        match (q, c) {
            (Some(e), c) if c == e => q = None,
            (Some('"'), '\\') | (None, '\\') => { if let Some(n) = it.next() { cur.push(n); any = true; } }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => { q = Some(c); any = true; }
            (None, c) if c.is_whitespace() && c != '\n' => if any || !cur.is_empty() { words.push(std::mem::take(&mut cur)); any = false; },
            // (`>&2`, `2>&1`, `&>file`: not the end of a part)
            (None, '&') if it.peek() == Some(&'>') || cur.ends_with('>') => cur.push(c),
            (None, '>') => { if it.peek() != Some(&'&') && !cur.ends_with('2') { gone = true; } cur.push(c); }
            (None, ';' | '|' | '&' | '\n') => {
                let twice = it.peek() == Some(&c) && it.next().is_some();
                if any || !cur.is_empty() { words.push(std::mem::take(&mut cur)); any = false; }
                if !words.is_empty() { out.push((std::mem::take(&mut words), gone || c == '|' && !twice)); }
                gone = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() { words.push(cur); }
    if !words.is_empty() { out.push((words, gone)); }
    out
}

/// the program a part starts (past `A=b`, `env`, `exec`…)
fn program(words: &[String]) -> Option<&str> {
    let w = words.iter().map(String::as_str).find(|w| {
        let set = w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        !set && !w.starts_with('-') && !matches!(*w, "env" | "exec" | "command" | "nice" | "time" | "nohup" | "(" | "{" | "!")
    })?;
    Some(w.trim_start_matches(['(', '{']))
}
fn name(w: &str) -> &str { w.rsplit('/').next().unwrap_or(w) }

/// how a command is best run; `known`: a program its own menu entry says is for a terminal
pub fn way(cmd: &str, known: impl Fn(&str) -> bool) -> Way {
    let mut wait = None;
    for (words, gone) in parts(cmd) {
        let Some(p) = program(&words) else { continue };
        let n = name(p);
        // (`bash script.sh`, `python x.py`, `sh -c …`: a script's work, not something to look at)
        if matches!(n, "bash" | "zsh" | "fish" | "nu" | "python" | "python3" | "node") && words.len() > 1 { continue; }
        // (a password is asked for on the terminal, wherever its words go)
        let asks = matches!(n, "sudo" | "doas" | "su");
        if gone && !asks { continue; }
        if FULL.contains(&n) || known(n) { wait.get_or_insert(false); } else if WRITES.contains(&n) { wait = Some(true); }
    }
    match wait { Some(wait) => Way::Terminal { wait }, None => Way::Alone }
}

/// a menu entry for a terminal program starts `n` (they're read at most once a minute)
fn terminal_app(n: &str) -> bool {
    static KEPT: std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>> = std::sync::Mutex::new(None);
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if k.as_ref().is_none_or(|k| k.0.elapsed().as_secs() > 60) {
        *k = Some((std::time::Instant::now(), crate::launcher::apps().iter().filter_map(|a| match &a.act { crate::launcher::Do::Run { exec, terminal: true, .. } => crate::launcher::exec_argv(exec).first().map(|w| name(w).to_string()), _ => None }).collect()));
    }
    k.as_ref().is_some_and(|k| k.1.iter().any(|x| x == n))
}

/// the words that run `cmd`: through sh, or, when it isn't one sh can run (a function or an alias
/// of your own shell, its way of writing things), through the shell you log in with
pub fn argv(cmd: &str) -> Vec<String> {
    let sh = |args: &[&str]| Command::new("sh").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    let own = own_shell();
    let there = || parts(cmd).iter().filter_map(|(w, _)| program(w).map(String::from)).filter(|p| !p.contains(['$', '`', '~'])).all(|p| sh(&["-c", "command -v -- \"$1\" >/dev/null", "_", &p]));
    if name(&own) != "sh" && !(sh(&["-n", "-c", cmd]) && there()) { return vec![own, "-i".into(), "-c".into(), cmd.into()]; }
    vec!["sh".into(), "-c".into(), cmd.into()]
}

/// run (on a thread of its own: menu entries are looked through). `how`: "terminal", "alone", or
/// as it's best run
pub fn run(cmd: String, how: String) {
    std::thread::spawn(move || {
        let w = match how.as_str() { "terminal" => way(&cmd, |_| false), "alone" => Way::Alone, _ => way(&cmd, terminal_app) };
        // (asked for in a terminal: it stays until Enter unless the program fills it)
        let w = if how == "terminal" && w == Way::Alone { Way::Terminal { wait: true } } else { w };
        let line = argv(&cmd);
        let mut full: Vec<String> = Vec::new();
        if let Way::Terminal { wait } = w {
            full = crate::launcher::terminal_argv();
            if !full.first().is_some_and(|t| crate::launcher::on_path(t)) { say(&crate::i18n::trf("There's no terminal to run “{}” in", &[&cmd])); return; }
            // (also after one that failed: what it said would be gone with the window)
            let hold = format!("w=$1; shift; \"$@\"; s=$?; if [ \"$w\" = 1 ] || {{ [ $s -ne 0 ] && [ $s -ne 130 ]; }}; then printf '\\n\\033[2m%s\\033[0m' {}; read -r _; fi", quoted(&crate::i18n::tr("Press Enter to close")));
            full.extend(["sh".into(), "-c".into(), hold, "_".into(), if wait { "1" } else { "0" }.into()]);
        }
        full.extend(line);
        let mut c = Command::new(&full[0]);
        c.args(&full[1..]).envs(crate::winlook::bedrock_cursor_env()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(h) = std::env::var_os("HOME").filter(|h| std::path::Path::new(h).is_dir()) { c.current_dir(h); }
        // (its own from the start: the shell going away doesn't take it along)
        use std::os::unix::process::CommandExt;
        unsafe { c.pre_exec(|| { libc::setsid(); Ok(()) }); }
        match c.spawn() {
            Ok(mut k) => {
                let Ok(s) = k.wait() else { return };
                // (what a shell says when there's no such program, or it may not be run)
                match (w, s.code()) {
                    (Way::Alone, Some(127)) => say(&crate::i18n::trf("“{}” didn't run: there's no such command here", &[&cmd])),
                    (Way::Alone, Some(126)) => say(&crate::i18n::trf("“{}” didn't run: it isn't a program, or you may not run it", &[&cmd])),
                    _ => {}
                }
            }
            Err(e) => say(&format!("{}: {e}", crate::i18n::trf("Couldn't start {}", &[&cmd]))),
        }
    });
}

fn say(t: &str) { crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "--", t]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()); }

#[cfg(test)]
mod test {
    use super::*;
    fn w(c: &str) -> Way { way(c, |n| n == "mytui") }
    const FULL_ONE: Way = Way::Terminal { wait: false };
    const WAITS: Way = Way::Terminal { wait: true };

    #[test]
    fn what_needs_a_terminal_gets_one() {
        for c in ["btop", "/usr/bin/btop --utf-force", "LANG=C btop", "cd ~/x && nvim notes.md", "ps aux | less", "mytui", "exec htop", "env FOO=1 top", "ssh box"] { assert_eq!(w(c), FULL_ONE, "{c}"); }
        for c in ["fastfetch", "sudo pacman -Syu", "fastfetch --logo none; echo", "echo hi | sudo tee /etc/x > /dev/null", "ls -l ~"] { assert_eq!(w(c), WAITS, "{c}"); }
        for c in ["firefox", "notify-send btop", "kitty -e btop", "fastfetch | wl-copy", "date > /tmp/x", "date >> x 2>&1", "echo 'a; btop'", "bash ~/bin/thing.sh", "python3 x.py", "", "  ", "playerctl next", "curl x | jq . > y"] { assert_eq!(w(c), Way::Alone, "{c:?}"); }
        assert_eq!(w("date 2>/dev/null"), WAITS);
    }

    #[test]
    fn words_and_parts() {
        let p = parts("a 'b c' \"d\\\"e\" && f; g|h & i>j");
        assert_eq!(p.iter().map(|x| x.0.join("+")).collect::<Vec<_>>(), ["a+b c+d\"e", "f", "g", "h", "i>j"]);
        assert_eq!(p.iter().map(|x| x.1).collect::<Vec<_>>(), [false, false, true, false, true]);
        assert_eq!(quoted("it's"), "'it'\\''s'");
    }

    #[test]
    fn sh_runs_what_it_can() {
        assert_eq!(argv("echo a && true"), ["sh", "-c", "echo a && true"]);
        assert_eq!(argv("$HOME/x")[0], "sh");
        // (not a program: your own shell may have a function by that name)
        if name(&own_shell()) != "sh" { assert_eq!(argv("no-such-thing-here a")[1..], ["-i", "-c", "no-such-thing-here a"]); }
    }
}
