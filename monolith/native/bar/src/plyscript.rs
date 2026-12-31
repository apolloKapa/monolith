//! Plymouth's script language, as much of it as Monolith's boot animations use: Settings shows them
//! by running the very files Plymouth runs, and the tests go through each of them the same way.
//! The rules are Plymouth's own (src/plugins/splash/script): a name is looked for in the function,
//! then in `this`, then outside; one that's nowhere is made in the function. A hash is shared, not
//! copied. NULL, 0, "" and NAN are false.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::Pixmap;

#[derive(Clone)]
pub enum V { Null, Num(f64), Str(Rc<str>), Hash(Rc<Hash>), Fun(Rc<Fun>), Native(&'static str), Img(Rc<Pixmap>) }
#[derive(Default)]
pub struct Hash { map: RefCell<HashMap<Rc<str>, V>>, sprite: Cell<Option<usize>> }
pub struct Fun { args: Vec<Rc<str>>, body: S }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op { Add, Sub, Mul, Div, Mod, Lt, Gt, Le, Ge, Eq, Ne, And, Or }
enum E { Num(f64), Str(Rc<str>), Null, Var(Rc<str>), Local, Global, This, Idx(Box<E>, Box<E>), Dot(Box<E>, Rc<str>), Call(Box<E>, Vec<E>), Bin(Op, Box<E>, Box<E>), Not(Box<E>), Neg(Box<E>), Set(Box<E>, Option<Op>, Box<E>), Fun(Rc<Fun>) }
enum S { Expr(E), If(E, Box<S>, Option<Box<S>>), While(E, Box<S>), For(Box<S>, E, Box<S>, Box<S>), Block(Vec<S>), Ret(Option<E>), Break, Next }
enum Flow { On, Ret(V), Break, Next }

#[derive(Clone, PartialEq, Debug)]
enum T { Num(f64), Str(String), Id(String), P(&'static str), End }

fn scan(src: &str) -> Result<Vec<(T, usize)>, String> {
    const PS: [&str; 32] = ["&&", "||", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "++", "--", "+", "-", "*", "/", "%", "<", ">", "!", "=", "(", ")", "{", "}", "[", "]", ";", ",", ".", "|", ":"];
    let b = src.as_bytes();
    let (mut i, mut line, mut out) = (0, 1, Vec::new());
    while i < b.len() {
        let c = b[i];
        if c == b'\n' { line += 1; i += 1; continue; }
        if c.is_ascii_whitespace() { i += 1; continue; }
        if c == b'#' || (c == b'/' && b.get(i + 1) == Some(&b'/')) { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
        if c.is_ascii_digit() {
            let a = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') { i += 1; }
            out.push((T::Num(src[a..i].parse().map_err(|_| format!("line {line}: a number"))?), line));
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let a = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1; }
            out.push((T::Id(src[a..i].into()), line));
            continue;
        }
        if c == b'"' {
            let a = i + 1;
            i = a;
            while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { return Err(format!("line {line}: no escapes")); } i += 1; }
            out.push((T::Str(src[a..i].into()), line));
            i += 1;
            continue;
        }
        let Some(p) = PS.iter().find(|p| src[i..].starts_with(**p)) else { return Err(format!("line {line}: {:?}", c as char)) };
        out.push((T::P(p), line));
        i += p.len();
    }
    out.push((T::End, line));
    Ok(out)
}

struct Parse { t: Vec<(T, usize)>, i: usize }
type R<X> = Result<X, String>;
impl Parse {
    fn is(&self, p: &str) -> bool { matches!(&self.t[self.i].0, T::P(q) if *q == p) }
    fn word(&self, w: &str) -> bool { matches!(&self.t[self.i].0, T::Id(q) if q == w) }
    fn eat(&mut self, p: &str) -> bool { let y = self.is(p); if y { self.i += 1; } y }
    fn eat_word(&mut self, w: &str) -> bool { let y = self.word(w); if y { self.i += 1; } y }
    fn need(&mut self, p: &str) -> R<()> { if self.eat(p) { Ok(()) } else { Err(format!("line {}: wanted {p}, found {:?}", self.t[self.i].1, self.t[self.i].0)) } }
    fn id(&mut self) -> R<Rc<str>> { if let T::Id(s) = &self.t[self.i].0 { let s: Rc<str> = s.as_str().into(); self.i += 1; Ok(s) } else { Err(format!("line {}: wanted a name", self.t[self.i].1)) } }
    fn fun(&mut self) -> R<Rc<Fun>> {
        self.need("(")?;
        let mut args = Vec::new();
        while !self.eat(")") { args.push(self.id()?); if !self.is(")") { self.need(",")?; } }
        self.need("{")?;
        Ok(Rc::new(Fun { args, body: self.block()? }))
    }
    fn block(&mut self) -> R<S> { let mut v = Vec::new(); while !self.eat("}") { if self.t[self.i].0 == T::End { return Err("an open {".into()); } v.push(self.stmt()?); } Ok(S::Block(v)) }
    fn stmt(&mut self) -> R<S> {
        if self.eat("{") { return self.block(); }
        if self.eat(";") { return Ok(S::Block(vec![])); }
        if self.eat_word("fun") { let n = self.id()?; let f = self.fun()?; return Ok(S::Expr(E::Set(Box::new(E::Var(n)), None, Box::new(E::Fun(f))))); }
        if self.eat_word("if") {
            self.need("(")?; let c = self.expr()?; self.need(")")?;
            let a = Box::new(self.stmt()?);
            let b = if self.eat_word("else") { Some(Box::new(self.stmt()?)) } else { None };
            return Ok(S::If(c, a, b));
        }
        if self.eat_word("while") { self.need("(")?; let c = self.expr()?; self.need(")")?; return Ok(S::While(c, Box::new(self.stmt()?))); }
        if self.eat_word("for") {
            self.need("(")?;
            let a = Box::new(S::Expr(self.expr()?)); self.need(";")?;
            let c = self.expr()?; self.need(";")?;
            let n = Box::new(S::Expr(self.expr()?)); self.need(")")?;
            return Ok(S::For(a, c, n, Box::new(self.stmt()?)));
        }
        let s = if self.eat_word("return") { S::Ret(if self.is(";") { None } else { Some(self.expr()?) }) }
            else if self.eat_word("break") { S::Break } else if self.eat_word("continue") { S::Next } else { S::Expr(self.expr()?) };
        self.need(";")?;
        Ok(s)
    }
    fn expr(&mut self) -> R<E> {
        let a = self.bin(0)?;
        for (p, op) in [("=", None), ("+=", Some(Op::Add)), ("-=", Some(Op::Sub)), ("*=", Some(Op::Mul)), ("/=", Some(Op::Div))] {
            if self.eat(p) { return Ok(E::Set(Box::new(a), op, Box::new(self.expr()?))); }
        }
        Ok(a)
    }
    fn bin(&mut self, lv: usize) -> R<E> {
        // (Plymouth's own order)
        const L: [&[(&str, Op)]; 6] = [&[("||", Op::Or)], &[("&&", Op::And)], &[("==", Op::Eq), ("!=", Op::Ne)], &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)], &[("+", Op::Add), ("-", Op::Sub)], &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Mod)]];
        if lv == L.len() { return self.un(); }
        let mut a = self.bin(lv + 1)?;
        'o: loop {
            for (p, op) in L[lv] { if self.eat(p) { let b = self.bin(lv + 1)?; a = E::Bin(*op, Box::new(a), Box::new(b)); continue 'o; } }
            return Ok(a);
        }
    }
    fn un(&mut self) -> R<E> {
        if self.eat("!") { return Ok(E::Not(Box::new(self.un()?))); }
        if self.eat("-") { return Ok(E::Neg(Box::new(self.un()?))); }
        let mut a = if self.eat("(") { let e = self.expr()?; self.need(")")?; e } else {
            let (t, l) = self.t[self.i].clone();
            self.i += 1;
            match t {
                T::Num(n) => E::Num(n), T::Str(s) => E::Str(s.as_str().into()),
                T::Id(s) => match s.as_str() { "NULL" => E::Null, "local" => E::Local, "global" => E::Global, "this" => E::This, "fun" => E::Fun(self.fun()?), _ => E::Var(s.as_str().into()) },
                t => return Err(format!("line {l}: {t:?}")),
            }
        };
        loop {
            if self.eat("(") { let mut v = Vec::new(); while !self.eat(")") { v.push(self.expr()?); if !self.is(")") { self.need(",")?; } } a = E::Call(Box::new(a), v); }
            else if self.eat("[") { let i = self.expr()?; self.need("]")?; a = E::Idx(Box::new(a), Box::new(i)); }
            else if self.eat(".") { a = E::Dot(Box::new(a), self.id()?); }
            else if self.eat("++") { a = E::Set(Box::new(a), Some(Op::Add), Box::new(E::Num(1.0))); }
            else if self.eat("--") { a = E::Set(Box::new(a), Some(Op::Sub), Box::new(E::Num(1.0))); }
            else { return Ok(a); }
        }
    }
}

