//! css-color-4/5 colours, resolved to 8-bit sRGB.
use super::token::{Tok, P};
use super::values::{parse_angle, parse_number};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}
impl Rgba {
    pub const BLACK: Rgba = Rgba::rgb(0, 0, 0);
    pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
    pub const TRANSPARENT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0 };
    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r, g, b, a: 255 }
    }
    pub const fn hex(v: u32) -> Rgba {
        Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    fn f(c: [f32; 3], a: f32) -> Rgba {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba { r: q(c[0]), g: q(c[1]), b: q(c[2]), a: q(a) }
    }
    fn to_f(self) -> ([f32; 3], f32) {
        ([self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0], self.a as f32 / 255.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Color {
    Current,
    Rgba(Rgba),
}
impl Color {
    #[inline]
    pub fn get(self, current: Rgba) -> Rgba {
        match self {
            Color::Current => current,
            Color::Rgba(c) => c,
        }
    }
}

#[rustfmt::skip]
static NAMED: &[(&str, u32)] = &[
("aliceblue",0xf0f8ff),("antiquewhite",0xfaebd7),("aqua",0x00ffff),("aquamarine",0x7fffd4),("azure",0xf0ffff),("beige",0xf5f5dc),("bisque",0xffe4c4),("black",0),("blanchedalmond",0xffebcd),("blue",0x0000ff),("blueviolet",0x8a2be2),("brown",0xa52a2a),("burlywood",0xdeb887),("cadetblue",0x5f9ea0),("chartreuse",0x7fff00),("chocolate",0xd2691e),("coral",0xff7f50),("cornflowerblue",0x6495ed),("cornsilk",0xfff8dc),("crimson",0xdc143c),("cyan",0x00ffff),("darkblue",0x00008b),("darkcyan",0x008b8b),("darkgoldenrod",0xb8860b),("darkgray",0xa9a9a9),("darkgreen",0x006400),("darkgrey",0xa9a9a9),("darkkhaki",0xbdb76b),("darkmagenta",0x8b008b),("darkolivegreen",0x556b2f),("darkorange",0xff8c00),("darkorchid",0x9932cc),("darkred",0x8b0000),("darksalmon",0xe9967a),("darkseagreen",0x8fbc8f),("darkslateblue",0x483d8b),("darkslategray",0x2f4f4f),("darkslategrey",0x2f4f4f),("darkturquoise",0x00ced1),("darkviolet",0x9400d3),("deeppink",0xff1493),("deepskyblue",0x00bfff),("dimgray",0x696969),("dimgrey",0x696969),("dodgerblue",0x1e90ff),("firebrick",0xb22222),("floralwhite",0xfffaf0),("forestgreen",0x228b22),("fuchsia",0xff00ff),("gainsboro",0xdcdcdc),("ghostwhite",0xf8f8ff),("gold",0xffd700),("goldenrod",0xdaa520),("gray",0x808080),("green",0x008000),("greenyellow",0xadff2f),("grey",0x808080),("honeydew",0xf0fff0),("hotpink",0xff69b4),("indianred",0xcd5c5c),("indigo",0x4b0082),("ivory",0xfffff0),("khaki",0xf0e68c),("lavender",0xe6e6fa),("lavenderblush",0xfff0f5),("lawngreen",0x7cfc00),("lemonchiffon",0xfffacd),("lightblue",0xadd8e6),("lightcoral",0xf08080),("lightcyan",0xe0ffff),("lightgoldenrodyellow",0xfafad2),("lightgray",0xd3d3d3),("lightgreen",0x90ee90),("lightgrey",0xd3d3d3),("lightpink",0xffb6c1),("lightsalmon",0xffa07a),("lightseagreen",0x20b2aa),("lightskyblue",0x87cefa),("lightslategray",0x778899),("lightslategrey",0x778899),("lightsteelblue",0xb0c4de),("lightyellow",0xffffe0),("lime",0x00ff00),("limegreen",0x32cd32),("linen",0xfaf0e6),("magenta",0xff00ff),("maroon",0x800000),("mediumaquamarine",0x66cdaa),("mediumblue",0x0000cd),("mediumorchid",0xba55d3),("mediumpurple",0x9370db),("mediumseagreen",0x3cb371),("mediumslateblue",0x7b68ee),("mediumspringgreen",0x00fa9a),("mediumturquoise",0x48d1cc),("mediumvioletred",0xc71585),("midnightblue",0x191970),("mintcream",0xf5fffa),("mistyrose",0xffe4e1),("moccasin",0xffe4b5),("navajowhite",0xffdead),("navy",0x000080),("oldlace",0xfdf5e6),("olive",0x808000),("olivedrab",0x6b8e23),("orange",0xffa500),("orangered",0xff4500),("orchid",0xda70d6),("palegoldenrod",0xeee8aa),("palegreen",0x98fb98),("paleturquoise",0xafeeee),("palevioletred",0xdb7093),("papayawhip",0xffefd5),("peachpuff",0xffdab9),("peru",0xcd853f),("pink",0xffc0cb),("plum",0xdda0dd),("powderblue",0xb0e0e6),("purple",0x800080),("rebeccapurple",0x663399),("red",0xff0000),("rosybrown",0xbc8f8f),("royalblue",0x4169e1),("saddlebrown",0x8b4513),("salmon",0xfa8072),("sandybrown",0xf4a460),("seagreen",0x2e8b57),("seashell",0xfff5ee),("sienna",0xa0522d),("silver",0xc0c0c0),("skyblue",0x87ceeb),("slateblue",0x6a5acd),("slategray",0x708090),("slategrey",0x708090),("snow",0xfffafa),("springgreen",0x00ff7f),("steelblue",0x4682b4),("tan",0xd2b48c),("teal",0x008080),("thistle",0xd8bfd8),("tomato",0xff6347),("turquoise",0x40e0d0),("violet",0xee82ee),("wheat",0xf5deb3),("white",0xffffff),("whitesmoke",0xf5f5f5),("yellow",0xffff00),("yellowgreen",0x9acd32),
];

pub fn named(s: &str) -> Option<Rgba> {
    let l = s.to_ascii_lowercase();
    if let Ok(i) = NAMED.binary_search_by_key(&&*l, |x| x.0) {
        return Some(Rgba::hex(NAMED[i].1));
    }
    Some(match &*l {
        "transparent" => Rgba::TRANSPARENT,
        "canvas" | "field" | "highlighttext" | "window" | "background" => Rgba::WHITE,
        "canvastext" | "fieldtext" | "buttontext" | "windowtext" | "marktext" | "infotext" | "captiontext" | "menutext" => Rgba::BLACK,
        "linktext" => Rgba::hex(0x0000ee),
        "visitedtext" => Rgba::hex(0x551a8b),
        "activetext" => Rgba::hex(0xff0000),
        "buttonface" | "threedface" | "buttonhighlight" | "buttonshadow" | "menu" | "threedhighlight" | "threedlightshadow" => Rgba::hex(0xf0f0f0),
        "buttonborder" | "activeborder" | "inactiveborder" | "windowframe" | "threedshadow" | "threeddarkshadow" => Rgba::hex(0x767676),
        "highlight" | "selecteditem" | "accentcolor" => Rgba::hex(0x0078d7),
        "selecteditemtext" | "accentcolortext" | "activecaption" | "appworkspace" | "inactivecaption" | "infobackground" | "scrollbar" => Rgba::WHITE,
        "mark" => Rgba::hex(0xffff00),
        "graytext" | "inactivecaptiontext" => Rgba::hex(0x6d6d6d),
        _ => return None,
    })
}

pub fn parse_hex(s: &str) -> Option<Rgba> {
    if !s.is_ascii() {
        return None;
    }
    let h = |i: usize| (s.as_bytes()[i] as char).to_digit(16).map(|v| v as u8);
    let (one, two) = (|i| h(i).map(|v| v * 17), |i| Some(h(i)? * 16 + h(i + 1)?));
    Some(match s.len() {
        3 => Rgba::rgb(one(0)?, one(1)?, one(2)?),
        4 => Rgba { r: one(0)?, g: one(1)?, b: one(2)?, a: one(3)? },
        6 => Rgba::rgb(two(0)?, two(2)?, two(4)?),
        8 => Rgba { r: two(0)?, g: two(2)?, b: two(4)?, a: two(6)? },
        _ => return None,
    })
}

/// The HTML "rules for parsing a legacy colour value" (`bgcolor`, `color`, ...).
pub fn parse_legacy(s: &str) -> Option<Rgba> {
    let s = s.trim_matches(|c: char| c.is_ascii_whitespace());
    if s.is_empty() || s.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Ok(i) = NAMED.binary_search_by_key(&&*s.to_ascii_lowercase(), |x| x.0) {
        return Some(Rgba::hex(NAMED[i].1));
    }
    if s.len() == 4 && s.starts_with('#') {
        if let Some(c) = parse_hex(&s[1..]) {
            return Some(c);
        }
    }
    let mut v: Vec<u8> = vec![];
    for c in s.chars() {
        if c as u32 > 0xffff {
            v.extend([0, 0]);
        } else {
            v.push(c.to_digit(16).unwrap_or(0) as u8 | if c == '#' && v.is_empty() { 0x80 } else { 0 });
        }
    }
    v.truncate(128);
    if v.first() == Some(&0x80) {
        v.remove(0);
    }
    while v.is_empty() || v.len() % 3 != 0 {
        v.push(0);
    }
    let n = v.len() / 3;
    let mut comps: Vec<&[u8]> = v.chunks(n).collect();
    if n > 8 {
        for c in &mut comps {
            *c = &c[n - 8..];
        }
    }
    while comps[0].len() > 2 && comps.iter().all(|c| c[0] == 0) {
        for c in &mut comps {
            *c = &c[1..];
        }
    }
    let q = |c: &[u8]| if c.len() == 1 { c[0] } else { c[0] * 16 + c[1] };
    Some(Rgba::rgb(q(comps[0]), q(comps[1]), q(comps[2])))
}

pub fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [f(0.0), f(8.0), f(4.0)]
}
fn to_lin(c: f32) -> f32 {
    let a = c.abs();
    (if a <= 0.04045 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) }).copysign(c)
}
fn from_lin(c: f32) -> f32 {
    let a = c.abs();
    (if a <= 0.0031308 { a * 12.92 } else { 1.055 * a.powf(1.0 / 2.4) - 0.055 }).copysign(c)
}
type M = [[f32; 3]; 3];
fn mul(m: &M, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}
const XYZ_RGB: M = [[3.240_97, -1.537_383_2, -0.498_610_76], [-0.969_243_65, 1.875_967_5, 0.041_555_06], [0.055_630_08, -0.203_976_96, 1.056_971_5]];
const RGB_XYZ: M = [[0.412_390_8, 0.357_584_33, 0.180_480_79], [0.212_639, 0.715_168_65, 0.072_192_32], [0.019_330_818, 0.119_194_78, 0.950_532_14]];
const D50_D65: M = [[0.955_473_4, -0.023_098_537, 0.063_259_31], [-0.028_369_706, 1.009_995_5, 0.021_041_399], [0.012_314_002, -0.020_507_696, 1.330_366]];
const D65_D50: M = [[1.047_929_8, 0.022_946_793, -0.050_192_23], [0.029_627_815, 0.990_434_5, -0.017_073_825], [-0.009_243_058, 0.015_055_145, 0.751_874_3]];
const P3_XYZ: M = [[0.486_570_95, 0.265_667_7, 0.198_217_29], [0.228_974_57, 0.691_738_5, 0.079_286_91], [0.0, 0.045_113_38, 1.043_944_4]];
const A98_XYZ: M = [[0.576_669, 0.185_558_24, 0.188_228_65], [0.297_344_97, 0.627_363_6, 0.075_291_46], [0.027_031_36, 0.070_688_85, 0.991_337_54]];
const PRO_XYZ50: M = [[0.797_760_5, 0.135_185_84, 0.031_349_35], [0.288_071_13, 0.711_843_2, 0.000_085_653_96], [0.0, 0.0, 0.825_104_6]];
const REC2020_XYZ: M = [[0.636_958, 0.144_616_9, 0.168_880_98], [0.262_700_2, 0.677_998_1, 0.059_301_715], [0.0, 0.028_072_693, 1.060_985]];

