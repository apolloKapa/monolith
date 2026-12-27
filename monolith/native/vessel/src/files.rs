//! Archives, folders, installers and what's inside Windows programs (icons, version info).

use crate::runners;
use crate::store::Entry;
use crate::util::{self, basename, dirname, isdir, isfile, join};
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};

/// progress of a long job, for a progress bar
#[derive(Clone, Debug)]
pub enum Progress {
    /// (stage, done, total): unpacking files, copying items
    #[allow(dead_code)]
    Count(&'static str, u64, u64),
    /// downloading (done bytes, total bytes, what)
    Download(u64, u64, String),
    /// unpacking a download (what)
    Unpack(String),
}

pub type Report<'a> = &'a dyn Fn(Progress);

static ARCHIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\.(zip|rar|7z|tar|tgz|txz|tbz2|tar\.(gz|xz|bz2|zst|lz4)|7z\.001)$").unwrap());
static LATER_PART_RE: LazyLock<Regex> =
    LazyLock::new(|| // (part01 and part001 are the first part too, #1241)
    Regex::new(r"(?i)(\.part0*([2-9]|[1-9]\d+)\.rar|\.r\d\d|\.z\d\d)$").unwrap());
static SEVENZ_PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.7z\.(\d{3})$").unwrap());
pub const IMAGE_EXT: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".bmp"];
static SKIP_PROGRAMS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        // (a crash handler by what it's called, not every name with "crash" in it: a game can have that, #978)
        r"(?i)unins|uninstall|crash[-_ .]?(handler|report|send|pad|dump|upload|service|monitor|catch|rpt)|",
        r"redist|vc_?redist|dxsetup|dxwebsetup|directx|dotnet|ue4prereq|prereq|physx|",
        r"easyanticheat|battleye|notification_helper|qtwebengineprocess|cefsharp|subprocess|helper|reporter|",
        r"vcrun|oalinst|xnafx|7z(a|g|fm)?\.exe|unitycrashhandler|winrar|unrar|dosbox_?debug"
    )).unwrap()
});
static INSTALLER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(setup|install|installer)([-_ .][^/]*)?\.exe$|[-_ ]setup[^/]*\.exe$|^setup_.*\.exe$").unwrap()
});

pub fn is_image(path: &str) -> bool {
    let low = path.to_lowercase();
    IMAGE_EXT.iter().any(|x| low.ends_with(x))
}

/// a later part of a split archive (.part2.rar, .r01, .7z.002, .z01): the first part unpacks them all
pub fn is_later_part(path: &str) -> bool {
    LATER_PART_RE.is_match(path) || SEVENZ_PART.captures(path).is_some_and(|c| &c[1] != "001")
}

pub fn is_archive(path: &str) -> bool {
    ARCHIVE_RE.is_match(path) && !is_later_part(path)
}

// an installer's own messages in its string table: two different ones are needed (a game's own strings can
// say "installer", French for "install": PlayRDR2.exe's "veuillez réinstaller le jeu")
const INSTALLER_PHRASES: &[&str] = &[r"\bInstalling\b", r"setup wizard", r"installation wizard", r"license agreement",
    r"destination (folder|directory|location)", r"select (a|the) (location|folder) (to|where)",
    r"\bready to install\b", r"\binstallation (is )?complete"];
static INSTALLER_STRINGS: LazyLock<Vec<Regex>> =
    LazyLock::new(|| INSTALLER_PHRASES.iter().map(|p| Regex::new(&format!("(?i){p}")).unwrap()).collect());
static INSTALLER_TEXT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(setup|installer|install|installation)\b").unwrap());
static VERSION_FIELDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:FileDescription|ProductName|InternalName|OriginalFilename)\x00+([^\x00]+)").unwrap()
});
// what installer builders leave in the file: NSIS's manifest name, Inno's data block, InstallShield's name
const INSTALLER_MARKS: &[&[u8]] = &[b"Nullsoft.NSIS.exehead", b"Inno Setup Setup Data", b"InstallShield"];

pub fn installer_phrase_count(text: &str) -> usize {
    INSTALLER_STRINGS.iter().filter(|r| r.is_match(text)).count()
}

// ---- reading Windows programs ------------------------------------------------------------------

struct Pe {
    f: fs::File,
    sections: Vec<(u32, u32, u32)>,
    names: Vec<String>,
    res_base: Option<u64>,
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn bad() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, "bad PE")
}

impl Pe {
    fn open(path: &str) -> std::io::Result<Option<Pe>> {
        let mut f = fs::File::open(path)?;
        let mut head = [0u8; 64];
        if f.read(&mut head)? < 64 || &head[..2] != b"MZ" {
            return Ok(None);
        }
        let pe = u32_at(&head, 0x3C).ok_or_else(bad)? as u64;
        f.seek(SeekFrom::Start(pe))?;
        let mut hdr = vec![0u8; 24 + 240 + 40 * 96];
        let n = read_up_to(&mut f, &mut hdr)?;
        hdr.truncate(n);
        if hdr.len() < 24 || &hdr[..4] != b"PE\0\0" {
            return Ok(None);
        }
        let nsec = u16_at(&hdr, 6).ok_or_else(bad)? as usize;
        let opt_size = u16_at(&hdr, 20).ok_or_else(bad)? as usize;
        let magic = u16_at(&hdr, 24).ok_or_else(bad)?;
        let dd = 24 + if magic == 0x10B { 96 } else { 112 };
        let res_rva = u32_at(&hdr, dd + 16).ok_or_else(bad)?;
        let mut sections = Vec::new();
        let mut names = Vec::new();
        for i in 0..nsec.min(96) {
            let o = 24 + opt_size + 40 * i;
            if o + 40 > hdr.len() {
                break;
            }
            let raw = &hdr[o..o + 8];
            let end = raw.iter().position(|c| *c == 0).unwrap_or(8);
            names.push(raw[..end].iter().map(|c| *c as char).collect());
            let vsize = u32_at(&hdr, o + 8).unwrap();
            let vaddr = u32_at(&hdr, o + 12).unwrap();
            let rawsize = u32_at(&hdr, o + 16).unwrap();
            let rawptr = u32_at(&hdr, o + 20).unwrap();
            sections.push((vaddr, vsize.max(rawsize), rawptr));
        }
        let mut pe = Pe { f, sections, names, res_base: None };
        if res_rva != 0 {
            pe.res_base = Some(pe.off_of(res_rva)?);
        }
        Ok(Some(pe))
    }

    fn at(&mut self, off: u64, n: usize) -> std::io::Result<Vec<u8>> {
        self.f.seek(SeekFrom::Start(off))?;
        let mut b = vec![0u8; n];
        self.f.read_exact(&mut b)?;
        Ok(b)
    }

    fn off_of(&self, rva: u32) -> std::io::Result<u64> {
        for &(va, size, raw) in &self.sections {
            if va <= rva && (rva as u64) < va as u64 + size as u64 {
                return Ok(raw as u64 + (rva - va) as u64);
            }
        }
        Err(bad())
    }

