//! What a program writes to a terminal, made into a grid of letters with their colours: the part of
//! the Terminal widget (wterm.rs) that knows nothing of windows, fonts or processes. It takes the
//! bytes as they come and keeps the screen as an xterm would have it: colours (16, 256 and true
//! ones), the second screen full-screen programs draw on, scrolling parts, line drawing, wide
//! letters, and the answers a program waits for when it asks what it's talking to.

use std::collections::VecDeque;

pub const BOLD: u16 = 1;
pub const DIM: u16 = 2;
pub const ITALIC: u16 = 4;
pub const UNDER: u16 = 8;
pub const REV: u16 = 16;
pub const STRIKE: u16 = 32;
pub const HIDE: u16 = 64;
/// a letter two cells wide, and the cell after it
pub const WIDE: u16 = 128;
pub const TAIL: u16 = 256;

/// a colour: 0 the screen's own, INDEX | n one of the 256, RGB | 0xrrggbb
pub const INDEX: u32 = 1 << 24;
pub const RGB: u32 = 2 << 24;

/// how many lines gone off the top are kept, to scroll back to
const BACK: usize = 2000;
/// the biggest screen there is
pub const MOST: (usize, usize) = (500, 300);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell { pub ch: char, pub fg: u32, pub bg: u32, pub at: u16 }
const BLANK: Cell = Cell { ch: ' ', fg: 0, bg: 0, at: 0 };
type Row = Vec<Cell>;

#[derive(Clone, Copy)]
struct Saved { x: usize, y: usize, pen: Cell, origin: bool, lines: [bool; 2], shift: usize }

#[derive(Clone, Copy, PartialEq)]
enum At { Ground, Esc, EscMore(u8), Csi, Text, TextEsc }

pub struct Screen {
    pub cols: usize, pub rows: usize,
    grid: Vec<Row>,
    /// the first screen, while a full-screen program draws on the second; its cursor
    under: Option<(Vec<Row>, Saved)>,
    pub back: VecDeque<Row>,
    /// how many went off the top in all
    pub gone: u64,
    pub x: usize, pub y: usize,
    /// a letter was put in the last column: the next one goes on the next line
    full: bool,
    pen: Cell,
    top: usize, bot: usize,
    saved: Option<Saved>,
    wrap: bool, origin: bool, insert: bool,
    /// line drawing in the two letter sets (`ESC ( 0`), and which one is used
    lines: [bool; 2], shift: usize,
    pub cursor: bool,
    /// the arrows' other codes, asked for by full-screen programs
    pub app_keys: bool,
    /// clicks are told to the program: 0 no, else 1000, 1002 or 1003; as SGR wants it
    pub mouse: u16, pub sgr_mouse: bool,
    pub paste: bool,
    /// the program is in the middle of a picture (nothing shown till it's done)
    pub busy: bool,
    /// what the program is to be told
    pub reply: Vec<u8>,
    /// the text's and the background's colour, for a program that asks
    pub own: ((u8, u8, u8), (u8, u8, u8)),
    st: At,
    /// a sequence's numbers (and whether each belongs to the one before it, `38:2:…`), its `?`, its
    /// letter in between
    nums: Vec<(u16, bool)>, mark: u8, mid: u8,
    text: Vec<u8>,
    /// the bytes of a letter not all here yet
    part: [u8; 4], have: usize, need: usize,
    last: char,
    /// letters of this line on the lines above it, and the longest line there was (written on from
    /// one line to the next: wider than the screen)
    run: usize, pub wide: usize,
}