fn lab_xyz50(l: f32, a: f32, b: f32) -> [f32; 3] {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (a / 500.0 + fy, fy - b / 200.0);
    let (e, k) = (216.0 / 24389.0, 24389.0 / 27.0);
    let g = |f: f32| if f.powi(3) > e { f.powi(3) } else { (116.0 * f - 16.0) / k };
    [g(fx) * 0.964_295_7, if l > k * e { fy.powi(3) } else { l / k }, g(fz) * 0.825_104_6]
}
fn oklab_lin(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l_ + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}
fn lin_oklab(c: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_46 * c[0] + 0.536_332_55 * c[1] + 0.051_445_995 * c[2]).cbrt();
    let m = (0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2]).cbrt();
    let s = (0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2]).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}
fn lin_srgb(c: [f32; 3]) -> [f32; 3] {
    c.map(from_lin)
}
fn srgb_lab(c: [f32; 3]) -> [f32; 3] {
    let x = mul(&D65_D50, mul(&RGB_XYZ, c.map(to_lin)));
    let (e, k) = (216.0 / 24389.0, 24389.0 / 27.0);
    let f = |v: f32| if v > e { v.cbrt() } else { (k * v + 16.0) / 116.0 };
    let (fx, fy, fz) = (f(x[0] / 0.964_295_7), f(x[1]), f(x[2] / 0.825_104_6));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}
