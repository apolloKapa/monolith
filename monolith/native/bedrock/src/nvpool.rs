//! NVIDIA's driver keeps the memory of buffers that were let go in a pool of its own, and a
//! compositor ends up holding near a gigabyte of it (NVIDIA/egl-wayland#126). The driver's own
//! switch against that is an "application profile": a small file it reads when its library loads
//! in a program, by the program's name. Bedrock puts that file in the user's own folder for them
//! (`~/.nv/nvidia-application-profiles-rc.d/`, read before /etc's), once, before it starts drawing.
//! The file is left alone after that: `{}` in it turns the switch off for good.

use std::path::{Path, PathBuf};

const NAME: &str = "50-bedrock-free-buffer-pool";

/// the profile: for programs named bedrock, no pool of freed buffers
pub fn text() -> &'static str {
    r#"{
    "rules": [
        { "pattern": { "feature": "procname", "matches": "bedrock" }, "profile": "Bedrock: no pool of freed buffers" }
    ],
    "profiles": [
        { "name": "Bedrock: no pool of freed buffers", "settings": [ { "key": "GLVidHeapReuseRatio", "value": 0 } ] }
    ]
}
"#
}

/// where it goes in that home
pub fn file(home: &Path) -> PathBuf { home.join(".nv/nvidia-application-profiles-rc.d").join(NAME) }

/// NVIDIA's own driver is loaded
pub fn nvidia() -> bool { Path::new("/sys/module/nvidia").exists() || Path::new("/proc/driver/nvidia").exists() }

/// written if it isn't there (Some: it was written now). One that is there stays as it is
pub fn put(home: &Path) -> Option<PathBuf> {
    let f = file(home);
    if f.symlink_metadata().is_ok() { return None; }
    std::fs::create_dir_all(f.parent()?).ok()?;
    let tmp = f.with_extension("new");
    std::fs::write(&tmp, text()).ok()?;
    std::fs::rename(&tmp, &f).ok()?;
    Some(f)
}

/// first thing on the screens, before the graphics library loads
pub fn limit() {
    if !nvidia() { return; }
    let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) else { return };
    if let Some(f) = put(Path::new(&home)) {
        tracing::info!("NVIDIA: its pool of freed buffers is off for Bedrock from now on ({})", f.display());
    }
}

/// the graphics drivers loaded for this PC's cards ("amdgpu", "nvidia", "i915"…), for `ipc mem`
pub fn drivers() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten()
        .filter(|e| { let n = e.file_name(); let n = n.to_string_lossy(); n.starts_with("card") && !n.contains('-') })
        .filter_map(|e| std::fs::read_link(e.path().join("device/driver")).ok())
        .filter_map(|l| l.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bedrock-nvpool-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_profile_is_what_the_driver_reads() {
        let v: serde_json::Value = serde_json::from_str(text()).unwrap();
        assert_eq!(v["rules"][0]["pattern"]["feature"], "procname");
        assert_eq!(v["rules"][0]["pattern"]["matches"], "bedrock");
        // (the rule names a profile that is there, with the one setting)
        assert_eq!(v["rules"][0]["profile"], v["profiles"][0]["name"]);
        assert_eq!(v["profiles"][0]["settings"][0]["key"], "GLVidHeapReuseRatio");
        assert_eq!(v["profiles"][0]["settings"][0]["value"], 0);
    }

    #[test]
    fn written_once_and_then_left_alone() {
        let h = scratch("once");
        let f = put(&h).expect("written the first time");
        assert_eq!(f, h.join(".nv/nvidia-application-profiles-rc.d/50-bedrock-free-buffer-pool"));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), text());
        // (the owner's own word in it: `{}` is "off", and it stays)
        std::fs::write(&f, "{}").unwrap();
        assert!(put(&h).is_none());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{}");
        // (nothing else in that folder is touched)
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn a_home_that_cant_be_written_is_no_error() {
        let h = scratch("ro");
        std::fs::write(h.join(".nv"), "a file where the folder would be").unwrap();
        assert!(put(&h).is_none());
        let _ = std::fs::remove_dir_all(&h);
    }
}