/// how many cells a letter takes: 0 (a mark over the one before it), 1 or 2
pub fn width(ch: char) -> usize {
    let c = ch as u32;
    if c < 0x300 { return 1; }
    const NONE: &[(u32, u32)] = &[(0x300, 0x36f), (0x483, 0x489), (0x591, 0x5bd), (0x610, 0x61a), (0x64b, 0x65f), (0x1ab0, 0x1aff), (0x1dc0, 0x1dff), (0x200b, 0x200f), (0x202a, 0x202e), (0x2060, 0x2064),
        (0x20d0, 0x20ff), (0xfe00, 0xfe0f), (0xfe20, 0xfe2f), (0xfeff, 0xfeff), (0xe0100, 0xe01ef)];
    const TWO: &[(u32, u32)] = &[(0x1100, 0x115f), (0x231a, 0x231b), (0x2329, 0x232a), (0x23e9, 0x23ec), (0x23f0, 0x23f0), (0x23f3, 0x23f3), (0x25fd, 0x25fe), (0x2614, 0x2615), (0x2648, 0x2653),
        (0x267f, 0x267f), (0x2693, 0x2693), (0x26a1, 0x26a1), (0x26aa, 0x26ab), (0x26bd, 0x26be), (0x26c4, 0x26c5), (0x26ce, 0x26ce), (0x26d4, 0x26d4), (0x26ea, 0x26ea), (0x26f2, 0x26f3),
        (0x26f5, 0x26f5), (0x26fa, 0x26fa), (0x26fd, 0x26fd), (0x2705, 0x2705), (0x270a, 0x270b), (0x2728, 0x2728), (0x274c, 0x274c), (0x274e, 0x274e), (0x2753, 0x2755), (0x2757, 0x2757),
        (0x2795, 0x2797), (0x27b0, 0x27b0), (0x27bf, 0x27bf), (0x2b1b, 0x2b1c), (0x2b50, 0x2b50), (0x2b55, 0x2b55), (0x2e80, 0x303e), (0x3041, 0x33ff), (0x3400, 0x4dbf), (0x4e00, 0x9fff),
        (0xa000, 0xa4cf), (0xa960, 0xa97f), (0xac00, 0xd7a3), (0xf900, 0xfaff), (0xfe30, 0xfe6f), (0xff00, 0xff60), (0xffe0, 0xffe6), (0x1f004, 0x1f004), (0x1f0cf, 0x1f0cf), (0x1f18e, 0x1f18e),
        (0x1f191, 0x1f19a), (0x1f200, 0x1f320), (0x1f32d, 0x1f335), (0x1f337, 0x1f37c), (0x1f37e, 0x1f393), (0x1f3a0, 0x1f3ca), (0x1f3cf, 0x1f3d3), (0x1f3e0, 0x1f3f0), (0x1f3f4, 0x1f3f4),
        (0x1f3f8, 0x1f43e), (0x1f440, 0x1f440), (0x1f442, 0x1f4fc), (0x1f4ff, 0x1f53d), (0x1f54b, 0x1f54e), (0x1f550, 0x1f567), (0x1f57a, 0x1f57a), (0x1f595, 0x1f596), (0x1f5a4, 0x1f5a4),
        (0x1f5fb, 0x1f64f), (0x1f680, 0x1f6c5), (0x1f6cc, 0x1f6cc), (0x1f6d0, 0x1f6d2), (0x1f6d5, 0x1f6d7), (0x1f6dc, 0x1f6df), (0x1f6eb, 0x1f6ec), (0x1f6f4, 0x1f6fc), (0x1f7e0, 0x1f7eb),
        (0x1f90c, 0x1f93a), (0x1f93c, 0x1f945), (0x1f947, 0x1f9ff), (0x1fa70, 0x1faff), (0x20000, 0x3fffd)];
    let within = |l: &[(u32, u32)]| l.binary_search_by(|&(a, z)| if c < a { std::cmp::Ordering::Greater } else if c > z { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }).is_ok();
    if within(NONE) { 0 } else if within(TWO) { 2 } else { 1 }
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Screen {
        let (cols, rows) = (cols.clamp(2, MOST.0), rows.clamp(1, MOST.1));
        Screen { cols, rows, grid: vec![vec![BLANK; cols]; rows], under: None, back: VecDeque::new(), gone: 0, x: 0, y: 0, full: false, pen: BLANK, top: 0, bot: rows - 1, saved: None,
            wrap: true, origin: false, insert: false, lines: [false; 2], shift: 0, cursor: true, app_keys: false, mouse: 0, sgr_mouse: false, paste: false, busy: false, reply: Vec::new(),
            own: ((230, 230, 230), (16, 16, 16)), st: At::Ground, nums: Vec::new(), mark: 0, mid: 0, text: Vec::new(), part: [0; 4], have: 0, need: 0, last: ' ', run: 0, wide: 0 }
    }

    /// a full-screen program is drawing (the second screen)
    pub fn alt(&self) -> bool { self.under.is_some() }
    /// something was written on it
    pub fn written(&self) -> bool { !self.back.is_empty() || self.grid.iter().flatten().any(|c| *c != BLANK) }

    /// how many lines were written, those gone off the top too
    pub fn tall(&self) -> usize { self.back.len() + self.grid.iter().rposition(|r| r.iter().any(|c| *c != BLANK)).map_or(0, |y| y + 1) }

    /// scrolled `up` lines back when `gone` lines had gone by: how far back the same lines are now (a
    /// program on a screen of its own: that's what is seen)
    pub fn still(&self, up: usize, gone: u64) -> usize {
        if up == 0 || self.alt() { 0 } else { up.saturating_add(self.gone.saturating_sub(gone) as usize).min(self.back.len()) }
    }

    /// what's seen `up` lines back from now
    pub fn view(&self, up: usize) -> Vec<Row> {
        let up = up.min(self.back.len());
        let mut out: Vec<Row> = self.back.iter().skip(self.back.len() - up).take(self.rows).map(|r| { let mut r = r.clone(); r.resize(self.cols, BLANK); r }).collect();
        let left = self.rows - out.len();
        out.extend(self.grid.iter().take(left).cloned());
        out
    }
    #[cfg(test)]
    pub fn line(&self, y: usize) -> String { self.grid[y].iter().filter(|c| c.at & TAIL == 0).map(|c| c.ch).collect::<String>().trim_end().to_string() }
    #[cfg(test)]
    pub fn cell(&self, x: usize, y: usize) -> Cell { self.grid[y][x] }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.clamp(2, MOST.0), rows.clamp(1, MOST.1));
        if (cols, rows) == (self.cols, self.rows) { return; }
        let alt = self.alt();
        // (made lower: the empty lines under the cursor go first, then the top ones, kept to scroll to)
        let fit = |g: &mut Vec<Row>, y: &mut usize, back: Option<&mut VecDeque<Row>>| {
            while g.len() > rows && *y + 1 < g.len() && g.last().is_some_and(|r| r.iter().all(|c| *c == BLANK)) { g.pop(); }
            let over = g.len().saturating_sub(rows);
            let gone: Vec<Row> = g.drain(..over).collect();
            if let Some(b) = back { b.extend(gone); while b.len() > BACK { b.pop_front(); } }
            *y = y.saturating_sub(over).min(rows - 1);
            for r in g.iter_mut() { r.resize(cols, BLANK); }
            g.resize(rows, vec![BLANK; cols]);
        };
        if let Some((g, s)) = &mut self.under { fit(g, &mut s.y, Some(&mut self.back)); s.x = s.x.min(cols - 1); }
        fit(&mut self.grid, &mut self.y, if alt { None } else { Some(&mut self.back) });
        (self.cols, self.rows) = (cols, rows);
        self.x = self.x.min(cols - 1);
        self.full = false;
        (self.top, self.bot) = (0, rows - 1);
    }

    // ── what's written ──

    fn blank(&self) -> Cell { Cell { bg: self.pen.bg, ..BLANK } }

    /// half of a wide letter written over: the other half goes too
    fn split(&mut self, x: usize, y: usize) {
        let row = &mut self.grid[y];
        if x >= row.len() { return; }
        if row[x].at & TAIL != 0 && x > 0 { row[x - 1].ch = ' '; row[x - 1].at &= !WIDE; }
        if row[x].at & WIDE != 0 && x + 1 < row.len() { row[x + 1].ch = ' '; row[x + 1].at &= !TAIL; }
    }

    /// letters are put in or taken out from here on: a wide one that lies across it is gone, both halves
    fn cut(&mut self, x: usize, y: usize) {
        let row = &mut self.grid[y];
        if x == 0 || x >= row.len() || row[x].at & TAIL == 0 { return; }
        for c in &mut row[x - 1..=x] { c.ch = ' '; c.at &= !(WIDE | TAIL); }
    }
    /// `n` empty ones put in, what's there going right and off the edge (a wide one half off it: gone)
    fn push_in(&mut self, x: usize, y: usize, n: usize) {
        let b = self.blank();
        self.cut(x, y);
        for _ in 0..n { self.grid[y].insert(x, b); self.grid[y].pop(); }
        if let Some(c) = self.grid[y].last_mut().filter(|c| c.at & WIDE != 0) { c.ch = ' '; c.at &= !WIDE; }
    }

    fn put(&mut self, ch: char) {
        let ch = if self.lines[self.shift] { drawn_line(ch) } else { ch };
        let w = width(ch);
        if w == 0 { return; }
        if self.full && self.wrap { self.x = 0; self.down(); self.run += self.cols; }
        self.full = false;
        if w == 2 && self.x + 1 >= self.cols {
            if !self.wrap { return; }
            self.x = 0;
            self.down();
        }
        let (x, y) = (self.x, self.y);
        if self.insert { self.push_in(x, y, w); }
        self.split(x, y);
        if w == 2 { self.split(x + 1, y); }
        self.grid[y][x] = Cell { ch, at: self.pen.at | if w == 2 { WIDE } else { 0 }, ..self.pen };
        if w == 2 { self.grid[y][x + 1] = Cell { ch: ' ', at: self.pen.at | TAIL, ..self.pen }; }
        self.last = ch;
        self.x += w;
        self.wide = self.wide.max(self.run + self.x);
        if self.x >= self.cols { self.x = self.cols - 1; self.full = true; }
    }

    fn down(&mut self) { if self.y == self.bot { self.scroll_up(1); } else if self.y + 1 < self.rows { self.y += 1; } }
    fn up(&mut self) { if self.y == self.top { self.scroll_down(1); } else if self.y > 0 { self.y -= 1; } }

    fn scroll_up(&mut self, n: usize) {
        let b = self.blank();
        for _ in 0..n.min(self.bot - self.top + 1) {
            let r = self.grid.remove(self.top);
            if self.top == 0 && !self.alt() { self.back.push_back(r); self.gone += 1; if self.back.len() > BACK { self.back.pop_front(); } }
            self.grid.insert(self.bot, vec![b; self.cols]);
        }
    }
    fn scroll_down(&mut self, n: usize) {
        let b = self.blank();
        for _ in 0..n.min(self.bot - self.top + 1) { self.grid.remove(self.bot); self.grid.insert(self.top, vec![b; self.cols]); }
    }

    fn wipe(&mut self, y: usize, from: usize, to: usize) {
        let to = to.min(self.cols);
        if from >= to { return; }
        self.split(from, y);
        self.split(to - 1, y);
        let b = self.blank();
        self.grid[y][from..to].fill(b);
    }

    fn save(&self) -> Saved { Saved { x: self.x, y: self.y, pen: self.pen, origin: self.origin, lines: self.lines, shift: self.shift } }
    fn back_to(&mut self, s: Saved) {
        self.x = s.x.min(self.cols - 1);
        self.y = s.y.min(self.rows - 1);
        (self.pen, self.origin, self.lines, self.shift, self.full) = (s.pen, s.origin, s.lines, s.shift, false);
    }

    fn go(&mut self, x: usize, y: usize) {
        let (lo, hi) = if self.origin { (self.top, self.bot) } else { (0, self.rows - 1) };
        self.x = x.min(self.cols - 1);
        self.y = (y + lo).min(hi);
        self.full = false;
    }

    fn second(&mut self, on: bool, keep: bool) {
        if on == self.alt() { return; }
        if on {
            let s = self.save();
            let g = std::mem::replace(&mut self.grid, vec![vec![BLANK; self.cols]; self.rows]);
            self.under = Some((g, s));
        } else if let Some((g, s)) = self.under.take() {
            self.grid = g;
            if keep { self.back_to(s); }
        }
        self.full = false;
        (self.top, self.bot) = (0, self.rows - 1);
    }

    // ── the bytes ──

    pub fn feed(&mut self, bytes: &[u8]) { for &b in bytes { self.byte(b); } }

    fn byte(&mut self, b: u8) {
        match self.st {
            // (a title, a picture, a clipboard: read to its end; only a colour asked for is answered)
            At::Text => match b {
                0x07 => { self.st = At::Ground; self.told(true); }
                0x1b => self.st = At::TextEsc,
                0x18 | 0x1a => self.st = At::Ground,
                _ => if self.text.len() < 256 { self.text.push(b); },
            },
            At::TextEsc => { self.st = At::Ground; self.told(false); if b != b'\\' { self.st = At::Esc; self.byte(b); } }
            _ if b < 0x20 || b == 0x7f => self.control(b),
            At::Ground => self.letter(b),
            At::Esc => self.escape(b),
            At::EscMore(m) => {
                self.st = At::Ground;
                match m {
                    b'(' => self.lines[0] = b == b'0',
                    b')' => self.lines[1] = b == b'0',
                    b'#' if b == b'8' => for r in &mut self.grid { r.fill(Cell { ch: 'E', ..BLANK }); },
                    _ => {}
                }
            }
            At::Csi => match b {
                b'0'..=b'9' => { if self.nums.is_empty() { self.nums.push((0, false)); } if let Some(n) = self.nums.last_mut() { n.0 = n.0.saturating_mul(10).saturating_add((b - b'0') as u16); } }
                b';' | b':' => { if self.nums.is_empty() { self.nums.push((0, false)); } if self.nums.len() < 32 { self.nums.push((0, b == b':')); } }
                b'<'..=b'?' => self.mark = b,
                0x20..=0x2f => self.mid = b,
                0x40..=0x7e => { self.st = At::Ground; self.csi(b); }
                _ => self.st = At::Ground,
            },
        }
    }

    fn control(&mut self, b: u8) {
        // (in the middle of a letter: that one never came whole)
        if std::mem::take(&mut self.need) > 0 { self.put('\u{fffd}'); }
        match b {
            0x08 => { self.x = self.x.saturating_sub(1); self.full = false; }
            b'\t' => { self.x = ((self.x / 8 + 1) * 8).min(self.cols - 1); self.full = false; }
            b'\n' | 0x0b | 0x0c => { self.down(); self.full = false; self.run = 0; }
            b'\r' => { self.x = 0; self.full = false; }
            0x0e => self.shift = 1,
            0x0f => self.shift = 0,
            0x18 | 0x1a => self.st = At::Ground,
            0x1b => self.st = At::Esc,
            _ => {}
        }
    }

    fn letter(&mut self, b: u8) {
        if self.need > 0 {
            if b & 0xc0 == 0x80 {
                self.part[self.have] = b;
                self.have += 1;
                if self.have == self.need {
                    self.need = 0;
                    let c = std::str::from_utf8(&self.part[..self.have]).ok().and_then(|s| s.chars().next()).unwrap_or('\u{fffd}');
                    self.put(c);
                }
                return;
            }
            self.need = 0;
            self.put('\u{fffd}');
        }
        match b {
            0x20..=0x7e => self.put(b as char),
            0xc2..=0xf4 => { self.part[0] = b; self.have = 1; self.need = if b < 0xe0 { 2 } else if b < 0xf0 { 3 } else { 4 }; }
            _ => self.put('\u{fffd}'),
        }
    }

    fn escape(&mut self, b: u8) {
        self.st = At::Ground;
        match b {
            b'[' => { self.st = At::Csi; self.nums.clear(); self.mark = 0; self.mid = 0; }
            b']' | b'P' | b'_' | b'^' | b'X' => { self.st = At::Text; self.text.clear(); self.text.push(b); }
            b'(' | b')' | b'*' | b'+' | b'#' | b' ' | b'%' => self.st = At::EscMore(b),
            b'7' => self.saved = Some(self.save()),
            b'8' => if let Some(s) = self.saved { self.back_to(s); },
            b'D' => self.down(),
            b'E' => { self.x = 0; self.full = false; self.down(); }
            b'M' => self.up(),
            b'c' => { let (own, reply) = (self.own, std::mem::take(&mut self.reply)); *self = Screen::new(self.cols, self.rows); self.own = own; self.reply = reply; }
            _ => {}
        }
    }

    /// a colour asked for (`OSC 10 ; ?`: the text's, 11: the background's): the widget's own, so a
    /// program picks what can be read on it
    fn told(&mut self, bell: bool) {
        let t = std::mem::take(&mut self.text);
        for (ask, c) in [(&b"]10;?"[..], self.own.0), (b"]11;?", self.own.1)] {
            if t != ask { continue; }
            let two = |v: u8| format!("{v:02x}{v:02x}");
            self.reply.extend(format!("\x1b{}rgb:{}/{}/{}{}", std::str::from_utf8(&ask[..4]).unwrap_or(""), two(c.0), two(c.1), two(c.2), if bell { "\x07" } else { "\x1b\\" }).bytes());
        }
    }

    fn n(&self, i: usize, d: usize) -> usize { match self.nums.get(i) { Some((v, _)) if *v > 0 => *v as usize, _ => d } }

    fn csi(&mut self, b: u8) {
        let one = self.n(0, 1);
        if self.mark != 0 {
            match (self.mark, b) {
                (b'?', b'h' | b'l') => for i in 0..self.nums.len() { self.mode(self.nums[i].0, b == b'h'); },
                // (does it know this mode? only the one that holds a picture back is worth the answer)
                (b'?', b'p') if self.mid == b'$' => { let m = self.n(0, 0); self.reply.extend(format!("\x1b[?{m};{}$y", if m == 2026 { if self.busy { 1 } else { 2 } } else { 0 }).bytes()); }
                (b'>', b'c') => self.reply.extend(b"\x1b[>1;10;0c"),
                _ => {}
            }
            return;
        }
        if self.mid != 0 {
            if (self.mid, b) == (b'!', b'p') { (self.pen, self.origin, self.insert, self.wrap, self.cursor, self.app_keys) = (BLANK, false, false, true, true, false); (self.top, self.bot) = (0, self.rows - 1); }
            return;
        }
        let (cols, rows) = (self.cols, self.rows);
        match b {
            b'A' => { let lo = if self.y >= self.top { self.top } else { 0 }; self.y = self.y.saturating_sub(one).max(lo); self.full = false; }
            b'B' | b'e' => { let hi = if self.y <= self.bot { self.bot } else { rows - 1 }; self.y = (self.y + one).min(hi); self.full = false; }
            b'C' | b'a' => { self.x = (self.x + one).min(cols - 1); self.full = false; }
            b'D' => { self.x = self.x.saturating_sub(one); self.full = false; }
            b'E' => { self.y = (self.y + one).min(self.bot.max(self.y)); self.x = 0; self.full = false; }
            b'F' => { self.y = self.y.saturating_sub(one).max(self.top.min(self.y)); self.x = 0; self.full = false; }
            b'G' | b'`' => { self.x = (one - 1).min(cols - 1); self.full = false; }
            b'd' => { let x = self.x; self.go(x, one - 1); }
            b'H' | b'f' => { let x = self.n(1, 1) - 1; self.go(x, one - 1); }
            b'J' => match self.n(0, 0) {
                0 => { self.wipe(self.y, self.x, cols); for y in self.y + 1..rows { self.wipe(y, 0, cols); } }
                1 => { for y in 0..self.y { self.wipe(y, 0, cols); } self.wipe(self.y, 0, self.x + 1); }
                2 => for y in 0..rows { self.wipe(y, 0, cols); },
                3 => self.back.clear(),
                _ => {}
            },
            b'K' => match self.n(0, 0) { 0 => self.wipe(self.y, self.x, cols), 1 => self.wipe(self.y, 0, self.x + 1), 2 => self.wipe(self.y, 0, cols), _ => {} },
            b'X' => self.wipe(self.y, self.x, self.x + one),
            b'P' => { let b = self.blank(); let (x, y) = (self.x, self.y); let n = one.min(cols - x); self.cut(x, y); self.cut(x + n, y); for _ in 0..n { self.grid[y].remove(x); self.grid[y].push(b); } }
            b'@' => self.push_in(self.x, self.y, one.min(cols - self.x)),
            b'L' | b'M' if (self.top..=self.bot).contains(&self.y) => {
                let was = std::mem::replace(&mut self.top, self.y);
                // (lines taken out of the middle aren't lines gone by)
                if b == b'L' { self.scroll_down(one); } else { let (kept, gone) = (std::mem::take(&mut self.back), self.gone); self.scroll_up(one); (self.back, self.gone) = (kept, gone); }
                self.top = was;
                self.x = 0;
                self.full = false;
            }
            b'S' => self.scroll_up(one),
            b'T' => self.scroll_down(one),
            b'b' => { let c = self.last; for _ in 0..one.min(cols * rows) { self.put(c); } }
            b'I' => for _ in 0..one.min(cols) { self.control(b'\t'); },
            b'Z' => for _ in 0..one.min(cols) { self.x = self.x.saturating_sub(1) / 8 * 8; self.full = false; },
            b'r' => {
                let (t, z) = (one - 1, self.n(1, rows).min(rows) - 1);
                if t < z { (self.top, self.bot) = (t, z); self.go(0, 0); }
            }
            b's' => self.saved = Some(self.save()),
            b'u' => if let Some(s) = self.saved { self.back_to(s); },
            b'h' | b'l' => if self.n(0, 0) == 4 { self.insert = b == b'h'; },
            b'c' => self.reply.extend(b"\x1b[?62;22c"),
            b'n' => match self.n(0, 0) {
                5 => self.reply.extend(b"\x1b[0n"),
                6 => { let y = self.y - if self.origin { self.top.min(self.y) } else { 0 }; self.reply.extend(format!("\x1b[{};{}R", y + 1, self.x + 1).bytes()); }
                _ => {}
            },
            // (its size in letters)
            b't' => if self.n(0, 0) == 18 { self.reply.extend(format!("\x1b[8;{rows};{cols}t").bytes()); },
            b'm' => self.colours(),
            _ => {}
        }
    }

    fn mode(&mut self, m: u16, on: bool) {
        match m {
            1 => self.app_keys = on,
            6 => { self.origin = on; self.go(0, 0); }
            7 => { self.wrap = on; self.full = false; }
            25 => self.cursor = on,
            1000 | 1002 | 1003 => self.mouse = if on { m } else { 0 },
            1006 => self.sgr_mouse = on,
            47 | 1047 => self.second(on, false),
            1048 => if on { self.saved = Some(self.save()); } else if let Some(s) = self.saved { self.back_to(s); },
            1049 => self.second(on, true),
            2004 => self.paste = on,
            2026 => self.busy = on,
            _ => {}
        }
    }

    fn colours(&mut self) {
        if self.nums.is_empty() { self.nums.push((0, false)); }
        let l = std::mem::take(&mut self.nums);
        let mut i = 0;
        while i < l.len() {
            // (`4:3`, a wavy line: the numbers that go with it)
            let mut z = i + 1;
            while l.get(z).is_some_and(|n| n.1) { z += 1; }
            let with: Vec<u16> = l[i + 1..z].iter().map(|n| n.0).collect();
            let p = &mut self.pen;
            match l[i].0 {
                0 => *p = BLANK,
                1 => p.at |= BOLD,
                2 => p.at |= DIM,
                3 => p.at |= ITALIC,
                4 => if with.first() == Some(&0) { p.at &= !UNDER } else { p.at |= UNDER },
                7 => p.at |= REV,
                8 => p.at |= HIDE,
                9 => p.at |= STRIKE,
                21 => p.at |= UNDER,
                22 => p.at &= !(BOLD | DIM),
                23 => p.at &= !ITALIC,
                24 => p.at &= !UNDER,
                27 => p.at &= !REV,
                28 => p.at &= !HIDE,
                29 => p.at &= !STRIKE,
                n @ 30..=37 => p.fg = INDEX | (n - 30) as u32,
                n @ 40..=47 => p.bg = INDEX | (n - 40) as u32,
                n @ 90..=97 => p.fg = INDEX | (n - 82) as u32,
                n @ 100..=107 => p.bg = INDEX | (n - 92) as u32,
                39 => p.fg = 0,
                49 => p.bg = 0,
                n @ (38 | 48 | 58) => {
                    let rgb = |v: &[u16]| RGB | (v[0].min(255) as u32) << 16 | (v[1].min(255) as u32) << 8 | v[2].min(255) as u32;
                    // (38:2::r:g:b, 38:2:r:g:b and 38:5:n; or the same with ;)
                    let c = if !with.is_empty() {
                        match (with[0], with.len()) { (2, 5..) => Some(rgb(&with[2..5])), (2, 4) => Some(rgb(&with[1..4])), (5, 2..) => Some(INDEX | with[1].min(255) as u32), _ => None }
                    } else {
                        let v: Vec<u16> = l[z..].iter().take(4).map(|n| n.0).collect();
                        match v.first() {
                            Some(2) if v.len() == 4 => { z += 4; Some(rgb(&v[1..4])) }
                            Some(5) if v.len() >= 2 => { z += 2; Some(INDEX | v[1].min(255) as u32) }
                            _ => { z = l.len(); None }
                        }
                    };
                    if let Some(c) = c { match n { 38 => p.fg = c, 48 => p.bg = c, _ => {} } }
                }
                _ => {}
            }
            i = z;
        }
    }
}