fn lab_srgb(c: [f32; 3]) -> [f32; 3] {
    lin_srgb(mul(&XYZ_RGB, mul(&D50_D65, lab_xyz50(c[0], c[1], c[2]))))
}
fn polar(c: [f32; 3]) -> [f32; 3] {
    [c[0], c[1].hypot(c[2]), c[2].atan2(c[1]).to_degrees().rem_euclid(360.0)]
}
fn unpolar(c: [f32; 3]) -> [f32; 3] {
    let h = c[2].to_radians();
    [c[0], c[1] * h.cos(), c[1] * h.sin()]
}
fn srgb_hsl(c: [f32; 3]) -> [f32; 3] {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let (l, d) = ((mx + mn) / 2.0, mx - mn);
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let s = if l == 0.0 || l == 1.0 { 0.0 } else { (mx - l) / l.min(1.0 - l) };
    let h = if mx == c[0] {
        (c[1] - c[2]) / d + if c[1] < c[2] { 6.0 } else { 0.0 }
    } else if mx == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    [h * 60.0, s, l]
}
fn hwb(h: f32, w: f32, b: f32) -> [f32; 3] {
    if w + b >= 1.0 {
        return [w / (w + b); 3];
    }
    hsl(h, 1.0, 0.5).map(|c| c * (1.0 - w - b) + w)
}

