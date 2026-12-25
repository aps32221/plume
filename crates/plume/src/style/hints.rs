//! Presentational attributes (`width`, `bgcolor`, `align`, ...) mapped to declarations.
use crate::atom::t;
use crate::css::color::{parse_legacy, Color, Rgba};
use crate::css::props::*;
use crate::css::sheet::DeclBlock;
use crate::css::values::Len;
use crate::dom::*;
use std::rc::Rc;

/// "Rules for parsing dimension values": number, optionally a percentage.
pub fn dimension(s: &str) -> Option<Len> {
    let s = s.trim_start();
    let s = s.strip_prefix('+').unwrap_or(s);
    let e = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if e == 0 {
        return None;
    }
    let mut end = e;
    if s[e..].starts_with('.') {
        end = e + 1 + s[e + 1..].find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len() - e - 1);
    }
    let v: f32 = s[..end].trim_end_matches('.').parse().ok()?;
    Some(if s[end..].starts_with('%') { Len::Pct(v) } else { Len::px(v) })
}
pub fn int(s: &str) -> Option<i32> {
    let s = s.trim_start();
    let neg = s.starts_with('-');
    let s = s.strip_prefix(['-', '+']).unwrap_or(s);
    let e = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s[..e].parse::<i32>().ok().map(|v| if neg { -v } else { v })
}