/// the old terminals' line drawing (`ESC ( 0`): q is a line, x an upright one…
fn drawn_line(ch: char) -> char {
    const L: &str = "◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·";
    match ch { '`'..='~' => L.chars().nth(ch as usize - '`' as usize).unwrap_or(ch), _ => ch }
}

/// a key as a program in a terminal expects it. `mods`: Shift, Alt, Ctrl
pub fn key(sym: smithay_client_toolkit::seat::keyboard::Keysym, text: Option<&str>, mods: (bool, bool, bool), app: bool) -> Vec<u8> {
    use smithay_client_toolkit::seat::keyboard::Keysym as K;
    let (shift, alt, ctrl) = mods;
    let m = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    let arrow = |c: char| if m > 1 { format!("\x1b[1;{m}{c}") } else if app { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
    let tilde = |n: u8| if m > 1 { format!("\x1b[{n};{m}~") } else { format!("\x1b[{n}~") };
    let f = |c: char| if m > 1 { format!("\x1b[1;{m}{c}") } else { format!("\x1bO{c}") };
    let with_alt = |s: &str| if alt { format!("\x1b{s}") } else { s.to_string() };
    let s = match sym {
        K::Up | K::KP_Up => arrow('A'), K::Down | K::KP_Down => arrow('B'), K::Right | K::KP_Right => arrow('C'), K::Left | K::KP_Left => arrow('D'),
        K::Home | K::KP_Home => arrow('H'), K::End | K::KP_End => arrow('F'),
        K::Insert | K::KP_Insert => tilde(2), K::Delete | K::KP_Delete => tilde(3), K::Page_Up | K::KP_Page_Up => tilde(5), K::Page_Down | K::KP_Page_Down => tilde(6),
        K::F1 => f('P'), K::F2 => f('Q'), K::F3 => f('R'), K::F4 => f('S'), K::F5 => tilde(15), K::F6 => tilde(17), K::F7 => tilde(18), K::F8 => tilde(19), K::F9 => tilde(20), K::F10 => tilde(21), K::F11 => tilde(23), K::F12 => tilde(24),
        K::Return | K::KP_Enter => with_alt("\r"),
        K::BackSpace => with_alt(if ctrl { "\x08" } else { "\x7f" }),
        K::Tab => with_alt("\t"),
        K::ISO_Left_Tab => "\x1b[Z".into(),
        K::Escape => with_alt("\x1b"),
        _ => {
            // (Ctrl with a letter: its number; in another alphabet, by the Latin letter on that key)
            if ctrl {
                let c = crate::typed::latin(sym).key_char().map(|c| c.to_ascii_lowercase());
                let v = match c { Some(c @ 'a'..='z') => Some(c as u8 - b'a' + 1), Some(' ' | '2' | '@') => Some(0), Some('[' | '3') => Some(27), Some('\\' | '4') => Some(28), Some(']' | '5') => Some(29), Some('6' | '^') => Some(30), Some('/' | '7' | '_' | '-') => Some(31), Some('8') => Some(127), _ => None };
                if let Some(v) = v { return if alt { vec![27, v] } else { vec![v] }; }
            }
            match text { Some(t) if !t.is_empty() => with_alt(t), _ => String::new() }
        }
    };
    s.into_bytes()
}

#[cfg(test)]
mod test {
    use super::*;
    fn s(t: &str) -> Screen { let mut s = Screen::new(10, 4); s.feed(t.as_bytes()); s }

    #[test]
    fn letters_lines_and_the_last_column() {
        let a = s("0123456789ab\r\nc");
        assert_eq!((a.line(0), a.line(1), a.line(2)), ("0123456789".into(), "ab".into(), "c".into()));
        // (just filled: nothing goes down until there's another letter)
        let a = s("0123456789\r\nx");
        assert_eq!((a.line(1), a.y), ("x".into(), 1));
        // (its lines not to be broken: the rest is written over the last column)
        assert_eq!(s("\x1b[?7l0123456789ab").line(0), "012345678b");
        let a = s("1\r\n2\r\n3\r\n4\r\n5\r\n6");
        assert_eq!((a.line(0), a.line(3), a.back.len()), ("3".into(), "6".into(), 2));
        assert_eq!(a.view(1)[0][0].ch, '2');
        assert_eq!(a.view(99)[0][0].ch, '1');
        // (how big it would have liked its screen: its longest line, all its lines)
        assert_eq!((a.tall(), a.wide), (6, 1));
        assert_eq!(s("0123456789abcdefghijklm\r\n0123456789").wide, 23);
        assert_eq!(s("0123456789\r\n").wide, 10);
    }

    #[test]
    fn colours_every_way_they_are_written() {
        let c = |t: &str| s(&format!("{t}x")).cell(0, 0);
        assert_eq!(c("\x1b[1;31m").fg, INDEX | 1);
        assert_eq!(c("\x1b[1;31m").at, BOLD);
        assert_eq!(c("\x1b[97;104m"), Cell { ch: 'x', fg: INDEX | 15, bg: INDEX | 12, at: 0 });
        assert_eq!(c("\x1b[38;5;208m").fg, INDEX | 208);
        for t in ["\x1b[38;2;1;2;3m", "\x1b[38:2:1:2:3m", "\x1b[38:2::1:2:3m"] { assert_eq!(c(t).fg, RGB | 0x010203, "{t:?}"); }
        assert_eq!(c("\x1b[38;2;1;2;3;48;5;7;4m"), Cell { ch: 'x', fg: RGB | 0x010203, bg: INDEX | 7, at: UNDER });
        assert_eq!(c("\x1b[4:3;31m\x1b[4:0m"), Cell { ch: 'x', fg: INDEX | 1, bg: 0, at: 0 });
        assert_eq!(c("\x1b[7;31m\x1b[m"), Cell { ch: 'x', ..BLANK });
    }

    #[test]
    fn the_second_screen_leaves_the_first_as_it_was() {
        let mut a = s("one\r\ntwo");
        a.feed(b"\x1b[?1049h\x1b[2J\x1b[Hfull\x1b[?25l");
        assert!(a.alt() && !a.cursor && a.line(0) == "full");
        a.feed(b"\x1b[?25h\x1b[?1049l!");
        assert_eq!((a.line(0), a.line(1), a.alt()), ("one".into(), "two!".into(), false));
    }

    #[test]
    fn a_part_scrolls_by_itself() {
        let mut a = s("a\r\nb\r\nc\r\nd");
        a.feed(b"\x1b[2;3r\x1b[3;1H\nX");
        assert_eq!([0, 1, 2, 3].map(|y| a.line(y)), ["a", "c", "X", "d"].map(String::from));
        a.feed(b"\x1b[2;1H\x1b[LY");
        assert_eq!([0, 1, 2, 3].map(|y| a.line(y)), ["a", "Y", "c", "d"].map(String::from));
        a.feed(b"\x1b[2;1H\x1b[M");
        assert_eq!([0, 1, 2, 3].map(|y| a.line(y)), ["a", "c", "", "d"].map(String::from));
        assert!(a.back.is_empty());
    }

    #[test]
    fn letters_taken_out_put_in_and_wiped() {
        assert_eq!(s("abcdef\x1b[3G\x1b[2P").line(0), "abef");
        assert_eq!(s("abcdef\x1b[3G\x1b[2@").line(0), "ab  cdef");
        assert_eq!(s("abcdef\x1b[3G\x1b[2X").line(0), "ab  ef");
        assert_eq!(s("abcdef\x1b[3G\x1b[K").line(0), "ab");
        assert_eq!(s("abcdef\x1b[3G\x1b[1K").line(0), "   def");
        assert_eq!(s("a\x1b[3b").line(0), "aaaa");
    }

    #[test]
    fn wide_letters_and_pieces_of_them() {
        let a = s("a日b");
        assert_eq!((a.cell(1, 0).at & WIDE, a.cell(2, 0).at & TAIL, a.cell(3, 0).ch), (WIDE, TAIL, 'b'));
        // (one half written over: no half left behind)
        let a = s("a日b\x1b[3Gx");
        assert_eq!(a.line(0), "a xb");
        // (no room for it in the last column: on the next line)
        assert_eq!(s("123456789日").line(1), "日");
        // (a letter that comes in two reads)
        let mut a = Screen::new(10, 2);
        a.feed(&[0xe2, 0x94]);
        a.feed(&[0x80]);
        assert_eq!(a.line(0), "─");
        assert_eq!(s("e\u{301}x").line(0), "ex");
        let mut a = Screen::new(10, 2);
        a.feed(&[0xff, b'a', 0xe2, b'b']);
        assert_eq!(a.line(0), "\u{fffd}a\u{fffd}b");
    }

    #[test]
    fn what_a_program_asks_is_answered() {
        assert_eq!(s("ab\x1b[6n").reply, b"\x1b[1;3R");
        assert_eq!(s("\x1b[c").reply, b"\x1b[?62;22c");
        assert_eq!(s("\x1b[?2026$p").reply, b"\x1b[?2026;2$y");
        assert_eq!(s("\x1b]11;?\x1b\\").reply, b"\x1b]11;rgb:1010/1010/1010\x1b\\");
        assert_eq!(s("\x1b[18t").reply, b"\x1b[8;4;10t");
        // (a title, a picture in kitty's way, one in sixels: nothing of them on the screen)
        assert_eq!(s("\x1b]0;hello\x07a\x1b_Gf=100;AAAA\x1b\\b\x1bPq#0\x1b\\c").line(0), "abc");
    }

    #[test]
    fn line_drawing_from_the_old_days() { assert_eq!(s("\x1b(0lqk\x1b(Bq").line(0), "┌─┐q"); }

    #[test]
    fn made_bigger_and_smaller() {
        let mut a = s("1\r\n2\r\n3\r\n4");
        a.resize(5, 2);
        assert_eq!((a.line(0), a.line(1), a.y, a.back.len()), ("3".into(), "4".into(), 1, 2));
        a.resize(12, 6);
        assert_eq!((a.line(0), a.y, a.cols), ("3".into(), 1, 12));
        a.feed(b"\x1b[6;12Hz");
        assert_eq!(a.cell(11, 5).ch, 'z');
        // (empty under the cursor: those lines go, nothing scrolls away)
        let mut a = s("1\r\n2");
        a.resize(10, 2);
        assert_eq!((a.line(0), a.back.len()), ("1".into(), 0));
    }

    /// whatever comes in, whatever its size: never a crash
    #[test]
    fn rubbish_is_survived() {
        let mut r = 0x2545f4914f6cdd1du64;
        let mut next = || { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r };
        let bits: Vec<&[u8]> = vec![b"\x1b[", b"\x1b]", b"\x1bP", b"?", b";", b":", b"H", b"r", b"L", b"M", b"P", b"@", b"X", b"m", b"J", b"K", b"S", b"T", b"b", b"h", b"l", b"1049", b"6", b"7", b"4", b"999", b"65535", b"2", b"\n", b"\r", b"\x1bM", b"\x1bD",
            b"\x1b7", b"\x1b8", "日".as_bytes(), "─".as_bytes(), b"\t", b"\x08", b"\x1b(0", b"\x1b[?1049h", b"\x1b[?1049l", b"\x1b[?6h", b"\x1b[2;3r", b"abc", b"\x1bc", b"\x1b[4h"];
        let mut a = Screen::new(9, 5);
        for i in 0..300_000 {
            let v = next();
            if v % 7 == 0 { a.feed(&[(v >> 8) as u8]); } else { a.feed(bits[(v >> 8) as usize % bits.len()]); }
            if i % 997 == 0 { a.resize((v >> 16) as usize % 40, (v >> 24) as usize % 20); }
            if i % 5000 == 0 { a.reply.clear(); }
            debug_assert!(a.x < a.cols && a.y < a.rows);
        }
        assert!(a.view(3).len() == a.rows && a.view(0).iter().all(|r| r.len() == a.cols));
    }

    #[test]
    fn keys_as_programs_expect_them() {
        use smithay_client_toolkit::seat::keyboard::Keysym as K;
        let no = (false, false, false);
        assert_eq!(key(K::Up, None, no, false), b"\x1b[A");
        assert_eq!(key(K::Up, None, no, true), b"\x1bOA");
        assert_eq!(key(K::Right, None, (false, false, true), true), b"\x1b[1;5C");
        assert_eq!(key(K::c, Some("\x03"), (false, false, true), false), b"\x03");
        assert_eq!(key(K::a, Some("a"), (false, true, false), false), b"\x1ba");
        assert_eq!(key(K::Greek_psi, Some("ψ"), (false, false, true), false), b"\x03");
        assert_eq!(key(K::F5, None, no, false), b"\x1b[15~");
        assert_eq!(key(K::Shift_L, None, (true, false, false), false), b"");
        assert_eq!(key(K::Greek_alpha, Some("α"), no, false), "α".as_bytes());
    }

    /// letters put in or taken out beside a wide one, and through it: never half of one left
    #[test]
    fn a_wide_letter_is_whole_or_gone() {
        let whole = |a: &Screen| for r in &a.grid { for (x, c) in r.iter().enumerate() {
            if c.at & WIDE != 0 { assert!(r.get(x + 1).is_some_and(|n| n.at & TAIL != 0), "half at {x}"); }
            if c.at & TAIL != 0 { assert!(x > 0 && r[x - 1].at & WIDE != 0, "tail at {x}"); }
        } };
        // (before it: it goes along; into it: gone; off the edge: gone)
        for (t, line) in [
            ("\u{6f22}bc\x1b[1G\x1b[4hX", "X\u{6f22}bc"), ("\u{6f22}bc\x1b[2G\x1b[4hX", " X bc"), ("\u{6f22}bc\x1b[1G\x1b[@", " \u{6f22}bc"), ("\u{6f22}bc\x1b[2G\x1b[@", "   bc"),
            ("a\u{6f22}bc\x1b[1G\x1b[P", "\u{6f22}bc"), ("a\u{6f22}bc\x1b[1G\x1b[2P", " bc"), ("a\u{6f22}bc\x1b[3G\x1b[P", "a bc"), ("12345678\u{6f22}\x1b[1G\x1b[@", " 12345678"),
        ] { let a = s(t); assert_eq!(a.line(0), line, "{t:?}"); whole(&a); }
        let mut seed = 5u32;
        let mut r = |n: u32| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) % n };
        for _ in 0..400 {
            let mut a = Screen::new(7, 3);
            for _ in 0..60 {
                let t = match r(12) { 0 => "\x1b[4h".into(), 1 => "\x1b[4l".into(), 2 => format!("\x1b[{}@", r(9)), 3 => format!("\x1b[{}P", r(9)), 4 => format!("\x1b[{}G", r(8)), 5 => format!("\x1b[{}X", r(9)), 6 => "\x1b[K".into(), 7 => "\r\n".into(), 8 | 9 => "\u{6f22}".into(), _ => "x".to_string() };
                a.feed(t.as_bytes());
                whole(&a);
            }
        }
    }

    /// a control byte in the middle of a letter: the letter that never came is said where it was
    #[test]
    fn a_letter_cut_short_is_marked_in_its_place() {
        let mut a = Screen::new(10, 4);
        a.feed(b"a\xe6\xbc\r\nb\xe6\x1b[mc");
        assert_eq!((a.line(0), a.line(1)), ("a\u{fffd}".into(), "b\u{fffd}c".into()));
    }

    /// scrolled back while more is written: the same lines stay in view
    #[test]
    fn what_is_read_further_up_stays_there() {
        let mut a = s("1\r\n2\r\n3\r\n4\r\n5\r\n6");
        let mut up = 2;
        assert_eq!(a.view(up)[0][0].ch, '1');
        for t in ["\r\n7", "\r\n8\r\n9", "x"] { let g = a.gone; a.feed(t.as_bytes()); up = a.still(up, g); assert_eq!(a.view(up)[0][0].ch, '1'); }
        // (at the end: it follows; on a program's own screen: that)
        let g = a.gone; a.feed(b"\r\nz"); assert_eq!(a.still(0, g), 0);
        a.feed(b"\x1b[?1049h"); assert_eq!(a.still(up, a.gone), 0);
        a.feed(b"\x1b[?1049l\x1b[3J"); assert_eq!(a.still(up, a.gone), 0);
    }
}
