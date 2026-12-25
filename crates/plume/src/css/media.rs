//! Media queries level 4, evaluated straight from the prelude text.
use super::token::{tokenize, Tok, P};
use super::values::{parse_length, parse_number, parse_resolution, LenCtx};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaEnv {
    pub width: f32,
    pub height: f32,
    pub dppx: f32,
    pub dark: bool,
}
impl MediaEnv {
    fn len(&self) -> LenCtx {
        LenCtx { em: 16.0, rem: 16.0, ex: 8.0, ch: 8.0, cap: 11.0, ic: 16.0, lh: 18.0, rlh: 18.0, vw: self.width, vh: self.height }
    }
}

pub fn matches(q: &str, env: &MediaEnv) -> bool {
    let toks = tokenize(q);
    let mut p = P::new(&toks, q);
    if p.done() {
        return true;
    }
    p.split_commas().iter_mut().any(|q| query(q, env) == Some(true))
}

/// `None` = unknown / invalid, which never matches (and survives `not`).
fn query(p: &mut P, env: &MediaEnv) -> Option<bool> {
    let mut neg = false;
    let mark = p.i;
    if p.kw("not") {
        neg = true;
    } else {
        p.kw("only");
    }
    if let Some(ty) = p.ident() {
        let ok = match &*ty.to_ascii_lowercase() {
            "all" | "screen" => true,
            "and" | "or" | "not" | "only" | "layer" => return None,
            _ => false,
        };
        let mut r = Some(ok);
        while p.kw("and") {
            let not = p.kw("not");
            let x = in_parens(p, env).map(|x| x != not);
            r = and(r, x);
            if x.is_none() && !matches!(r, Some(false)) {
                r = None;
            }
        }
        if !p.done() {
            return None;
        }
        return r.map(|x| x != neg);
    }
    p.i = mark;
    let r = condition(p, env);
    if p.done() {
        r
    } else {
        None
    }
}
fn and(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}
fn condition(p: &mut P, env: &MediaEnv) -> Option<bool> {
    if p.kw("not") {
        return in_parens(p, env).map(|x| !x);
    }
    let mut r = in_parens(p, env);
    let is_and = matches!(p.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case("and"));
    let word = if is_and { "and" } else { "or" };
    while p.kw(word) {
        let x = in_parens(p, env);
        r = if is_and { and(r, x) } else { and(r.map(|v| !v), x.map(|v| !v)).map(|v| !v) };
    }
    r
}
fn in_parens(p: &mut P, env: &MediaEnv) -> Option<bool> {
    match p.next()? {
        Tok::OpenParen => {
            let mut b = p.block();
            match b.peek()? {
                Tok::OpenParen | Tok::Function(_) => {
                    let r = condition(&mut b.clone(), env);
                    if r.is_some() {
                        return r;
                    }
                    feature(&mut b, env)
                }
                Tok::Ident(s) if s.eq_ignore_ascii_case("not") => condition(&mut b, env),
                _ => feature(&mut b, env),
            }
        }
        Tok::Function(_) => {
            p.block();
            None
        }
        _ => None,
    }
}

enum Val {
    N(f32),
    Id(String),
}

