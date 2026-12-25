//! Serialization of computed values, for `getComputedStyle`.
use crate::css::color::{Color, Rgba};
use crate::css::props::*;
use crate::css::values::Lp;
use std::fmt::Write;

pub fn color(c: Rgba) -> String {
    if c.a == 255 {
        format!("rgb({}, {}, {})", c.r, c.g, c.b)
    } else {
        let a = (c.a as f32 / 255.0 * 1000.0).round() / 1000.0;
        // Two decimals when they round-trip.
        let b = (a * 100.0).round() / 100.0;
        let a = if (b * 255.0).round() as u8 == c.a { b } else { a };
        format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, a)
    }
}
pub fn num(v: f32) -> String {
    let v = (v as f64 * 1e4).round() / 1e4;
    format!("{}", if v == 0.0 { 0.0 } else { v })
}
fn px(v: f32) -> String {
    num(v) + "px"
}
fn lp(l: &Lp) -> String {
    match l {
        Lp::Lin { px: p, pct } if *pct == 0.0 => px(*p),
        Lp::Lin { px: p, pct } if *p == 0.0 => format!("{}%", num(*pct * 100.0)),
        Lp::Lin { px: p, pct } => format!("calc({}% {} {}px)", num(*pct * 100.0), if *p < 0.0 { "-" } else { "+" }, num(p.abs())),
        l => px(l.resolve(0.0)),
    }
}
fn size(s: &Size<Lp>) -> String {
    match s {
        Size::Auto => "auto".into(),
        Size::None => "none".into(),
        Size::Lp(l) => lp(l),
        Size::MinContent => "min-content".into(),
        Size::MaxContent => "max-content".into(),
        Size::FitContent | Size::FitContentTo(_) => "fit-content".into(),
        Size::Stretch => "stretch".into(),
        Size::Content => "content".into(),
    }
}
pub fn display(d: Display) -> &'static str {
    use Display::*;
    match d {
        None => "none",
        Contents => "contents",
        Inline => "inline",
        Block => "block",
        FlowRoot => "flow-root",
        ListItem => "list-item",
        InlineBlock => "inline-block",
        Flex => "flex",
        InlineFlex => "inline-flex",
        Grid => "grid",
        InlineGrid => "inline-grid",
        Table => "table",
        InlineTable => "inline-table",
        RowGroup => "table-row-group",
        HeaderGroup => "table-header-group",
        FooterGroup => "table-footer-group",
        Row => "table-row",
        Cell => "table-cell",
        Caption => "table-caption",
        Column => "table-column",
        ColumnGroup => "table-column-group",
        _ => "inline",
    }
}
fn image(i: &Image<Lp>) -> String {
    match i {
        Image::None => "none".into(),
        Image::Url(u) => format!("url(\"{u}\")"),
        Image::Gradient(_) => "linear-gradient()".into(),
    }
}
fn list<T>(v: &[T], f: impl Fn(&T) -> String) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.iter().map(f).collect::<Vec<_>>().join(", ")
}
fn shadow(v: &[Shadow<f32>], cur: Rgba) -> String {
    list(v, |s| {
        let mut o = format!("{} {} {} {}", color(s.color.get(cur)), px(s.x), px(s.y), px(s.blur));
        if s.spread != 0.0 || s.inset {
            let _ = write!(o, " {}", px(s.spread));
        }
        if s.inset {
            o.push_str(" inset");
        }
        o
    })
}
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-right", "bottom-left"];

