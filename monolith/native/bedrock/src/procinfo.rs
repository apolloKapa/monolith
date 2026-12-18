//! What the kernel says of another program: its file, its words, what started it, its settings.
//! Linux: /proc. FreeBSD: sysctl's kern.proc (it has no /proc unless mounted by hand). None: the
//! program is gone, or isn't yours to look at.

use std::path::PathBuf;

/// the program's file
pub fn exe(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "freebsd")]
    {
        let b = kern_proc(libc::KERN_PROC_PATHNAME, pid)?;
        let b = b.split(|c| *c == 0).next()?;
        (!b.is_empty()).then(|| PathBuf::from(String::from_utf8_lossy(b).into_owned()))
    }
    #[cfg(not(target_os = "freebsd"))]
    {
        std::fs::read_link(format!("/proc/{pid}/exe")).ok()
    }
}

/// the words it was started with, each ending in a zero byte (as /proc/PID/cmdline)
pub fn cmdline(pid: u32) -> Option<Vec<u8>> {
    #[cfg(target_os = "freebsd")]
    {
        kern_proc(libc::KERN_PROC_ARGS, pid)
    }
    #[cfg(not(target_os = "freebsd"))]
    {
        std::fs::read(format!("/proc/{pid}/cmdline")).ok()
    }
}

/// its settings (environment), each "NAME=value" ending in a zero byte (as /proc/PID/environ)
pub fn environ(pid: u32) -> Option<Vec<u8>> {
    #[cfg(target_os = "freebsd")]
    {
        kern_proc(libc::KERN_PROC_ENV, pid)
    }
    #[cfg(not(target_os = "freebsd"))]
    {
        std::fs::read(format!("/proc/{pid}/environ")).ok()
    }
}

/// the program that started it
pub fn parent(pid: u32) -> Option<u32> {
    #[cfg(target_os = "freebsd")]
    {
        let mut k: libc::kinfo_proc = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::kinfo_proc>();
        let mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid as libc::c_int];
        let r = unsafe { libc::sysctl(mib.as_ptr(), mib.len() as libc::c_uint, &mut k as *mut _ as *mut libc::c_void, &mut len, std::ptr::null(), 0) };
        (r == 0 && len == std::mem::size_of::<libc::kinfo_proc>()).then_some(k.ki_ppid as u32)
    }
    #[cfg(not(target_os = "freebsd"))]
    {
        let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // (the name is in brackets and may hold anything: the fields after the last one)
        s.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
    }
}

/// (FreeBSD: one kern.proc answer, its size asked first)
#[cfg(target_os = "freebsd")]
fn kern_proc(what: libc::c_int, pid: u32) -> Option<Vec<u8>> {
    let mib = [libc::CTL_KERN, libc::KERN_PROC, what, pid as libc::c_int];
    let mut len = 0usize;
    let r = unsafe { libc::sysctl(mib.as_ptr(), mib.len() as libc::c_uint, std::ptr::null_mut(), &mut len, std::ptr::null(), 0) };
    if r != 0 || len == 0 {
        return None;
    }
    // (a little more: the answer may have grown since)
    let mut buf = vec![0u8; len + 256];
    len = buf.len();
    let r = unsafe { libc::sysctl(mib.as_ptr(), mib.len() as libc::c_uint, buf.as_mut_ptr() as *mut libc::c_void, &mut len, std::ptr::null(), 0) };
    if r != 0 {
        return None;
    }
    buf.truncate(len);
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_at_itself() {
        let me = std::process::id();
        assert!(exe(me).is_some_and(|p| p.is_absolute()));
        assert!(cmdline(me).is_some_and(|c| !c.is_empty()));
        assert!(environ(me).is_some_and(|e| e.windows(5).any(|w| w == b"PATH=")));
        assert!(parent(me).is_some_and(|p| p > 0));
    }
}