    /// a resource directory's entries: (name or id, offset)
    fn entries(&mut self, rel: u32, cap: usize) -> std::io::Result<Vec<(u32, u32)>> {
        let base = self.res_base.ok_or_else(bad)?;
        let b = self.at(base + rel as u64 + 12, 4)?;
        let count = (u16_at(&b, 0).unwrap() as usize + u16_at(&b, 2).unwrap() as usize).min(cap);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let e = self.at(base + rel as u64 + 16 + 8 * i as u64, 8)?;
            out.push((u32_at(&e, 0).unwrap(), u32_at(&e, 4).unwrap()));
        }
        Ok(out)
    }

    /// (rva, size) of a data entry
    fn data_entry(&mut self, off: u32) -> std::io::Result<(u32, u32)> {
        let base = self.res_base.ok_or_else(bad)?;
        let b = self.at(base + off as u64, 8)?;
        Ok((u32_at(&b, 0).unwrap(), u32_at(&b, 4).unwrap()))
    }

    fn leaves(&mut self, node: u32, depth: u32, out: &mut Vec<(u32, u32)>) -> std::io::Result<()> {
        if out.len() >= 64 {
            return Ok(());
        }
        if node & 0x8000_0000 != 0 {
            if depth < 3 {
                for (_, sub) in self.entries(node & 0x7FFF_FFFF, 512)? {
                    self.leaves(sub, depth + 1, out)?;
                }
            }
        } else {
            out.push(self.data_entry(node)?);
        }
        Ok(())
    }

    fn read_rva(&mut self, rva: u32, size: u32) -> std::io::Result<Vec<u8>> {
        let off = self.off_of(rva)?;
        self.at(off, size as usize)
    }
}

fn read_up_to(f: &mut fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&units).replace('\u{FFFD}', "")
}

/// (section names, version-info text, string-table text) of a Windows .exe
fn pe_sections_and_version(path: &str) -> std::io::Result<(Vec<String>, String, String)> {
    let Some(mut pe) = Pe::open(path)? else { return Ok((vec![], String::new(), String::new())) };
    let (mut text, mut strings) = (String::new(), String::new());
    if pe.res_base.is_some() {
        // read on demand: installers keep their whole payload in .rsrc
        for (name, off) in pe.entries(0, 512)? {
            if name == 16 && off & 0x8000_0000 != 0 {
                // RT_VERSION: the first language's is enough
                let mut l = Vec::new();
                pe.leaves(off, 0, &mut l)?;
                if let Some(&(rva, size)) = l.first() {
                    text = utf16(&pe.read_rva(rva, size.min(64 << 10))?);
                }
            } else if name == 6 && off & 0x8000_0000 != 0 {
                // RT_STRING: every language, capped
                let mut l = Vec::new();
                pe.leaves(off, 0, &mut l)?;
                let mut got: Vec<String> = Vec::new();
                let mut total = 0;
                for (rva, size) in l {
                    let s = utf16(&pe.read_rva(rva, size.min(64 << 10))?);
                    total += s.chars().count();
                    got.push(s);
                    if total > 256 << 10 {
                        break;
                    }
                }
                strings = got.join("\n");
            }
        }
    }
    Ok((pe.names, text, strings))
}

static INSTALLER_CACHE: LazyLock<Mutex<HashMap<(String, u64, i64), bool>>> = LazyLock::new(Default::default);

/// true when the .exe says it's an installer: WiX Burn's section, version info calling it a setup or
/// installer ("Rockstar Games Launcher Installer"), or an installer builder's marks
pub fn installer_by_content(path: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(st) = fs::metadata(path) else { return false };
    let key = (path.to_string(), st.size(), st.mtime());
    if let Some(v) = INSTALLER_CACHE.lock().unwrap().get(&key) {
        return *v;
    }
    let found = (|| -> std::io::Result<bool> {
        let (names, text, strings) = pe_sections_and_version(path)?;
        if names.iter().any(|n| n.to_lowercase() == ".wixburn") {
            return Ok(true);
        }
        if VERSION_FIELDS.captures_iter(&text).any(|c| INSTALLER_TEXT_RE.is_match(&c[1]))
            || installer_phrase_count(&strings) >= 2 {
            return Ok(true);
        }
        let mut f = fs::File::open(path)?;
        let mut blob = vec![0u8; 2 << 20];
        let n = read_up_to(&mut f, &mut blob)?;
        blob.truncate(n);
        Ok(INSTALLER_MARKS.iter().any(|m| blob.windows(m.len()).any(|w| w == *m)))
    })()
    .unwrap_or(false);
    INSTALLER_CACHE.lock().unwrap().insert(key, found);
    found
}

/// an installer by its name (setup.exe, install_x.exe, x-setup.exe) or, for a real .exe file, by its contents
pub fn is_installer(path: &str) -> bool {
    if INSTALLER_RE.is_match(&basename(path)) {
        return true;
    }
    path.to_lowercase().ends_with(".exe") && path.starts_with('/') && isfile(path) && installer_by_content(path)
}

/// the biggest icon inside a Windows .exe, as PNG or ICO bytes (None if it has none)
pub fn exe_icon(path: &str) -> Option<Vec<u8>> {
    (|| -> std::io::Result<Option<Vec<u8>>> {
        let Some(mut pe) = Pe::open(path)? else { return Ok(None) };
        if pe.res_base.is_none() {
            return Ok(None);
        }
        let types: HashMap<u32, u32> = pe.entries(0, 4096)?.into_iter().collect();
        let (Some(&icons_off), Some(&groups_off)) = (types.get(&3), types.get(&14)) else { return Ok(None) };
        if icons_off & 0x8000_0000 == 0 || groups_off & 0x8000_0000 == 0 {
            return Ok(None);
        }
        let mut icons = HashMap::new();
        for (name, off) in pe.entries(icons_off & 0x7FFF_FFFF, 4096)? {
            if name & 0x8000_0000 == 0 {
                icons.insert(name, off);
            }
        }
        let groups = pe.entries(groups_off & 0x7FFF_FFFF, 4096)?;
        let Some(&(_, first_group)) = groups.first() else { return Ok(None) };
        // walk down subdirectories to the first data entry
        let first_data = |pe: &mut Pe, mut off: u32| -> std::io::Result<Option<Vec<u8>>> {
            for _ in 0..4 {
                if off & 0x8000_0000 != 0 {
                    let sub = pe.entries(off & 0x7FFF_FFFF, 4096)?;
                    match sub.first() {
                        Some(&(_, o)) => off = o,
                        None => return Ok(None),
                    }
                } else {
                    let (rva, size) = pe.data_entry(off)?;
                    if size > 32 * 1024 * 1024 {
                        return Ok(None);
                    }
                    return Ok(Some(pe.read_rva(rva, size)?));
                }
            }
            Ok(None)
        };
        let Some(grp) = first_data(&mut pe, first_group)? else { return Ok(None) };
        if grp.len() < 6 {
            return Ok(None);
        }
        let count = u16_at(&grp, 4).unwrap() as usize;
        let mut best: Option<((u32, u16), Vec<u8>, u32)> = None;
        for i in 0..count {
            let Some(rec) = grp.get(6 + 14 * i..20 + 14 * i) else { break };
            let (w, h) = (rec[0], rec[1]);
            let bits = u16_at(rec, 6).unwrap();
            let iid = u16_at(rec, 12).unwrap() as u32;
            let score = ((if w == 0 { 256 } else { w as u32 }) * (if h == 0 { 256 } else { h as u32 }), bits);
            if icons.contains_key(&iid) && best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, rec.to_vec(), iid));
            }
        }
        let Some((_, rec, iid)) = best else { return Ok(None) };
        let Some(data) = first_data(&mut pe, icons[&iid])? else { return Ok(None) };
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Ok(Some(data));
        }
        // an ICO file around the bitmap: its header, then the group record with the image's offset
        let mut ico = vec![0, 0, 1, 0, 1, 0];
        ico.extend_from_slice(&rec[..4]);
        ico.extend_from_slice(&rec[4..8]);
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&data);
        Ok(Some(ico))
    })()
    .ok()
    .flatten()
}

// ---- archives and folders ------------------------------------------------------------------------

pub fn bsdtar() -> Option<String> {
    match std::env::var("VESSEL_BSDTAR") {
        Ok(p) if isfile(&p) => Some(p),
        _ => runners::which("bsdtar"),
    }
}