impl V {
    pub fn num(&self) -> f64 { if let V::Num(n) = self { *n } else { f64::NAN } }
    fn yes(&self) -> bool { match self { V::Null => false, V::Num(n) => *n != 0.0 && !n.is_nan(), V::Str(s) => !s.is_empty(), _ => true } }
    fn text(&self) -> Rc<str> { match self { V::Str(s) => s.clone(), V::Num(n) if n.fract() == 0.0 && n.abs() < 1e6 => format!("{}", *n as i64).as_str().into(), V::Num(n) => format!("{n}").as_str().into(), _ => "".into() } }
}

/// one picture on the screen
#[derive(Clone, Default)]
pub struct Sprite { pub img: Option<Rc<Pixmap>>, pub x: f64, pub y: f64, pub z: f64, pub op: f64, of: std::rc::Weak<Hash> }

impl Sprite {
    /// still held by the script (one it let go of is gone from the screen)
    pub fn held(&self) -> bool { self.of.strong_count() > 0 }
}

/// the script, running
pub struct Play { global: Rc<Hash>, pub sprites: Vec<Sprite>, pub ground: [f32; 3], pub w: u32, pub h: u32, /** more screens beside the first */ pub also: Vec<(u32, u32)>, mode: String, hooks: HashMap<&'static str, V>, load: Box<dyn Fn(&str) -> Option<Rc<Pixmap>>>, left: u64, pub wrong: Vec<String> }

const HOOKS: [&str; 10] = ["SetRefreshFunction", "SetBootProgressFunction", "SetUpdateStatusFunction", "SetDisplayNormalFunction", "SetDisplayPasswordFunction", "SetDisplayQuestionFunction", "SetDisplayMessageFunction", "SetHideMessageFunction", "SetSystemUpdateFunction", "SetQuitFunction"];

impl Play {
    pub fn new(src: &str, w: u32, h: u32, mode: &str, load: Box<dyn Fn(&str) -> Option<Rc<Pixmap>>>) -> R<Play> {
        let mut p = Parse { t: scan(src)?, i: 0 };
        let mut body = Vec::new();
        while p.t[p.i].0 != T::End { body.push(p.stmt()?); }
        let global = Rc::new(Hash::default());
        let lib = |name: &str, fns: &[&'static str]| { let h = Rc::new(Hash::default()); for f in fns { h.map.borrow_mut().insert(f.rsplit('.').next().unwrap().into(), V::Native(f)); } global.map.borrow_mut().insert(name.into(), V::Hash(h)); };
        lib("Math", &["Math.Sin", "Math.Cos", "Math.Tan", "Math.ATan2", "Math.Sqrt", "Math.Int", "Math.Abs", "Math.Min", "Math.Max", "Math.Clamp", "Math.Random"]);
        lib("Window", &["Window.GetWidth", "Window.GetHeight", "Window.SetBackgroundTopColor", "Window.SetBackgroundBottomColor"]);
        lib("Plymouth", &["Plymouth.GetMode", "Plymouth.SetRefreshFunction", "Plymouth.SetBootProgressFunction", "Plymouth.SetUpdateStatusFunction", "Plymouth.SetDisplayNormalFunction", "Plymouth.SetDisplayPasswordFunction", "Plymouth.SetDisplayQuestionFunction", "Plymouth.SetDisplayMessageFunction", "Plymouth.SetHideMessageFunction", "Plymouth.SetSystemUpdateFunction", "Plymouth.SetQuitFunction"]);
        if let Some(V::Hash(m)) = global.map.borrow().get("Math") { m.map.borrow_mut().insert("Pi".into(), V::Num(std::f64::consts::PI)); }
        for f in ["Image", "Sprite", "String"] { global.map.borrow_mut().insert(f.into(), V::Native(f)); }
        let mut me = Play { global: global.clone(), sprites: Vec::new(), ground: [0.0; 3], w, h, also: Vec::new(), mode: mode.into(), hooks: HashMap::new(), load, left: 0, wrong: Vec::new() };
        me.left = 60_000_000;
        me.run(&S::Block(body), &global, &V::Null)?;
        Ok(me)
    }
    /// one of the things Plymouth says: a new frame, how far the start is, a password wanted…
    pub fn tell(&mut self, hook: &str, args: &[V]) -> R<()> {
        self.left = 20_000_000;
        let Some(V::Fun(f)) = self.hooks.get(hook).cloned() else { return Ok(()) };
        self.call(&f, args.to_vec(), &V::Null).map(|_| ())
    }
    pub fn value(&self, name: &str) -> f64 { self.global.map.borrow().get(name).map_or(f64::NAN, V::num) }

    fn call(&mut self, f: &Fun, args: Vec<V>, this: &V) -> R<V> {
        let local = Rc::new(Hash::default());
        for (n, v) in f.args.iter().zip(args) { local.map.borrow_mut().insert(n.clone(), v); }
        Ok(match self.run(&f.body, &local, this)? { Flow::Ret(v) => v, _ => V::Null })
    }
    fn run(&mut self, s: &S, l: &Rc<Hash>, t: &V) -> R<Flow> {
        self.left = self.left.checked_sub(1).ok_or("it never ends")?;
        match s {
            S::Expr(e) => { self.eval(e, l, t)?; }
            S::Block(v) => for s in v { match self.run(s, l, t)? { Flow::On => {} f => return Ok(f) } },
            S::If(c, a, b) => { if self.eval(c, l, t)?.yes() { return self.run(a, l, t); } else if let Some(b) = b { return self.run(b, l, t); } }
            S::While(c, a) => while self.eval(c, l, t)?.yes() { match self.run(a, l, t)? { Flow::Break => break, Flow::Ret(v) => return Ok(Flow::Ret(v)), _ => {} } },
            S::For(i, c, n, a) => { self.run(i, l, t)?; while self.eval(c, l, t)?.yes() { match self.run(a, l, t)? { Flow::Break => break, Flow::Ret(v) => return Ok(Flow::Ret(v)), _ => {} } self.run(n, l, t)?; } }
            S::Ret(e) => return Ok(Flow::Ret(match e { Some(e) => self.eval(e, l, t)?, None => V::Null })),
            S::Break => return Ok(Flow::Break),
            S::Next => return Ok(Flow::Next),
        }
        Ok(Flow::On)
    }
    fn look(&self, n: &str, l: &Hash, t: &V) -> V {
        if let Some(v) = l.map.borrow().get(n) { return v.clone(); }
        if let V::Hash(h) = t { if let Some(v) = h.map.borrow().get(n) { return v.clone(); } }
        self.global.map.borrow().get(n).cloned().unwrap_or(V::Null)
    }
    /// the place a value goes to: a hash and a name in it (a hash is made where there's none yet)
    fn place(&mut self, e: &E, l: &Rc<Hash>, t: &V) -> R<(Rc<Hash>, Rc<str>)> {
        Ok(match e {
            E::Var(n) => {
                if l.map.borrow().contains_key(n) { return Ok((l.clone(), n.clone())); }
                if let V::Hash(h) = t { if h.map.borrow().contains_key(n) { return Ok((h.clone(), n.clone())); } }
                if self.global.map.borrow().contains_key(n) { return Ok((self.global.clone(), n.clone())); }
                (l.clone(), n.clone())
            }
            E::Dot(a, n) => (self.hash(a, l, t)?, n.clone()),
            E::Idx(a, i) => { let i = self.eval(i, l, t)?; let k = match &i { V::Num(n) => format!("{}", *n as i64).as_str().into(), v => v.text() }; (self.hash(a, l, t)?, k) }
            _ => return Err("nothing to put a value in".into()),
        })
    }
    fn hash(&mut self, e: &E, l: &Rc<Hash>, t: &V) -> R<Rc<Hash>> {
        match e { E::Local => return Ok(l.clone()), E::Global => return Ok(self.global.clone()), E::Var(_) | E::Dot(..) | E::Idx(..) => {}, _ => return match self.eval(e, l, t)? { V::Hash(h) => Ok(h), _ => Err("not a hash".into()) } }
        let (h, n) = self.place(e, l, t)?;
        if let Some(V::Hash(x)) = h.map.borrow().get(&n) { return Ok(x.clone()); }
        let x = Rc::new(Hash::default());
        h.map.borrow_mut().insert(n, V::Hash(x.clone()));
        Ok(x)
    }
    fn eval(&mut self, e: &E, l: &Rc<Hash>, t: &V) -> R<V> {
        Ok(match e {
            E::Num(n) => V::Num(*n), E::Str(s) => V::Str(s.clone()), E::Null => V::Null,
            E::Local => V::Hash(l.clone()), E::Global => V::Hash(self.global.clone()), E::This => t.clone(),
            E::Var(n) => self.look(n, l, t),
            E::Dot(a, n) => { let a = self.eval(a, l, t)?; self.member(&a, n) }
            E::Idx(a, i) => { let a = self.eval(a, l, t)?; let i = self.eval(i, l, t)?; let k = match &i { V::Num(n) => format!("{}", *n as i64).as_str().into(), v => v.text() }; self.member(&a, &k) }
            E::Fun(f) => V::Fun(f.clone()),
            E::Not(a) => V::Num(if self.eval(a, l, t)?.yes() { 0.0 } else { 1.0 }),
            E::Neg(a) => V::Num(-self.eval(a, l, t)?.num()),
            E::Set(p, op, v) => {
                let v = self.eval(v, l, t)?;
                let (h, n) = self.place(p, l, t)?;
                let v = match op { Some(op) => { let was = h.map.borrow().get(&n).cloned().unwrap_or(V::Null); bin(*op, &was, &v) } None => v };
                h.map.borrow_mut().insert(n, v.clone());
                v
            }
            E::Bin(Op::And, a, b) => { let a = self.eval(a, l, t)?; if a.yes() { self.eval(b, l, t)? } else { a } }
            E::Bin(Op::Or, a, b) => { let a = self.eval(a, l, t)?; if a.yes() { a } else { self.eval(b, l, t)? } }
            E::Bin(op, a, b) => { let a = self.eval(a, l, t)?; let b = self.eval(b, l, t)?; bin(*op, &a, &b) }
            E::Call(f, args) => {
                let (this, f, name) = match &**f {
                    E::Dot(o, n) => { let o = self.eval(o, l, t)?; let f = self.member(&o, n); (o, f, n.to_string()) }
                    E::Var(n) => (V::Null, self.look(n, l, t), n.to_string()),
                    f => (V::Null, self.eval(f, l, t)?, String::new()),
                };
                let mut v = Vec::with_capacity(args.len());
                for a in args { v.push(self.eval(a, l, t)?); }
                match f {
                    V::Fun(f) => self.call(&f, v, &this)?,
                    V::Native(n) => self.native(n, &v, &this)?,
                    // (Plymouth says nothing about a function that isn't there; a mistake is worth knowing here)
                    _ => { let w = format!("no function {name}"); if !self.wrong.contains(&w) { self.wrong.push(w); } V::Null }
                }
            }
        })
    }
    fn member(&self, a: &V, n: &str) -> V {
        match a {
            V::Hash(h) => {
                if let Some(v) = h.map.borrow().get(n) { return v.clone(); }
                if h.sprite.get().is_some() { return match n { "SetImage" => V::Native("S.SetImage"), "SetX" => V::Native("S.SetX"), "SetY" => V::Native("S.SetY"), "SetZ" => V::Native("S.SetZ"), "SetOpacity" => V::Native("S.SetOpacity"), _ => V::Null }; }
                V::Null
            }
            V::Img(_) => match n { "GetWidth" => V::Native("I.GetWidth"), "GetHeight" => V::Native("I.GetHeight"), "Scale" => V::Native("I.Scale"), "Rotate" => V::Native("I.Rotate"), "Tile" => V::Native("I.Tile"), _ => V::Null },
            V::Str(_) => match n { "CharAt" => V::Native("T.CharAt"), "Length" => V::Native("T.Length"), "SubString" => V::Native("T.SubString"), _ => V::Null },
            _ => V::Null,
        }
    }
    fn native(&mut self, n: &'static str, v: &[V], this: &V) -> R<V> {
        let a = |i: usize| v.get(i).map_or(f64::NAN, V::num);
        let num = |x: f64| Ok(V::Num(x));
        match n {
            "Math.Sin" => num(a(0).sin()), "Math.Cos" => num(a(0).cos()), "Math.Tan" => num(a(0).tan()), "Math.ATan2" => num(a(0).atan2(a(1))), "Math.Sqrt" => num(a(0).sqrt()),
            "Math.Int" => num(a(0).trunc()), "Math.Abs" => num(a(0).abs()), "Math.Min" => num(a(0).min(a(1))), "Math.Max" => num(a(0).max(a(1))), "Math.Clamp" => num(a(0).max(a(1)).min(a(2))), "Math.Random" => num(0.5),
            // (as Plymouth: without a number the biggest of all screens, with one that screen's own, nothing past the last)
            "Window.GetWidth" | "Window.GetHeight" => {
                let wide = n == "Window.GetWidth";
                let of = |(w, h): (u32, u32)| if wide { w as f64 } else { h as f64 };
                match v.first().map(V::num).filter(|i| !i.is_nan()) {
                    None => num(self.also.iter().map(|&s| of(s)).fold(of((self.w, self.h)), f64::max)),
                    Some(i) if i == 0.0 => num(of((self.w, self.h))),
                    Some(i) => Ok(self.also.get((i as usize).wrapping_sub(1)).map_or(V::Null, |&s| V::Num(of(s)))),
                }
            }
            "Window.SetBackgroundTopColor" | "Window.SetBackgroundBottomColor" => { self.ground = [a(0) as f32, a(1) as f32, a(2) as f32]; Ok(V::Null) }
            "Plymouth.GetMode" => Ok(V::Str(self.mode.as_str().into())),
            "String" => Ok(V::Str(v.first().map_or("".into(), V::text))),
            "Image" => {
                let name = v.first().map_or("".into(), V::text);
                Ok(match (self.load)(&name) { Some(p) => V::Img(p), None => { self.wrong.push(format!("no picture {name}")); V::Null } })
            }
            "Sprite" => {
                let h = Rc::new(Hash::default());
                h.sprite.set(Some(self.sprites.len()));
                self.sprites.push(Sprite { img: if let Some(V::Img(p)) = v.first() { Some(p.clone()) } else { None }, op: 1.0, of: Rc::downgrade(&h), ..Default::default() });
                Ok(V::Hash(h))
            }
            _ if n.starts_with("S.") => {
                let V::Hash(h) = this else { return Ok(V::Null) };
                let Some(s) = h.sprite.get().and_then(|i| self.sprites.get_mut(i)) else { return Ok(V::Null) };
                // (Plymouth keeps it in a byte: 1.2 comes out as 0.2)
                if n == "S.SetOpacity" && !(-0.001..=1.0001).contains(&a(0)) { let w = format!("an opacity of {:.2}", a(0)); if self.wrong.len() < 20 { self.wrong.push(w); } }
                if n != "S.SetImage" && a(0).is_nan() { self.wrong.push(format!("{n}: not a number")); return Ok(V::Null); }
                match n { "S.SetX" => s.x = a(0), "S.SetY" => s.y = a(0), "S.SetZ" => s.z = a(0), "S.SetOpacity" => s.op = a(0), _ => s.img = if let Some(V::Img(p)) = v.first() { Some(p.clone()) } else { None } }
                Ok(V::Null)
            }
            _ if n.starts_with("I.") => {
                let V::Img(p) = this else { return Ok(V::Null) };
                let int = |i: usize| if a(i).is_nan() { 0 } else { a(i) as i32 };
                Ok(match n {
                    "I.GetWidth" => V::Num(p.width() as f64), "I.GetHeight" => V::Num(p.height() as f64),
                    "I.Scale" => { if int(0) < 1 || int(1) < 1 { self.wrong.push("a picture scaled to nothing".into()); } V::Img(Rc::new(scale(p, int(0).max(1) as u32, int(1).max(1) as u32))) }
                    "I.Rotate" => V::Img(Rc::new(turned(p, a(0)))),
                    // (no Crop: Plymouth's darkens every see-through pixel (it lays the picture on an empty
                    // one). Tile smaller than the picture is a cut from its top left corner, exact)
                    _ => { if int(0) < 1 || int(1) < 1 { self.wrong.push("a picture laid out to nothing".into()); } V::Img(Rc::new(tile(p, int(0).max(1) as u32, int(1).max(1) as u32))) }
                })
            }
            _ if n.starts_with("T.") => {
                let V::Str(s) = this else { return Ok(V::Null) };
                Ok(match n { "T.Length" => V::Num(s.len() as f64), "T.CharAt" => V::Str(s.as_bytes().get(a(0) as usize).map_or("".into(), |c| (*c as char).to_string().as_str().into())), _ => V::Str(String::from_utf8_lossy(s.as_bytes().get(a(0) as usize..(a(1) as usize).min(s.len())).unwrap_or(b"")).as_ref().into()) })
            }
            _ => { if let (Some(h), Some(f)) = (HOOKS.iter().find(|h| n.ends_with(**h)), v.first()) { self.hooks.insert(h, f.clone()); } Ok(V::Null) }
        }
    }
    /// what's on the screen now (red first, as PNGs have it)
    pub fn draw(&self, out: &mut Pixmap) {
        let g = self.ground.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8);
        for p in out.data_mut().chunks_exact_mut(4) { p.copy_from_slice(&[g[0], g[1], g[2], 255]); }
        let mut order: Vec<&Sprite> = self.sprites.iter().filter(|s| s.img.is_some() && s.op > 0.0 && s.held()).collect();
        order.sort_by(|a, b| a.z.total_cmp(&b.z));
        let (w, h) = (out.width() as i32, out.height() as i32);
        let data = out.data_mut();
        for s in order {
            let p = s.img.as_ref().unwrap();
            let (x, y, op) = (s.x as i32, s.y as i32, (s.op.clamp(0.0, 1.0) * 255.0) as u32);
            let (pw, src) = (p.width() as i32, p.data());
            for j in 0.max(-y)..(p.height() as i32).min(h - y) {
                for i in 0.max(-x)..pw.min(w - x) {
                    let a = ((j * pw + i) * 4) as usize;
                    let k = src[a + 3] as u32 * op / 255;
                    if k == 0 { continue; }
                    let d = (((y + j) * w + x + i) * 4) as usize;
                    for c in 0..3 { data[d + c] = (src[a + c] as u32 * op / 255 + data[d + c] as u32 * (255 - k) / 255).min(255) as u8; }
                }
            }
        }
    }
}

fn bin(op: Op, a: &V, b: &V) -> V {
    if let (Op::Add, true) = (op, matches!(a, V::Str(_)) || matches!(b, V::Str(_))) { return V::Str(format!("{}{}", a.text(), b.text()).as_str().into()); }
    let yes = |x: bool| V::Num(if x { 1.0 } else { 0.0 });
    if let (V::Str(x), V::Str(y)) = (a, b) { match op { Op::Eq => return yes(x == y), Op::Ne => return yes(x != y), _ => {} } }
    if matches!((a, b), (V::Null, V::Null)) { match op { Op::Eq => return yes(true), Op::Ne => return yes(false), _ => {} } }
    let (x, y) = (a.num(), b.num());
    match op { Op::Add => V::Num(x + y), Op::Sub => V::Num(x - y), Op::Mul => V::Num(x * y), Op::Div => V::Num(x / y), Op::Mod => V::Num(x % y), Op::Lt => yes(x < y), Op::Gt => yes(x > y), Op::Le => yes(x <= y), Op::Ge => yes(x >= y), Op::Eq => yes(x == y), Op::Ne => yes(x != y), _ => V::Null }
}

/// as ply_pixel_buffer_resize does it
pub fn scale(p: &Pixmap, w: u32, h: u32) -> Pixmap {
    let mut o = Pixmap::new(w, h).unwrap();
    let (ow, oh) = (p.width() as usize, p.height() as usize);
    let (sx, sy) = ((ow - 1) as f32 / (w.max(2) - 1) as f32, (oh - 1) as f32 / (h.max(2) - 1) as f32);
    let (s, d) = (p.data(), o.data_mut());
    for y in 0..h as usize {
        let fy = y as f32 * sy; let (y0, ky) = ((fy as usize).min(oh - 1), fy.fract()); let y1 = (y0 + 1).min(oh - 1);
        for x in 0..w as usize {
            let fx = x as f32 * sx; let (x0, kx) = ((fx as usize).min(ow - 1), fx.fract()); let x1 = (x0 + 1).min(ow - 1);
            for c in 0..4 {
                let g = |x: usize, y: usize| s[(y * ow + x) * 4 + c] as f32;
                d[(y * w as usize + x) * 4 + c] = ((g(x0, y0) * (1.0 - kx) + g(x1, y0) * kx) * (1.0 - ky) + (g(x0, y1) * (1.0 - kx) + g(x1, y1) * kx) * ky) as u8;
            }
        }
    }
    o
}
/// as ply_pixel_buffer_rotate does it: about its middle, clockwise, on a picture as large as before
pub fn turned(p: &Pixmap, by: f64) -> Pixmap {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let (cx, cy) = ((w / 2) as f64, (h / 2) as f64);
    let (d, t) = (cx.hypot(cy), (-cy).atan2(-cx) - by);
    let (mut sx, mut sy) = (cx + d * t.cos(), cy + d * t.sin());
    let (dx, dy) = ((-by).cos(), (-by).sin());
    let s = p.data();
    let at = |x: i32, y: i32, c: usize| if x < 0 || y < 0 || x >= w || y >= h { 0.0 } else { s[((y * w + x) * 4) as usize + c] as f64 };
    let mut o = Pixmap::new(w as u32, h as u32).unwrap();
    for row in o.data_mut().chunks_exact_mut(w as usize * 4) {
        let (mut x, mut y) = (sx, sy);
        for q in row.chunks_exact_mut(4) {
            if x >= 0.0 && x <= w as f64 && y >= 0.0 && y <= h as f64 {
                let (i, j) = (x as i32, y as i32);
                let (kx, ky) = (x.fract(), y.fract());
                for (c, v) in q.iter_mut().enumerate() { *v = ((at(i, j, c) * (1.0 - kx) + at(i + 1, j, c) * kx) * (1.0 - ky) + (at(i, j + 1, c) * (1.0 - kx) + at(i + 1, j + 1, c) * kx) * ky) as u8; }
            }
            x += dx; y += dy;
        }
        sx -= dy; sy += dx;
    }
    o
}
fn tile(p: &Pixmap, w: u32, h: u32) -> Pixmap {
    let mut o = Pixmap::new(w, h).unwrap();
    let (pw, ph) = (p.width() as usize, p.height() as usize);
    for (i, d) in o.pixels_mut().iter_mut().enumerate() { let (x, y) = (i % w as usize, i / w as usize); *d = p.pixels()[y % ph * pw + x % pw]; }
    o
}
