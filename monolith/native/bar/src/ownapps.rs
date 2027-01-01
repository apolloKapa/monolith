//! Settings → Menus & launcher → Your entries: a command, a script or a website of yours, shown as
//! an app. Each is a real app file (~/.local/share/applications/monolith-own-….desktop), so it's in
//! the launcher, Start and the dock, on every desktop and in other launchers too; there's no list of
//! them anywhere else. A command is kept in a script of its own beside them (no app file's quoting
//! round it, so |, ~ and $ work as you typed them). Its icon: Apps & startup → App icons, as any app's;
//! a website's own is asked for once, from that website alone.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PRE: &str = "monolith-own-";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Own { pub id: String, pub name: String, pub run: String, pub terminal: bool, pub icon: String }

fn data() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("XDG_DATA_HOME").ok().filter(|x| x.starts_with('/')).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("{home}/.local/share")))
}
fn file(id: &str) -> PathBuf { data().join("applications").join(format!("{id}.desktop")) }
/// what belongs to it: its script, its website's icon
fn beside(id: &str, ext: &str) -> PathBuf { data().join("monolith-entries").join(format!("{id}.{ext}")) }
/// the app is one of these
pub fn is(id: &str) -> bool { id.starts_with(PRE) }

/// what an entry's words are
#[derive(Debug, PartialEq)]
enum Kind { Site(String), Script(String), Command }
fn kind(run: &str) -> Kind {
    let t = run.trim();
    let low = t.to_lowercase();
    if !t.contains(char::is_whitespace) {
        if low.starts_with("http://") || low.starts_with("https://") { return Kind::Site(t.into()); }
        // (a site's name alone: letters, then a dot, then letters to the end or the first /)
        let host = low.split(['/', '?', '#']).next().unwrap_or("");
        let end = host.rsplit('.').next().unwrap_or("");
        let site = host.contains('.') && !host.starts_with(['.', '~', '-']) && (2..=12).contains(&end.len()) && end.chars().all(|c| c.is_ascii_alphabetic()) && host.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-');
        if site && !["sh", "py", "pl", "rb", "js", "lua", "bash", "fish", "zsh", "desktop", "exe", "appimage"].contains(&end) { return Kind::Site(format!("https://{t}")); }
    }
    let p = home_of(t.trim_matches(['"', '\'']));
    if p.starts_with('/') && Path::new(&p).is_file() { Kind::Script(p) } else { Kind::Command }
}
fn home_of(t: &str) -> String { match t.strip_prefix("~/") { Some(r) => format!("{}/{r}", std::env::var("HOME").unwrap_or_default()), None => t.to_string() } }
fn quoted(t: &str) -> String { format!("'{}'", t.replace('\'', "'\\''")) }

/// a name for it until you give one: the site's, the script's, the command's
fn name_for(run: &str) -> String {
    let up = |t: &str| { let mut c = t.chars(); c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str()) };
    match kind(run) {
        Kind::Site(u) => {
            let host = u.split("://").nth(1).unwrap_or(&u).split(['/', '?', '#', ':']).next().unwrap_or("");
            let host = host.strip_prefix("www.").unwrap_or(host);
            let parts: Vec<&str> = host.split('.').collect();
            up(if parts.len() > 1 { parts[parts.len() - 2] } else { host })
        }
        Kind::Script(p) => up(&Path::new(&p).file_stem().map(|f| f.to_string_lossy().replace(['-', '_'], " ")).unwrap_or_default()),
        Kind::Command => up(run.split_whitespace().next().unwrap_or("").rsplit('/').next().unwrap_or("")),
    }
}