/// One component: number, percentage (scaled so 100% = `full`), or `none` (0).
fn comp(p: &mut P, full: f32) -> Option<f32> {
    if p.kw("none") {
        return Some(0.0);
    }
    if let Some(Tok::Pct(v)) = p.peek() {
        p.i += 1;
        return Some(v / 100.0 * full);
    }
    parse_number(p)
}
fn hue(p: &mut P) -> Option<f32> {
    if p.kw("none") {
        return Some(0.0);
    }
    parse_angle(p).or_else(|| parse_number(p))
}

pub fn parse_color(p: &mut P) -> Option<Color> {
    p.try_(color_inner)
}

fn color_inner(p: &mut P) -> Option<Color> {
    match p.peek()? {
        Tok::Hash(s, _) => {
            p.i += 1;
            return parse_hex(s).map(Color::Rgba);
        }
        Tok::Ident(s) => {
            p.i += 1;
            if s.eq_ignore_ascii_case("currentcolor") {
                return Some(Color::Current);
            }
            return named(s).map(Color::Rgba);
        }
        Tok::Function(_) => {}
        _ => return None,
    }
    let (name, mut a) = p.any_func()?;
    let a = &mut a;
    match &*name {
        "color-mix" => return color_mix(a),
        "light-dark" => {
            let c = parse_color(a)?;
            a.comma().then_some(())?;
            parse_color(a)?;
            return a.done().then_some(c);
        }
        _ => {}
    }
    let space = if name == "color" { Some(a.ident()?.to_ascii_lowercase()) } else { None };
    let mut v = [0.0f32; 3];
    let mut legacy = false;
    // Percent reference ranges per function.
    let full: [f32; 3] = match &*name {
        "rgb" | "rgba" => [255.0; 3],
        "hsl" | "hsla" | "hwb" => [0.0, 100.0, 100.0],
        "lab" => [100.0, 125.0, 125.0],
        "lch" => [100.0, 150.0, 0.0],
        "oklab" => [1.0, 0.4, 0.4],
        "oklch" => [1.0, 0.4, 0.0],
        "color" => [1.0; 3],
        _ => return None,
    };
    let hue_at = match &*name {
        "hsl" | "hsla" | "hwb" => 0,
        "lch" | "oklch" => 2,
        _ => 9,
    };
    let mut pcts = 0;
    for i in 0..3 {
        if i == 1 && matches!(&*name, "rgb" | "rgba" | "hsl" | "hsla") {
            legacy = a.comma();
        } else if i == 2 && legacy && !a.comma() {
            return None;
        }
        if matches!(a.peek(), Some(Tok::Pct(_))) {
            pcts += 1;
        }
        if legacy && matches!(a.peek(), Some(Tok::Ident(_))) {
            return None;
        }
        v[i] = if i == hue_at { hue(a)? } else { comp(a, full[i])? };
    }
    if legacy && matches!(&*name, "rgb" | "rgba") && pcts != 0 && pcts != 3 {
        return None;
    }
    if legacy && matches!(&*name, "hsl" | "hsla") && pcts != 2 {
        return None;
    }
    let mut alpha = 1.0;
    if if legacy { a.comma() } else { a.delim('/') } {
        alpha = comp(a, 1.0)?;
    }
    if !a.done() {
        return None;
    }
    let rgb = match &*name {
        "rgb" | "rgba" => v.map(|c| c / 255.0),
        "hsl" | "hsla" => hsl(v[0], (v[1] / 100.0).clamp(0.0, 1.0), (v[2] / 100.0).clamp(0.0, 1.0)),
        "hwb" => hwb(v[0], (v[1] / 100.0).max(0.0), (v[2] / 100.0).max(0.0)),
        "lab" => lab_srgb([v[0].clamp(0.0, 100.0), v[1], v[2]]),
        "lch" => lab_srgb(unpolar([v[0].clamp(0.0, 100.0), v[1].max(0.0), v[2]])),
        "oklab" | "oklch" => {
            let c = if name == "oklab" { v } else { unpolar([v[0], v[1].max(0.0), v[2]]) };
            gamut_map_oklab([c[0].clamp(0.0, 1.0), c[1], c[2]])
        }
        _ => match &*space? {
            "srgb" => v,
            "srgb-linear" => lin_srgb(v),
            "display-p3" => lin_srgb(mul(&XYZ_RGB, mul(&P3_XYZ, v.map(to_lin)))),
            "display-p3-linear" => lin_srgb(mul(&XYZ_RGB, mul(&P3_XYZ, v))),
            "a98-rgb" => lin_srgb(mul(&XYZ_RGB, mul(&A98_XYZ, v.map(|c| c.abs().powf(563.0 / 256.0).copysign(c))))),
            "prophoto-rgb" => {
                let l = v.map(|c| if c.abs() <= 16.0 / 512.0 { c / 16.0 } else { c.abs().powf(1.8).copysign(c) });
                lin_srgb(mul(&XYZ_RGB, mul(&D50_D65, mul(&PRO_XYZ50, l))))
            }
            "rec2020" => lin_srgb(mul(&XYZ_RGB, mul(&REC2020_XYZ, v.map(|c| c.abs().powf(2.4).copysign(c))))),
            "xyz" | "xyz-d65" => lin_srgb(mul(&XYZ_RGB, v)),
            "xyz-d50" => lin_srgb(mul(&XYZ_RGB, mul(&D50_D65, v))),
            _ => return None,
        },
    };
    Some(Color::Rgba(Rgba::f(rgb, alpha)))
}

