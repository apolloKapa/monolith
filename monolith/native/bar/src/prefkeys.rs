//! Settings by the keyboard alone, in every look of the window (nothing being typed):
//! up and down go from setting to setting, left and right change the one you're on, Enter or Space
//! does what a click on it does, Tab turns to the next page (Shift the one before, Ctrl the next
//! part), Page Up and Page Down go through a long page. In an open list up and down go through its
//! choices and Enter picks one; in the search they go through what was found.
use crate::prefs::{cats_now, Ctl, Do, Hit, Prefs, Row};
use smithay_client_toolkit::seat::keyboard::Keysym;

/// a setting the keys can stop at
pub fn stop(r: &Row) -> bool {
    !r.title.is_empty() && matches!(r.ctl, Ctl::Toggle | Ctl::Gallery(_) | Ctl::Choice(_) | Ctl::DynChoice(_) | Ctl::Number { .. } | Ctl::Field { .. } | Ctl::FieldBtn { .. } | Ctl::Button { .. } | Ctl::Buttons(_) | Ctl::Keybind | Ctl::Keys)
}

/// one along, `by` steps; from nowhere the first (or the last, going back)
fn along(n: usize, at: Option<usize>, by: i64) -> Option<usize> {
    if n == 0 { return None; }
    Some(match at { Some(a) => (a as i64 + by).clamp(0, n as i64 - 1) as usize, None if by < 0 => n - 1, None => 0 })
}

impl Prefs {
    /// the setting the keys are on
    pub fn key_row(&self) -> Option<usize> {
        let i = self.kb?;
        (self.hover.as_ref().and_then(Hit::row) == Some(i) && self.rows.get(i).is_some_and(|r| stop(r))).then_some(i)
    }
    /// the keys go to a setting: lit, and brought into view
    pub fn key_to(&mut self, i: usize) {
        self.kb = Some(i);
        self.hover = Some(Hit::Over(i));
        self.reveal = Some(i);
    }