/// the script a command is kept in
fn script(o: &Own) -> Option<String> {
    let line = match kind(&o.run) {
        Kind::Site(_) => return None,
        Kind::Script(p) => {
            use std::os::unix::fs::PermissionsExt;
            let can = std::fs::metadata(&p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
            let mut head = [0u8; 200];
            let n = std::fs::File::open(&p).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
            let first = String::from_utf8_lossy(&head[..n]).lines().next().unwrap_or("").to_string();
            // (one not marked as a program: by what its first line asks for; no script: opened)
            if can { quoted(&p) } else if let Some(with) = first.strip_prefix("#!").map(str::trim).filter(|w| !w.is_empty() && !w.contains(['\'', '"', ';', '&', '|', '$', '`'])) { format!("{with} {}", quoted(&p)) }
            else if p.ends_with(".sh") { format!("sh {}", quoted(&p)) } else { format!("xdg-open {}", quoted(&p)) }
        }
        Kind::Command => o.run.trim().to_string(),
    };
    let mut t = format!("#!/bin/sh\n# made by Monolith: Settings → Menus & launcher → Your entries\ncd \"$HOME\"\n");
    if o.terminal { t += "began=$(date +%s)\n"; }
    t += &line;
    t.push('\n');
    // (one that's over at once: what it said stays to be read)
    if o.terminal { t += "[ $(( $(date +%s) - began )) -gt 5 ] || { printf '\\n[Enter] '; read -r _; }\n"; }
    Some(t)
}

/// an address fit for the app file's quotes
fn address(u: &str) -> String { u.chars().map(|c| match c { '"' => "%22".into(), '$' => "%24".into(), '`' => "%60".into(), '\\' => "%5C".into(), c if c.is_control() => String::new(), c => c.to_string() }).collect::<String>().replace('%', "%%") }

fn text(o: &Own) -> String {
    let line = |t: &str| t.chars().filter(|c| !c.is_control()).collect::<String>().replace('\\', "\\\\");
    let site = kind(&o.run);
    let exec = match &site { Kind::Site(u) => format!("xdg-open \"{}\"", address(u)), _ => format!("sh \"{}\"", address_path(&beside(&o.id, "sh"))) };
    let icon = if !o.icon.is_empty() { o.icon.clone() } else { match site { Kind::Site(_) => "web-browser", Kind::Script(_) => "text-x-script", Kind::Command => "utilities-terminal" }.into() };
    format!("[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec={exec}\nIcon={}\nTerminal={}\nCategories=Utility;\nX-Monolith-Run={}\n", line(o.name.trim()), line(&o.run), line(&icon), o.terminal && !matches!(kind(&o.run), Kind::Site(_)), line(&o.run))
}
fn address_path(p: &Path) -> String { p.to_string_lossy().replace('%', "%%") }

fn read(id: &str, t: &str) -> Option<Own> {
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.replace("\\\\", "\\"));
    let icon = get("Icon=").unwrap_or_default();
    Some(Own { id: id.into(), name: get("Name=")?, run: get("X-Monolith-Run=")?, terminal: get("Terminal=").as_deref() == Some("true"), icon: if ["web-browser", "text-x-script", "utilities-terminal"].contains(&icon.as_str()) { String::new() } else { icon } })
}
/// yours, by name
pub fn list() -> Vec<Own> {
    let mut l: Vec<Own> = std::fs::read_dir(data().join("applications")).into_iter().flatten().flatten().filter_map(|f| {
        let n = f.file_name().to_string_lossy().to_string();
        let id = n.strip_suffix(".desktop").filter(|i| is(i))?;
        read(id, &std::fs::read_to_string(f.path()).ok()?)
    }).collect();
    l.sort_by_key(|o| (o.name.to_lowercase(), o.id.clone()));
    l
}

fn keep(o: &Own) -> bool {
    let write = |f: &Path, t: &str| -> std::io::Result<()> {
        if let Some(d) = f.parent() { std::fs::create_dir_all(d)?; }
        let tmp = f.with_extension("new");
        std::fs::write(&tmp, t)?;
        std::fs::rename(&tmp, f)
    };
    let sh = beside(&o.id, "sh");
    let ok = match script(o) { Some(t) => write(&sh, &t).is_ok(), None => { let _ = std::fs::remove_file(&sh); true } } && write(&file(&o.id), &text(o)).is_ok();
    crate::pages::apps_changed();
    ok
}

/// a new one, its fields opened
pub fn add(run: &str) -> bool {
    let run: String = run.trim().chars().filter(|c| !c.is_control()).take(1000).collect();
    if run.is_empty() { return false; }
    let name = name_for(&run);
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(30).collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "entry" } else { slug };
    let id = (1..1000).map(|n| if n == 1 { format!("{PRE}{slug}") } else { format!("{PRE}{slug}-{n}") }).find(|i| !file(i).exists()).unwrap_or_else(|| format!("{PRE}{slug}"));
    let o = Own { id: id.clone(), name: if name.is_empty() { run.clone() } else { name }, run, ..Default::default() };
    if !keep(&o) { return false; }
    if let Ok(mut g) = OPEN.lock() { *g = id; }
    site_icon(&o);
    true
}
/// one part changed ("name", "run", "terminal")
pub fn set(id: &str, part: &str, v: &serde_json::Value) -> bool {
    let Some(mut o) = list().into_iter().find(|o| o.id == id) else { return false };
    let t: String = v.as_str().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(1000).collect();
    match part {
        "name" if !t.is_empty() => o.name = t,
        "run" if !t.is_empty() => { if t != o.run { o.icon = String::new(); let _ = std::fs::remove_file(beside(id, "png")); } o.run = t; }
        "terminal" => o.terminal = v.as_bool() == Some(true),
        _ => return false,
    }
    let ok = keep(&o);
    if part == "run" { site_icon(&o); }
    ok
}
/// taken away, its script and its icon too
pub fn take_off(id: &str) {
    if !is(id) || id.contains('/') { return; }
    for f in [file(id), beside(id, "sh"), beside(id, "png")] { let _ = std::fs::remove_file(f); }
    crate::appicons::set(id, None);
    crate::pages::apps_changed();
}

