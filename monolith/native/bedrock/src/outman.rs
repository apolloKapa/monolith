//! The screens told to apps and changed by them: wlr-output-management (Monolith's Settings →
//! Displays, wdisplays, kanshi, wlr-randr). Every screen with its sizes and rates, the one in use,
//! its place, scale and turn; the ones switched off too. A change asked for is applied at once
//! and kept in outputs.toml beside config.toml, so it stays for the next login.

use std::sync::Mutex;

use smithay::{
    reexports::{
        wayland_protocols_wlr::output_management::v1::server::{
            zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
            zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
            zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
            zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
            zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
        },
        wayland_server::{
            protocol::wl_output, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
        },
    },
    utils::{Logical, Point, Transform},
};

use crate::{config::OutputConf, state::{AnvilState, Backend}};

/// a size and rate a screen can show (refresh in mHz)
#[derive(Clone, Debug, PartialEq)]
pub struct ModeInfo {
    pub w: i32,
    pub h: i32,
    pub refresh: i32,
    pub preferred: bool,
}

/// a screen as told: connected, on or off
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenInfo {
    pub name: String,
    pub make: String,
    pub model: String,
    pub phys: (i32, i32),
    pub modes: Vec<ModeInfo>,
    pub enabled: bool,
    pub current: Option<usize>,
    pub pos: Point<i32, Logical>,
    pub scale: f64,
    pub transform: Transform,
    /// it shows this screen's picture (mirrored), not one of its own
    pub mirror_of: Option<String>,
}

/// the apps listening, and the heads (with their modes) each was told
#[derive(Default, Debug)]
pub struct OutMan {
    managers: Vec<(ZwlrOutputManagerV1, Vec<(ZwlrOutputHeadV1, Vec<ZwlrOutputModeV1>)>)>,
    pub serial: u32,
    told: Vec<ScreenInfo>,
}

pub struct HeadData {
    name: String,
}

pub struct ModeData {
    w: i32,
    h: i32,
    refresh: i32,
}

pub struct ConfData {
    serial: u32,
    heads: Mutex<Vec<(String, Option<ZwlrOutputConfigurationHeadV1>)>>,
    used: Mutex<bool>,
}

#[derive(Default)]
pub struct Pending {
    mode: Option<(i32, i32, i32)>,
    pos: Option<(i32, i32)>,
    transform: Option<Transform>,
    scale: Option<f64>,
}

/// not an app in a sandbox (Flatpak's): what changes the screens, reads the clipboard unasked or types
/// for you isn't offered to those, as with the screen's pictures and Sway's rule
pub fn trusted(client: &Client) -> bool {
    client.get_data::<crate::state::ClientState>().is_none_or(|c| c.security_context.is_none())
}

pub fn init<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, ZwlrOutputManagerV1, ()>(4, ());
}

pub fn transform_name(t: Transform) -> &'static str {
    match t {
        Transform::Normal => "normal",
        Transform::_90 => "90",
        Transform::_180 => "180",
        Transform::_270 => "270",
        Transform::Flipped => "flipped",
        Transform::Flipped90 => "flipped-90",
        Transform::Flipped180 => "flipped-180",
        Transform::Flipped270 => "flipped-270",
    }
}

fn to_wl(t: Transform) -> wl_output::Transform {
    match t {
        Transform::Normal => wl_output::Transform::Normal,
        Transform::_90 => wl_output::Transform::_90,
        Transform::_180 => wl_output::Transform::_180,
        Transform::_270 => wl_output::Transform::_270,
        Transform::Flipped => wl_output::Transform::Flipped,
        Transform::Flipped90 => wl_output::Transform::Flipped90,
        Transform::Flipped180 => wl_output::Transform::Flipped180,
        Transform::Flipped270 => wl_output::Transform::Flipped270,
    }
}

fn from_wl(t: wl_output::Transform) -> Transform {
    match t {
        wl_output::Transform::_90 => Transform::_90,
        wl_output::Transform::_180 => Transform::_180,
        wl_output::Transform::_270 => Transform::_270,
        wl_output::Transform::Flipped => Transform::Flipped,
        wl_output::Transform::Flipped90 => Transform::Flipped90,
        wl_output::Transform::Flipped180 => Transform::Flipped180,
        wl_output::Transform::Flipped270 => Transform::Flipped270,
        _ => Transform::Normal,
    }
}