    /// a key that isn't typing: what it does (None: not one of these)
    pub fn go_key(&mut self, sym: Keysym, ctrl: bool, shift: bool) -> Option<Do> {
        let step = match sym { Keysym::Down | Keysym::KP_Down => 1, Keysym::Up | Keysym::KP_Up => -1, _ => 0 };
        let enter = matches!(sym, Keysym::Return | Keysym::KP_Enter);
        let look = crate::preflooks::of(self);
        let (cross, term) = (look == Some(crate::preflooks::Look::Cross), look == Some(crate::preflooks::Look::Term));
        // (Cross: Escape goes from the page back to the pages, then closes)
        if cross && sym == Keysym::Escape && !self.nav && self.popup.is_none() && !self.searching && self.query.is_empty() {
            self.nav = true; self.kb = None; self.hover = None;
            return Some(Do::Nothing);
        }
        // an open list
        if let Some(i) = self.popup {
            let list = self.pop_list(i);
            let at = match self.hover { Some(Hit::Pick(k)) => list.iter().position(|x| *x == k), _ => None };
            if step != 0 {
                let from = at.or_else(|| self.pop_now(i).and_then(|k| list.iter().position(|x| *x == k)));
                let to = along(list.len(), from, step)?;
                self.hover = Some(Hit::Pick(list[to]));
                let fit = self.pop_shown.max(1);
                if to < self.popup_top { self.popup_top = to; } else if to >= self.popup_top + fit { self.popup_top = to + 1 - fit; }
                return Some(Do::Nothing);
            }
            if enter { if let Some(a) = at { let d = self.choose(i, list[a]); self.key_to(i); return Some(d); } }
            return None;
        }
        // what the search found
        if !self.query.trim().is_empty() {
            if step == 0 && !enter { return None; }
            let at = match self.hover { Some(Hit::Result(k)) if k < self.results.len() => Some(k), _ => None };
            if enter { return at.map(|k| self.press(Hit::Result(k))); }
            let to = along(self.results.len(), at, step)?;
            self.hover = Some(Hit::Result(to));
            self.res_show = Some(to);
            return Some(Do::Nothing);
        }
        if self.searching { return None; }
        if (cross || term) && !ctrl { if let Some(d) = self.look_key(sym, step, enter, term) { return Some(d); } }
        let here = self.key_row();
        if step != 0 {
            let l: Vec<usize> = (0..self.rows.len()).filter(|&i| stop(self.rows[i])).collect();
            // (from the setting under the pointer, else the first one in view)
            let near = self.hover.as_ref().and_then(Hit::row).filter(|i| l.contains(i));
            match here {
                Some(i) => { let to = along(l.len(), l.iter().position(|x| *x == i), step)?; self.key_to(l[to]); }
                None => { let to = near.or_else(|| self.first_in_view(&l)).or(l.first().copied())?; self.key_to(to); }
            }
            return Some(Do::Nothing);
        }
        match sym {
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let back = shift || sym == Keysym::ISO_Left_Tab;
                let cats = cats_now();
                let next = if ctrl {
                    let c = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == self.tab)).unwrap_or(0) as i64;
                    cats[(c + if back { -1 } else { 1 }).rem_euclid(cats.len() as i64) as usize].tabs[0].0
                } else {
                    let l: Vec<&'static str> = cats.iter().flat_map(|c| c.tabs.iter().map(|t| t.0)).collect();
                    let at = l.iter().position(|t| *t == self.tab).unwrap_or(0) as i64;
                    l[(at + if back { -1 } else { 1 }).rem_euclid(l.len() as i64) as usize]
                };
                Some(self.press(Hit::Tab(next)))
            }
            Keysym::Page_Down | Keysym::KP_Page_Down => { self.scroll_keys(0.85); Some(Do::Nothing) }
            Keysym::Page_Up | Keysym::KP_Page_Up => { self.scroll_keys(-0.85); Some(Do::Nothing) }
            Keysym::Home | Keysym::KP_Home => { self.scroll_keys(-1e4); Some(Do::Nothing) }
            Keysym::End | Keysym::KP_End => { self.scroll_keys(1e4); Some(Do::Nothing) }
            Keysym::Left | Keysym::Right | Keysym::KP_Left | Keysym::KP_Right => {
                let i = here?;
                let more = matches!(sym, Keysym::Right | Keysym::KP_Right);
                Some(self.nudge(i, more))
            }
            _ if enter || sym == Keysym::space => {
                let i = here?;
                let d = match self.rows[i].ctl {
                    Ctl::Buttons(_) => self.press(Hit::Btn(i, 0)),
                    Ctl::Number { .. } => self.press(Hit::NumEdit(i)),
                    Ctl::Keys => self.press(Hit::KeyAdd(i)),
                    // (two or three choices side by side: the next one, round again)
                    _ => self.press(Hit::Row(i)),
                };
                self.kb = Some(i);
                self.hover = Some(Hit::Over(i));
                Some(d)
            }
            _ => None,
        }
    }

    /// the keys only Cross and Terminal have: through the parts and pages with the arrows (`nav`), and
    /// Terminal's letters
    fn look_key(&mut self, sym: Keysym, step: i64, enter: bool, term: bool) -> Option<Do> {
        let cats = cats_now();
        let c = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == self.tab)).unwrap_or(0);
        let tabs = cats[c].tabs;
        let side = match sym { Keysym::Right | Keysym::KP_Right => 1, Keysym::Left | Keysym::KP_Left => -1, _ => 0 };
        if term {
            if matches!(sym, Keysym::Tab | Keysym::ISO_Left_Tab) { self.nav = !self.nav; self.kb = None; self.hover = None; return Some(Do::Nothing); }
            match sym.key_char() {
                Some(d @ '1'..='9') => { let k = d as usize - '1' as usize; return Some(match tabs.get(k) { Some(t) => self.press(Hit::Tab(t.0)), None => Do::Nothing }); }
                Some('/') => { self.searching = true; return Some(Do::Nothing); }
                Some('r') => return Some(match self.hover.as_ref().and_then(Hit::row) { Some(i) => self.press(Hit::Revert(i)), None => Do::Nothing }),
                Some('u') => return Some(self.press(Hit::Set("undo:do", "0"))),
                Some('q') => return Some(Do::Close),
                _ => {}
            }
        }
        if !self.nav { return None; }
        if enter || (term && side == 1) {
            self.nav = false;
            let l: Vec<usize> = (0..self.rows.len()).filter(|&i| stop(self.rows[i])).collect();
            if let Some(i) = self.first_in_view(&l).or(l.first().copied()) { self.key_to(i); }
            return Some(Do::Nothing);
        }
        let (part, page) = if term { (step, 0) } else { (side, step) };
        let to = if part != 0 { cats[along(cats.len(), Some(c), part)?].tabs[0].0 } else if page != 0 { tabs[along(tabs.len(), tabs.iter().position(|t| t.0 == self.tab), page)?].0 } else { return None };
        let d = if to == self.tab { Do::Nothing } else { self.press(Hit::Tab(to)) };
        self.nav = true;
        Some(d)
    }

    /// left or right on a setting: a switch off or on, a number a step, a choice the one beside
    pub fn nudge(&mut self, i: usize, more: bool) -> Do {
        let r = self.rows[i];
        let d = match r.ctl {
            Ctl::Toggle => if self.is_on(i) == more { Do::Nothing } else { self.press(Hit::Row(i)) },
            Ctl::Number { .. } => self.press(if more { Hit::More(i) } else { Hit::Less(i) }),
            Ctl::Choice(_) | Ctl::DynChoice(_) | Ctl::Gallery(_) => {
                let n = self.pop_list_all(i);
                let at = self.pop_now(i).unwrap_or(0);
                match if more { (at + 1 < n).then_some(at + 1) } else { at.checked_sub(1) } { Some(k) => self.choose(i, k), None => Do::Nothing }
            }
            _ => Do::Nothing,
        };
        self.kb = Some(i);
        self.hover = Some(Hit::Over(i));
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::value;

    fn at(tab: &str) -> Prefs { let mut p = Prefs::new(tab); p.v = serde_json::json!({}); p.rows = crate::prefs::rows_of(&p.v, &p.niri, p.file()); p }

    #[test]
    fn arrows_go_from_setting_to_setting_and_change_them() {
        let mut p = at("nightlight");
        let first = p.rows.iter().position(|r| stop(r)).unwrap();
        assert!(matches!(p.go_key(Keysym::Down, false, false), Some(Do::Nothing)));
        assert_eq!(p.key_row(), Some(first));
        // (the switch: right turns it on, left leaves it off)
        assert!(matches!(p.go_key(Keysym::Left, false, false), Some(Do::Nothing)));
        assert!(matches!(p.go_key(Keysym::Right, false, false), Some(Do::Write("nightlight.enabled", serde_json::Value::Bool(true)))));
        p.v = serde_json::json!({ "nightlight": { "enabled": true } });
        p.go_key(Keysym::Down, false, false);
        let r = p.rows[p.key_row().unwrap()];
        assert_eq!(r.key, "nightlight.temp");
        let was = value(&p.v, &p.niri, r).as_f64().unwrap();
        match p.go_key(Keysym::Right, false, false) { Some(Do::Write("nightlight.temp", v)) => assert_eq!(v.as_f64(), Some(was + 100.0)), _ => panic!() }
        // (at the top it stays there)
        for _ in 0..9 { p.go_key(Keysym::Up, false, false); }
        assert_eq!(p.key_row(), Some(first));
    }

    #[test]
    fn a_list_opens_and_is_picked_from_by_keys() {
        let mut p = at("general");
        let i = p.rows.iter().position(|r| r.key == "language").or_else(|| p.rows.iter().position(|r| matches!(r.ctl, Ctl::Choice(o) if o.len() > 5))).unwrap();
        p.key_to(i);
        p.go_key(Keysym::Return, false, false);
        assert_eq!(p.popup, Some(i));
        p.go_key(Keysym::Down, false, false);
        let Some(Hit::Pick(k)) = p.hover.clone() else { panic!() };
        assert_eq!(k, p.pop_now(i).unwrap() + 1);
        assert!(matches!(p.go_key(Keysym::Return, false, false), Some(Do::Write(..))));
        assert_eq!((p.popup, p.key_row()), (None, Some(i)));
    }

    #[test]
    fn tab_turns_the_pages_round_and_round() {
        let mut p = at("general");
        p.go_key(Keysym::ISO_Left_Tab, false, true);
        assert_eq!(p.tab, cats_now().last().unwrap().tabs.last().unwrap().0);
        p.go_key(Keysym::Tab, false, false);
        assert_eq!(p.tab, "general");
        p.go_key(Keysym::Tab, true, false);
        assert_eq!(p.tab, cats_now()[1].tabs[0].0);
    }
}