/// `used`: content width and height when the element has a box.
pub fn get(s: &Style, p: &str, used: Option<(f32, f32)>) -> String {
    let cur = s.text.color;
    let col = |c: Color| color(c.get(cur));
    let kw = |k: &str| k.to_owned();
    let side = |v: &str| SIDES.iter().position(|x| *x == v);
    let four = |f: &dyn Fn(usize) -> String| {
        let v: Vec<String> = (0..4).map(f).collect();
        if v[1..].iter().all(|x| *x == v[0]) {
            v[0].clone()
        } else if v[0] == v[2] && v[1] == v[3] {
            format!("{} {}", v[0], v[1])
        } else {
            v.join(" ")
        }
    };
    if let Some(name) = p.strip_prefix("--") {
        let k = crate::atom::Atom::new(&format!("--{name}"));
        return s.vars.as_ref().and_then(|v| v.get(&k).map(|t| t.trim().to_owned())).unwrap_or_default();
    }
    if let Some(i) = p.strip_prefix("margin-").and_then(side) {
        return s.bx.margin[i].as_ref().map_or_else(|| "0px".into(), lp);
    }
    if let Some(i) = p.strip_prefix("padding-").and_then(side) {
        return lp(&s.bx.padding[i]);
    }
    if let Some(i) = side(p) {
        return s.bx.inset[i].as_ref().map_or_else(|| "auto".into(), lp);
    }
    if let Some(r) = p.strip_prefix("border-") {
        if let Some((a, b)) = r.split_once('-') {
            if let Some(i) = side(a) {
                match b {
                    "width" => return px(s.bo.w(i)),
                    "style" => return kw(s.bo.style[i].as_str()),
                    "color" => return col(s.bo.color[i]),
                    _ => {}
                }
            }
        }
        if let Some(i) = r.strip_suffix("-radius").and_then(|c| CORNERS.iter().position(|x| *x == c)) {
            let q = &s.bo.radius[i];
            let (a, b) = (lp(&q.0), lp(&q.1));
            return if a == b { a } else { format!("{a} {b}") };
        }
    }
    let f = &s.font;
    match p {
        "display" => kw(display(s.bx.display)),
        "position" => kw(s.bx.position.as_str()),
        "float" => kw(s.bx.float.as_str()),
        "clear" => kw(s.bx.clear.as_str()),
        "visibility" => kw(s.text.visibility.as_str()),
        "overflow-x" => kw(s.bx.overflow[0].as_str()),
        "overflow-y" => kw(s.bx.overflow[1].as_str()),
        "overflow" => {
            let [a, b] = s.bx.overflow;
            if a == b { kw(a.as_str()) } else { format!("{} {}", a.as_str(), b.as_str()) }
        }
        "width" => used.map_or_else(|| size(&s.bx.width), |u| px(u.0)),
        "height" => used.map_or_else(|| size(&s.bx.height), |u| px(u.1)),
        "min-width" => size(&s.bx.min[0]),
        "min-height" => size(&s.bx.min[1]),
        "max-width" => size(&s.bx.max[0]),
        "max-height" => size(&s.bx.max[1]),
        "box-sizing" => kw(s.bx.sizing.as_str()),
        "z-index" => s.bx.z.map_or_else(|| "auto".into(), |z| z.to_string()),
        "margin" => four(&|i| s.bx.margin[i].as_ref().map_or_else(|| "0px".into(), lp)),
        "padding" => four(&|i| lp(&s.bx.padding[i])),
        "border-width" => four(&|i| px(s.bo.w(i))),
        "border-style" => four(&|i| kw(s.bo.style[i].as_str())),
        "border-color" => four(&|i| col(s.bo.color[i])),
        "border-radius" => four(&|i| lp(&s.bo.radius[i].0)),
        "color" => color(cur),
        "background-color" => col(s.bg.color),
        "background-image" => list(&s.bg.image, image),
        "opacity" => num(s.fx.opacity),
        "font-size" => px(f.size),
        "font-weight" => f.weight.to_string(),
        "font-style" => kw(match f.style { FontStyle::Normal => "normal", FontStyle::Italic => "italic", _ => "oblique" }),
        "font-family" => list(&f.family, |x| match x {
            Family::Generic(g) => g.as_str().to_owned(),
            Family::Named(n) => if n.as_str().contains(' ') { format!("\"{}\"", n.as_str()) } else { n.as_str().to_owned() },
        }),
        "line-height" => match f.line_height {
            LineHeight::Normal => "normal".into(),
            LineHeight::Num(n) => px(n * f.size),
            LineHeight::Px(v) => px(v),
        },
        "letter-spacing" => if f.letter_spacing == 0.0 { "normal".into() } else { px(f.letter_spacing) },
        "word-spacing" => lp(&f.word_spacing),
        "text-align" => kw(s.text.align.as_str()),
        "text-transform" => kw(s.text.transform.as_str()),
        "text-indent" => lp(&s.text.indent),
        "text-decoration-line" | "text-decoration" => {
            let l = s.fx.deco_line;
            let v: Vec<&str> = [(1, "underline"), (2, "overline"), (4, "line-through")].iter().filter(|x| l & x.0 != 0).map(|x| x.1).collect();
            if v.is_empty() { "none".into() } else { v.join(" ") }
        }
        "white-space" => kw(match (s.text.ws_collapse, s.text.wrap) {
            (WsCollapse::Collapse, TextWrap::Wrap) => "normal",
            (WsCollapse::Collapse, _) => "nowrap",
            (WsCollapse::Preserve, TextWrap::Nowrap) => "pre",
            (WsCollapse::Preserve, _) => "pre-wrap",
            (WsCollapse::PreserveBreaks, _) => "pre-line",
            _ => "break-spaces",
        }),
        "word-break" => kw(s.text.word_break.as_str()),
        "overflow-wrap" => kw(s.text.overflow_wrap.as_str()),
        "direction" => kw(s.text.direction.as_str()),
        "writing-mode" => kw(s.text.writing_mode.as_str()),
        "cursor" => kw(s.text.cursor.as_str()),
        "pointer-events" => kw(s.text.pointer_events.as_str()),
        "user-select" => kw(s.text.user_select.as_str()),
        "text-shadow" => shadow(&s.text.shadow, cur),
        "box-shadow" => shadow(&s.fx.shadow, cur),
        "flex-direction" => kw(s.fl.direction.as_str()),
        "flex-wrap" => kw(s.fl.wrap.as_str()),
        "flex-grow" => num(s.fl.grow),
        "flex-shrink" => num(s.fl.shrink),
        "flex-basis" => size(&s.fl.basis),
        "order" => s.fl.order.to_string(),
        "object-fit" => kw(s.fx.object_fit.as_str()),
        "outline-width" => px(s.bo.outline_width),
        "outline-color" => col(s.bo.outline_color),
        "outline-style" => kw(s.bo.outline_style.0.as_str()),
        "transform" => {
            if s.fx.transform.is_empty() {
                return "none".into();
            }
            let (w, h) = used.unwrap_or((0.0, 0.0));
            let m = crate::paint::ops_matrix(&s.fx.transform, w, h);
            format!("matrix({}, {}, {}, {}, {}, {})", num(m.a), num(m.b), num(m.c), num(m.d), num(m.e), num(m.f))
        }
        "transition-duration" | "animation-duration" | "transition-delay" | "animation-delay" => "0s".into(),
        "transition-property" => "all".into(),
        "animation-name" => "none".into(),
        "content" => "normal".into(),
        _ => String::new(),
    }
}