/// one app told every screen, then done
fn tell<B: Backend + 'static>(
    dh: &DisplayHandle,
    mgr: &ZwlrOutputManagerV1,
    screens: &[ScreenInfo],
    serial: u32,
) -> Vec<(ZwlrOutputHeadV1, Vec<ZwlrOutputModeV1>)> {
    let Some(client) = mgr.client() else { return Vec::new() };
    let v = mgr.version();
    let mut out = Vec::new();
    for s in screens {
        let Ok(head) = client.create_resource::<ZwlrOutputHeadV1, HeadData, AnvilState<B>>(dh, v, HeadData { name: s.name.clone() }) else { continue };
        mgr.head(&head);
        head.name(s.name.clone());
        head.description(format!("{} {} ({})", s.make, s.model, s.name));
        if s.phys.0 > 0 && s.phys.1 > 0 {
            head.physical_size(s.phys.0, s.phys.1);
        }
        let mut modes = Vec::new();
        for m in &s.modes {
            let Ok(mode) = client.create_resource::<ZwlrOutputModeV1, ModeData, AnvilState<B>>(dh, v, ModeData { w: m.w, h: m.h, refresh: m.refresh }) else { continue };
            head.mode(&mode);
            mode.size(m.w, m.h);
            if m.refresh > 0 {
                mode.refresh(m.refresh);
            }
            if m.preferred {
                mode.preferred();
            }
            modes.push(mode);
        }
        head.enabled(s.enabled as i32);
        if s.enabled {
            if let Some(m) = s.current.and_then(|i| modes.get(i)) {
                head.current_mode(m);
            }
            head.position(s.pos.x, s.pos.y);
            head.transform(to_wl(s.transform));
            head.scale(s.scale);
        }
        if v >= 2 {
            head.make(s.make.clone());
            head.model(s.model.clone());
        }
        out.push((head, modes));
    }
    mgr.done(serial);
    out
}

fn forget(heads: Vec<(ZwlrOutputHeadV1, Vec<ZwlrOutputModeV1>)>) {
    for (h, modes) in heads {
        for m in modes {
            m.finished();
        }
        h.finished();
    }
}