fn value(p: &mut P, env: &MediaEnv) -> Option<Val> {
    if let Some(l) = p.try_(|p| {
        if matches!(p.peek(), Some(Tok::Num(..))) {
            return None;
        }
        parse_length(p)
    }) {
        return Some(Val::N(l.compute_px(&env.len())));
    }
    if let Some(r) = p.try_(parse_resolution) {
        return Some(Val::N(r));
    }
    if let Some(n) = p.try_(parse_number) {
        if p.delim('/') {
            let d = parse_number(p)?;
            return Some(Val::N(if d == 0.0 { f32::INFINITY } else { n / d }));
        }
        return Some(Val::N(n));
    }
    p.ident().map(|s| Val::Id(s.to_ascii_lowercase()))
}
fn numeric(name: &str, env: &MediaEnv) -> Option<f32> {
    Some(match name {
        "width" | "device-width" => env.width,
        "height" | "device-height" => env.height,
        "aspect-ratio" | "device-aspect-ratio" => env.width / env.height,
        "resolution" | "-webkit-device-pixel-ratio" => env.dppx,
        "color" => 8.0,
        "color-index" | "monochrome" | "grid" => 0.0,
        "-webkit-transform-3d" => 1.0,
        _ => return None,
    })
}
fn keyword(name: &str, env: &MediaEnv) -> Option<&'static str> {
    Some(match name {
        "orientation" => {
            if env.height >= env.width {
                "portrait"
            } else {
                "landscape"
            }
        }
        "hover" | "any-hover" => "hover",
        "pointer" | "any-pointer" => "fine",
        "prefers-color-scheme" => {
            if env.dark {
                "dark"
            } else {
                "light"
            }
        }
        // Animations are not run, so say so.
        "prefers-reduced-motion" => "reduce",
        "prefers-contrast" | "prefers-reduced-transparency" | "prefers-reduced-data" => "no-preference",
        "forced-colors" | "inverted-colors" => "none",
        "display-mode" => "browser",
        "update" => "fast",
        "scripting" => "enabled",
        "scan" => "progressive",
        "overflow-block" | "overflow-inline" => "scroll",
        "color-gamut" => "srgb",
        "dynamic-range" | "video-dynamic-range" => "standard",
        _ => return None,
    })
}
fn cmp(op: &str, a: f32, b: f32) -> bool {
    let eq = (a - b).abs() < 1e-4 * b.abs().max(1.0);
    match op {
        "<" => a < b && !eq,
        "<=" => a < b || eq,
        ">" => a > b && !eq,
        ">=" => a > b || eq,
        _ => eq,
    }
}
fn op(p: &mut P) -> Option<&'static str> {
    let c = match p.next()? {
        Tok::Delim(c @ ('<' | '>' | '=')) => *c,
        _ => return None,
    };
    let eq = c != '=' && p.raw_peek() == Some(&Tok::Delim('=')) && {
        p.i += 1;
        true
    };
    Some(match (c, eq) {
        ('<', false) => "<",
        ('<', true) => "<=",
        ('>', false) => ">",
        ('>', true) => ">=",
        _ => "=",
    })
}
fn feature(p: &mut P, env: &MediaEnv) -> Option<bool> {
    // `value op name [op value]`
    let r = p.try_(|p| {
        let Val::N(a) = value(p, env)? else { return None };
        let o1 = op(p)?;
        let x = numeric(&p.ident()?.to_ascii_lowercase(), env)?;
        let mut ok = cmp(o1, a, x);
        if !p.done() {
            let o2 = op(p)?;
            if o1.as_bytes()[0] != o2.as_bytes()[0] || o1 == "=" {
                return None;
            }
            let Val::N(b) = value(p, env)? else { return None };
            ok &= cmp(o2, x, b);
        }
        p.done().then_some(ok)
    });
    if r.is_some() {
        return r;
    }
    let name = p.ident()?.to_ascii_lowercase();
    if p.done() {
        if let Some(n) = numeric(&name, env) {
            return Some(n != 0.0);
        }
        return keyword(&name, env).map(|k| !matches!(k, "none" | "no-preference"));
    }
    if p.peek() == Some(&Tok::Colon) {
        p.i += 1;
        let v = value(p, env)?;
        if !p.done() {
            return None;
        }
        return match v {
            Val::N(v) => {
                for (pre, o) in [("min-", ">="), ("max-", "<=")] {
                    if let Some(n) = name.strip_prefix(pre) {
                        return Some(cmp(o, numeric(n, env)?, v));
                    }
                }
                match &*name {
                    "-webkit-min-device-pixel-ratio" => return Some(env.dppx >= v),
                    "-webkit-max-device-pixel-ratio" => return Some(env.dppx <= v),
                    _ => {}
                }
                Some(cmp("=", numeric(&name, env)?, v))
            }
            Val::Id(v) => {
                let k = keyword(&name, env)?;
                if name == "color-gamut" {
                    return Some(v == "srgb");
                }
                Some(k == v)
            }
        };
    }
    let o = op(p)?;
    let Val::N(v) = value(p, env)? else { return None };
    p.done().then(|| numeric(&name, env).map(|x| cmp(o, x, v)))?
}
