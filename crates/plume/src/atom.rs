//! Interned strings. Tag names, attribute names, classes and ids are compared as `u32`s.
//!
//! Well-known names are compile-time constants (usable in `match` patterns); everything else is
//! interned at run time in a thread-local table, so a `Document` lives on one thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Atom(pub u32);

macro_rules! atoms {
    ($($id:ident $(= $s:literal)?),* $(,)?) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum Idx { $($id),* }
        /// Well-known atoms.
        #[allow(non_upper_case_globals)]
        pub mod t { use super::{Atom, Idx}; $(pub const $id: Atom = Atom(Idx::$id as u32);)* }
        static STATIC: &[&str] = &[$(atoms!(@s $id $($s)?)),*];
    };
    (@s $id:ident) => { stringify!($id) };
    (@s $id:ident $s:literal) => { $s };
}

atoms! {
    empty = "", a, abbr, address, applet, area, article, aside, audio, b, base, basefont, bdi, bdo, bgsound,
    big, blockquote, body, br, button, canvas, caption, center, cite, code, col, colgroup, data,
    datalist, dd, del, details, dfn, dialog, dir, div, dl, dt, em, embed, fieldset, figcaption,
    figure, font, footer, form, frame, frameset, h1, h2, h3, h4, h5, h6, head, header, hgroup, hr,
    html, i, iframe, image, img, input, ins, kbd, keygen, label, legend, li, link, listing, main,
    map, mark, marquee, math, menu, menuitem, meta, meter, nav, nobr, noembed, noframes, noscript,
    object, ol, optgroup, option, output, p, param, picture, plaintext, pre, progress, q, rb, rp,
    rt, rtc, ruby, s, samp, script, search, section, select, small, source, span, strike, strong,
    style, sub, summary, sup, svg, table, tbody, td, template, textarea, tfoot, th, thead, time,
    title, tr, track, tt, u, ul, var, video, wbr, xmp,
    // MathML / SVG
    mi, mo, mn, ms, mtext, mglyph, malignmark, annotation_xml = "annotation-xml",
    foreignObject, desc, path, rect, circle, ellipse, line, polyline, polygon, g, defs, use_ = "use",
    symbol, text, tspan, linearGradient, radialGradient, stop, clipPath, mask, switch,
    // attributes
    id, class, href, src, alt, width, height, type_ = "type", value, name, rel, media, lang,
    align, valign, bgcolor, background, color, face, size, border, cellpadding, cellspacing,
    colspan, rowspan, nowrap, hidden, checked, disabled, selected, readonly, required, placeholder,
    open, start, reversed, rows, cols, action, method, for_ = "for", target, encoding, definitionurl,
    charset, http_equiv = "http-equiv", content, srcset, sizes, viewBox, d, fill, stroke, x, y,
    x1, y1, x2, y2, cx, cy, r, rx, ry, fx, fy, points, transform, offset, multiple,
    prompt, hspace, vspace, clear, compact, noshade, vlink, alink, max, min, low, high, optimum,
    marginwidth, marginheight, leftmargin, topmargin, rightmargin, bottommargin, rules, bordercolor,
    tabindex, contenteditable, xlink_href = "xlink:href", preserveAspectRatio, gradientUnits,
    gradientTransform, spreadMethod, opacity, async_ = "async", defer, onclick, loading, spellcheck,
    popover, layout, text_anchor = "text-anchor", dominant_baseline = "dominant-baseline", dx, dy,
    maxlength, step, pattern, novalidate, download, shadowrootmode, selectedcontent, universal = "*", marker_ = "marker", filter_ = "filter",
}

struct Interner {
    map: HashMap<&'static str, u32, BuildFx>,
    names: Vec<&'static str>,
}

/// Small, fast, non-cryptographic hasher (FxHash).
#[derive(Default, Clone, Copy)]
pub struct Fx(u64);
pub type BuildFx = std::hash::BuildHasherDefault<Fx>;
pub type FxMap<K, V> = HashMap<K, V, BuildFx>;
pub type FxSet<K> = std::collections::HashSet<K, BuildFx>;
const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;
impl Fx {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(SEED);
    }
}
impl std::hash::Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        let mut c = bytes.chunks_exact(8);
        for w in &mut c {
            self.add(u64::from_le_bytes(w.try_into().unwrap()));
        }
        for &b in c.remainder() {
            self.add(b as u64);
        }
    }
    fn write_u8(&mut self, n: u8) {
        self.add(n as u64)
    }
    fn write_u16(&mut self, n: u16) {
        self.add(n as u64)
    }
    fn write_u32(&mut self, n: u32) {
        self.add(n as u64)
    }
    fn write_u64(&mut self, n: u64) {
        self.add(n)
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64)
    }
    fn finish(&self) -> u64 {
        // hashbrown takes control bits from the top; mix them down as well.
        self.0 ^ (self.0 >> 29)
    }
}

thread_local! {
    static INTERNER: RefCell<Interner> = RefCell::new({
        let mut map = HashMap::with_capacity_and_hasher(STATIC.len() * 2, BuildFx::default());
        for (i, s) in STATIC.iter().enumerate() { map.insert(*s, i as u32); }
        Interner { map, names: STATIC.to_vec() }
    });
}

impl Atom {
    pub fn new(s: &str) -> Atom {
        INTERNER.with(|i| {
            let mut i = i.borrow_mut();
            if let Some(&v) = i.map.get(s) {
                return Atom(v);
            }
            let leaked: &'static str = Box::leak(s.to_owned().into_boxed_str());
            let v = i.names.len() as u32;
            i.names.push(leaked);
            i.map.insert(leaked, v);
            Atom(v)
        })
    }
    /// Look up without interning; `None` means no document or stylesheet ever used the name.
    pub fn get(s: &str) -> Option<Atom> {
        INTERNER.with(|i| i.borrow().map.get(s).map(|&v| Atom(v)))
    }
    pub fn as_str(self) -> &'static str {
        if (self.0 as usize) < STATIC.len() {
            return STATIC[self.0 as usize];
        }
        INTERNER.with(|i| i.borrow().names[self.0 as usize])
    }
    pub fn is_empty(self) -> bool {
        self == t::empty
    }
}
impl fmt::Debug for Atom {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
impl fmt::Display for Atom {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