impl<B: Backend + 'static> AnvilState<B> {
    /// the screens changed (plugged in, out, moved, a mode): every app listening told again
    pub fn outman_changed(&mut self) {
        let now = B::screens(self);
        if now == self.wm.outman.told && !self.wm.outman.managers.is_empty() {
            return;
        }
        self.wm.outman.serial = self.wm.outman.serial.wrapping_add(1);
        let serial = self.wm.outman.serial;
        let dh = self.display_handle.clone();
        let managers = std::mem::take(&mut self.wm.outman.managers);
        let mut kept = Vec::new();
        for (mgr, heads) in managers {
            if !mgr.is_alive() {
                continue;
            }
            forget(heads);
            let h = tell::<B>(&dh, &mgr, &now, serial);
            kept.push((mgr, h));
        }
        self.wm.outman.managers = kept;
        self.wm.outman.told = now;
    }

    /// screens to change looked at before anything is: what Test answers, and what Apply checks
    /// first (#7: Test said yes to all of them, every screen off too)
    pub fn check_screens(&self, changes: &[(String, OutputConf)]) -> Result<(), String> {
        let screens = B::screens(self);
        // (one screen at least left on)
        let on_after = screens
            .iter()
            .filter(|s| changes.iter().find(|(n, _)| *n == s.name).map_or(s.enabled, |(_, c)| c.enabled != Some(false)))
            .count();
        if on_after == 0 {
            return Err("every screen would be off".into());
        }
        // (each screen as it would be: on or not, and the screen it shows if it shows another)
        let after: Vec<(&str, bool, Option<String>)> = screens
            .iter()
            .map(|s| {
                let c = changes.iter().find(|(n, _)| *n == s.name).map(|(_, c)| c);
                let on = c.map_or(s.enabled, |c| c.enabled != Some(false));
                let m = match c.and_then(|c| c.mirror.as_ref()) { Some(_) => c.and_then(|c| c.mirror_of()).map(String::from), None => s.mirror_of.clone() };
                (s.name.as_str(), on, m)
            })
            .collect();
        // (one screen of its own at least: every screen showing another's would show nothing)
        if !after.iter().any(|(_, on, m)| *on && m.is_none()) {
            return Err("every screen would show another one".into());
        }
        for (name, on, m) in &after {
            let Some(m) = m.as_deref().filter(|_| *on) else { continue };
            if !B::MIRRORS {
                return Err("screens can't be mirrored here".into());
            }
            if m == *name {
                return Err(format!("{name} can't show itself"));
            }
            // (the screen it shows: there, on, and a screen of its own (no chains))
            match after.iter().find(|x| x.0 == m) {
                None => return Err(format!("{name}: no screen {m} to show")),
                Some((_, src_on, src_m)) if !*src_on || src_m.is_some() => return Err(format!("{name} shows {m}: {m} has to stay on, and a screen of its own")),
                _ => {}
            }
        }
        for (name, c) in changes {
            let Some(s) = screens.iter().find(|s| s.name == *name) else { return Err(format!("{name}: no such screen")) };
            if c.enabled == Some(false) {
                continue;
            }
            if let (Some(x), None) = (c.scale, c.scale_wanted()) {
                return Err(format!("{name}: scale {x} is out of range"));
            }
            if let Some(m) = &c.mode {
                let Some((w, h, r)) = c.mode_wanted() else { return Err(format!("{name}: can't read the mode {m:?}")) };
                // (one the screen has: its size, and the rate within 5 mHz-ish of one it lists)
                if !s.modes.is_empty() && !s.modes.iter().any(|x| x.w == w && x.h == h && r.is_none_or(|r| (x.refresh - r).abs() <= 5)) {
                    return Err(format!("{name}: has no mode {m}"));
                }
            }
        }
        Ok(())
    }

    /// the screens' settings read again (reload-config): those changed in the files are applied. What was
    /// changed for now only (the file can't be written) stays as it is
    pub fn screens_reread(&mut self, live: std::collections::BTreeMap<String, OutputConf>) -> Result<(), String> {
        let read = self.wm.config.output.clone();
        let last = std::mem::replace(&mut self.wm.outputs_read, read.clone());
        let names: std::collections::BTreeSet<&String> = read.keys().chain(last.keys()).collect();
        let there = B::screens(self);
        let mut changes = Vec::new();
        for n in names {
            if read.get(n) == last.get(n) {
                match live.get(n) {
                    Some(c) => _ = self.wm.config.output.insert(n.clone(), c.clone()),
                    None => _ = self.wm.config.output.remove(n),
                }
            } else if there.iter().any(|s| s.name == *n) {
                changes.push((n.clone(), read.get(n).cloned().unwrap_or_default()));
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        let asked: Vec<(String, OutputConf)> = changes.iter().map(|(n, c)| (n.clone(), OutputConf { mirror: Some(c.mirror.clone().unwrap_or_default()), ..c.clone() })).collect();
        if let Err(e) = self.check_screens(&asked) {
            for (n, _) in &changes {
                match live.get(n) {
                    Some(c) => _ = self.wm.config.output.insert(n.clone(), c.clone()),
                    None => _ = self.wm.config.output.remove(n),
                }
            }
            return Err(format!("the screens are kept as they were: {e}"));
        }
        let mut bad = Vec::new();
        for (n, new) in &changes {
            if let Err(e) = B::reconfigure(self, n, &live.get(n).cloned().unwrap_or_default(), new) {
                bad.push(e);
            }
        }
        self.fixup_screens();
        self.stay_off();
        self.outman_changed();
        if bad.is_empty() { Ok(()) } else { Err(bad.join("; ")) }
    }

    /// (the screens are off, and one was just set up, which lights it: off again, as device_changed does)
    fn stay_off(&mut self) {
        if self.wm.screens_off {
            B::screens_power(self, false);
        }
    }

    /// screens changed by an app (or `bedrock msg`): applied, and kept in outputs.toml. All or
    /// nothing: one that fails puts the ones before it back as they were (#7)
    pub fn apply_screens(&mut self, changes: Vec<(String, OutputConf)>) -> Result<(), String> {
        self.check_screens(&changes)?;
        let read = crate::config::saved_outputs_checked();
        let mut saved = read.clone().unwrap_or_default();
        let before = B::screens(self);
        let spots: Vec<(String, crate::places::Spot)> = self.space.outputs().filter_map(|o| self.space.output_geometry(o).map(|g| (o.name(), (g.loc.x, g.loc.y, g.size.w, g.size.h)))).collect();
        let mut done: Vec<(String, OutputConf, OutputConf)> = Vec::new();
        for (name, c) in &changes {
            let old = self.wm.config.output.get(name).cloned().unwrap_or_default();
            let mut new = old.clone();
            if c.enabled.is_some() {
                new.enabled = c.enabled;
            }
            if c.mode.is_some() {
                new.mode = c.mode.clone();
            }
            if c.position.is_some() {
                new.position = c.position;
            }
            if c.scale.is_some() {
                new.scale = c.scale;
            }
            if c.transform.is_some() {
                new.transform = c.transform.clone();
            }
            // ("" back to a screen of its own: nothing kept)
            if c.mirror.is_some() {
                new.mirror = c.mirror_of().map(String::from);
            }
            // ("off" kept as nothing: the file stays as it was for who never sets it)
            if c.vrr.is_some() {
                new.vrr = Some(c.vrr_mode()).filter(|v| *v != crate::config::Vrr::Off).map(|v| v.name().to_string());
            }
            // (off kept as nothing, and 203 as nothing: the file stays as it was for who never sets them)
            if c.hdr.is_some() {
                new.hdr = c.hdr.filter(|on| *on);
            }
            if c.hdr_brightness.is_some() {
                new.hdr_brightness = c.hdr_brightness.map(|v| v.clamp(80.0, 500.0)).filter(|v| (*v - crate::hdr::SDR_NITS as f64).abs() > 0.5);
            }
            self.wm.config.output.insert(name.clone(), new.clone());
            saved.insert(name.clone(), new.clone());
            if let Err(e) = B::reconfigure(self, name, &old, &new) {
                // (this one and the ones done before it: back as they were, nothing saved)
                done.push((name.clone(), old, new));
                for (n, old, new) in done.into_iter().rev() {
                    // (as it really was, all of it said: what its settings left out, no scale or
                    // turn of its own, was left as the failed change had made it (#799))
                    let was = before.iter().find(|s| s.name == n).map_or_else(|| old.clone(), |s| as_it_is(s, &old));
                    self.wm.config.output.insert(n.clone(), was.clone());
                    if let Err(e2) = B::reconfigure(self, &n, &new, &was) {
                        tracing::warn!("screens: {n} couldn't be put back: {e2}");
                    }
                    self.wm.config.output.insert(n, old);
                }
                self.fixup_screens();
                self.relayout();
                self.stay_off();
                self.outman_changed();
                return Err(e);
            }
            done.push((name.clone(), old, new));
        }
        for (n, c) in self.screens_carried(&spots, &changes) {
            saved.insert(n, c);
        }
        // (on now either way; not kept for the next login said as a failure, the file left as it
        // was when it couldn't be read)
        let kept = read.and_then(|_| crate::config::save_outputs(&saved));
        if kept.is_ok() {
            self.wm.outputs_read.extend(saved);
        }
        self.fixup_screens();
        self.relayout();
        self.stay_off();
        self.outman_changed();
        kept.map_err(|e| format!("changed for now, but not kept: {e}"))
    }
}

impl<B: Backend + 'static> AnvilState<B> {
    /// the screens beside one that's another size now moved along with it (crate::places), those that
    /// have a place set: their settings as they are after it
    fn screens_carried(&mut self, before: &[(String, crate::places::Spot)], changes: &[(String, OutputConf)]) -> Vec<(String, OutputConf)> {
        let now: Vec<(String, (i32, i32))> = self.space.outputs().filter_map(|o| self.space.output_geometry(o).map(|g| (o.name(), (g.size.w, g.size.h)))).collect();
        let both: Vec<(&String, crate::places::Spot, (i32, i32))> = before.iter().filter_map(|(n, s)| now.iter().find(|x| x.0 == *n).map(|x| (n, *s, x.1))).collect();
        // (a place asked for that's the one it had isn't a wish: some tools send every screen's along)
        let given: Vec<Option<(i32, i32)>> = both
            .iter()
            .map(|(n, s, _)| changes.iter().find(|c| c.0 == **n).and_then(|c| c.1.position).map(|[x, y]| (x, y)).filter(|p| *p != (s.0, s.1)))
            .collect();
        let at = crate::places::carried(&both.iter().map(|b| b.1).collect::<Vec<_>>(), &both.iter().map(|b| b.2).collect::<Vec<_>>(), &given);
        let mut out = Vec::new();
        for ((n, s, _), (x, y)) in both.iter().zip(at) {
            if (x, y) == (s.0, s.1) || given[both.iter().position(|b| b.0 == *n).unwrap_or(0)].is_some() {
                continue;
            }
            let Some(c) = self.wm.config.output.get_mut(*n).filter(|c| c.position.is_some()) else { continue };
            c.position = Some([x, y]);
            out.push(((*n).clone(), c.clone()));
        }
        out
    }
}