fn gamut_map_oklab(c: [f32; 3]) -> [f32; 3] {
    lin_srgb(oklab_lin(c[0], c[1], c[2]))
}

fn color_mix(a: &mut P) -> Option<Color> {
    let mut space = "oklab".to_string();
    let mut longer = 0;
    if a.kw("in") {
        space = a.ident()?.to_ascii_lowercase();
        for (i, k) in ["shorter", "longer", "increasing", "decreasing"].iter().enumerate() {
            if a.kw(k) {
                longer = i;
                a.kw("hue").then_some(())?;
            }
        }
        a.comma().then_some(())?;
    }
    let one = |a: &mut P| -> Option<(Rgba, Option<f32>)> {
        let pct = |a: &mut P| match a.peek() {
            Some(Tok::Pct(v)) if (0.0..=100.0).contains(v) => {
                a.i += 1;
                Some(*v / 100.0)
            }
            _ => None,
        };
        let mut w = pct(a);
        let Color::Rgba(c) = parse_color(a)? else { return None };
        w = w.or_else(|| pct(a));
        Some((c, w))
    };
    let (c1, w1) = one(a)?;
    a.comma().then_some(())?;
    let (c2, w2) = one(a)?;
    if !a.done() {
        return None;
    }
    let (p1, p2) = match (w1, w2) {
        (None, None) => (0.5, 0.5),
        (Some(a), None) => (a, 1.0 - a),
        (None, Some(b)) => (1.0 - b, b),
        (Some(a), Some(b)) => (a, b),
    };
    let sum = p1 + p2;
    if sum == 0.0 {
        return None;
    }
    let scale = sum.min(1.0);
    let (p1, p2) = (p1 / sum, p2 / sum);
    let to = |c: [f32; 3]| -> Option<[f32; 3]> {
        Some(match &*space {
            "srgb" => c,
            "srgb-linear" => c.map(to_lin),
            "xyz" | "xyz-d65" => mul(&RGB_XYZ, c.map(to_lin)),
            "xyz-d50" => mul(&D65_D50, mul(&RGB_XYZ, c.map(to_lin))),
            "oklab" => lin_oklab(c.map(to_lin)),
            "oklch" => polar(lin_oklab(c.map(to_lin))),
            "lab" => srgb_lab(c),
            "lch" => polar(srgb_lab(c)),
            "hsl" => srgb_hsl(c),
            "hwb" => {
                let h = srgb_hsl(c)[0];
                [h, c[0].min(c[1]).min(c[2]), 1.0 - c[0].max(c[1]).max(c[2])]
            }
            _ => return None,
        })
    };
    let hi = match &*space {
        "oklch" | "lch" => 2,
        "hsl" | "hwb" => 0,
        _ => 9,
    };
    let ((f1, a1), (f2, a2)) = (c1.to_f(), c2.to_f());
    let (mut x, mut y) = (to(f1)?, to(f2)?);
    if hi < 3 {
        // An achromatic colour has a powerless hue: take the other one's.
        let gray = |c: Rgba| c.r == c.g && c.g == c.b;
        if gray(c1) {
            x[hi] = y[hi];
        } else if gray(c2) {
            y[hi] = x[hi];
        }
        let d = y[hi] - x[hi];
        match longer {
            0 if d > 180.0 => x[hi] += 360.0,
            0 if d < -180.0 => y[hi] += 360.0,
            1 if d > 0.0 && d < 180.0 => x[hi] += 360.0,
            1 if d > -180.0 && d <= 0.0 => y[hi] += 360.0,
            2 if d < 0.0 => y[hi] += 360.0,
            3 if d > 0.0 => x[hi] += 360.0,
            _ => {}
        }
    }
    let al = a1 * p1 + a2 * p2;
    let mut m = [0.0; 3];
    for i in 0..3 {
        m[i] = if i == hi {
            x[i] * p1 + y[i] * p2
        } else if al == 0.0 {
            0.0
        } else {
            (x[i] * a1 * p1 + y[i] * a2 * p2) / al
        };
    }
    let rgb = match &*space {
        "srgb" => m,
        "srgb-linear" => lin_srgb(m),
        "xyz" | "xyz-d65" => lin_srgb(mul(&XYZ_RGB, m)),
        "xyz-d50" => lin_srgb(mul(&XYZ_RGB, mul(&D50_D65, m))),
        "oklab" => gamut_map_oklab(m),
        "oklch" => gamut_map_oklab(unpolar(m)),
        "lab" => lab_srgb(m),
        "lch" => lab_srgb(unpolar(m)),
        "hsl" => hsl(m[0], m[1], m[2]),
        _ => hwb(m[0], m[1], m[2]),
    };
    Some(Color::Rgba(Rgba::f(rgb, al * scale)))
}
