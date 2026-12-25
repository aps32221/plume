//! Stylesheet parsing: rules, nesting, conditional groups, layers, `@font-face`, `@import`.
use super::media::{self, MediaEnv};
use super::props::*;
use super::selector::{self, Nest, Selector};
use super::token::{tokenize, Tok, P};
use crate::atom::Atom;
use std::rc::Rc;

#[derive(Debug, Default)]
pub struct DeclBlock {
    pub normal: Vec<Decl>,
    pub important: Vec<Decl>,
}
#[derive(Debug, Clone)]
pub struct StyleRule {
    pub selectors: Rc<[Selector]>,
    pub decls: Rc<DeclBlock>,
}
#[derive(Debug, Clone)]
pub struct FontFace {
    pub family: Atom,
    pub sources: Vec<FontSrc>,
    pub weight: (u16, u16),
    pub style: FontStyle,
    pub ranges: Vec<(u32, u32)>,
}
#[derive(Debug, Clone)]
pub enum FontSrc {
    Url(Rc<str>),
    Local(String),
}
#[derive(Debug)]
pub enum Rule {
    Style(StyleRule),
    Media(String, Vec<Rule>),
    Layer(Vec<Atom>, Vec<Rule>),
    LayerOrder(Vec<Vec<Atom>>),
    FontFace(FontFace),
    Import { url: Rc<str>, media: String, layer: Option<Vec<Atom>> },
    /// name, and the declarations of the last (`to`/`100%`) keyframe
    Keyframes(Atom, Rc<DeclBlock>),
}

#[derive(Debug, Default)]
pub struct Sheet {
    pub rules: Vec<Rule>,
}

pub fn parse_sheet(src: &str, base: Option<url::Url>) -> Sheet {
    let toks = tokenize(src);
    let mut p = P::new(&toks, src);
    Sheet { rules: with_base(base, || rules(&mut p, &None, true)) }
}

/// Parse a `style` attribute.
pub fn parse_inline(src: &str, base: Option<url::Url>) -> DeclBlock {
    let toks = tokenize(src);
    let mut p = P::new(&toks, src);
    let mut b = DeclBlock::default();
    with_base(base, || block_contents(&mut p, &mut b, &None, &mut vec![], false));
    b
}

/// A rule list (stylesheet or conditional-group body).
fn rules(p: &mut P, nest: &Nest, top: bool) -> Vec<Rule> {
    let mut out = vec![];
    let mut imports_ok = top;
    loop {
        match p.peek() {
            None => break,
            Some(Tok::Cdo | Tok::Cdc) if top => {
                p.i += 1;
            }
            Some(Tok::At(name)) => {
                p.i += 1;
                let name = name.to_ascii_lowercase();
                if !matches!(&*name, "import" | "charset" | "layer") {
                    imports_ok = false;
                }
                at_rule(&name, p, nest, &mut out, imports_ok);
            }
            Some(_) => {
                imports_ok = false;
                qualified(p, nest, &mut out, top);
            }
        }
    }
    out
}

/// Tokens up to `{` (or `;` when `semi`), then the block if there is one.
fn prelude<'a, 't>(p: &mut P<'a, 't>, semi: bool) -> (P<'a, 't>, Option<P<'a, 't>>) {
    p.skip_ws();
    let s = p.i;
    loop {
        match p.raw_peek() {
            None => return (P { t: &p.t[s..], i: 0, src: p.src }, None),
            Some(Tok::OpenCurly) => {
                let pre = P { t: &p.t[s..p.i], i: 0, src: p.src };
                p.i += 1;
                return (pre, Some(p.block()));
            }
            Some(Tok::Semi) if semi => {
                let pre = P { t: &p.t[s..p.i], i: 0, src: p.src };
                p.i += 1;
                return (pre, None);
            }
            Some(Tok::OpenParen | Tok::OpenSq | Tok::Function(_)) => {
                p.i += 1;
                p.block();
            }
            _ => p.i += 1,
        }
    }
}