/// a website's own icon, asked for once from the website itself (a PNG, up to 1 MB), on a thread
fn site_icon(o: &Own) {
    let Kind::Site(u) = kind(&o.run) else { return };
    let Some(root) = u.find("://").map(|i| match u[i + 3..].find(['/', '?', '#']) { Some(j) => u[..i + 3 + j].to_string(), None => u.clone() }) else { return };
    let (id, run) = (o.id.clone(), o.run.clone());
    std::thread::spawn(move || {
        for f in ["apple-touch-icon.png", "favicon.png"] {
            let r = crate::net::curl().args(["-sfL", "--proto", "=http,https", "--max-redirs", "4", "--max-time", "8", "--max-filesize", "1000000", "-A", "Mozilla/5.0", "--", &format!("{root}/{f}")])
                .stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
            let Ok(r) = r else { return };
            if !r.stdout.starts_with(&[0x89, b'P', b'N', b'G']) || r.stdout.len() > 1_000_000 { continue; }
            let to = beside(&id, "png");
            // (still there, still that website)
            let Some(mut o) = list().into_iter().find(|o| o.id == id && o.run == run) else { return };
            if to.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&to, &r.stdout).is_ok() { o.icon = to.to_string_lossy().into_owned(); keep(&o); crate::pages::redraw(); }
            return;
        }
    });
}

// ── the page ──

/// the one whose fields are open
pub static OPEN: Mutex<String> = Mutex::new(String::new());

pub fn value(key: &str) -> Option<serde_json::Value> {
    let (part, id) = key.strip_prefix("ownapp.")?.split_once(':')?;
    let o = list().into_iter().find(|o| o.id == id)?;
    Some(match part { "name" => o.name.into(), "run" => o.run.into(), _ => o.terminal.into() })
}

pub fn rows() -> Vec<&'static crate::prefs::Row> {
    use crate::prefs::{intern, intern_row, Ctl, Lit, Row, Show};
    const PAGE: &str = "Entries";
    let open = OPEN.lock().map(|o| o.clone()).unwrap_or_default();
    let mut out = Vec::new();
    for o in list() {
        let on = o.id == open;
        let row = |key: &str, title: &'static str, desc: &'static str, icon: &'static str, def: Lit, ctl: Ctl| intern_row(Row { page: PAGE, key: intern(&format!("ownapp.{key}:{}", o.id)), def, icon, title, desc, ctl, show: Show::Always });
        out.push(intern_row(Row { page: PAGE, key: intern(&format!("ownapp:{}", o.id)), def: Lit::Null, icon: "apps", title: intern(&o.name), desc: intern(&o.run), ctl: Ctl::Buttons(crate::apprules::button(intern(&format!("ownapp.open:{}", o.id)), on)), show: Show::Always }));
        if !on { continue; }
        out.push(row("name", "Name", "", "edit", Lit::Null, Ctl::Field { placeholder: "Its name" }));
        out.push(row("run", "What it opens", "", "terminal", Lit::Null, Ctl::Field { placeholder: "A command, a script or a website" }));
        if !matches!(kind(&o.run), Kind::Site(_)) { out.push(row("terminal", "In a terminal", "For commands that say something or ask", "terminal", Lit::B(false), Ctl::Toggle)); }
        out.push(row("icon", "Icon", "One of your icon pack's, or a picture of yours", "image", Lit::Null, Ctl::Button { label: "Choose", act: intern(&format!("ownapp.icon:{}", o.id)) }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn told_apart() {
        for (t, k) in [("https://example.org/a?b=1", "https://example.org/a?b=1"), ("youtube.com", "https://youtube.com"), ("news.example.co.uk/x", "https://news.example.co.uk/x")] { assert_eq!(kind(t), Kind::Site(k.into()), "{t}"); }
        for t in ["htop", "backup.sh", "echo a.b", "./run.com", "kitty -e btop | tee", "main.py", "1.5"] { assert_eq!(kind(t), Kind::Command, "{t}"); }
        assert_eq!(kind("/etc/passwd"), Kind::Script("/etc/passwd".into()));
        assert_eq!((name_for("https://www.youtube.com/x"), name_for("/usr/bin/htop -d 5"), name_for("news.example.org")), ("Youtube".into(), "Htop".into(), "Example".into()));
    }

    #[test]
    fn an_app_file_says_what_was_typed() {
        let o = Own { id: "monolith-own-x".into(), name: "A \\ b".into(), run: "echo \"$HOME\" | sed 's/\\//x/' 100%".into(), terminal: true, icon: String::new() };
        let t = text(&o);
        assert_eq!(read("monolith-own-x", &t), Some(o.clone()));
        assert!(script(&o).unwrap().contains("\necho \"$HOME\" | sed 's/\\//x/' 100%\n"));
        let s = Own { run: "https://example.org/?q=a%20b&c=\"$x`".into(), ..o };
        let e = crate::launcher::parse_entry(&text(&s)).unwrap();
        let crate::launcher::Do::Run { exec, terminal, .. } = e.act else { panic!() };
        assert_eq!(crate::launcher::exec_argv(&exec), ["xdg-open", "https://example.org/?q=a%20b&c=%22%24x%60"]);
        assert!(!terminal && script(&s).is_none());
    }
}