/// a screen as it is now, in settings that say all of it
fn as_it_is(s: &ScreenInfo, set: &OutputConf) -> OutputConf {
    let mut c = set.clone();
    c.enabled = Some(s.enabled);
    if s.enabled {
        if let Some(m) = s.current.and_then(|i| s.modes.get(i)) {
            c.mode = Some(format!("{}x{}@{:.3}", m.w, m.h, m.refresh as f64 / 1000.0));
        }
        c.position = Some([s.pos.x, s.pos.y]);
        c.scale = Some(s.scale);
        c.transform = Some(transform_name(s.transform).to_string());
    }
    c
}

/// a screen's place, scale and turn changed as it is (no new mode needed)
pub fn place_live<B: Backend + 'static>(state: &mut AnvilState<B>, name: &str, conf: &OutputConf) -> Result<(), String> {
    let Some(output) = state.space.outputs().find(|o| o.name() == name).cloned() else {
        return Err(format!("{name}: no such screen on"));
    };
    let pos = conf
        .position
        .map(|[x, y]| Point::from((x, y)))
        .or_else(|| state.space.output_geometry(&output).map(|g| g.loc))
        .unwrap_or_default();
    let scale = conf.scale_wanted().map(|s| {
        if s.fract() == 0.0 { smithay::output::Scale::Integer(s as i32) } else { smithay::output::Scale::Fractional(s) }
    });
    // (none set: 1 and upright, as when it's set up. A line taken out of the file changed nothing till the
    // next login. In a window of another desktop: its own kept, as that window's flip)
    let scale = scale.or(B::OWN_SESSION.then_some(smithay::output::Scale::Integer(1)));
    let transform = conf.transform.as_ref().map(|_| conf.transform()).or(B::OWN_SESSION.then_some(smithay::utils::Transform::Normal));
    output.change_current_state(None, transform, scale, Some(pos));
    state.space.map_output(&output, pos);
    Ok(())
}