fn qualified(p: &mut P, nest: &Nest, out: &mut Vec<Rule>, _top: bool) {
    let (mut pre, body) = prelude(p, false);
    let Some(mut body) = body else { return };
    let Some(sels) = selector::parse_list(&mut pre, nest) else { return };
    style_body(sels, &mut body, out);
}
fn style_body(sels: Vec<Selector>, body: &mut P, out: &mut Vec<Rule>) {
    let selectors: Rc<[Selector]> = sels.into();
    let mut b = DeclBlock::default();
    let mut nested = vec![];
    block_contents(body, &mut b, &Some(selectors.clone()), &mut nested, true);
    out.push(Rule::Style(StyleRule { selectors, decls: Rc::new(b) }));
    out.extend(nested);
}

/// Declarations mixed with nested rules.
fn block_contents(p: &mut P, b: &mut DeclBlock, nest: &Nest, nested: &mut Vec<Rule>, allow_nested: bool) {
    loop {
        match p.peek() {
            None => return,
            Some(Tok::Semi) => p.i += 1,
            Some(Tok::At(name)) if allow_nested => {
                p.i += 1;
                let name = name.to_ascii_lowercase();
                at_rule(&name, p, nest, nested, false);
            }
            Some(_) => {
                let s = p.i;
                // Find the end of the declaration: top-level ';', or '{' which makes it a rule.
                let custom = matches!(p.raw_peek(), Some(Tok::Ident(n)) if n.starts_with("--"));
                let mut e;
                let mut curly = false;
                {
                    let mut q = p.clone();
                    loop {
                        e = q.i;
                        match q.raw_peek() {
                            None | Some(Tok::Semi) => break,
                            Some(Tok::OpenCurly) if !custom && allow_nested => {
                                curly = true;
                                break;
                            }
                            Some(Tok::OpenCurly | Tok::OpenParen | Tok::OpenSq | Tok::Function(_)) => {
                                q.i += 1;
                                q.block();
                            }
                            _ => q.i += 1,
                        }
                    }
                }
                if curly {
                    let (mut pre, body) = prelude(p, false);
                    if let (Some(mut body), Some(sels)) = (body, selector::parse_list(&mut pre, nest)) {
                        style_body(sels, &mut body, nested);
                    }
                    continue;
                }
                let mut d = P { t: &p.t[s..e], i: 0, src: p.src };
                p.i = e;
                declaration(&mut d, b);
            }
        }
    }
}

fn declaration(d: &mut P, b: &mut DeclBlock) {
    let Some(name) = d.ident() else { return };
    if d.next() != Some(&Tok::Colon) {
        return;
    }
    d.skip_ws();
    // Strip a trailing `!important`.
    let mut end = d.t.len();
    let ws = |t: &[super::token::Token], e: usize| e > 0 && t[e - 1].t == Tok::Ws;
    while end > d.i && ws(d.t, end) {
        end -= 1;
    }
    let mut important = false;
    if end > d.i && matches!(&d.t[end - 1].t, Tok::Ident(s) if s.eq_ignore_ascii_case("important")) {
        let mut k = end - 1;
        while k > d.i && ws(d.t, k) {
            k -= 1;
        }
        if k > d.i && d.t[k - 1].t == Tok::Delim('!') {
            important = true;
            end = k - 1;
            while end > d.i && ws(d.t, end) {
                end -= 1;
            }
        }
    }
    let mut v = P { t: &d.t[d.i.min(end)..end], i: 0, src: d.src };
    if v.done() && !name.starts_with("--") {
        return;
    }
    if v.t.iter().any(|t| matches!(t.t, Tok::BadStr | Tok::BadUrl | Tok::Delim('!'))) {
        return;
    }
    parse_decl(name, &mut v, if important { &mut b.important } else { &mut b.normal });
}