/// Declarations from attributes, with a key identifying them for sharing.
pub fn presentational(doc: &Document, n: NodeId, e: &Element, base: Option<&url::Url>) -> Option<(Vec<u64>, DeclBlock)> {
    if e.ns == Ns::Svg {
        return svg(e);
    }
    if e.ns != Ns::Html {
        return None;
    }
    let cell = matches!(e.name, t::td | t::th);
    if e.attrs.is_empty() && !cell {
        return None;
    }
    let mut v: Vec<Decl> = vec![];
    let attr = |a| e.attr(a);
    let color = |a| e.attr(a).and_then(parse_legacy).map(Color::Rgba);
    let dim = |a| e.attr(a).and_then(dimension);
    let size = |l: Len| Size::Lp(l);
    let nz = |l: &Len| !matches!(l, Len::L(v, _) | Len::Pct(v) if *v == 0.0);
    let width = |v: &mut Vec<Decl>| {
        if let Some(l) = dim(t::width) {
            v.push(Decl::Width(size(l)));
        }
    };
    let height = |v: &mut Vec<Decl>| {
        if let Some(l) = dim(t::height) {
            v.push(Decl::Height(size(l)));
        }
    };
    let bg = |v: &mut Vec<Decl>| {
        if let Some(c) = color(t::bgcolor) {
            v.push(Decl::BackgroundColor(c));
        }
        if let Some(u) = attr(t::background).filter(|s| !s.is_empty()) {
            let u = with_base(base.cloned(), || resolve_url(u.trim()));
            v.push(Decl::BackgroundImage(Rc::new([Image::Url(u)])));
        }
    };
    let align_block = |v: &mut Vec<Decl>| {
        if let Some(a) = attr(t::align) {
            let a = match &*a.to_ascii_lowercase() {
                "center" | "middle" => TextAlign::WebkitCenter,
                "left" => TextAlign::WebkitLeft,
                "right" => TextAlign::WebkitRight,
                "justify" => TextAlign::Justify,
                _ => return,
            };
            v.push(Decl::TextAlignP(a));
        }
    };
    let valign = |v: &mut Vec<Decl>| {
        if let Some(a) = attr(t::valign) {
            let a = match &*a.to_ascii_lowercase() {
                "top" => VAlign::Top,
                "middle" | "center" => VAlign::Middle,
                "bottom" => VAlign::Bottom,
                "baseline" => VAlign::Baseline,
                _ => return,
            };
            v.push(Decl::VerticalAlign(a));
        }
    };
    match e.name {
        t::body => {
            bg(&mut v);
            if let Some(Color::Rgba(c)) = color(t::text) {
                v.push(Decl::ColorP(TextColor(Color::Rgba(c))));
            }
            let m = |a, b| dim(a).or_else(|| dim(b)).map(Some);
            if let Some(l) = m(t::marginheight, t::topmargin) {
                v.push(Decl::MarginTop(l.clone()));
                v.push(Decl::MarginBottom(l));
            }
            if let Some(l) = m(t::marginwidth, t::leftmargin) {
                v.push(Decl::MarginLeft(l.clone()));
                v.push(Decl::MarginRight(l));
            }
        }
        t::a => {
            if let Some(b) = doc.body().filter(|_| attr(t::href).is_some()) {
                if let Some(c) = doc.attr(b, t::link).and_then(parse_legacy) {
                    v.push(Decl::ColorP(TextColor(Color::Rgba(c))));
                }
            }
        }
        t::font => {
            if let Some(Color::Rgba(c)) = color(t::color) {
                v.push(Decl::ColorP(TextColor(Color::Rgba(c))));
            }
            if let Some(f) = attr(t::face) {
                let toks = crate::css::token::tokenize(f);
                if let Some(f) = font_family(&mut crate::css::token::P::new(&toks, f)) {
                    v.push(Decl::FontFamily(f));
                }
            }
            if let Some(s) = attr(t::size) {
                let s = s.trim();
                if let Some(n) = int(s) {
                    let n = if s.starts_with(['+', '-']) { 3 + n } else { n }.clamp(1, 7);
                    let f = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0][n as usize - 1] / 16.0;
                    v.push(Decl::FontSize(FontSizeSpec::Kw(f)));
                }
            }
        }
        t::table => {
            width(&mut v);
            height(&mut v);
            bg(&mut v);
            if let Some(c) = color(t::bordercolor) {
                v.extend([Decl::BorderTopColor(c), Decl::BorderRightColor(c), Decl::BorderBottomColor(c), Decl::BorderLeftColor(c)]);
            }
            if let Some(s) = attr(t::cellspacing).and_then(int).filter(|v| *v >= 0) {
                let l = || PxLen(Len::px(s as f32));
                v.push(Decl::BorderSpacing((l(), l())));
            }
            if let Some(b) = attr(t::border) {
                let w = int(b).unwrap_or(1).max(0) as f32;
                let l = || LineWidth(Len::px(w));
                v.extend([Decl::BorderTopWidth(l()), Decl::BorderRightWidth(l()), Decl::BorderBottomWidth(l()), Decl::BorderLeftWidth(l())]);
                if w > 0.0 {
                    let o = BorderStyle::Outset;
                    v.extend([Decl::BorderTopStyle(o), Decl::BorderRightStyle(o), Decl::BorderBottomStyle(o), Decl::BorderLeftStyle(o)]);
                }
            }
            match attr(t::align).map(|a| a.to_ascii_lowercase()).as_deref() {
                Some("center") => v.extend([Decl::MarginLeft(None), Decl::MarginRight(None)]),
                Some("left") => v.push(Decl::FloatP(Float::Left)),
                Some("right") => v.push(Decl::FloatP(Float::Right)),
                _ => {}
            }
        }
        t::td | t::th => {
            if let Some(l) = dim(t::width).filter(nz) {
                v.push(Decl::Width(size(l)));
            }
            if let Some(l) = dim(t::height).filter(nz) {
                v.push(Decl::Height(size(l)));
            }
            bg(&mut v);
            align_block(&mut v);
            valign(&mut v);
            if attr(t::nowrap).is_some() {
                v.push(Decl::TextWrapMode(TextWrap::Nowrap));
            }
            if let Some(tb) = doc.ancestors(n).find(|&a| doc.is_html(a, t::table)).and_then(|a| doc.elem(a)) {
                if let Some(p) = tb.attr(t::cellpadding).and_then(int).filter(|v| *v >= 0) {
                    let l = || Len::px(p as f32);
                    v.extend([Decl::PaddingTop(l()), Decl::PaddingRight(l()), Decl::PaddingBottom(l()), Decl::PaddingLeft(l())]);
                }
                if tb.attr(t::border).is_some_and(|b| int(b).unwrap_or(1) > 0) {
                    let l = || LineWidth(Len::px(1.0));
                    let o = BorderStyle::Inset;
                    v.extend([Decl::BorderTopWidth(l()), Decl::BorderRightWidth(l()), Decl::BorderBottomWidth(l()), Decl::BorderLeftWidth(l())]);
                    v.extend([Decl::BorderTopStyle(o), Decl::BorderRightStyle(o), Decl::BorderBottomStyle(o), Decl::BorderLeftStyle(o)]);
                }
            }
        }
        t::tr | t::tbody | t::thead | t::tfoot => {
            height(&mut v);
            bg(&mut v);
            align_block(&mut v);
            valign(&mut v);
        }
        t::col | t::colgroup => width(&mut v),
        t::caption => {
            align_block(&mut v);
            if attr(t::align).is_some_and(|a| a.eq_ignore_ascii_case("bottom")) {
                v.push(Decl::CaptionSideP(CaptionSide::Bottom));
            }
        }
        t::div | t::p | t::h1 | t::h2 | t::h3 | t::h4 | t::h5 | t::h6 => align_block(&mut v),
        t::hr => {
            width(&mut v);
            match attr(t::align).map(|a| a.to_ascii_lowercase()).as_deref() {
                Some("left") => v.extend([Decl::MarginLeft(Some(Len::ZERO)), Decl::MarginRight(None)]),
                Some("right") => v.extend([Decl::MarginLeft(None), Decl::MarginRight(Some(Len::ZERO))]),
                _ => {}
            }
            if let Some(Color::Rgba(c)) = color(t::color) {
                v.push(Decl::ColorP(TextColor(Color::Rgba(c))));
            }
            if color(t::color).is_some() || attr(t::noshade).is_some() {
                let s = BorderStyle::Solid;
                v.extend([Decl::BorderTopStyle(s), Decl::BorderRightStyle(s), Decl::BorderBottomStyle(s), Decl::BorderLeftStyle(s)]);
            }
            if let Some(s) = attr(t::size).and_then(int) {
                if s <= 1 {
                    v.push(Decl::BorderBottomWidth(LineWidth(Len::ZERO)));
                } else {
                    v.push(Decl::Height(size(Len::px((s - 2) as f32))));
                }
            }
        }
        t::br => {
            if let Some(c) = attr(t::clear) {
                let c = match &*c.to_ascii_lowercase() {
                    "left" => Clear::Left,
                    "right" => Clear::Right,
                    "all" | "both" => Clear::Both,
                    _ => Clear::None,
                };
                v.push(Decl::ClearP(c));
            }
        }
        t::img | t::video | t::canvas | t::iframe | t::embed | t::object | t::input | t::marquee => {
            let img_input = e.name != t::input || attr(t::type_).is_some_and(|s| s.eq_ignore_ascii_case("image"));
            if !img_input {
                return None;
            }
            if e.name != t::canvas {
                width(&mut v);
                height(&mut v);
            }
            if matches!(e.name, t::img | t::video) {
                if let (Some(Len::L(w, _)), Some(Len::L(h, _))) = (dim(t::width), dim(t::height)) {
                    if w > 0.0 && h > 0.0 {
                        v.push(Decl::AspectRatioP(AspectRatio { auto: true, ratio: Some(w / h) }));
                    }
                }
            }
            if let Some(l) = dim(t::hspace) {
                v.extend([Decl::MarginLeft(Some(l.clone())), Decl::MarginRight(Some(l))]);
            }
            if let Some(l) = dim(t::vspace) {
                v.extend([Decl::MarginTop(Some(l.clone())), Decl::MarginBottom(Some(l))]);
            }
            if e.name == t::iframe {
                if attr(Atom::new("frameborder")).is_some_and(|b| int(b) == Some(0) || b.eq_ignore_ascii_case("no")) {
                    let z = || LineWidth(Len::ZERO);
                    v.extend([Decl::BorderTopWidth(z()), Decl::BorderRightWidth(z()), Decl::BorderBottomWidth(z()), Decl::BorderLeftWidth(z())]);
                }
            } else if let Some(b) = attr(t::border).and_then(int).filter(|b| *b > 0) {
                let l = || LineWidth(Len::px(b as f32));
                let s = BorderStyle::Solid;
                v.extend([Decl::BorderTopWidth(l()), Decl::BorderRightWidth(l()), Decl::BorderBottomWidth(l()), Decl::BorderLeftWidth(l())]);
                v.extend([Decl::BorderTopStyle(s), Decl::BorderRightStyle(s), Decl::BorderBottomStyle(s), Decl::BorderLeftStyle(s)]);
            }
            match attr(t::align).map(|a| a.to_ascii_lowercase()).as_deref() {
                Some("left") => v.push(Decl::FloatP(Float::Left)),
                Some("right") => v.push(Decl::FloatP(Float::Right)),
                Some("top") => v.push(Decl::VerticalAlign(VAlign::Top)),
                Some("middle" | "center" | "absmiddle") => v.push(Decl::VerticalAlign(VAlign::Middle)),
                Some("bottom" | "baseline") => v.push(Decl::VerticalAlign(VAlign::Baseline)),
                _ => {}
            }
        }
        _ => {}
    }
    if v.is_empty() {
        return None;
    }
    // Key: the declarations' debug text hashes are overkill; attributes determine the result.
    let mut key = vec![e.name.0 as u64];
    for a in &e.attrs {
        if !matches!(a.name, t::class | t::id | t::href | t::style | t::src | t::title | t::alt) {
            key.push(a.name.0 as u64);
            key.push(hash(&a.value));
        }
    }
    if cell || e.name == t::a {
        key.push(doc.ancestors(n).find(|&a| doc.is_html(a, t::table)).map_or(0, |x| x.0 as u64));
    }
    Some((key, DeclBlock { normal: v, important: vec![] }))
}