/// the screens as the outputs in the space say them (no others known: winit, the nested test)
pub fn screens_of_space<B: Backend + 'static>(state: &AnvilState<B>) -> Vec<ScreenInfo> {
    state
        .space
        .outputs()
        .map(|o| {
            let p = o.physical_properties();
            let cur = o.current_mode();
            let pref = o.preferred_mode();
            let mut modes: Vec<ModeInfo> = o.modes().iter().map(|m| ModeInfo { w: m.size.w, h: m.size.h, refresh: m.refresh, preferred: Some(*m) == pref }).collect();
            if modes.is_empty() {
                if let Some(m) = cur {
                    modes.push(ModeInfo { w: m.size.w, h: m.size.h, refresh: m.refresh, preferred: true });
                }
            }
            let current = cur.and_then(|c| modes.iter().position(|m| m.w == c.size.w && m.h == c.size.h && m.refresh == c.refresh));
            ScreenInfo {
                name: o.name(),
                make: p.make,
                model: p.model,
                phys: (p.size.w, p.size.h),
                modes,
                enabled: true,
                current,
                pos: state.space.output_geometry(o).map(|g| g.loc).unwrap_or_default(),
                scale: o.current_scale().fractional_scale(),
                transform: o.current_transform(),
                mirror_of: None,
            }
        })
        .collect()
}