fn empty_dir(dest: &str) {
    for item in util::listdir(dest) {
        let path = join(dest, &item);
        if isdir(&path) && !util::islink(&path) {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

/// unpacks an archive into dest, with whichever tool can: unrar/7z/bsdtar/unzip/tar
pub fn extract(archive: &str, dest: &str, report: Report) -> Result<String, String> {
    let env = runners::host_env();
    let low = archive.to_lowercase();
    let bt = bsdtar();
    let s = |x: &str| x.to_string();
    let seven = vec![s("7z"), s("x"), s("-y"), format!("-o{dest}"), s(archive)];
    let mut tools: Vec<Vec<String>> = Vec::new();
    if low.ends_with(".7z.001") {
        tools.push(seven);
    } else if low.ends_with(".rar") {
        tools.push(vec![s("unrar"), s("x"), s("-o+"), s("-y"), s("-idq"), s(archive), format!("{dest}/")]);
        tools.push(seven);
        if let Some(bt) = &bt {
            tools.push(vec![bt.clone(), s("-xvf"), s(archive), s("-C"), s(dest)]);
        }
    } else {
        if let Some(bt) = &bt {
            tools.push(vec![bt.clone(), s("-xvf"), s(archive), s("-C"), s(dest)]);
        }
        tools.push(seven);
        if low.ends_with(".zip") {
            tools.push(vec![s("unzip"), s("-o"), s("-q"), s(archive), s("-d"), s(dest)]);
        } else {
            tools.push(vec![s("tar"), s("-xf"), s(archive), s("-C"), s(dest)]);
        }
    }
    let mut errors: Vec<String> = Vec::new();
    for cmd in tools {
        let exe = if cmd[0].starts_with('/') { Some(cmd[0].clone()) } else { util::which_in(&cmd[0], &env["PATH"]) };
        let Some(exe) = exe else { continue };
        fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        let mut total = 0u64;
        if basename(&exe) == "bsdtar" {
            if let Ok(out) = Command::new(&exe).args(["-tf", archive]).env_clear().envs(&env).stdin(Stdio::null())
                .stderr(Stdio::null()).output() {
                total = out.stdout.iter().filter(|c| **c == b'\n').count() as u64;
            }
        }
        report(Progress::Count("unpack", 0, total));
        // its output and errors in one stream (bsdtar -v lists the files on stderr)
        let Ok((reader, writer)) = std::io::pipe() else { continue };
        let Ok(w2) = writer.try_clone() else { continue };
        let mut c = Command::new(&exe);
        c.args(&cmd[1..]).env_clear().envs(&env).stdin(Stdio::null()).stdout(w2).stderr(writer);
        let child = c.spawn();
        drop(c);
        let Ok(mut child) = child else { continue };
        let mut tail: Vec<String> = Vec::new();
        let mut done = 0u64;
        for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
            done += 1;
            tail.push(String::from_utf8_lossy(&line).trim().to_string());
            if tail.len() > 6 {
                tail.remove(0);
            }
            if total > 0 && done % 20 == 0 {
                report(Progress::Count("unpack", done.min(total), total));
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(dest.to_string());
        }
        let msg: Vec<&String> = tail.iter().filter(|x| !x.is_empty()).collect();
        let msg = if msg.is_empty() {
            format!("exit {}", status.code().unwrap_or(-1))
        } else {
            msg.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(" / ")
        };
        errors.push(format!("{}: {msg}", basename(&exe)));
        // start the next tool on an empty folder
        empty_dir(dest);
    }
    if errors.is_empty() {
        let need = if low.ends_with(".7z.001") { "7z" } else { "bsdtar, unrar or 7z" };
        return Err(format!("nothing here can unpack it; install {need}"));
    }
    Err(errors.join("; "))
}

/// an archive with one folder inside: its contents move up into `folder`
pub fn flatten(folder: &str) -> std::io::Result<()> {
    let items: Vec<String> = util::listdir(folder).into_iter().filter(|i| i != "__MACOSX").collect();
    if items.len() != 1 || !isdir(&join(folder, &items[0])) {
        return Ok(());
    }
    let tmp = join(folder, &format!(".vessel-{}", util::random_hex(6)));
    fs::rename(join(folder, &items[0]), &tmp)?;
    for item in fs::read_dir(&tmp)? {
        let item = item?;
        move_path(&item.path(), &Path::new(folder).join(item.file_name()))?;
    }
    fs::remove_dir(&tmp)?;
    let _ = fs::remove_dir_all(join(folder, "__MACOSX"));
    Ok(())
}

pub fn is_native_program(path: &str) -> bool {
    let low = path.to_lowercase();
    if low.ends_with(".x86_64") || low.ends_with(".x86") || low.ends_with(".appimage") {
        return true;
    }
    if low.ends_with(".sh") {
        return ["start.sh", "run.sh", "launch.sh", "play.sh"].contains(&basename(&low).as_str()) || util::is_executable(path);
    }
    if !util::is_executable(path) {
        return false;
    }
    // (a name with a dot can be a program's too: game.elf, game.linux, "Game 1.2". Not a library, a
    // module or a file of debug symbols, which are of the same format, #1242. A name without one says
    // nothing either: a library called "libshared" was offered as the game, #1265)
    !(basename(path).contains('.') && NOT_PROGRAM.is_match(&low)) && fs::File::open(path).is_ok_and(starts)
}

static NOT_PROGRAM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.so(\.[\w.-]+)?$|\.(o|ko|a|node|debug|dbg|dll|pyd|bak|old)$").unwrap());

/// the CPU a program or library is made for, by the file itself ("" when it's none of these)
pub fn elf_arch(path: &str) -> &'static str {
    use std::io::Read;
    let mut h = [0u8; 20];
    if fs::File::open(path).and_then(|mut f| f.read_exact(&mut h)).is_err() || &h[..4] != b"\x7fELF" {
        return "";
    }
    match (h[4], if h[5] == 2 { u16::from_be_bytes([h[18], h[19]]) } else { u16::from_le_bytes([h[18], h[19]]) }) {
        (2, 62) => "x86_64",
        (2, 183) => "aarch64",
        _ => "",
    }
}

/// an ELF file that is started by itself: it has a fixed place in memory, says it's a program that can be
/// put anywhere (one with all its libraries in it has no loader, #1264), or names the loader that starts it.
/// A library has none of these; one with a loader (libc) has a library's name in it
fn starts(mut f: impl std::io::Read + std::io::Seek) -> bool {
    const LOADER: u64 = 3;
    const DYNAMIC: u64 = 2;
    const SONAME: u64 = 14;
    const FLAGS_1: u64 = 0x6fff_fffb;
    const PIE: u64 = 0x0800_0000;
    let mut h = [0u8; 64];
    let Ok(()) = f.read_exact(&mut h[..52]) else { return false };
    if &h[..4] != b"\x7fELF" {
        return false;
    }
    let (wide, little) = (h[4] == 2, h[5] != 2);
    if wide && f.read_exact(&mut h[52..]).is_err() {
        return false;
    }
    let n = |b: &[u8]| b.iter().enumerate().fold(0u64, |v, (i, x)| v | (*x as u64) << (8 * if little { i } else { b.len() - 1 - i }));
    match n(&h[16..18]) {
        2 => return true,
        3 => {}
        _ => return false,
    }
    let (at, size, count) = if wide { (n(&h[32..40]), n(&h[54..56]), n(&h[56..58])) } else { (n(&h[28..32]), n(&h[42..44]), n(&h[44..46])) };
    let mut read = |at: u64, most: usize| {
        let mut b = vec![0u8; most];
        f.seek(std::io::SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut b)).is_ok().then_some(b)
    };
    let (mut loader, mut library) = (false, false);
    for i in 0..count.min(64) {
        let Some(p) = read(at.saturating_add(i * size), if wide { 40 } else { 20 }) else { continue };
        match n(&p[..4]) {
            LOADER => loader = true,
            DYNAMIC => {
                let (from, len, word) = if wide { (n(&p[8..16]), n(&p[32..40]), 8) } else { (n(&p[4..8]), n(&p[16..20]), 4) };
                for e in read(from, len.min(64 << 10) as usize).unwrap_or_default().chunks_exact(word * 2) {
                    match (n(&e[..word]), n(&e[word..])) {
                        (0, _) => break,
                        (FLAGS_1, v) if v & PIE != 0 => return true,
                        (SONAME, _) => library = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    loader && !library
}

// (AppData itself is looked into: an installer "for this user" puts the game in AppData/Local/Programs. Its
// temporary files and caches aren't, #976)
const SKIP_DIRS: &[&str] = &["windows", "__macosx", "_commonredist", "redist", "directx", "dotnetfx", "vcredist",
    "support", "temp", "tmp", "cache", "caches", "inetcache", "package cache", "crashdumps", "internet explorer", "windows nt",
    "windows media player", "common files", "msbuild"];

/// a helper by its name (a crash handler, a redistributable, an uninstaller…): never the program to start.
/// A word the folder has in its name too is the game's own ("The Reporter/Reporter.exe"), and doesn't count
fn is_helper(fname: &str, want: &str) -> bool {
    SKIP_PROGRAMS.find_iter(fname).any(|m| {
        let word = util::NOT_LOWER_ALNUM.replace_all(&m.as_str().to_lowercase(), "").into_owned();
        word.is_empty() || !want.contains(&word)
    })
}

/// likely main programs in a folder, best first; what can be played before the installers (#977)
pub fn find_programs(folder: &str, newer_than: f64, max_depth: usize) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let want = util::NOT_LOWER_ALNUM.replace_all(&basename(folder.trim_end_matches('/')).to_lowercase(), "").into_owned();
    let root_depth = folder.trim_end_matches('/').matches('/').count();
    let mut found: Vec<(bool, f64, String)> = Vec::new();
    util::walk(folder, |dirpath, dirs, files| {
        let depth = dirpath.matches('/').count().saturating_sub(root_depth);
        if depth >= max_depth {
            dirs.clear();
        }
        dirs.retain(|d| !SKIP_DIRS.contains(&d.to_lowercase().as_str()));
        for fname in files {
            let path = join(dirpath, fname);
            let win = fname.to_lowercase().ends_with(".exe");
            if !(win || is_native_program(&path)) || is_helper(fname, &want) {
                continue;
            }
            let Ok(st) = fs::metadata(&path) else { continue };
            if newer_than > 0.0 && (st.ctime() as f64) < newer_than {
                continue;
            }
            let name = util::NOT_LOWER_ALNUM.replace_all(&util::stem(fname).to_lowercase(), "").into_owned();
            let mut score = -(depth as f64) * 12.0 + (st.size().min(300 << 20) as f64) / ((6u64 << 20) as f64);
            if !want.is_empty() && !name.is_empty() && (want.contains(&name) || name.contains(&want)) {
                score += 40.0;
            }
            // (by the file itself, not only its name: "Bundle.exe" says what it is inside, #977)
            let installer = is_installer(&path);
            if installer {
                score -= 60.0;
            }
            if name.contains("launcher") {
                score -= 5.0;
            }
            // (it may be the game, or something for its crashes nobody knows by name: kept, behind its
            // equals, #978)
            if name.contains("crash") {
                score -= 4.0;
            }
            found.push((installer, score, path));
        }
        true
    });
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)).then_with(|| b.2.cmp(&a.2)));
    found.into_iter().map(|(_, _, p)| p).collect()
}

// ---- copying and moving. (Everything below goes by the names as the disk has them: as text, two names that
// aren't proper UTF-8 can read the same, and one of the files was copied twice and the other lost)

/// a file that was copied: where to, and how it looked then
struct Copied {
    from: PathBuf,
    to: PathBuf,
    size: u64,
    changed: [i64; 4],
    /// it had only just been written: something written right after may not show in its times
    fresh: bool,
}

fn times(m: &fs::Metadata) -> [i64; 4] {
    use std::os::unix::fs::MetadataExt;
    [m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()]
}

impl Copied {
    /// is the original still what was copied?
    fn still(&self) -> bool {
        let Ok(m) = fs::symlink_metadata(&self.from) else { return false };
        if m.file_type().is_symlink() {
            return fs::read_link(&self.from).ok() == fs::read_link(&self.to).ok();
        }
        m.is_file() && m.len() == self.size && times(&m) == self.changed && (!self.fresh || same_contents(&self.from, &self.to))
    }
}

fn same_contents(a: &Path, b: &Path) -> bool {
    let (Ok(mut a), Ok(mut b)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut x, mut y) = (vec![0u8; 1 << 18], vec![0u8; 1 << 18]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return matches!(b.read(&mut y), Ok(0));
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// puts what `make` writes at a path beside `dst` in the place of `dst`, once it's all there: when it fails,
/// the file that was there before still is
fn put_in_place(dst: &Path, make: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    let tmp = dst.parent().unwrap_or(Path::new("/")).join(format!(".vessel-{}.part", util::random_hex(10)));
    let done = make(&tmp).and_then(|_| fs::rename(&tmp, dst));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// shutil.copy2: the file, its permissions and times. (None: it's that file already)
fn copy_file(src: &Path, dst: &Path) -> std::io::Result<Option<Copied>> {
    // (onto itself, by whatever path: it would be taken away for its own copy)
    if same_path(src, dst) {
        return Ok(None);
    }
    let m = fs::metadata(src)?;
    if !m.is_file() {
        return Err(std::io::Error::other("it isn't a file"));
    }
    // (a link to a file there stays one: what it points at is replaced)
    let dst = fs::canonicalize(dst).unwrap_or_else(|_| dst.to_path_buf());
    if dst.is_dir() {
        return Err(std::io::Error::other("there's a folder with its name"));
    }
    let replaces = dst.exists();
    put_in_place(&dst, |tmp| {
        let n = fs::copy(src, tmp)?;
        if n < m.len() && fs::metadata(src).is_ok_and(|now| now.len() == m.len() && times(&now) == times(&m)) {
            return Err(std::io::Error::other("not all of it was copied"));
        }
        // (a file that's only read can be given its times too)
        let f = fs::File::open(tmp)?;
        let _ = f.set_times(fs::FileTimes::new().set_modified(m.modified()?).set_accessed(m.accessed()?));
        if replaces { f.sync_all() } else { Ok(()) }
    })?;
    let now = util::now_secs();
    let t = times(&m);
    Ok(Some(Copied { from: src.to_path_buf(), to: dst, size: m.len(), changed: t, fresh: t[0] >= now - 5 || t[2] >= now - 5 }))
}

fn copy_link(src: &Path, dst: &Path) -> std::io::Result<Copied> {
    let target = fs::read_link(src)?;
    put_in_place(dst, |tmp| std::os::unix::fs::symlink(&target, tmp))?;
    Ok(Copied { from: src.to_path_buf(), to: dst.to_path_buf(), size: 0, changed: [0; 4], fresh: false })
}

/// the same file or folder on the disk, whatever paths lead to it (a link, a hard link, ~/x/../x)
fn same_path(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::metadata(a), fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino())
}

/// two names of one thing in a folder, links not followed
fn one_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::symlink_metadata(a), fs::symlink_metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino())
}

/// shutil.copytree(symlinks=True, dirs_exist_ok=True)
pub fn copy_tree(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> std::io::Result<()> {
    not_into_itself(src.as_ref(), dst.as_ref())?;
    copy_dir(src.as_ref(), dst.as_ref(), &mut Vec::new())
}

/// (a copy inside itself would find itself there and be copied too, until the disk is full)
fn not_into_itself(src: &Path, dst: &Path) -> std::io::Result<()> {
    // where `dst` will be: the part of it that's there, and the rest
    let mut there = std::path::absolute(dst)?;
    let mut rest = Vec::new();
    let real = loop {
        match fs::canonicalize(&there) {
            Ok(r) => break rest.iter().rev().fold(r, |at: PathBuf, part| at.join(part)),
            Err(_) => match (there.file_name().map(|n| n.to_os_string()), there.parent().map(Path::to_path_buf)) {
                (Some(n), Some(up)) => {
                    rest.push(n);
                    there = up;
                }
                _ => break dst.to_path_buf(),
            },
        }
    };
    if real.starts_with(fs::canonicalize(src)?) {
        return Err(std::io::Error::other(format!("{} can't be copied into itself", src.file_name().unwrap_or_default().to_string_lossy())));
    }
    Ok(())
}

fn copy_dir(src: &Path, dst: &Path, done: &mut Vec<Copied>) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    let mut put: std::collections::HashMap<String, PathBuf> = Default::default();
    for ent in fs::read_dir(src)? {
        let ent = ent?;
        let to = dst.join(ent.file_name());
        // (a drive where "Data" and "data" are one name: the second took the first's place, and a move then
        // deleted both. A game needs both names, so it can't be there)
        if let Some(first) = put.insert(ent.file_name().to_string_lossy().to_lowercase(), to.clone()) {
            if one_entry(&first, &to) {
                let n = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                return Err(std::io::Error::other(format!("“{}” and “{}” are one name on that drive (it doesn't tell capitals apart)", n(&first), n(&to))));
            }
        }
        copy_any(&ent.path(), &to, done)?;
    }
    Ok(())
}

/// a link as a link, a folder with all that's in it, or a file; what it copied goes into `done`
fn copy_any(src: &Path, dst: &Path, done: &mut Vec<Copied>) -> std::io::Result<()> {
    let ft = fs::symlink_metadata(src)?.file_type();
    if ft.is_dir() {
        return copy_dir(src, dst, done);
    }
    let copied = if ft.is_symlink() { copy_link(src, dst).map(Some) } else { copy_file(src, dst) };
    // (which one it was: in a folder of thousands nobody finds it else)
    let copied = copied.map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", src.file_name().unwrap_or_default().to_string_lossy())))?;
    done.extend(copied);
    Ok(())
}

/// moves across drives: all of it is copied first, then the originals go that are still what was copied. A game
/// that saves meanwhile, or a sync program, has its newer file there: it's copied again, and what keeps
/// changing (or can't be deleted) stays. The files that stayed
fn move_across(src: &Path, dst: &Path) -> std::io::Result<Vec<String>> {
    let mut done = Vec::new();
    copy_any(src, dst, &mut done)?;
    on_disk(dst)?;
    let mut gone = clear_copied(src, &done);
    for _ in 0..2 {
        // (one that can't be deleted won't go the next time either)
        if !gone || fs::symlink_metadata(src).is_err() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
        let mut again = Vec::new();
        if copy_any(src, dst, &mut again).and_then(|_| on_disk(dst)).is_err() {
            break;
        }
        gone = clear_copied(src, &again);
    }
    let mut left = Vec::new();
    list_files(src, &mut left);
    if left.is_empty() && fs::symlink_metadata(src).is_ok() {
        left.push(util::path_str(src));
    }
    Ok(left)
}

/// deletes the originals of what was copied, as far as they're still the same, and the folders that are empty
/// then; false when one couldn't be deleted
fn clear_copied(src: &Path, done: &[Copied]) -> bool {
    let mut all = true;
    for c in done.iter().filter(|c| c.still()) {
        all &= fs::remove_file(&c.from).is_ok();
    }
    remove_empty(src);
    all
}

fn remove_empty(dir: &Path) {
    let Ok(m) = fs::symlink_metadata(dir) else { return };
    if m.is_dir() {
        for ent in fs::read_dir(dir).into_iter().flatten().flatten() {
            remove_empty(&ent.path());
        }
        let _ = fs::remove_dir(dir);
    }
}

fn list_files(at: &Path, out: &mut Vec<String>) {
    let Ok(m) = fs::symlink_metadata(at) else { return };
    if !m.is_dir() {
        out.push(util::path_str(at));
        return;
    }
    for ent in fs::read_dir(at).into_iter().flatten().flatten() {
        list_files(&ent.path(), out);
    }
}

/// waits until what was written is on the disk: a full one may only say so now
fn on_disk(at: &Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let dir = if at.is_dir() { at } else { at.parent().unwrap_or(at) };
    let f = fs::File::open(dir)?;
    if unsafe { libc::syncfs(f.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// shutil.move: a rename, or a copy and delete across drives. The files that had to stay (move_across)
pub fn move_path(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> std::io::Result<Vec<String>> {
    let (src, dst) = (src.as_ref(), dst.as_ref());
    let dst = if dst.is_dir() { dst.join(src.file_name().unwrap_or_default()) } else { dst.to_path_buf() };
    if fs::rename(src, &dst).is_ok() {
        return Ok(Vec::new());
    }
    if fs::symlink_metadata(src)?.is_dir() {
        not_into_itself(src, &dst)?;
    }
    move_across(src, &dst)
}

/// moves the folder `src` to `dst`, an empty folder made for it. The files that had to stay (move_across)
pub fn move_folder(src: &str, dst: &str) -> std::io::Result<Vec<String>> {
    // (instant on the same drive)
    if fs::rename(src, dst).is_ok() {
        return Ok(Vec::new());
    }
    // (only a link to a folder: what it points at is somebody's, so just the link goes)
    if util::islink(src) {
        copy_tree(src, dst)?;
        fs::remove_file(src)?;
        return Ok(Vec::new());
    }
    not_into_itself(Path::new(src), Path::new(dst))?;
    move_across(Path::new(src), Path::new(dst))
}

/// a new folder for `name` in `parent` (another name when it's taken), made at once: two things unpacked or
/// copied at the same time never get the same one
pub fn claim_dir(parent: &str, name: &str) -> Result<String, String> {
    fs::create_dir_all(parent).map_err(|e| format!("{parent}: {e}"))?;
    for _ in 0..100 {
        let dir = util::unique_dir(parent, name);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{dir}: {e}")),
        }
    }
    Err(format!("{parent} has no room for another {name}"))
}

/// copies (or moves) files and folders into dest, unpacking archives there if `unpack`. The names of the ones
/// that were there already (nothing happens to those)
pub fn copy_into(paths: &[String], dest: &str, mv: bool, unpack: bool, report: Report) -> Result<Vec<String>, String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut there = Vec::new();
    for (i, src) in paths.iter().enumerate() {
        report(Progress::Count("copy", i as u64, paths.len() as u64));
        if unpack && isfile(src) && is_archive(src) {
            // (into a folder of its own first: a tool that fails has its half of it cleared away, and that
            // must never be what was in dest before)
            let tmp = join(dest, &format!(".vessel-{}", util::random_hex(6)));
            let done = extract(src, &tmp, report).and_then(|_| {
                let items = fs::read_dir(&tmp).map_err(|e| e.to_string())?;
                items.flatten().try_for_each(|i| put_into(&i.path(), Path::new(dest), true).map(|_| ()))
            });
            let _ = fs::remove_dir_all(&tmp);
            done?;
            continue;
        }
        if !put_into(Path::new(src.trim_end_matches('/')), Path::new(dest), mv)? {
            there.push(basename(src.trim_end_matches('/')));
        }
    }
    Ok(there)
}

/// moves a file or a folder to `target`, into the folder that's there if one is
fn merge(src: &Path, target: &Path) -> std::io::Result<()> {
    let folder = fs::symlink_metadata(src)?.is_dir();
    if folder && target.is_dir() {
        not_into_itself(src, target)?;
        for ent in fs::read_dir(src)? {
            let ent = ent?;
            merge(&ent.path(), &target.join(ent.file_name()))?;
        }
        return fs::remove_dir(src);
    }
    // (a link to a file there stays one, as in copy_file)
    let to = if folder { target.to_path_buf() } else { fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf()) };
    if fs::rename(src, &to).is_ok() {
        return Ok(());
    }
    if folder {
        not_into_itself(src, target)?;
    }
    move_across(src, target).map(|_| ())
}

/// one file or folder into `dest`; false when it's there already
fn put_into(src: &Path, dest: &Path, mv: bool) -> Result<bool, String> {
    let name = src.file_name().unwrap_or_default();
    let target = dest.join(name);
    if same_path(src, &target) {
        return Ok(false);
    }
    let r = if mv {
        merge(src, &target)
    } else if src.is_dir() {
        copy_tree(src, &target)
    } else {
        copy_file(src, &target).map(|_| ())
    };
    r.map(|_| true).map_err(|e| format!("{}: {e}", name.to_string_lossy()))
}

pub fn game_folder(e: &Entry) -> String {
    if !e.cwd.is_empty() && isdir(&util::expanduser(&e.cwd)) {
        return util::expanduser(&e.cwd);
    }
    let exe = util::expanduser(&e.exe);
    if isfile(&exe) { dirname(&exe) } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (VESSEL_CASEFOLD names a folder on a drive that doesn't tell capitals apart)
    #[test]
    fn two_names_that_are_one_there_stop_the_move() {
        let Some(d) = std::env::var_os("VESSEL_CASEFOLD").map(PathBuf::from) else { return };
        let from = std::env::temp_dir().join(format!("vessel-caps-{}", util::random_hex(6)));
        fs::create_dir_all(from.join("g/Data")).unwrap();
        fs::create_dir_all(from.join("g/data")).unwrap();
        fs::write(from.join("g/Data/a"), "1").unwrap();
        fs::write(from.join("g/data/b"), "2").unwrap();
        let to = d.join("g");
        fs::create_dir(&to).unwrap();
        assert!(move_folder(&util::path_str(&from.join("g")), &util::path_str(&to)).unwrap_err().to_string().contains("one name"));
        assert!(from.join("g/Data/a").exists() && from.join("g/data/b").exists());
        // with one name only it goes
        fs::remove_dir_all(from.join("g/data")).unwrap();
        fs::remove_dir_all(&to).unwrap();
        fs::create_dir(&to).unwrap();
        assert!(move_folder(&util::path_str(&from.join("g")), &util::path_str(&to)).unwrap().is_empty());
        assert!(to.join("Data/a").exists() && !from.join("g").exists());
        let _ = fs::remove_dir_all(&from);
    }

    #[test]
    fn archives() {
        assert!(is_archive("/a/x.zip"));
        assert!(is_archive("/a/x.part1.rar"));
        assert!(!is_archive("/a/x.part2.rar"));
        // (the number may have zeros before it, #1241)
        for first in ["part1", "part01", "part001", "PART01"] {
            assert!(is_archive(&format!("/a/x.{first}.rar")) && !is_later_part(&format!("/a/x.{first}.rar")), "{first}");
        }
        for later in ["part2", "part02", "part10", "part010", "part11", "part100"] {
            assert!(is_later_part(&format!("/a/x.{later}.rar")), "{later}");
        }
        assert!(is_archive("/a/x.7z.001"));
        assert!(!is_archive("/a/x.7z.002"));
        assert!(is_archive("/a/x.tar.zst"));
        assert!(INSTALLER_RE.is_match("setup.exe"));
        assert!(INSTALLER_RE.is_match("Game-Setup.exe"));
        assert!(!INSTALLER_RE.is_match("game.exe"));
    }

    /// a Linux program is one whatever its name; a library isn't (#1242)
    #[test]
    fn a_program_with_a_dot_in_its_name() {
        let h = util::scratch::home();
        let me = std::env::current_exe().unwrap();
        let dir = join(&h.dir, "Some Game");
        fs::create_dir_all(&dir).unwrap();
        for name in ["game", "game.elf", "game.linux", "Game 1.2", "game.x86_64"] {
            let p = join(&dir, name);
            fs::copy(&me, &p).unwrap();
            assert!(is_native_program(&p), "{name}");
        }
        for name in ["libgame.so", "libgame.so.1.2", "game.debug", "part.o"] {
            let p = join(&dir, name);
            fs::copy(&me, &p).unwrap();
            assert!(!is_native_program(&p), "{name}");
        }
        // (an ELF header alone: a library called something else, a program with a fixed place)
        let made = |name: &str, kind: u8, run: bool| {
            let mut b = vec![0u8; 128];
            b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            (b[16], b[32], b[54], b[56], b[64]) = (kind, 64, 56, 1, if run { 3 } else { 1 });
            let p = join(&dir, name);
            fs::write(&p, b).unwrap();
            fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            is_native_program(&p)
        };
        // (the same without a dot, #1265)
        assert!(made("a", 2, false) && made("b", 3, true) && !made("libshared", 3, false));
        for n in ["a", "b", "libshared"] {
            fs::remove_file(join(&dir, n)).unwrap();
        }
        assert_eq!(elf_arch(&join(&dir, "game")), runners::machine());
        assert!(made("a.bin", 2, false) && made("b.bin", 3, true) && !made("c.bin", 3, false) && !made("d.bin", 1, true));
        // (real ones, when there's a compiler: a program with all its libraries in it, a library, #1264)
        let c = util::scratch::put(&join(&h.dir, "x.c"), "int f(void){return 1;}\nint main(void){return f();}\n");
        for (args, is) in [(["-static-pie", "-fPIE"], true), (["-pie", "-fPIE"], true), (["-no-pie", "-fno-pie"], true), (["-shared", "-fPIC"], false)] {
            for name in ["libshared", "it.linux"] {
                let p = join(&h.dir, name);
                if std::process::Command::new("gcc").args(args).args(["-o", &p, &c]).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success()) {
                    assert_eq!(is_native_program(&p), is, "{args:?} {name}");
                }
            }
        }
        // (a text, a cut-off file, one that can't be run)
        let t = util::scratch::put(&join(&dir, "read.me"), "not a program");
        fs::set_permissions(&t, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(!is_native_program(&t));
        fs::set_permissions(join(&dir, "game.elf"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        assert!(!is_native_program(&join(&dir, "game.elf")));
        assert_eq!(find_programs(&dir, 0.0, 1).len(), 6);
    }

    #[test]
    fn a_file_copied_onto_itself_stays() {
        let h = util::scratch::home();
        let game = join(&h.dir, "game");
        let exe = util::scratch::put(&join(&game, "game.exe"), "the game");
        std::os::unix::fs::symlink(&game, join(&h.dir, "link")).unwrap();
        fs::hard_link(&exe, join(&h.dir, "game.exe")).unwrap();
        let new = util::scratch::put(&join(&h.dir, "mod.pak"), "a mod");
        // as it is, through a link to its folder, as another name of the same file; with a new one
        for (paths, there) in [(vec![exe.clone()], 1), (vec![join(&h.dir, "link/game.exe")], 1), (vec![join(&h.dir, "game.exe"), new], 1)] {
            assert_eq!(copy_into(&paths, &game, false, false, &|_| {}).unwrap().len(), there);
            assert_eq!(fs::read_to_string(&exe).unwrap(), "the game");
        }
        assert_eq!(fs::read_to_string(join(&game, "mod.pak")).unwrap(), "a mod");
        // (moved onto itself too, and a folder that's there already)
        util::scratch::put(&join(&game, "data/a"), "x");
        assert_eq!(copy_into(&[exe.clone(), join(&game, "data")], &game, true, false, &|_| {}).unwrap(), ["game.exe", "data"]);
        assert!(isfile(&exe) && isfile(&join(&game, "data/a")));
        copy_file(exe.as_ref(), join(&h.dir, "link/game.exe").as_ref()).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "the game");
    }

    #[test]
    fn a_folder_is_not_copied_into_itself() {
        let h = util::scratch::home();
        let games = join(&h.dir, "Games");
        util::scratch::put(&join(&games, "One/one.exe"), "1");
        std::os::unix::fs::symlink(&games, join(&h.dir, "link")).unwrap();
        for to in [join(&games, "Games"), games.clone(), join(&h.dir, "link/Games"), join(&games, "One/deep/er")] {
            assert!(copy_tree(&games, &to).is_err(), "{to}");
            assert!(move_path(&games, &join(&to, "x")).is_err(), "{to}");
        }
        assert_eq!(util::listdir(&games), ["One"]);
        assert_eq!(util::listdir(&join(&games, "One")), ["one.exe"]);
        // beside it is fine, and so is a name that only starts the same
        copy_tree(&games, &join(&h.dir, "Games2")).unwrap();
        assert!(isfile(&join(&h.dir, "Games2/One/one.exe")));
    }

    /// what's in a folder, its names as the disk has them
    fn names(dir: &str) -> Vec<std::ffi::OsString> {
        let mut l: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        l.sort();
        l
    }

    #[test]
    fn a_copy_that_fails_leaves_what_was_there() {
        let h = util::scratch::home();
        let game = join(&h.dir, "game");
        let save = util::scratch::put(&join(&game, "data.pak"), "the old one, all of it");
        // (a file that's there but can't be read to its end)
        assert!(copy_file(Path::new("/proc/self/mem"), save.as_ref()).is_err());
        assert_eq!(fs::read_to_string(&save).unwrap(), "the old one, all of it");
        assert_eq!(names(&game), ["data.pak"]);
        // one that works replaces it, with its permissions and times, and through a link what that points at
        use std::os::unix::fs::PermissionsExt;
        let new = util::scratch::put(&join(&h.dir, "data.pak"), "the new one");
        fs::set_permissions(&new, fs::Permissions::from_mode(0o444)).unwrap();
        let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        fs::File::open(&new).unwrap().set_times(fs::FileTimes::new().set_modified(then)).unwrap();
        std::os::unix::fs::symlink(&save, join(&h.dir, "link.pak")).unwrap();
        copy_file(new.as_ref(), join(&h.dir, "link.pak").as_ref()).unwrap();
        assert!(util::islink(&join(&h.dir, "link.pak")));
        let m = fs::metadata(&save).unwrap();
        assert_eq!((fs::read_to_string(&save).unwrap().as_str(), m.modified().unwrap(), m.permissions().mode() & 0o777), ("the new one", then, 0o444));
        // a folder with its name is said, not written over
        fs::create_dir(join(&game, "dir")).unwrap();
        assert!(copy_file(new.as_ref(), join(&game, "dir").as_ref()).is_err());
        assert_eq!(names(&game), ["data.pak", "dir"]);
    }

    /// a drive that takes no more in the middle of a file. (In a process of its own: the limit on how big a file
    /// may get is the whole process's)
    #[test]
    fn a_full_drive_leaves_what_was_there() {
        const DIR: &str = "VESSEL_TEST_FULL";
        let Ok(dir) = std::env::var(DIR) else {
            let h = util::scratch::home();
            util::scratch::put(&join(&h.dir, "game/data.pak"), "the old one");
            fs::write(join(&h.dir, "data.pak"), vec![7u8; 300_000]).unwrap();
            let out = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "files::tests::a_full_drive_leaves_what_was_there"]).env(DIR, &h.dir).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
            assert_eq!(fs::read_to_string(join(&h.dir, "game/data.pak")).unwrap(), "the old one");
            assert_eq!(names(&join(&h.dir, "game")), ["data.pak"]);
            return;
        };
        unsafe {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            let most = libc::rlimit { rlim_cur: 100_000, rlim_max: 100_000 };
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &most), 0);
        }
        assert!(copy_into(&[join(&dir, "data.pak")], &join(&dir, "game"), false, false, &|_| {}).is_err());
        let to = join(&dir, "game");
        assert!(move_across(Path::new(&join(&dir, "data.pak")), Path::new(&join(&to, "data.pak"))).is_err());
        assert_eq!(fs::metadata(join(&dir, "data.pak")).unwrap().len(), 300_000);
    }

    #[test]
    fn names_that_look_the_same_are_two_files() {
        use std::os::unix::ffi::OsStrExt;
        let h = util::scratch::home();
        let odd = [std::ffi::OsStr::from_bytes(b"save\xff.dat"), std::ffi::OsStr::new("save\u{fffd}.dat")];
        assert_eq!(odd[0].to_string_lossy(), odd[1].to_string_lossy());
        let fill = |dir: &str| {
            fs::create_dir_all(join(dir, "sub")).unwrap();
            for (i, n) in odd.iter().enumerate() {
                fs::write(Path::new(dir).join("sub").join(n), format!("number {i}")).unwrap();
            }
        };
        let whole = |dir: &str| odd.iter().enumerate().all(|(i, n)| fs::read_to_string(Path::new(dir).join("sub").join(n)).is_ok_and(|t| t == format!("number {i}")));
        let (a, b) = (join(&h.dir, "a"), join(&h.dir, "b"));
        fill(&a);
        copy_tree(&a, &b).unwrap();
        assert!(whole(&a) && whole(&b));
        // across drives (as if: the same thing without the rename that works here)
        let c = join(&h.dir, "c");
        assert!(move_across(Path::new(&a), Path::new(&c)).unwrap().is_empty());
        assert!(whole(&c) && !util::lexists(&a));
        // and out of an archive: into the game, and up out of the one folder it has
        let tar = join(&h.dir, "x.tar.gz");
        assert!(Command::new("tar").args(["-czf", &tar, "-C", &b, "."]).status().unwrap().success());
        let game = join(&h.dir, "game");
        fs::create_dir_all(join(&game, "sub")).unwrap();
        copy_into(&[tar], &game, false, true, &|_| {}).unwrap();
        assert!(whole(&game) && names(&game) == ["sub"]);
        fill(&join(&h.dir, "f/Only one"));
        flatten(&join(&h.dir, "f")).unwrap();
        assert!(whole(&join(&h.dir, "f")));
    }

    #[test]
    fn what_changes_while_it_is_moved_stays() {
        let h = util::scratch::home();
        let (a, b) = (join(&h.dir, "a"), join(&h.dir, "b"));
        let put = |n: &str, t: &str| util::scratch::put(&join(&a, n), t);
        put("game.exe", "game");
        put("saves/one.sav", "level 1");
        put("saves/two.sav", "level 1");
        put("saves/deep/three.sav", "level 1");
        std::os::unix::fs::symlink("game.exe", join(&a, "link")).unwrap();
        let mut done = Vec::new();
        copy_any(Path::new(&a), Path::new(&b), &mut done).unwrap();
        assert_eq!(done.len(), 5);
        // the game saves before the originals go: longer, as long as before, and one that wasn't there
        put("saves/one.sav", "level 22");
        put("saves/two.sav", "level 3");
        put("saves/new.sav", "new");
        assert!(clear_copied(Path::new(&a), &done));
        let mut left = Vec::new();
        list_files(Path::new(&a), &mut left);
        left.sort();
        assert_eq!(left, ["new.sav", "one.sav", "two.sav"].map(|n| join(&a, &format!("saves/{n}"))));
        assert_eq!(fs::read_to_string(join(&a, "saves/two.sav")).unwrap(), "level 3");
        assert!(isfile(&join(&b, "saves/deep/three.sav")) && util::islink(&join(&b, "link")));
        // gone on with: they're copied again, the newer ones over the older, and all of it is there
        assert!(move_across(Path::new(&a), Path::new(&b)).unwrap().is_empty());
        assert!(!util::lexists(&a));
        for (n, t) in [("one", "level 22"), ("two", "level 3"), ("new", "new"), ("deep/three", "level 1")] {
            assert_eq!(fs::read_to_string(join(&b, &format!("saves/{n}.sav"))).unwrap(), t);
        }
    }

    #[test]
    fn something_that_keeps_writing_keeps_its_file() {
        let h = util::scratch::home();
        let (a, b) = (join(&h.dir, "a"), join(&h.dir, "b"));
        util::scratch::put(&join(&a, "game.exe"), "game");
        let log = util::scratch::put(&join(&a, "log.txt"), "");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s2, l2) = (stop.clone(), log.clone());
        let writer = std::thread::spawn(move || {
            use std::io::Write;
            let mut f = fs::OpenOptions::new().append(true).open(l2).unwrap();
            while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                f.write_all(b"line\n").unwrap();
            }
        });
        let left = move_across(Path::new(&a), Path::new(&b));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        writer.join().unwrap();
        assert_eq!(left.unwrap(), [log.clone()]);
        assert!(isfile(&log) && isfile(&join(&b, "game.exe")) && !isfile(&join(&a, "game.exe")));
    }

    #[test]
    fn an_original_that_cannot_be_deleted_is_named() {
        use std::os::unix::fs::PermissionsExt;
        let h = util::scratch::home();
        let (a, b) = (join(&h.dir, "a"), join(&h.dir, "b"));
        let f = util::scratch::put(&join(&a, "ro/x"), "x");
        util::scratch::put(&join(&a, "y"), "y");
        fs::set_permissions(join(&a, "ro"), fs::Permissions::from_mode(0o555)).unwrap();
        assert_eq!(move_across(Path::new(&a), Path::new(&b)).unwrap(), [f.clone()]);
        assert!(isfile(&f) && isfile(&join(&b, "ro/x")) && isfile(&join(&b, "y")) && !isfile(&join(&a, "y")));
        fs::set_permissions(join(&a, "ro"), fs::Permissions::from_mode(0o755)).unwrap();
        // a link to a folder: only the link goes
        std::os::unix::fs::symlink(&b, join(&h.dir, "link")).unwrap();
        fs::create_dir(join(&h.dir, "c")).unwrap();
        assert!(move_folder(&join(&h.dir, "link"), &join(&h.dir, "c")).unwrap().is_empty());
        assert!(isfile(&join(&h.dir, "c/y")) && isfile(&join(&b, "y")) && !util::lexists(&join(&h.dir, "link")));
    }

    #[test]
    fn two_at_once_get_folders_of_their_own() {
        let h = util::scratch::home();
        let (a, b) = (claim_dir(&h.dir, "Game").unwrap(), claim_dir(&h.dir, "Game").unwrap());
        assert!(a != b && isdir(&a) && isdir(&b));
    }

    #[test]
    fn unpacking_into_a_game_that_fails_leaves_the_game() {
        let h = util::scratch::home();
        let game = join(&h.dir, "game");
        let exe = util::scratch::put(&join(&game, "game.exe"), "the game");
        let bad = util::scratch::put(&join(&h.dir, "bad.zip"), "not a zip");
        assert!(copy_into(&[bad], &game, false, true, &|_| {}).is_err());
        assert_eq!(util::listdir(&game), ["game.exe"]);
        // one that works goes in, over what has the same name
        util::scratch::put(&join(&h.dir, "in/game.exe"), "patched");
        util::scratch::put(&join(&h.dir, "in/data/new"), "n");
        util::scratch::put(&join(&game, "data/old"), "o");
        let tar = join(&h.dir, "mod.tar.gz");
        assert!(Command::new("tar").args(["-czf", &tar, "-C", &join(&h.dir, "in"), "."]).status().unwrap().success());
        copy_into(&[tar], &game, false, true, &|_| {}).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "patched");
        let mut data = util::listdir(&join(&game, "data"));
        data.sort();
        assert_eq!(data, ["new", "old"]);
        assert_eq!(util::listdir(&game).len(), 2);
    }

    /// a file that looks like a Windows program; `mark`: what an installer builder leaves in one
    fn exe(path: &str, mark: &str, size: usize) -> String {
        let mut data = b"MZ".to_vec();
        data.resize(128, 0);
        data.extend_from_slice(mark.as_bytes());
        data.resize(data.len().max(size), 0);
        fs::create_dir_all(dirname(path)).unwrap();
        fs::write(path, data).unwrap();
        path.to_string()
    }

    #[test]
    fn an_installer_never_comes_before_the_game() {
        let h = util::scratch::home();
        let dir = join(&h.dir, "Mixed");
        // (bigger and nearer the top than the game, and its name says nothing: it was the best one)
        let bundle = exe(&join(&dir, "Bundle.exe"), "Inno Setup Setup Data", 3 << 20);
        let game = exe(&join(&dir, "bin/play.exe"), "", 1000);
        assert!(is_installer(&bundle) && !is_installer(&basename(&bundle)));
        assert_eq!(find_programs(&dir, 0.0, 6), [game, bundle]);
        // nothing but an installer: that's the one, to be asked about
        let only = join(&h.dir, "Only");
        let setup = exe(&join(&only, "Bundle.exe"), "Nullsoft.NSIS.exehead", 1000);
        assert_eq!(find_programs(&only, 0.0, 6), [setup]);
    }

    #[test]
    fn a_game_installed_for_one_user_is_found() {
        let h = util::scratch::home();
        let drive = join(&h.dir, "pfx/drive_c");
        let local = join(&drive, "users/steamuser/AppData/Local");
        let game = exe(&join(&local, "Programs/Game/game.exe"), "", 1000);
        // what the installer and Windows leave around it isn't the game
        exe(&join(&local, "Temp/is-A1B2.tmp/stub.exe"), "", 1000);
        exe(&join(&local, "CrashDumps/dump.exe"), "", 1000);
        exe(&join(&local, "Game/Cache/web.exe"), "", 1000);
        exe(&join(&drive, "windows/system32/notepad.exe"), "", 1000);
        assert_eq!(find_programs(&drive, 0.0, 7), [game]);
    }

    #[test]
    fn a_game_with_crash_in_its_name_is_still_suggested() {
        let h = util::scratch::home();
        let dir = join(&h.dir, "CB");
        let game = exe(&join(&dir, "CrashBandicoot.exe"), "", 1000);
        let launcher = exe(&join(&dir, "launcher.exe"), "", 1000);
        for helper in ["UnityCrashHandler64.exe", "crashpad_handler.exe", "CrashReportClient.exe", "CrashSender1403.exe",
                       "crash_reporter.exe", "vc_redist.x64.exe", "unins000.exe"] {
            exe(&join(&dir, helper), "", 1000);
        }
        assert_eq!(find_programs(&dir, 0.0, 6), [game, launcher]);
        // a word the game's folder has too is its name, not a helper's
        let dir = join(&h.dir, "The Reporter v1.2");
        let game = exe(&join(&dir, "Reporter.exe"), "", 1000);
        exe(&join(&dir, "ReporterCrashHandler.exe"), "", 1000);
        exe(&join(&dir, "UnityCrashHandler64.exe"), "", 1000);
        assert_eq!(find_programs(&dir, 0.0, 6), [game]);
    }
}