fn layer_name(p: &mut P) -> Option<Vec<Atom>> {
    let mut v = vec![Atom::new(p.ident()?)];
    while p.raw_peek() == Some(&Tok::Delim('.')) {
        p.i += 1;
        let Some(Tok::Ident(s)) = p.raw_next() else { return None };
        v.push(Atom::new(s));
    }
    Some(v)
}

fn at_rule(name: &str, p: &mut P, nest: &Nest, out: &mut Vec<Rule>, imports_ok: bool) {
    let (mut pre, body) = prelude(p, true);
    // Inside a style rule, the body of a conditional group holds declarations too.
    let group = |mut body: P| -> Vec<Rule> {
        if let Some(n) = nest {
            let mut v = vec![];
            style_body_nested(n, &mut body, &mut v);
            v
        } else {
            rules(&mut body, nest, false)
        }
    };
    match (name, body) {
        ("import", None) if imports_ok => {
            let url = match pre.peek() {
                Some(Tok::Str(s)) => {
                    pre.i += 1;
                    resolve_url(s)
                }
                _ => match parse_url(&mut pre) {
                    Some(u) => u,
                    None => return,
                },
            };
            let mut layer = None;
            if pre.kw("layer") {
                layer = Some(vec![Atom::new("")]);
            } else if let Some(mut a) = pre.func("layer") {
                layer = layer_name(&mut a);
            }
            if let Some(mut a) = pre.func("supports") {
                if !(supports(&mut a.clone()) || supports_decl(&mut a)) {
                    return;
                }
            }
            out.push(Rule::Import { url, media: pre.text().to_owned(), layer });
        }
        ("media", Some(b)) => out.push(Rule::Media(pre.text().to_owned(), group(b))),
        ("supports", Some(b)) => {
            if supports(&mut pre) {
                out.extend(group(b));
            }
        }
        ("layer", None) => {
            let v: Vec<_> = pre.split_commas().iter_mut().filter_map(layer_name).collect();
            out.push(Rule::LayerOrder(v));
        }
        ("layer", Some(b)) => {
            let n = layer_name(&mut pre).unwrap_or_else(|| {
                thread_local!(static ANON: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
                let i = ANON.with(|a| a.replace(a.get() + 1));
                vec![Atom::new(&format!(" anon{i}"))]
            });
            out.push(Rule::Layer(n, group(b)));
        }
        ("scope", Some(b)) if pre.done() => out.extend(group(b)),
        ("font-face", Some(mut b)) => {
            if let Some(f) = font_face(&mut b) {
                out.push(Rule::FontFace(f));
            }
        }
        ("keyframes" | "-webkit-keyframes", Some(mut b)) => {
            let n = match pre.next() {
                Some(Tok::Ident(s) | Tok::Str(s)) => Atom::new(s),
                _ => return,
            };
            let mut last = DeclBlock::default();
            while !b.done() {
                let (mut sel, body) = prelude(&mut b, false);
                let Some(mut body) = body else { break };
                let is_to = sel.split_commas().iter_mut().any(|q| q.kw("to") || q.peek() == Some(&Tok::Pct(100.0)));
                if is_to {
                    block_contents(&mut body, &mut last, &None, &mut vec![], false);
                }
            }
            out.push(Rule::Keyframes(n, Rc::new(last)));
        }
        _ => {}
    }
}
fn style_body_nested(n: &Rc<[Selector]>, body: &mut P, out: &mut Vec<Rule>) {
    let mut b = DeclBlock::default();
    let mut nested = vec![];
    block_contents(body, &mut b, &Some(n.clone()), &mut nested, true);
    if !b.normal.is_empty() || !b.important.is_empty() {
        out.push(Rule::Style(StyleRule { selectors: n.clone(), decls: Rc::new(b) }));
    }
    out.extend(nested);
}

fn supports_decl(p: &mut P) -> bool {
    let Some(name) = p.ident() else { return false };
    if p.next() != Some(&Tok::Colon) {
        return false;
    }
    let mut v = P { t: &p.t[p.i..], i: 0, src: p.src };
    !v.done() && parse_decl(name, &mut v, &mut vec![])
}
/// `@supports` condition.
pub fn supports(p: &mut P) -> bool {
    fn unit(p: &mut P) -> bool {
        match p.next() {
            Some(Tok::OpenParen) => {
                let b = p.block();
                supports_decl(&mut b.clone()) || {
                    let mut c = b.clone();
                    matches!(c.peek(), Some(Tok::OpenParen | Tok::Function(_))) && supports(&mut c)
                        || matches!(c.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case("not")) && supports(&mut c)
                }
            }
            Some(Tok::Function(f)) => {
                let mut b = p.block();
                f.eq_ignore_ascii_case("selector") && selector::parse_list(&mut b, &None).is_some()
            }
            _ => false,
        }
    }
    if p.kw("not") {
        return !unit(p);
    }
    let mut r = unit(p);
    loop {
        if p.kw("and") {
            r &= unit(p);
        } else if p.kw("or") {
            r |= unit(p);
        } else {
            return r;
        }
    }
}

fn font_face(p: &mut P) -> Option<FontFace> {
    let mut f = FontFace { family: Atom::new(""), sources: vec![], weight: (400, 400), style: FontStyle::Normal, ranges: vec![] };
    while !p.done() {
        if p.peek() == Some(&Tok::Semi) {
            p.i += 1;
            continue;
        }
        let s = p.i;
        while !matches!(p.raw_peek(), None | Some(Tok::Semi)) {
            if matches!(p.raw_next(), Some(Tok::Function(_) | Tok::OpenParen)) {
                p.block();
            }
        }
        let mut d = P { t: &p.t[s..p.i], i: 0, src: p.src };
        let Some(name) = d.ident() else { continue };
        if d.next() != Some(&Tok::Colon) {
            continue;
        }
        match &*name.to_ascii_lowercase() {
            "font-family" => {
                if let Some(Family::Named(a)) = font_family(&mut d).and_then(|v| v.first().cloned()) {
                    f.family = a;
                }
            }
            "src" => {
                f.sources.clear();
                for mut q in d.split_commas() {
                    if let Some(mut a) = q.func("local") {
                        let n = match a.next() {
                            Some(Tok::Str(s)) => s.to_string(),
                            Some(Tok::Ident(_)) => a.text().to_owned(),
                            _ => continue,
                        };
                        f.sources.push(FontSrc::Local(n));
                    } else if let Some(u) = parse_url(&mut q) {
                        let ok = match q.func("format") {
                            Some(mut a) => match a.next() {
                                Some(Tok::Str(s) | Tok::Ident(s)) => {
                                    let s = s.to_ascii_lowercase();
                                    ["woff2", "woff", "truetype", "opentype", "collection"].iter().any(|k| s.starts_with(k))
                                }
                                _ => false,
                            },
                            None => true,
                        };
                        if ok {
                            f.sources.push(FontSrc::Url(u));
                        }
                    }
                }
            }
            "font-weight" => {
                if let Some(WeightSpec::Abs(a)) = font_weight(&mut d) {
                    let b = match font_weight(&mut d) {
                        Some(WeightSpec::Abs(b)) => b,
                        _ => a,
                    };
                    f.weight = (a.min(b), a.max(b));
                }
            }
            "font-style" => {
                if let Some(s) = font_style(&mut d) {
                    f.style = s;
                }
            }
            "unicode-range" => {
                for part in d.text().split(',') {
                    let Some(r) = part.trim().get(2..) else { continue };
                    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
                    let v = match r.split_once('-') {
                        Some((a, b)) => hex(a).zip(hex(b)),
                        None => hex(&r.replace('?', "0")).zip(hex(&r.replace('?', "F"))),
                    };
                    f.ranges.extend(v);
                }
            }
            _ => {}
        }
    }
    (!f.family.is_empty() && !f.sources.is_empty()).then_some(f)
}

pub fn media_matches(q: &str, env: &MediaEnv) -> bool {
    media::matches(q, env)
}