impl<B: Backend + 'static> GlobalDispatch<ZwlrOutputManagerV1, ()> for AnvilState<B> {
    fn bind(state: &mut Self, dh: &DisplayHandle, _client: &Client, resource: New<ZwlrOutputManagerV1>, _data: &(), init: &mut DataInit<'_, Self>) {
        let mgr = init.init(resource, ());
        let now = B::screens(state);
        let heads = tell::<B>(dh, &mgr, &now, state.wm.outman.serial);
        // (those whose app has gone, without saying it would stop, leave the list here: it only
        // lost them when the screens changed, and grew by one with every run of a screens tool)
        state.wm.outman.managers.retain(|(m, _)| m.is_alive());
        state.wm.outman.managers.push((mgr, heads));
        state.wm.outman.told = now;
    }

    fn can_view(client: Client, _data: &()) -> bool {
        trusted(&client)
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrOutputManagerV1, ()> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        mgr: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } => {
                init.init(id, ConfData { serial, heads: Mutex::new(Vec::new()), used: Mutex::new(false) });
            }
            zwlr_output_manager_v1::Request::Stop => {
                if let Some(i) = state.wm.outman.managers.iter().position(|(m, _)| m == mgr) {
                    let (_, heads) = state.wm.outman.managers.remove(i);
                    forget(heads);
                }
                mgr.finished();
            }
            _ => {}
        }
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrOutputHeadV1, HeadData> for AnvilState<B> {
    fn request(_: &mut Self, _: &Client, _: &ZwlrOutputHeadV1, _: zwlr_output_head_v1::Request, _: &HeadData, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {}
}

impl<B: Backend + 'static> Dispatch<ZwlrOutputModeV1, ModeData> for AnvilState<B> {
    fn request(_: &mut Self, _: &Client, _: &ZwlrOutputModeV1, _: zwlr_output_mode_v1::Request, _: &ModeData, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {}
}

impl<B: Backend + 'static> Dispatch<ZwlrOutputConfigurationV1, ConfData> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        conf: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        data: &ConfData,
        _dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let name_of = |h: &ZwlrOutputHeadV1| h.data::<HeadData>().map(|d| d.name.clone()).unwrap_or_default();
        match request {
            zwlr_output_configuration_v1::Request::EnableHead { id, head } => {
                let ch = init.init(id, Mutex::new(Pending::default()));
                data.heads.lock().unwrap_or_else(|e| e.into_inner()).push((name_of(&head), Some(ch)));
            }
            zwlr_output_configuration_v1::Request::DisableHead { head } => {
                data.heads.lock().unwrap_or_else(|e| e.into_inner()).push((name_of(&head), None));
            }
            zwlr_output_configuration_v1::Request::Apply | zwlr_output_configuration_v1::Request::Test => {
                let apply = matches!(request, zwlr_output_configuration_v1::Request::Apply);
                {
                    let mut used = data.used.lock().unwrap_or_else(|e| e.into_inner());
                    if *used {
                        conf.post_error(zwlr_output_configuration_v1::Error::AlreadyUsed, "already applied or tested");
                        return;
                    }
                    *used = true;
                }
                if data.serial != state.wm.outman.serial {
                    conf.cancelled();
                    return;
                }
                let mut changes = Vec::new();
                for (name, ch) in data.heads.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                    let mut c = OutputConf::default();
                    match ch {
                        None => c.enabled = Some(false),
                        Some(ch) => {
                            c.enabled = Some(true);
                            if let Some(p) = ch.data::<Mutex<Pending>>() {
                                let p = p.lock().unwrap_or_else(|e| e.into_inner());
                                c.mode = p.mode.map(|(w, h, r)| if r > 0 { format!("{w}x{h}@{:.3}", r as f64 / 1000.0) } else { format!("{w}x{h}") });
                                c.position = p.pos.map(|(x, y)| crate::places::sane(x, y).into());
                                c.scale = p.scale;
                                c.transform = p.transform.map(|t| transform_name(t).to_string());
                            }
                        }
                    }
                    changes.push((name.clone(), c));
                }
                if !apply {
                    match state.check_screens(&changes) {
                        Ok(()) => conf.succeeded(),
                        Err(e) => {
                            tracing::info!("screens (test): {e}");
                            conf.failed();
                        }
                    }
                    return;
                }
                match state.apply_screens(changes) {
                    Ok(()) => conf.succeeded(),
                    Err(e) => {
                        tracing::warn!("screens: {e}");
                        conf.failed();
                        state.outman_changed();
                    }
                }
            }
            _ => {}
        }
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrOutputConfigurationHeadV1, Mutex<Pending>> for AnvilState<B> {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _ch: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        data: &Mutex<Pending>,
        _dh: &DisplayHandle,
        _init: &mut DataInit<'_, Self>,
    ) {
        let mut p = data.lock().unwrap_or_else(|e| e.into_inner());
        match request {
            zwlr_output_configuration_head_v1::Request::SetMode { mode } => {
                if let Some(m) = mode.data::<ModeData>() {
                    p.mode = Some((m.w, m.h, m.refresh));
                }
            }
            zwlr_output_configuration_head_v1::Request::SetCustomMode { width, height, refresh } => p.mode = Some((width, height, refresh)),
            zwlr_output_configuration_head_v1::Request::SetPosition { x, y } => p.pos = Some((x, y)),
            zwlr_output_configuration_head_v1::Request::SetTransform { transform } => {
                if let WEnum::Value(t) = transform {
                    p.transform = Some(from_wl(t));
                }
            }
            zwlr_output_configuration_head_v1::Request::SetScale { scale } => p.scale = Some(scale),
            _ => {}
        }
    }
}