use crate::atom::Atom;

fn hash(s: &str) -> u64 {
    use std::hash::Hasher;
    let mut h = crate::atom::Fx::default();
    h.write(s.as_bytes());
    h.write_usize(s.len());
    h.finish()
}

fn svg(e: &Element) -> Option<(Vec<u64>, DeclBlock)> {
    let mut v = vec![];
    let mut key = vec![1u64 << 40];
    for a in &e.attrs {
        let n = a.name.as_str();
        let geometry = matches!(a.name, t::width | t::height) && matches!(e.name, t::svg);
        let known = matches!(
            n,
            "fill" | "stroke" | "stroke-width" | "fill-opacity" | "stroke-opacity" | "fill-rule" | "clip-rule" | "stroke-linecap"
                | "stroke-linejoin" | "stroke-miterlimit" | "stroke-dasharray" | "stroke-dashoffset" | "opacity" | "color" | "display"
                | "visibility" | "font-family" | "font-size" | "font-weight" | "font-style" | "text-anchor" | "letter-spacing"
                | "overflow" | "clip-path" | "mask" | "filter" | "pointer-events"
        );
        if !(geometry || known) {
            continue;
        }
        key.push(a.name.0 as u64);
        key.push(hash(&a.value));
        // Unitless lengths are pixels in attributes.
        let num = |s: &str| s.trim().parse::<f32>().is_ok();
        let text = if (geometry || matches!(n, "font-size" | "letter-spacing")) && num(&a.value) { format!("{}px", a.value.trim()) } else { a.value.to_string() };
        let toks = crate::css::token::tokenize(&text);
        parse_decl(n, &mut crate::css::token::P::new(&toks, &text), &mut v);
    }
    let _ = Rgba::BLACK;
    (!v.is_empty()).then_some((key, DeclBlock { normal: v, important: vec![] }))
}
