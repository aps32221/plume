//! Numbers, lengths, percentages, angles and the math functions of css-values-4.
use super::token::{Tok, P};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Unit {
    Px,
    Em,
    Rem,
    Ex,
    Rex,
    Ch,
    Rch,
    Cap,
    Rcap,
    Ic,
    Ric,
    Lh,
    Rlh,
    Vw,
    Vh,
    Vmin,
    Vmax,
}

/// A specified `<length-percentage>`.
#[derive(Clone, PartialEq, Debug)]
pub enum Len {
    L(f32, Unit),
    Pct(f32),
    Calc(Rc<Calc>),
}
impl Len {
    pub const ZERO: Len = Len::L(0.0, Unit::Px);
    pub fn px(v: f32) -> Len {
        Len::L(v, Unit::Px)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Calc {
    Num(f32),
    Len(f32, Unit),
    Pct(f32),
    /// Degrees.
    Angle(f32),
    /// Seconds.
    Time(f32),
    Dppx(f32),
    Sum(Vec<Calc>),
    Mul(Box<Calc>, Box<Calc>),
    Div(Box<Calc>, Box<Calc>),
    Min(Vec<Calc>),
    Max(Vec<Calc>),
    Clamp(Box<[Calc; 3]>),
    Fun(MathFn, Vec<Calc>),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MathFn {
    RoundNearest,
    RoundUp,
    RoundDown,
    RoundZero,
    Mod,
    Rem,
    Abs,
    Sign,
    Hypot,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty {
    Num,
    Len,
    Angle,
    Time,
    Res,
}

/// Environment for turning specified lengths into pixels.
#[derive(Clone, Copy, Debug)]
pub struct LenCtx {
    pub em: f32,
    pub rem: f32,
    pub ex: f32,
    pub ch: f32,
    pub cap: f32,
    pub ic: f32,
    pub lh: f32,
    pub rlh: f32,
    pub vw: f32,
    pub vh: f32,
}
impl LenCtx {
    pub fn px(&self, v: f32, u: Unit) -> f32 {
        let r = v * match u {
            Unit::Px => 1.0,
            Unit::Em => self.em,
            Unit::Rem => self.rem,
            Unit::Ex => self.ex,
            Unit::Ch => self.ch,
            Unit::Cap => self.cap,
            Unit::Ic => self.ic,
            Unit::Rex | Unit::Rch => self.rem * 0.5,
            Unit::Rcap => self.rem * 0.7,
            Unit::Ric => self.rem,
            Unit::Lh => self.lh,
            Unit::Rlh => self.rlh,
            Unit::Vw => self.vw / 100.0,
            Unit::Vh => self.vh / 100.0,
            Unit::Vmin => self.vw.min(self.vh) / 100.0,
            Unit::Vmax => self.vw.max(self.vh) / 100.0,
        };
        if r.is_finite() {
            r.clamp(-3.3e7, 3.3e7)
        } else {
            0.0
        }
    }
}

/// A computed `<length-percentage>`.
#[derive(Clone, PartialEq, Debug)]
pub enum Lp {
    Lin { px: f32, pct: f32 },
    Tree(Rc<Calc>),
}
impl Lp {
    pub const ZERO: Lp = Lp::Lin { px: 0.0, pct: 0.0 };
    pub const fn px(px: f32) -> Lp {
        Lp::Lin { px, pct: 0.0 }
    }
    pub const fn pct(p: f32) -> Lp {
        Lp::Lin { px: 0.0, pct: p / 100.0 }
    }
    #[inline]
    pub fn resolve(&self, base: f32) -> f32 {
        match self {
            Lp::Lin { px, pct } => {
                if *pct == 0.0 {
                    *px
                } else {
                    px + pct * base
                }
            }
            Lp::Tree(c) => c.eval(&|l| l, base),
        }
    }
    pub fn has_pct(&self) -> bool {
        match self {
            Lp::Lin { pct, .. } => *pct != 0.0,
            Lp::Tree(c) => c.has_pct(),
        }
    }
    /// Resolve; `None` when it depends on an indefinite percentage basis.
    pub fn resolve_opt(&self, base: Option<f32>) -> Option<f32> {
        match base {
            Some(b) => Some(self.resolve(b)),
            None if self.has_pct() => None,
            None => Some(self.resolve(0.0)),
        }
    }
    pub fn is_zero(&self) -> bool {
        matches!(self, Lp::Lin { px, pct } if *px == 0.0 && *pct == 0.0)
    }
}

impl Len {
    pub fn compute(&self, c: &LenCtx) -> Lp {
        match self {
            Len::L(v, u) => Lp::px(c.px(*v, *u)),
            Len::Pct(p) => Lp::pct(*p),
            Len::Calc(t) => match t.linear(c) {
                Some((px, pct)) => Lp::Lin { px, pct },
                None => Lp::Tree(Rc::new(t.to_px(c))),
            },
        }
    }
    /// Compute a value where percentages were not allowed.
    pub fn compute_px(&self, c: &LenCtx) -> f32 {
        self.compute(c).resolve(0.0)
    }
}

fn round_to(f: MathFn, a: f32, b: f32) -> f32 {
    if b == 0.0 {
        return f32::NAN;
    }
    let (b, q) = (b.abs(), a / b.abs());
    let v = match f {
        MathFn::RoundUp => q.ceil(),
        MathFn::RoundDown => q.floor(),
        MathFn::RoundZero => q.trunc(),
        _ => (q + 0.5).floor(),
    };
    v * b
}

impl Calc {
    fn has_pct(&self) -> bool {
        match self {
            Calc::Pct(_) => true,
            Calc::Sum(v) | Calc::Min(v) | Calc::Max(v) | Calc::Fun(_, v) => v.iter().any(|c| c.has_pct()),
            Calc::Mul(a, b) | Calc::Div(a, b) => a.has_pct() || b.has_pct(),
            Calc::Clamp(v) => v.iter().any(|c| c.has_pct()),
            _ => false,
        }
    }
    /// Evaluate with absolute lengths mapped by `len` and percentages against `base`.
    fn eval(&self, len: &dyn Fn(f32) -> f32, base: f32) -> f32 {
        let r = self.eval_raw(&|v, _| len(v), base);
        if r.is_nan() {
            0.0
        } else {
            r.clamp(-3.3e7, 3.3e7)
        }
    }
    fn eval_raw(&self, len: &dyn Fn(f32, Unit) -> f32, base: f32) -> f32 {
        let e = |c: &Calc| c.eval_raw(len, base);
        match self {
            Calc::Num(v) | Calc::Angle(v) | Calc::Time(v) | Calc::Dppx(v) => *v,
            Calc::Len(v, u) => len(*v, *u),
            Calc::Pct(p) => p / 100.0 * base,
            Calc::Sum(v) => v.iter().map(e).sum(),
            Calc::Mul(a, b) => e(a) * e(b),
            Calc::Div(a, b) => e(a) / e(b),
            Calc::Min(v) => v.iter().map(e).fold(f32::INFINITY, |a, b| if a.is_nan() || b.is_nan() { f32::NAN } else { a.min(b) }),
            Calc::Max(v) => v.iter().map(e).fold(f32::NEG_INFINITY, |a, b| if a.is_nan() || b.is_nan() { f32::NAN } else { a.max(b) }),
            Calc::Clamp(v) => e(&v[1]).min(e(&v[2])).max(e(&v[0])),
            Calc::Fun(f, v) => match f {
                MathFn::Abs => e(&v[0]).abs(),
                MathFn::Sign => {
                    let x = e(&v[0]);
                    if x > 0.0 {
                        1.0
                    } else if x < 0.0 {
                        -1.0
                    } else {
                        x
                    }
                }
                MathFn::Hypot => v.iter().map(|c| e(c).powi(2)).sum::<f32>().sqrt(),
                MathFn::Mod => {
                    let (a, b) = (e(&v[0]), e(&v[1]));
                    a - b * (a / b).floor()
                }
                MathFn::Rem => e(&v[0]) % e(&v[1]),
                f => round_to(*f, e(&v[0]), e(&v[1])),
            },
        }
    }
    /// `px + pct%` when the expression is linear in the percentage basis.
    fn linear(&self, c: &LenCtx) -> Option<(f32, f32)> {
        if !self.has_pct() {
            let r = self.eval_raw(&|v, u| c.px(v, u), 0.0);
            return Some((if r.is_nan() { 0.0 } else { r.clamp(-3.3e7, 3.3e7) }, 0.0));
        }
        match self {
            Calc::Pct(p) => Some((0.0, p / 100.0)),
            Calc::Sum(v) => v.iter().try_fold((0.0, 0.0), |a, x| {
                let b = x.linear(c)?;
                Some((a.0 + b.0, a.1 + b.1))
            }),
            Calc::Mul(a, b) => {
                let (n, x) = if let Some(n) = a.as_num() { (n, b) } else { (b.as_num()?, a) };
                let v = x.linear(c)?;
                Some((v.0 * n, v.1 * n))
            }
            Calc::Div(a, b) => {
                let n = b.as_num()?;
                let v = a.linear(c)?;
                (n != 0.0).then_some((v.0 / n, v.1 / n))
            }
            _ => None,
        }
    }
    fn as_num(&self) -> Option<f32> {
        (self.ty() == Some(Ty::Num)).then(|| self.eval_raw(&|v, _| v, 0.0))
    }
    fn to_px(&self, c: &LenCtx) -> Calc {
        let m = |v: &Vec<Calc>| v.iter().map(|x| x.to_px(c)).collect();
        match self {
            Calc::Len(v, u) => Calc::Len(c.px(*v, *u), Unit::Px),
            Calc::Sum(v) => Calc::Sum(m(v)),
            Calc::Min(v) => Calc::Min(m(v)),
            Calc::Max(v) => Calc::Max(m(v)),
            Calc::Fun(f, v) => Calc::Fun(*f, m(v)),
            Calc::Mul(a, b) => Calc::Mul(Box::new(a.to_px(c)), Box::new(b.to_px(c))),
            Calc::Div(a, b) => Calc::Div(Box::new(a.to_px(c)), Box::new(b.to_px(c))),
            Calc::Clamp(v) => Calc::Clamp(Box::new([v[0].to_px(c), v[1].to_px(c), v[2].to_px(c)])),
            x => x.clone(),
        }
    }
    fn ty(&self) -> Option<Ty> {
        let same = |v: &[Calc]| {
            let t = v[0].ty()?;
            v.iter().all(|c| c.ty() == Some(t)).then_some(t)
        };
        match self {
            Calc::Num(_) => Some(Ty::Num),
            Calc::Len(..) | Calc::Pct(_) => Some(Ty::Len),
            Calc::Angle(_) => Some(Ty::Angle),
            Calc::Time(_) => Some(Ty::Time),
            Calc::Dppx(_) => Some(Ty::Res),
            Calc::Sum(v) | Calc::Min(v) | Calc::Max(v) => same(v),
            Calc::Clamp(v) => same(&v[..]),
            Calc::Mul(a, b) => match (a.ty()?, b.ty()?) {
                (Ty::Num, t) | (t, Ty::Num) => Some(t),
                _ => None,
            },
            Calc::Div(a, b) => match (a.ty()?, b.ty()?) {
                (t, Ty::Num) => Some(t),
                (a, b) if a == b => Some(Ty::Num),
                _ => None,
            },
            Calc::Fun(MathFn::Sign, v) => v[0].ty().map(|_| Ty::Num),
            Calc::Fun(_, v) => same(v),
        }
    }
}

fn unit(v: f32, u: &str) -> Option<Calc> {
    let l = |v, u| Some(Calc::Len(v, u));
    let mut buf = [0u8; 8];
    if u.len() > 8 {
        return None;
    }
    for (i, b) in u.bytes().enumerate() {
        buf[i] = b.to_ascii_lowercase();
    }
    match &buf[..u.len()] {
        b"px" => l(v, Unit::Px),
        b"em" => l(v, Unit::Em),
        b"rem" => l(v, Unit::Rem),
        b"ex" => l(v, Unit::Ex),
        b"rex" => l(v, Unit::Rex),
        b"ch" => l(v, Unit::Ch),
        b"rch" => l(v, Unit::Rch),
        b"cap" => l(v, Unit::Cap),
        b"rcap" => l(v, Unit::Rcap),
        b"ic" => l(v, Unit::Ic),
        b"ric" => l(v, Unit::Ric),
        b"lh" => l(v, Unit::Lh),
        b"rlh" => l(v, Unit::Rlh),
        b"vw" | b"svw" | b"lvw" | b"dvw" | b"vi" | b"svi" | b"lvi" | b"dvi" | b"cqw" | b"cqi" => l(v, Unit::Vw),
        b"vh" | b"svh" | b"lvh" | b"dvh" | b"vb" | b"svb" | b"lvb" | b"dvb" | b"cqh" | b"cqb" => l(v, Unit::Vh),
        b"vmin" | b"svmin" | b"lvmin" | b"dvmin" | b"cqmin" => l(v, Unit::Vmin),
        b"vmax" | b"svmax" | b"lvmax" | b"dvmax" | b"cqmax" => l(v, Unit::Vmax),
        b"in" => l(v * 96.0, Unit::Px),
        b"cm" => l(v * 96.0 / 2.54, Unit::Px),
        b"mm" => l(v * 96.0 / 25.4, Unit::Px),
        b"q" => l(v * 96.0 / 101.6, Unit::Px),
        b"pt" => l(v * 96.0 / 72.0, Unit::Px),
        b"pc" => l(v * 16.0, Unit::Px),
        b"deg" => Some(Calc::Angle(v)),
        b"grad" => Some(Calc::Angle(v * 0.9)),
        b"rad" => Some(Calc::Angle(v.to_degrees())),
        b"turn" => Some(Calc::Angle(v * 360.0)),
        b"s" => Some(Calc::Time(v)),
        b"ms" => Some(Calc::Time(v / 1000.0)),
        b"dppx" | b"x" => Some(Calc::Dppx(v)),
        b"dpi" => Some(Calc::Dppx(v / 96.0)),
        b"dpcm" => Some(Calc::Dppx(v * 2.54 / 96.0)),
        _ => None,
    }
}

fn sum(p: &mut P) -> Option<Calc> {
    let mut v = vec![product(p)?];
    loop {
        // '+' and '-' must be surrounded by whitespace.
        p.skip_ws();
        let had_ws = p.i > 0 && p.t[p.i - 1].t == Tok::Ws;
        let neg = match p.raw_peek() {
            Some(Tok::Delim('+')) => false,
            Some(Tok::Delim('-')) => true,
            _ => break,
        };
        p.i += 1;
        if !had_ws || p.raw_peek() != Some(&Tok::Ws) {
            return None;
        }
        let x = product(p)?;
        v.push(if neg { Calc::Mul(Box::new(Calc::Num(-1.0)), Box::new(x)) } else { x });
    }
    Some(if v.len() == 1 { v.pop().unwrap() } else { Calc::Sum(v) })
}
fn product(p: &mut P) -> Option<Calc> {
    let mut a = atom(p)?;
    loop {
        if p.delim('*') {
            a = Calc::Mul(Box::new(a), Box::new(atom(p)?));
        } else if p.delim('/') {
            a = Calc::Div(Box::new(a), Box::new(atom(p)?));
        } else {
            return Some(a);
        }
    }
}
fn atom(p: &mut P) -> Option<Calc> {
    let c = match p.peek()? {
        Tok::Num(v, _) => Calc::Num(*v),
        Tok::Pct(v) => Calc::Pct(*v),
        Tok::Dim(v, u, _) => unit(*v, u)?,
        Tok::Ident(s) => Calc::Num(match &*s.to_ascii_lowercase() {
            "pi" => std::f32::consts::PI,
            "e" => std::f32::consts::E,
            "infinity" => f32::INFINITY,
            "-infinity" => f32::NEG_INFINITY,
            "nan" => f32::NAN,
            _ => return None,
        }),
        Tok::OpenParen => {
            p.i += 1;
            let mut b = p.block();
            let c = sum(&mut b)?;
            return b.done().then_some(c);
        }
        Tok::Function(_) => return math(p),
        _ => return None,
    };
    p.i += 1;
    Some(c)
}

/// Parse a math function. Fails (without a guaranteed cursor position) on anything else.
fn math(p: &mut P) -> Option<Calc> {
    let (name, mut a) = p.any_func()?;
    let args = |a: &mut P| -> Option<Vec<Calc>> {
        a.split_commas()
            .iter_mut()
            .map(|x| {
                let c = sum(x)?;
                x.done().then_some(c)
            })
            .collect()
    };
    let c = match &*name {
        "calc" | "-webkit-calc" | "-moz-calc" => {
            let c = sum(&mut a)?;
            if !a.done() {
                return None;
            }
            c
        }
        "min" => Calc::Min(args(&mut a)?),
        "max" => Calc::Max(args(&mut a)?),
        "clamp" => {
            let mut parts = a.split_commas();
            if parts.len() != 3 {
                return None;
            }
            let mut v = vec![];
            for (i, x) in parts.iter_mut().enumerate() {
                if i != 1 && x.kw("none") && x.done() {
                    v.push(None);
                } else {
                    let c = sum(x)?;
                    if !x.done() {
                        return None;
                    }
                    v.push(Some(c));
                }
            }
            let (hi, mid, lo) = (v.pop()?, v.pop()??, v.pop()?);
            match (lo, hi) {
                (Some(l), Some(h)) => Calc::Clamp(Box::new([l, mid, h])),
                (Some(l), None) => Calc::Max(vec![l, mid]),
                (None, Some(h)) => Calc::Min(vec![mid, h]),
                (None, None) => mid,
            }
        }
        "round" => {
            let mut f = MathFn::RoundNearest;
            for (k, m) in [("nearest", MathFn::RoundNearest), ("up", MathFn::RoundUp), ("down", MathFn::RoundDown), ("to-zero", MathFn::RoundZero)] {
                if a.kw(k) {
                    f = m;
                    if !a.comma() {
                        return None;
                    }
                    break;
                }
            }
            let mut v = args(&mut a)?;
            if v.len() == 1 && v[0].ty()? == Ty::Num {
                v.push(Calc::Num(1.0));
            }
            if v.len() != 2 {
                return None;
            }
            Calc::Fun(f, v)
        }
        "mod" | "rem" => {
            let v = args(&mut a)?;
            if v.len() != 2 {
                return None;
            }
            Calc::Fun(if name == "mod" { MathFn::Mod } else { MathFn::Rem }, v)
        }
        "abs" | "sign" => {
            let v = args(&mut a)?;
            if v.len() != 1 {
                return None;
            }
            Calc::Fun(if name == "abs" { MathFn::Abs } else { MathFn::Sign }, v)
        }
        "hypot" => Calc::Fun(MathFn::Hypot, args(&mut a)?),
        "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sqrt" | "exp" | "atan2" | "pow" | "log" => {
            let v = args(&mut a)?;
            let val = |c: &Calc, angle: bool| -> Option<f32> {
                match c.ty()? {
                    Ty::Num => Some(c.eval_raw(&|v, _| v, 0.0)),
                    Ty::Angle if angle => Some(c.eval_raw(&|v, _| v, 0.0).to_radians()),
                    _ => None,
                }
            };
            let x = val(v.first()?, matches!(&*name, "sin" | "cos" | "tan"));
            let r = match (&*name, v.len()) {
                ("sin", 1) => x?.sin(),
                ("cos", 1) => x?.cos(),
                ("tan", 1) => x?.tan(),
                ("asin", 1) => return Some(Calc::Angle(x?.asin().to_degrees())),
                ("acos", 1) => return Some(Calc::Angle(x?.acos().to_degrees())),
                ("atan", 1) => return Some(Calc::Angle(x?.atan().to_degrees())),
                ("sqrt", 1) => x?.sqrt(),
                ("exp", 1) => x?.exp(),
                ("log", 1) => x?.ln(),
                ("log", 2) => x?.log(val(&v[1], false)?),
                ("pow", 2) => x?.powf(val(&v[1], false)?),
                ("atan2", 2) => {
                    if v[0].ty()? != v[1].ty()? {
                        return None;
                    }
                    let f = |c: &Calc| c.eval_raw(&|v, u| if u == Unit::Px { v } else { v * 16.0 }, 0.0);
                    return Some(Calc::Angle(f(&v[0]).atan2(f(&v[1])).to_degrees()));
                }
                _ => return None,
            };
            Calc::Num(if r.abs() < 1e-7 { 0.0 } else { r })
        }
        _ => return None,
    };
    c.ty()?;
    Some(c)
}

fn typed(p: &mut P, ty: Ty) -> Option<Calc> {
    p.try_(|p| {
        let c = match p.peek()? {
            Tok::Function(_) => math(p)?,
            Tok::Num(..) | Tok::Pct(_) | Tok::Dim(..) => atom(p)?,
            _ => return None,
        };
        (c.ty()? == ty).then_some(c)
    })
}

pub fn parse_number(p: &mut P) -> Option<f32> {
    if let Some(Tok::Num(v, _)) = p.peek() {
        p.i += 1;
        return Some(*v);
    }
    typed(p, Ty::Num).map(|c| c.eval(&|l| l, 0.0))
}
pub fn parse_angle(p: &mut P) -> Option<f32> {
    typed(p, Ty::Angle).map(|c| c.eval(&|l| l, 0.0))
}
/// Angle where a unitless zero is also accepted (transforms, gradients).
pub fn parse_angle0(p: &mut P) -> Option<f32> {
    if let Some(Tok::Num(0.0, _)) = p.peek() {
        p.i += 1;
        return Some(0.0);
    }
    parse_angle(p)
}
pub fn parse_time(p: &mut P) -> Option<f32> {
    typed(p, Ty::Time).map(|c| c.eval(&|l| l, 0.0))
}
pub fn parse_resolution(p: &mut P) -> Option<f32> {
    typed(p, Ty::Res).map(|c| c.eval(&|l| l, 0.0))
}

/// `<length-percentage>`; a unitless `0` is a length.
pub fn parse_lp(p: &mut P) -> Option<Len> {
    match p.peek()? {
        Tok::Num(0.0, _) => {
            p.i += 1;
            Some(Len::ZERO)
        }
        Tok::Pct(v) => {
            p.i += 1;
            Some(Len::Pct(*v))
        }
        Tok::Dim(v, u, _) => match unit(*v, u)? {
            Calc::Len(v, u) => {
                p.i += 1;
                Some(Len::L(v, u))
            }
            _ => None,
        },
        Tok::Function(_) => typed(p, Ty::Len).map(|c| Len::Calc(Rc::new(c))),
        _ => None,
    }
}
pub fn parse_length(p: &mut P) -> Option<Len> {
    p.try_(|p| {
        let l = parse_lp(p)?;
        match &l {
            Len::Pct(_) => None,
            Len::Calc(c) if c.has_pct() => None,
            _ => Some(l),
        }
    })
}
fn negative(l: &Len) -> bool {
    matches!(l, Len::L(v, _) | Len::Pct(v) if *v < 0.0)
}
pub fn parse_lp_nonneg(p: &mut P) -> Option<Len> {
    p.try_(|p| parse_lp(p).filter(|l| !negative(l)))
}
pub fn parse_length_nonneg(p: &mut P) -> Option<Len> {
    p.try_(|p| parse_length(p).filter(|l| !negative(l)))
}
