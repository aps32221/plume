//! Inline formatting contexts.
//!
//! Content is turned once into width-independent *pieces* (shaped words, spaces, inline box edges,
//! atomic boxes...). Every layout then only breaks the piece list into lines, which is linear in
//! the number of pieces.
use super::block::Floats;
use super::*;
use crate::css::color::Rgba;
use crate::style::line_height_px;
use crate::text::{FontId, Metrics, Shaped};
use swash::text::{analyze, cluster::Boundary};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum PK {
    Word,
    /// One collapsible space.
    Space,
    /// Preserved spaces.
    Pre,
    Tab,
    /// Zero-width characters that only matter for line breaking and bidi.
    Zero,
    Open,
    Close,
    Atomic,
    Float,
    Abs,
    Br,
}
/// Soft wrap opportunity before this piece.
const BRK: u8 = 1;
/// Ends in a soft hyphen.
const SHY: u8 = 2;
/// Ideographic: justification may add space after it.
const CJK: u8 = 4;

#[derive(Debug, Clone)]
pub struct Piece {
    pub k: PK,
    pub lvl: u8,
    flags: u8,
    pub span: u32,
    /// Byte offset in `Ifc::text`; the box id for boxes; the `clear` value for breaks.
    pub start: u32,
    pub w: f32,
    pub shaped: Option<Rc<Shaped>>,
}

#[derive(Debug)]
pub struct Span {
    pub style: Rc<Style>,
    pub node: NodeId,
    pub parent: u32,
    pub font: FontId,
    pub m: Metrics,
    pub lh: f32,
    edge_start: bool,
    edge_end: bool,
    rel: (f32, f32),
}
impl Span {
    /// margin + border + padding on the left and right.
    fn edges(&self, cb_w: f32) -> (f32, f32) {
        let s = &self.style;
        let e = |i: usize| s.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, cb_w)) + s.bo.w(i) + lp(&s.bx.padding[i], cb_w).max(0.0);
        (e(3), e(1))
    }
    fn wraps(&self) -> bool {
        self.style.text.wrap == TextWrap::Wrap
    }
    fn anywhere(&self) -> bool {
        let t = &self.style.text;
        matches!(t.overflow_wrap, OverflowWrap::Anywhere | OverflowWrap::BreakWord) || t.word_break == WordBreak::BreakWord || self.break_all()
    }
    fn break_all(&self) -> bool {
        self.style.text.word_break == WordBreak::BreakAll || self.style.text.line_break == LineBreak::Anywhere
    }
    pub fn decorated(&self) -> bool {
        let s = &self.style;
        s.bg.color != crate::css::color::Color::Rgba(Rgba::TRANSPARENT)
            || s.bg.image.iter().any(|i| *i != Image::None)
            || s.bo.widths() != [0.0; 4]
            || !s.fx.shadow.is_empty()
            || s.bo.outline_style.0 != BorderStyle::None
            || s.bo.outline_style.1
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FK {
    /// Glyphs `g0..g1` (in visual order) of a piece.
    Text { piece: u32, g0: u16, g1: u16 },
    /// An entry of `Ifc::extra` (hyphen, ellipsis).
    Extra(u32),
    /// Fragment of an inline box (border box). Bits: 1 = has left edge, 2 = has right edge.
    Box { span: u32, h: f32, edges: u8 },
    Atomic(BoxId),
}
#[derive(Debug, Clone, Copy)]
pub struct Frag {
    pub x: f32,
    /// Baseline for text, top edge for boxes.
    pub y: f32,
    pub w: f32,
    pub k: FK,
}
#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub y: f32,
    pub h: f32,
    pub base: f32,
    pub x: f32,
    pub w: f32,
    pub f0: u32,
    pub f1: u32,
}

#[derive(Debug, Default)]
pub struct Ifc {
    pub text: String,
    pub items: Vec<Piece>,
    pub spans: Vec<Span>,
    pub lines: Vec<Line>,
    pub frags: Vec<Frag>,
    pub extra: Vec<(Rc<Shaped>, u32)>,
    rtl: bool,
    /// Any piece with a nonzero bidi level.
    bidi: bool,
}

impl Ifc {
    pub fn box_ids(&self) -> impl Iterator<Item = BoxId> + '_ {
        self.items.iter().filter(|p| matches!(p.k, PK::Atomic | PK::Float | PK::Abs)).map(|p| p.start)
    }
    pub fn heap_bytes(&self) -> usize {
        self.text.capacity()
            + self.items.capacity() * std::mem::size_of::<Piece>()
            + self.spans.capacity() * std::mem::size_of::<Span>()
            + self.lines.capacity() * std::mem::size_of::<Line>()
            + self.frags.capacity() * std::mem::size_of::<Frag>()
    }
    /// True when no line box would be created, so margins collapse through.
    pub fn no_lines(&self) -> bool {
        self.items.iter().all(|p| match p.k {
            PK::Space | PK::Float | PK::Abs | PK::Zero => true,
            PK::Open | PK::Close => self.edge(p, 0.0) == 0.0,
            _ => false,
        })
    }
    fn edge(&self, p: &Piece, cb_w: f32) -> f32 {
        let s = &self.spans[p.span as usize];
        if p.k == PK::Open && !s.edge_start || p.k == PK::Close && !s.edge_end {
            return 0.0;
        }
        let (l, r) = s.edges(cb_w);
        if (p.k == PK::Open) == (s.style.text.direction == Direction::Ltr) {
            l
        } else {
            r
        }
    }
    /// Width of logical glyphs `a..b` of a word.
    fn part(&self, p: &Piece, a: usize, b: usize) -> f32 {
        let sh = p.shaped.as_ref().unwrap();
        let n = sh.glyphs.len();
        if a == 0 && b >= n {
            return p.w;
        }
        let ls = self.spans[p.span as usize].style.font.letter_spacing;
        let r = if p.lvl & 1 == 1 { n - b.min(n)..n - a } else { a..b.min(n) };
        sh.glyphs[r].iter().map(|g| g.advance + if g.first { ls } else { 0.0 }).sum()
    }
    /// The innermost common ancestor of two spans.
    fn common(&self, a: u32, b: u32) -> u32 {
        let mut x = a;
        loop {
            let mut y = b;
            loop {
                if x == y {
                    return x;
                }
                if y == 0 {
                    break;
                }
                y = self.spans[y as usize].parent;
            }
            if x == 0 {
                return 0;
            }
            x = self.spans[x as usize].parent;
        }
    }
    /// Glyph range in logical order that a text fragment covers, as byte offsets in `text`.
    pub fn frag_bytes(&self, f: &Frag) -> Option<(usize, usize)> {
        let FK::Text { piece, g0, g1 } = f.k else { return None };
        let p = &self.items[piece as usize];
        let end = self.piece_end(piece as usize);
        let Some(sh) = &p.shaped else { return Some((p.start as usize, end)) };
        let g = &sh.glyphs[g0 as usize..g1 as usize];
        let lo = g.iter().map(|g| g.cluster as usize).min()?;
        let hi = g.iter().map(|g| g.cluster as usize).max()?;
        let next = sh.glyphs.iter().map(|g| g.cluster as usize).filter(|&c| c > hi).min().map_or(end, |c| p.start as usize + c);
        Some((p.start as usize + lo, next))
    }
    fn piece_end(&self, i: usize) -> usize {
        self.items[i + 1..].iter().find(|p| matches!(p.k, PK::Word | PK::Space | PK::Pre | PK::Tab | PK::Zero)).map_or(self.text.len(), |p| p.start as usize)
    }
}

// ---------- building ----------

enum Raw {
    Text(usize, u32),
    Open(u32),
    Close(u32),
    Br(u32, u8),
    Atomic(BoxId, u32),
    Float(BoxId, u32),
    Abs(BoxId, u32),
}

pub struct IfcBuilder {
    buf: String,
    raw: Vec<Raw>,
    spans: Vec<(Rc<Style>, NodeId, u32, bool, bool)>,
    cur: u32,
    /// The text so far ends in collapsible white space.
    space: bool,
    /// Previous character is part of a word (for `capitalize`).
    in_word: bool,
    content: bool,
}

fn wide(c: char) -> bool {
    matches!(c as u32, 0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff01..=0xff60 | 0x20000..=0x3ffff)
}

impl IfcBuilder {
    pub fn new(root: Rc<Style>) -> Self {
        IfcBuilder { buf: String::new(), raw: vec![], spans: vec![(root, NodeId::NONE, 0, false, false)], cur: 0, space: false, in_word: false, content: false }
    }
    pub fn has_content(&self) -> bool {
        self.content
    }
    pub fn box_ids(&self) -> Vec<BoxId> {
        self.raw
            .iter()
            .filter_map(|r| match r {
                Raw::Atomic(b, _) | Raw::Float(b, _) | Raw::Abs(b, _) => Some(*b),
                _ => None,
            })
            .collect()
    }
    fn bidi_open(s: &Style) -> &'static str {
        let rtl = s.text.direction == Direction::Rtl;
        match (s.bx.unicode_bidi, rtl) {
            (UnicodeBidi::Normal, _) => "",
            (UnicodeBidi::Embed, false) => "\u{202a}",
            (UnicodeBidi::Embed, true) => "\u{202b}",
            (UnicodeBidi::Override, false) => "\u{202d}",
            (UnicodeBidi::Override, true) => "\u{202e}",
            (UnicodeBidi::Isolate, false) => "\u{2066}",
            (UnicodeBidi::Isolate, true) => "\u{2067}",
            (UnicodeBidi::IsolateOverride, false) => "\u{2068}\u{202d}",
            (UnicodeBidi::IsolateOverride, true) => "\u{2068}\u{202e}",
            (UnicodeBidi::Plaintext, _) => "\u{2068}",
        }
    }
    fn bidi_close(s: &Style) -> &'static str {
        match s.bx.unicode_bidi {
            UnicodeBidi::Normal => "",
            UnicodeBidi::Embed | UnicodeBidi::Override => "\u{202c}",
            UnicodeBidi::Isolate | UnicodeBidi::Plaintext => "\u{2069}",
            UnicodeBidi::IsolateOverride => "\u{202c}\u{2069}",
        }
    }
    pub fn open(&mut self, s: Rc<Style>, node: NodeId, start: bool) {
        self.spans.push((s.clone(), node, self.cur, start, true));
        self.cur = (self.spans.len() - 1) as u32;
        self.raw.push(Raw::Open(self.cur));
        let b = Self::bidi_open(&s);
        if !b.is_empty() {
            self.raw.push(Raw::Text(self.buf.len(), self.cur));
            self.buf.push_str(b);
        }
        let e = |i: usize| s.bo.w(i) != 0.0 || !s.bx.padding[i].is_zero() || s.bx.margin[i].as_ref().is_some_and(|m| !m.is_zero());
        if start && (e(1) || e(3)) {
            self.content = true;
        }
    }
    pub fn close(&mut self, end: bool) {
        let c = self.cur as usize;
        let s = self.spans[c].0.clone();
        let b = Self::bidi_close(&s);
        if !b.is_empty() {
            self.raw.push(Raw::Text(self.buf.len(), self.cur));
            self.buf.push_str(b);
        }
        self.spans[c].4 = end;
        self.raw.push(Raw::Close(self.cur));
        self.cur = self.spans[c].2;
    }
    pub fn br(&mut self, s: &Rc<Style>) {
        self.raw.push(Raw::Br(self.cur, s.bx.clear as u8));
        self.buf.push('\n');
        self.space = false;
        self.in_word = false;
        self.content = true;
    }
    pub fn wbr(&mut self) {
        self.raw.push(Raw::Text(self.buf.len(), self.cur));
        self.buf.push('\u{200b}');
    }
    pub fn atomic(&mut self, b: BoxId) {
        self.raw.push(Raw::Atomic(b, self.cur));
        self.buf.push('\u{fffc}');
        self.space = false;
        self.in_word = false;
        self.content = true;
    }
    pub fn float(&mut self, b: BoxId) {
        self.raw.push(Raw::Float(b, self.cur));
    }
    pub fn abs(&mut self, b: BoxId) {
        self.raw.push(Raw::Abs(b, self.cur));
    }

    pub fn text(&mut self, text: &str, s: &Rc<Style>) {
        if text.is_empty() {
            return;
        }
        let same = {
            let c = &self.spans[self.cur as usize].0;
            Rc::ptr_eq(c, s) || (Rc::ptr_eq(&c.font, &s.font) && Rc::ptr_eq(&c.text, &s.text))
        };
        if !same {
            self.spans.push((s.clone(), NodeId::NONE, self.cur, false, false));
            let old = self.cur;
            self.cur = (self.spans.len() - 1) as u32;
            self.raw.push(Raw::Open(self.cur));
            self.text(text, s);
            self.raw.push(Raw::Close(self.cur));
            self.cur = old;
            return;
        }
        let t = &s.text;
        let start = self.buf.len();
        self.buf.reserve(text.len());
        if !matches!(self.raw.last(), Some(Raw::Text(_, c)) if *c == self.cur) {
            self.raw.push(Raw::Text(start, self.cur));
        }
        let plain = t.transform == TextTransform::None;
        let (collapse, keep_nl) = match t.ws_collapse {
            WsCollapse::Collapse => (true, false),
            WsCollapse::PreserveBreaks => (true, true),
            WsCollapse::PreserveSpaces => (false, false),
            _ => (false, true),
        };
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' if chars.peek() == Some(&'\n') && keep_nl => {}
                '\n' | '\r' if keep_nl => {
                    if collapse && self.space && self.buf.ends_with(' ') && self.buf.len() > start {
                        self.buf.pop();
                    }
                    self.buf.push('\n');
                    self.raw.push(Raw::Br(self.cur, Clear::None as u8));
                    self.raw.push(Raw::Text(self.buf.len(), self.cur));
                    self.space = collapse;
                    self.in_word = false;
                    self.content = true;
                }
                ' ' | '\t' | '\n' | '\r' | '\x0c' if collapse => {
                    if !self.space {
                        self.buf.push(' ');
                        self.space = true;
                    }
                    self.in_word = false;
                }
                '\n' | '\r' | '\x0c' => self.buf.push(' '),
                ' ' | '\t' => {
                    self.buf.push(c);
                    self.space = false;
                    self.in_word = false;
                    self.content = true;
                }
                _ => {
                    self.space = false;
                    self.content = true;
                    // Control characters are shown, not hidden (css-text §4).
                    let c = if c.is_control() { '\u{fffd}' } else { c };
                    if plain {
                        self.buf.push(c);
                        continue;
                    }
                    match t.transform {
                        TextTransform::Uppercase => self.buf.extend(c.to_uppercase()),
                        TextTransform::Lowercase => {
                            if c == 'Σ' && self.in_word && !chars.peek().is_some_and(|c| c.is_alphabetic()) {
                                self.buf.push('ς');
                            } else {
                                self.buf.extend(c.to_lowercase())
                            }
                        }
                        TextTransform::Capitalize if !self.in_word && c.is_alphanumeric() => match c {
                            'ǆ' | 'Ǆ' => self.buf.push('ǅ'),
                            'ß' => self.buf.push_str("Ss"),
                            _ => self.buf.extend(c.to_uppercase()),
                        },
                        TextTransform::FullWidth => self.buf.push(match c {
                            '!'..='~' => char::from_u32(c as u32 + 0xfee0).unwrap(),
                            _ => c,
                        }),
                        _ => self.buf.push(c),
                    }
                    self.in_word = c.is_alphanumeric() || (self.in_word && matches!(c, '\'' | '’' | '\u{ad}' | '\u{300}'..='\u{36f}'));
                }
            }
        }
    }

    pub fn finish(mut self, _s: &Rc<Style>, fonts: &FontCx) -> Ifc {
        while self.cur != 0 {
            self.close(false);
        }
        let IfcBuilder { buf, raw, spans, .. } = self;
        let spans: Vec<Span> = spans
            .into_iter()
            .map(|(style, node, parent, es, ee)| {
                let font = fonts.id(&style.font);
                let m = fonts.metrics_of(font);
                let lh = line_height_px(&style.font, &m);
                Span { font, m, lh, style, node, parent, edge_start: es, edge_end: ee, rel: (0.0, 0.0) }
            })
            .collect();
        let root = &spans[0].style;
        let rtl = root.text.direction == Direction::Rtl;
        let plaintext = root.bx.unicode_bidi == UnicodeBidi::Plaintext;
        // Bidi levels.
        let need_bidi = rtl || plaintext || buf.chars().any(|c| matches!(c as u32, 0x590..=0x8ff | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069 | 0xfb1d..=0xfdff | 0xfe70..=0xfeff | 0x10800..=0x10fff | 0x1e800..=0x1efff));
        let bidi = need_bidi.then(|| {
            let base = if plaintext { None } else { Some(if rtl { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() }) };
            if matches!(root.bx.unicode_bidi, UnicodeBidi::Override | UnicodeBidi::IsolateOverride) {
                let lvl = if rtl { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
                return vec![lvl; buf.len()];
            }
            unicode_bidi::BidiInfo::new(&buf, base).levels
        });
        let base_lvl = rtl as u8;
        // Line breaking opportunities, by byte offset.
        let fast = buf.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b' ' | b'\n' | b',' | b'.' | b':' | b';' | b'\'' | b'"' | b'(' | b')' | b'&' | b'*' | b'#' | b'@' | b'=' | b'<' | b'>' | b'_' | b'~' | b'`' | b'^')
        });
        let mut opp: Vec<u8> = vec![];
        if !fast {
            opp = vec![0u8; buf.len() + 1];
            for ((i, _), (_, b)) in buf.char_indices().zip(analyze(buf.chars())) {
                opp[i] = matches!(b, Boundary::Line | Boundary::Mandatory) as u8;
            }
        }
        let mut ifc = Ifc { text: buf, items: Vec::with_capacity(raw.len() * 2), spans, lines: vec![], frags: vec![], extra: vec![], rtl, bidi: false };
        let level = |i: usize| bidi.as_ref().map_or(0, |b| b.get(i).map_or(base_lvl, |l| l.number()));
        let mut prev: Option<(char, u32)> = None;
        let mut offs = 0usize;
        let buf = std::mem::take(&mut ifc.text);
        // Decide whether the opportunity between two characters is enabled by `white-space` etc.
        let allowed = |ifc: &Ifc, prev: Option<(char, u32)>, at: usize, c: char, span: u32| -> bool {
            let Some((pc, ps)) = prev else { return false };
            let sp = matches!(pc, ' ' | '\t' | '\u{200b}');
            let own = if sp { ps } else if ps == span { span } else { ifc.common(ps, span) };
            let st = &ifc.spans[own as usize];
            if !st.wraps() {
                return false;
            }
            if st.style.text.line_break == LineBreak::Anywhere {
                return true;
            }
            if fast {
                return sp;
            }
            let o = opp[at] != 0;
            match st.style.text.word_break {
                WordBreak::KeepAll if o && !sp => !((pc.is_alphanumeric() || wide(pc)) && (c.is_alphanumeric() || wide(c)) && pc != '-'),
                _ => {
                    if pc == '\u{ad}' && st.style.text.hyphens == Hyphens::None {
                        return false;
                    }
                    o
                }
            }
        };
        for (ri, r) in raw.iter().enumerate() {
            let push = |ifc: &mut Ifc, k, span, start, lvl, flags| ifc.items.push(Piece { k, lvl, flags, span, start, w: 0.0, shaped: None });
            match *r {
                Raw::Open(s) => push(&mut ifc, PK::Open, s, 0, 0, 0),
                Raw::Close(s) => push(&mut ifc, PK::Close, s, 0, 0, 0),
                Raw::Float(b, s) => push(&mut ifc, PK::Float, s, b, 0, 0),
                Raw::Abs(b, s) => push(&mut ifc, PK::Abs, s, b, 0, 0),
                Raw::Br(s, clear) => {
                    push(&mut ifc, PK::Br, s, clear as u32, base_lvl, 0);
                    offs = buf[offs..].find('\n').map_or(buf.len(), |i| offs + i + 1);
                    prev = None;
                }
                Raw::Atomic(b, s) => {
                    let ok = allowed(&ifc, prev, offs, '\u{fffc}', s);
                    push(&mut ifc, PK::Atomic, s, b, level(offs), ok as u8);
                    prev = Some(('\u{fffc}', s));
                    offs += 3;
                }
                Raw::Text(start, span) => {
                    let mut end = buf.len();
                    for r in &raw[ri + 1..] {
                        match r {
                            Raw::Text(s, _) => {
                                end = *s;
                                break;
                            }
                            Raw::Br(..) => {
                                end = start + buf[start..].find('\n').unwrap_or(buf.len() - start);
                                break;
                            }
                            Raw::Atomic(..) => {
                                end = start + buf[start..].find('\u{fffc}').unwrap_or(buf.len() - start);
                                break;
                            }
                            _ => {}
                        }
                    }
                    let st = ifc.spans[span as usize].style.clone();
                    let (font, m) = (ifc.spans[span as usize].font, ifc.spans[span as usize].m);
                    let f = &st.font;
                    let ls = f.letter_spacing;
                    let ws = st.text.ws_collapse;
                    let space_w = m.space + ls + f.word_spacing.resolve(m.space);
                    let mut i = start;
                    let t = &buf[..end];
                    while i < end {
                        let c = t[i..].chars().next().unwrap();
                        let lvl = level(i);
                        match c {
                            ' ' if matches!(ws, WsCollapse::Collapse | WsCollapse::PreserveBreaks) => {
                                ifc.items.push(Piece { k: PK::Space, lvl, flags: 0, span, start: i as u32, w: space_w, shaped: None });
                                prev = Some((c, span));
                                i += 1;
                            }
                            ' ' => {
                                let mut j = i + 1;
                                let bs = ws == WsCollapse::BreakSpaces;
                                while !bs && j < end && t.as_bytes()[j] == b' ' && level(j) == lvl {
                                    j += 1;
                                }
                                let mut fl = 0;
                                if bs && st.text.wrap == TextWrap::Wrap && prev.is_some_and(|p| matches!(p.0, ' ' | '\t')) {
                                    fl = BRK;
                                }
                                ifc.items.push(Piece { k: PK::Pre, lvl, flags: fl, span, start: i as u32, w: space_w * (j - i) as f32, shaped: None });
                                prev = Some((c, span));
                                i = j;
                            }
                            '\t' => {
                                ifc.items.push(Piece { k: PK::Tab, lvl, flags: 0, span, start: i as u32, w: 0.0, shaped: None });
                                prev = Some((c, span));
                                i += 1;
                            }
                            '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}' => {
                                let brk = c == '\u{200b}' && allowed(&ifc, prev, i, c, span);
                                ifc.items.push(Piece { k: PK::Zero, lvl, flags: brk as u8, span, start: i as u32, w: 0.0, shaped: None });
                                if matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}') {
                                    prev = Some((c, span));
                                }
                                i += c.len_utf8();
                            }
                            _ => {
                                let mut flags = allowed(&ifc, prev, i, c, span) as u8;
                                let mut j = i;
                                let (mut p, mut e) = (prev, i);
                                for (k, c) in t[i..].char_indices() {
                                    let at = i + k;
                                    if matches!(c, ' ' | '\t' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
                                        || (k > 0 && (level(at) != lvl || k > 2000 || (!fast && allowed(&ifc, p, at, c, span) && st.text.line_break != LineBreak::Anywhere)))
                                    {
                                        break;
                                    }
                                    p = Some((c, span));
                                    e = at + c.len_utf8();
                                    j = if c == '\u{ad}' { j } else { e };
                                }
                                prev = p;
                                let shy = p.is_some_and(|p| p.0 == '\u{ad}');
                                if shy && st.text.hyphens != Hyphens::None {
                                    flags |= SHY;
                                }
                                let word = &t[i..j.max(i)];
                                if wide(c) {
                                    flags |= CJK;
                                }
                                let sh = fonts.shape(font, word, lvl & 1 == 1);
                                let w = sh.width + ls * sh.clusters as f32;
                                let w = if word.starts_with('\u{a0}') || word.contains('\u{a0}') { w + word.matches('\u{a0}').count() as f32 * f.word_spacing.resolve(m.space) } else { w };
                                ifc.items.push(Piece { k: PK::Word, lvl, flags, span, start: i as u32, w, shaped: Some(sh) });
                                i = e;
                            }
                        }
                    }
                    offs = end;
                }
            }
        }
        ifc.text = buf;
        ifc.items.shrink_to_fit();
        ifc.spans.shrink_to_fit();
        ifc.text.shrink_to_fit();
        // Inline box edges take the level of their content.
        if bidi.is_some() {
            ifc.bidi = ifc.items.iter().any(|p| p.lvl != 0);
            let n = ifc.items.len();
            let mut lv = base_lvl;
            for i in (0..n).rev() {
                match ifc.items[i].k {
                    PK::Open | PK::Float | PK::Abs => ifc.items[i].lvl = lv,
                    PK::Close => {}
                    PK::Br => lv = base_lvl,
                    _ => lv = ifc.items[i].lvl,
                }
            }
            lv = base_lvl;
            for i in 0..n {
                match ifc.items[i].k {
                    PK::Close => ifc.items[i].lvl = lv,
                    _ => lv = ifc.items[i].lvl,
                }
            }
        }
        ifc
    }
}

// ---------- line layout ----------

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pos {
    i: usize,
    g: usize,
}
#[derive(Clone, Copy)]
struct Leaf {
    i: u32,
    g0: u16,
    g1: u16,
    w: f32,
    x: f32,
    ls: u16,
    extra: bool,
    hang: bool,
}
struct LineSpan {
    span: u32,
    group: usize,
    dy: f32,
    x0: f32,
    x1: f32,
    first: bool,
    last: bool,
    text: bool,
    frag: usize,
}
#[derive(Clone, Copy, Default)]
struct Group {
    asc: f32,
    desc: f32,
    /// 0 = root, 1 = top, 2 = bottom
    kind: u8,
    used: bool,
}
impl Group {
    fn add(&mut self, a: f32, d: f32) {
        if self.used {
            self.asc = self.asc.max(a);
            self.desc = self.desc.max(d);
        } else {
            *self = Group { asc: a, desc: d, kind: self.kind, used: true };
        }
    }
}

const EPS: f32 = 1.0 / 64.0;

/// Ascent and descent of an inline box including half-leading.
fn leading(m: &Metrics, lh: f32) -> (f32, f32) {
    let half = ((lh - (m.ascent + m.descent)) / 2.0).floor();
    let a = m.ascent + half;
    (a, lh - a)
}

pub struct IfcResult {
    pub h: f32,
    pub first: f32,
    pub last: f32,
}

impl Cx<'_> {
    /// Lay out the boxes that take part in lines so that their sizes are known.
    fn layout_atomics(&mut self, ifc: &mut Ifc, w: f32, cb_h: Option<f32>) {
        for p in &mut ifc.items {
            match p.k {
                PK::Atomic | PK::Float => {
                    let mut cs = Cs::new(w, cb_h);
                    cs.shrink = true;
                    self.layout(p.start, &cs, None);
                    let b = self.b(p.start);
                    p.w = b.w + b.margin[1] + b.margin[3];
                }
                _ => {}
            }
        }
    }

    pub fn layout_ifc(&mut self, b: BoxId, x0: f32, y0: f32, w: f32, cb_h: Option<f32>, bfc: Bfc) -> IfcResult {
        let mut ifc = self.bm(b).ifc.take().unwrap();
        ifc.lines.clear();
        ifc.frags.clear();
        ifc.extra.clear();
        self.layout_atomics(&mut ifc, w, cb_h);
        for i in 1..ifc.spans.len() {
            let s = &ifc.spans[i];
            let mut rel = ifc.spans[s.parent as usize].rel;
            if s.style.bx.position == Position::Relative {
                let r = rel_offset(&s.style, w, cb_h);
                rel = (rel.0 + r.0, rel.1 + r.1);
            }
            ifc.spans[i].rel = rel;
        }
        let bs = self.b(b).style.clone();
        let quirks = self.quirks;
        let n = ifc.items.len();
        let mut pos = Pos { i: 0, g: 0 };
        let mut y = y0;
        let mut res = IfcResult { h: 0.0, first: f32::NAN, last: f32::NAN };
        let (ra, rd) = leading(&ifc.spans[0].m, ifc.spans[0].lh);
        let strut_h = (ra + rd).max(0.0);
        let indent = lp(&bs.text.indent, w);
        let mut first_line = true;
        let clamp = bs.bx.line_clamp.map(|c| c as usize);
        let mut queued: Vec<BoxId> = vec![];
        let ellipsis = bs.bx.text_overflow == TextOverflow::Ellipsis && bs.bx.overflow[0] != Overflow::Visible;
        while pos.i < n {
            let mark = self.floats[bfc.id].mark();
            let mut min_h = strut_h.max(1.0);
            let mut tries = 0;
            // Break one line; retried when it turns out taller than assumed next to floats.
            let (end, forced, hyphen, l, r, leaves, spans, asc, desc, real, groups) = loop {
                tries += 1;
                let ind = if first_line { indent } else { 0.0 };
                let (mut l, mut r) = self.floats[bfc.id].band(bfc.y + y, bfc.y + y + min_h, bfc.x + x0, bfc.x + x0 + w);
                let had_floats = l > bfc.x + x0 + EPS || r < bfc.x + x0 + w - EPS;
                let (end, forced, hyphen, fits) = self.break_line(&ifc, pos, ind, &mut l, &mut r, w, bfc, y, &mut queued, x0);
                if !fits && had_floats && tries < 200 {
                    // Not even the first unbreakable part fits beside the floats: move down.
                    if let Some(ny) = self.floats[bfc.id].next_bottom(bfc.y + y) {
                        self.floats[bfc.id].reset(mark);
                        queued.clear();
                        y = ny - bfc.y;
                        continue;
                    }
                }
                let (leaves, spans, groups, asc, desc, real) = self.collect_line(&mut ifc, pos, end, hyphen, ind, w, quirks);
                let h = asc + desc;
                if real && h > min_h + EPS && tries < 200 && !self.floats[bfc.id].is_empty() {
                    let (l2, r2) = self.floats[bfc.id].band(bfc.y + y, bfc.y + y + h, bfc.x + x0, bfc.x + x0 + w);
                    if l2 > l + EPS || r2 < r - EPS {
                        self.floats[bfc.id].reset(mark);
                        queued.clear();
                        min_h = h;
                        continue;
                    }
                }
                break (end, forced, hyphen, l - bfc.x, r - bfc.x, leaves, spans, asc, desc, real, groups);
            };
            let _ = hyphen;
            let last_line = forced || end.i >= n;
            let mut h = if real { asc + desc } else { 0.0 };
            let mut end = end;
            let clamped = real && clamp == Some(ifc.lines.len() + 1) && ifc.items[end.i.min(n)..].iter().any(|p| !matches!(p.k, PK::Space | PK::Close | PK::Open | PK::Zero));
            if real || !leaves.is_empty() {
                let ind = if first_line { indent } else { 0.0 };
                let over = self.place_line(&mut ifc, leaves, spans, &groups, l, r, ind, y, asc, h, last_line, &bs, x0, ellipsis, clamped, real);
                let _ = over;
            }
            if real {
                let base = y + asc;
                if res.first.is_nan() {
                    res.first = base;
                }
                res.last = base;
                first_line = false;
            }
            // Clearing breaks.
            if forced && end.i > 0 {
                let p = &ifc.items[end.i - 1];
                if p.k == PK::Br && p.start != Clear::None as u32 {
                    let side = match p.start as u8 {
                        x if x == Clear::Left as u8 => Clear::Left,
                        x if x == Clear::Right as u8 => Clear::Right,
                        _ => Clear::Both,
                    };
                    let c = self.floats[bfc.id].clear(side) - bfc.y;
                    if c > y + h {
                        h = c - y;
                    }
                }
            }
            y += h;
            for f in std::mem::take(&mut queued) {
                self.place_float(f, x0, w, y, bfc);
            }
            if clamped {
                // Hide everything after the clamp.
                for p in &ifc.items[end.i..] {
                    if p.k == PK::Atomic {
                        let b = self.bm(p.start);
                        b.x = -1e6;
                    }
                }
                end.i = n;
            }
            debug_assert!(end != pos);
            if end == pos {
                break;
            }
            pos = end;
        }
        res.h = y - y0;
        ifc.lines.shrink_to_fit();
        ifc.frags.shrink_to_fit();
        self.bm(b).ifc = Some(ifc);
        res
    }

    fn tab_width(ifc: &Ifc, p: &Piece, x: f32) -> f32 {
        let s = &ifc.spans[p.span as usize];
        let sp = s.m.space + s.style.font.letter_spacing + s.style.font.word_spacing.resolve(s.m.space);
        let t = match s.style.text.tab_size {
            TabSize::Num(n) => n * sp,
            TabSize::Len(l) => l,
        };
        if t <= 0.0 {
            return 0.0;
        }
        let mut next = ((x / t + 1e-3).floor() + 1.0) * t;
        if next - x < s.m.zero_advance / 2.0 {
            next += t;
        }
        next - x
    }

    /// Find where the line starting at `from` ends. Returns (end, forced break, hyphenate, fits).
    #[allow(clippy::too_many_arguments)]
    fn break_line(&mut self, ifc: &Ifc, from: Pos, indent: f32, l: &mut f32, r: &mut f32, cb_w: f32, bfc: Bfc, y: f32, queued: &mut Vec<BoxId>, x0: f32) -> (Pos, bool, bool, bool) {
        let n = ifc.items.len();
        let mut avail = *r - *l;
        let mut w = indent;
        let mut trail = 0.0;
        let mut any = false;
        let mut lead = from.g == 0;
        let mut last: Option<(Pos, bool)> = None;
        let mut opens: Option<usize> = None;
        let mut i = from.i;
        let mut g = from.g;
        let mut shy: Option<f32> = None;
        let mut fits = true;
        while i < n {
            let p = &ifc.items[i];
            let sp = &ifc.spans[p.span as usize];
            if p.flags & BRK != 0 && any && g == 0 {
                let at = Pos { i: opens.unwrap_or(i), g: 0 };
                let hy = shy.map_or(0.0, |s| s);
                let over = w - trail + hy > avail + EPS;
                if over && last.is_none() {
                    fits = false;
                    return (at, false, shy.is_some(), fits);
                }
                if !over {
                    last = Some((at, shy.is_some()));
                }
            }
            let mut need = match p.k {
                PK::Word => ifc.part(p, g, usize::MAX),
                PK::Atomic => p.w,
                PK::Open | PK::Close => ifc.edge(p, cb_w),
                PK::Tab => Self::tab_width(ifc, p, w),
                PK::Space if !any || lead => 0.0,
                PK::Space | PK::Pre => p.w,
                PK::Float => {
                    let b = p.start;
                    if !any || (queued.is_empty() && w - trail + p.w <= avail + EPS) {
                        self.place_float(b, x0, cb_w, y, bfc);
                        let (nl, nr) = self.floats[bfc.id].band(bfc.y + y, bfc.y + y + 1.0, bfc.x + x0, bfc.x + x0 + cb_w);
                        *l = l.max(nl);
                        *r = r.min(nr);
                        avail = *r - *l;
                    } else {
                        queued.push(b);
                    }
                    i += 1;
                    continue;
                }
                PK::Br => return (Pos { i: i + 1, g: 0 }, true, false, fits && (w - trail <= avail + EPS || !any)),
                PK::Abs | PK::Zero => 0.0,
            };
            let hangs = match p.k {
                PK::Space => true,
                PK::Pre | PK::Tab => sp.style.text.ws_collapse != WsCollapse::BreakSpaces,
                _ => false,
            };
            if !hangs && need > 0.0 && w + need > avail + EPS {
                if matches!(p.k, PK::Pre | PK::Tab) && any && sp.wraps() && (last.is_none() && sp.anywhere() || sp.break_all()) {
                    return (Pos { i: opens.unwrap_or(i), g: 0 }, false, false, fits);
                }
                let ba = p.k == PK::Word && sp.break_all() && sp.wraps();
                if let (Some((at, hy)), false) = (last, ba) {
                    // Floats after the break belong to the next line.
                    return (at, false, hy, fits);
                }
                if p.k == PK::Word && sp.wraps() && sp.anywhere() {
                    let sh = p.shaped.as_ref().unwrap();
                    let total = sh.glyphs.len();
                    let rtl = p.lvl & 1 == 1;
                    let at = |k: usize| if rtl { &sh.glyphs[total - 1 - k] } else { &sh.glyphs[k] };
                    let ls = sp.style.font.letter_spacing;
                    let (mut k, mut good, mut ww) = (g, g, w);
                    while k < total {
                        // One cluster.
                        let c = at(k).cluster;
                        let mut cw = 0.0;
                        let mut e = k;
                        while e < total && at(e).cluster == c {
                            cw += at(e).advance + if at(e).first { ls } else { 0.0 };
                            e += 1;
                        }
                        if ww + cw > avail + EPS && (any || good > g) {
                            break;
                        }
                        if ww + cw > avail + EPS {
                            fits = false;
                        }
                        ww += cw;
                        k = e;
                        good = e;
                    }
                    if good > g && good < total {
                        return (Pos { i, g: good }, false, false, fits);
                    }
                    if good == g && any {
                        if let (Some((at, hy)), true) = (last, !ba) {
                            return (at, false, hy, fits);
                        }
                        return (Pos { i: opens.unwrap_or(i), g: 0 }, false, false, fits);
                    }
                    need = ww - w;
                } else if last.is_none() {
                    fits = false;
                }
            }
            w += need;
            match p.k {
                PK::Space => {
                    if any {
                        trail += need;
                    }
                }
                PK::Pre | PK::Tab if hangs => {
                    trail += need;
                    any = true;
                    lead = false;
                }
                PK::Word | PK::Atomic | PK::Pre | PK::Tab => {
                    any = true;
                    lead = false;
                    trail = 0.0;
                }
                PK::Open | PK::Close if need != 0.0 => any = true,
                _ => {}
            }
            shy = match p.k {
                PK::Word if p.flags & SHY != 0 => Some(self.fonts.shape(sp.font, "\u{2010}", false).width),
                PK::Close | PK::Open | PK::Abs => shy,
                _ => None,
            };
            opens = match p.k {
                PK::Open => opens.or(Some(i)),
                PK::Abs => opens,
                _ => None,
            };
            i += 1;
            g = 0;
        }
        (Pos { i: n, g: 0 }, false, false, fits)
    }

    /// Gather the visible leaves of a line and its vertical metrics.
    #[allow(clippy::type_complexity)]
    fn collect_line(&mut self, ifc: &mut Ifc, from: Pos, end: Pos, hyphen: bool, indent: f32, cb_w: f32, quirks: bool) -> (Vec<Leaf>, Vec<LineSpan>, Vec<Group>, f32, f32, bool) {
        let mut leaves: Vec<Leaf> = Vec::with_capacity(end.i - from.i + 1);
        let mut spans: Vec<LineSpan> = vec![];
        let mk = |span: u32, first: bool| LineSpan { span, group: 0, dy: 0.0, x0: f32::MAX, x1: f32::MIN, first, last: false, text: false, frag: usize::MAX };
        // Spans still open at the start of the line.
        let mut stack: Vec<u16> = vec![0];
        spans.push(mk(0, false));
        {
            let mut chain = vec![];
            if let Some(p) = ifc.items.get(from.i) {
                let mut s = match p.k {
                    PK::Open => ifc.spans[p.span as usize].parent,
                    _ => p.span,
                };
                while s != 0 {
                    chain.push(s);
                    s = ifc.spans[s as usize].parent;
                }
            }
            for s in chain.into_iter().rev() {
                spans.push(mk(s, false));
                stack.push((spans.len() - 1) as u16);
            }
        }
        let mut real = false;
        // Collapsible spaces vanish up to the first content, whatever inline box edges precede it.
        let mut any = false;
        let mut x = indent;
        let mut i = from.i;
        let mut g = from.g;
        while i < end.i || (i == end.i && end.g > 0) {
            let p = &ifc.items[i];
            let ls = *stack.last().unwrap();
            let mut leaf = Leaf { i: i as u32, g0: 0, g1: 0, w: 0.0, x: 0.0, ls, extra: false, hang: false };
            match p.k {
                PK::Word => {
                    let e = if i == end.i { end.g } else { p.shaped.as_ref().unwrap().glyphs.len() };
                    leaf.g0 = g as u16;
                    leaf.g1 = e as u16;
                    leaf.w = ifc.part(p, g, e);
                    spans[ls as usize].text = true;
                    real = true;
                    any = true;
                }
                PK::Space => {
                    if !any {
                        i += 1;
                        continue;
                    }
                    leaf.w = p.w;
                }
                PK::Pre | PK::Tab => {
                    leaf.w = if p.k == PK::Tab { Self::tab_width(ifc, p, x) } else { p.w };
                    spans[ls as usize].text = true;
                    real = true;
                    any = true;
                }
                PK::Atomic => {
                    leaf.w = p.w;
                    real = true;
                    any = true;
                }
                PK::Open => {
                    spans.push(mk(p.span, true));
                    leaf.ls = (spans.len() - 1) as u16;
                    stack.push(leaf.ls);
                    leaf.w = ifc.edge(p, cb_w);
                    if leaf.w != 0.0 {
                        real = true;
                    }
                }
                PK::Close => {
                    leaf.w = ifc.edge(p, cb_w);
                    if leaf.w != 0.0 {
                        real = true;
                    }
                    spans[ls as usize].last = true;
                    stack.pop();
                    if stack.is_empty() {
                        stack.push(0);
                    }
                }
                PK::Br => {
                    real = true;
                    spans[ls as usize].text = true;
                }
                PK::Abs => {}
                PK::Zero | PK::Float => {
                    i += 1;
                    g = 0;
                    continue;
                }
            }
            if p.k != PK::Br {
                x += leaf.w;
                leaves.push(leaf);
            }
            i += 1;
            g = 0;
            if i > end.i {
                break;
            }
        }
        if hyphen {
            if let Some(k) = leaves.iter().rposition(|l| ifc.items[l.i as usize].k == PK::Word) {
                let span = ifc.items[leaves[k].i as usize].span;
                let sh = self.fonts.shape(ifc.spans[span as usize].font, "\u{2010}", false);
                let l = Leaf { i: ifc.extra.len() as u32, g0: 0, g1: 0, w: sh.width, x: 0.0, ls: leaves[k].ls, extra: true, hang: false };
                ifc.extra.push((sh, span));
                leaves.insert(k + 1, l);
            }
        }
        // Trailing white space: collapsible spaces go away, preserved ones hang.
        let mut k = leaves.len();
        while k > 0 {
            k -= 1;
            if leaves[k].extra {
                break;
            }
            match ifc.items[leaves[k].i as usize].k {
                PK::Space => {
                    leaves.remove(k);
                }
                PK::Pre | PK::Tab => {
                    let s = &ifc.spans[ifc.items[leaves[k].i as usize].span as usize].style.text;
                    if s.ws_collapse == WsCollapse::BreakSpaces || !(s.wrap == TextWrap::Wrap) {
                        break;
                    }
                    leaves[k].hang = true;
                }
                PK::Open | PK::Close | PK::Abs => {}
                _ => break,
            }
        }
        if !real {
            return (leaves, spans, vec![Group::default()], 0.0, 0.0, false);
        }
        // Vertical alignment.
        let mut groups = vec![Group::default()];
        for k in 0..spans.len() {
            let s = &ifc.spans[spans[k].span as usize];
            let (a, d) = leading(&s.m, s.lh);
            if k > 0 {
                let pk = (0..k).rev().find(|&j| spans[j].span == s.parent).unwrap_or(0);
                let (g, dy) = self.valign(&s.style, a, d, &ifc.spans[s.parent as usize], &spans[pk], &mut groups);
                spans[k].group = g;
                spans[k].dy = dy;
            }
            if !quirks || spans[k].text {
                let dy = spans[k].dy;
                groups[spans[k].group].add(a - dy, d + dy);
            }
        }
        for l in &mut leaves {
            if l.extra {
                continue;
            }
            let p = &ifc.items[l.i as usize];
            match p.k {
                PK::Word => {
                    let sh = p.shaped.as_ref().unwrap();
                    let ls = &spans[l.ls as usize];
                    if sh.fb_ascent > 0.0 && ifc.spans[p.span as usize].style.font.line_height == LineHeight::Normal {
                        groups[ls.group].add(sh.fb_ascent.round() - ls.dy, sh.fb_descent.round() + ls.dy);
                    }
                }
                PK::Atomic => {
                    let b = self.b(p.start);
                    let h = b.h + b.margin[0] + b.margin[2];
                    let base = match b.style.bx.display {
                        Display::InlineBlock | Display::Inline | Display::InlineListItem => b.base_last,
                        _ => b.base,
                    };
                    let a = if base.is_nan() { h } else { base + b.margin[0] };
                    let st = b.style.clone();
                    let ls = &spans[l.ls as usize];
                    let (g, dy) = self.valign(&st, a, h - a, &ifc.spans[p.span as usize], ls, &mut groups);
                    groups[g].add(a - dy, h - a + dy);
                    // Remember the alignment for placement.
                    l.g0 = g as u16;
                    l.x = dy - a;
                }
                _ => {}
            }
        }
        let (mut asc, mut desc) = (groups[0].asc, groups[0].desc);
        for g in &groups[1..] {
            if g.used {
                let over = g.asc + g.desc - (asc + desc);
                if over > 0.0 {
                    if g.kind == 1 {
                        desc += over;
                    } else {
                        asc += over;
                    }
                }
            }
        }
        (leaves, spans, groups, asc, desc, true)
    }

    /// Baseline shift (positive = down) and alignment group of a box with extents `a`/`d`.
    fn valign(&self, s: &Style, a: f32, d: f32, parent: &Span, pl: &LineSpan, groups: &mut Vec<Group>) -> (usize, f32) {
        let pm = &parent.m;
        let shift = match &s.bx.valign {
            VAlign::Baseline => 0.0,
            VAlign::Sub => (parent.style.font.size / 5.0 + 1.0).floor(),
            VAlign::Super => -(parent.style.font.size / 3.0 + 1.0).floor(),
            VAlign::TextTop => a - pm.ascent,
            VAlign::TextBottom => pm.descent - d,
            VAlign::Middle => {
                let v = -pm.x_height / 2.0 - (d - a) / 2.0;
                v.round()
            }
            VAlign::Lp(l) => {
                let lh = line_height_px(&s.font, &self.fonts.metrics(&s.font));
                -lp(l, lh)
            }
            VAlign::Top | VAlign::Bottom => {
                groups.push(Group { kind: if s.bx.valign == VAlign::Top { 1 } else { 2 }, ..Default::default() });
                return (groups.len() - 1, 0.0);
            }
        };
        (pl.group, pl.dy + shift)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_line(&mut self, ifc: &mut Ifc, mut leaves: Vec<Leaf>, mut spans: Vec<LineSpan>, groups: &[Group], l: f32, r: f32, indent: f32, y: f32, asc: f32, h: f32, last_line: bool, bs: &Style, x0: f32, ellipsis: bool, clamped: bool, real: bool) -> bool {
        let rtl = ifc.rtl;
        let lvl = |ifc: &Ifc, lf: &Leaf| if lf.extra { ifc.rtl as u8 } else if lf.hang { ifc.rtl as u8 } else { ifc.items[lf.i as usize].lvl };
        let mut tw: f32 = leaves.iter().filter(|l| !l.hang).map(|l| l.w).sum();
        let avail = r - l - indent;
        // Truncate with an ellipsis.
        if (ellipsis && tw > avail + EPS || clamped) && real {
            let k = leaves.iter().position(|l| !l.extra && ifc.items[l.i as usize].k == PK::Word).unwrap_or(0);
            let span = leaves.get(k).filter(|l| !l.extra).map_or(0, |l| ifc.items[l.i as usize].span);
            let sh = self.fonts.shape(ifc.spans[0].font, "\u{2026}", false);
            let _ = span;
            let room = avail - sh.width;
            let mut x = 0.0;
            let mut cut = leaves.len();
            for k in 0..leaves.len() {
                let lf = leaves[k];
                if x + lf.w > room + EPS {
                    cut = k;
                    if !lf.extra && ifc.items[lf.i as usize].k == PK::Word {
                        let p = &ifc.items[lf.i as usize];
                        let mut e = lf.g0 as usize;
                        while e < lf.g1 as usize && x + ifc.part(p, lf.g0 as usize, e + 1) <= room + EPS {
                            e += 1;
                        }
                        if e > lf.g0 as usize {
                            leaves[k].g1 = e as u16;
                            leaves[k].w = ifc.part(&ifc.items[lf.i as usize], lf.g0 as usize, e);
                            cut = k + 1;
                        }
                    }
                    break;
                }
                x += lf.w;
            }
            for lf in &leaves[cut..] {
                if !lf.extra && ifc.items[lf.i as usize].k == PK::Atomic {
                    self.bm(ifc.items[lf.i as usize].start).x = -1e6;
                }
            }
            leaves.truncate(cut);
            while leaves.last().is_some_and(|l| !l.extra && ifc.items[l.i as usize].k == PK::Space) {
                leaves.pop();
            }
            leaves.push(Leaf { i: ifc.extra.len() as u32, g0: 0, g1: 0, w: sh.width, x: 0.0, ls: 0, extra: true, hang: false });
            ifc.extra.push((sh, 0));
            tw = leaves.iter().map(|l| l.w).sum();
        }
        // Alignment.
        use TextAlign as A;
        let mut al = bs.text.align;
        if last_line && !matches!(al, A::JustifyAll) {
            al = match bs.text.align_last {
                TextAlignLast::Auto => {
                    if al == A::Justify {
                        A::Start
                    } else {
                        al
                    }
                }
                TextAlignLast::Start => A::Start,
                TextAlignLast::End => A::End,
                TextAlignLast::Left => A::Left,
                TextAlignLast::Right => A::Right,
                TextAlignLast::Center => A::Center,
                TextAlignLast::Justify => A::Justify,
            };
        }
        let free = avail - tw;
        let off = match al {
            A::Justify | A::JustifyAll => {
                if free > 0.0 {
                    let opp = |ifc: &Ifc, l: &Leaf, next: Option<&Leaf>| -> bool {
                        if l.extra || l.hang {
                            return false;
                        }
                        let p = &ifc.items[l.i as usize];
                        match p.k {
                            PK::Space | PK::Pre => true,
                            PK::Word => p.flags & CJK != 0 && next.is_some_and(|n| !n.extra && ifc.items[n.i as usize].k == PK::Word),
                            _ => false,
                        }
                    };
                    let cnt: usize = (0..leaves.len()).filter(|&k| opp(ifc, &leaves[k], leaves.get(k + 1))).count();
                    if cnt > 0 {
                        let add = free / cnt as f32;
                        for k in 0..leaves.len() {
                            if opp(ifc, &leaves[k], leaves.get(k + 1)) {
                                leaves[k].w += add;
                            }
                        }
                        tw += free;
                        0.0
                    } else if rtl {
                        free
                    } else {
                        0.0
                    }
                } else if rtl {
                    free
                } else {
                    0.0
                }
            }
            A::Center | A::WebkitCenter => {
                if free > 0.0 {
                    free / 2.0
                } else if rtl {
                    free
                } else {
                    0.0
                }
            }
            A::Left | A::WebkitLeft => {
                if free < 0.0 && rtl {
                    free
                } else {
                    0.0
                }
            }
            A::Right | A::WebkitRight => {
                if free < 0.0 && !rtl {
                    0.0
                } else {
                    free
                }
            }
            A::End if rtl => free.min(0.0),
            A::End => free.max(0.0),
            _ if rtl => free,
            _ => 0.0,
        };
        // Visual order.
        let mut order: Vec<usize> = (0..leaves.len()).collect();
        if ifc.bidi || rtl {
            let max = leaves.iter().map(|l| lvl(ifc, l)).max().unwrap_or(0);
            let mut v = max;
            while v >= 1 {
                let mut i = 0;
                while i < order.len() {
                    if lvl(ifc, &leaves[order[i]]) >= v {
                        let s = i;
                        while i < order.len() && lvl(ifc, &leaves[order[i]]) >= v {
                            i += 1;
                        }
                        order[s..i].reverse();
                    } else {
                        i += 1;
                    }
                }
                v -= 1;
            }
        }
        // An inline box's start and end edges go to its visually outermost ends.
        let mixed = (ifc.bidi || rtl) && spans.len() > 1;
        if mixed {
            for k in (1..spans.len()).rev() {
                let ltr = ifc.spans[spans[k].span as usize].style.text.direction == Direction::Ltr;
                for (kind, front) in [(PK::Open, ltr), (PK::Close, !ltr)] {
                    let edge = |v: &usize| !leaves[*v].extra && leaves[*v].ls as usize == k && ifc.items[leaves[*v].i as usize].k == kind;
                    let Some(at) = order.iter().position(edge) else { continue };
                    let e = order.remove(at);
                    let inside = |v: &usize| in_span(ifc, &spans, leaves[*v].ls as usize, k);
                    let to = if front { order.iter().position(inside) } else { order.iter().rposition(inside).map(|p| p + 1) };
                    order.insert(to.unwrap_or(at), e);
                }
            }
        }
        let line_x = l + off + if rtl { 0.0 } else { indent };
        let mut x = line_x;
        if rtl {
            // Hanging spaces extend past the start of the visual line.
            x -= leaves.iter().filter(|l| l.hang).map(|l| l.w).sum::<f32>();
        }
        let mut xs = vec![0.0f32; leaves.len()];
        for &k in &order {
            xs[k] = x;
            x += leaves[k].w;
        }
        let base_of = |g: usize| match groups[g].kind {
            0 => y + asc,
            1 => y + groups[g].asc,
            _ => y + h - groups[g].desc,
        };
        let f0 = ifc.frags.len() as u32;
        // Boxes of spans continued from earlier lines come first.
        let started: Vec<usize> = (1..spans.len()).filter(|&k| !spans[k].first).collect();
        for k in started {
            box_frag(ifc, &mut spans, k);
        }
        for k in 0..leaves.len() {
            let lf = leaves[k];
            let (x, w) = (xs[k], lf.w);
            let ls = lf.ls as usize;
            if lf.extra {
                let sp = &spans[ls];
                let rel = ifc.spans[sp.span as usize].rel;
                let by = base_of(sp.group) + sp.dy + rel.1;
                ifc.frags.push(Frag { x: x + rel.0, y: by, w, k: FK::Extra(lf.i) });
                extend(ifc, &mut spans, ls, x, x + w);
                continue;
            }
            let p = &ifc.items[lf.i as usize];
            let (pk, bid, pspan) = (p.k, p.start, p.span as usize);
            let odd = p.lvl & 1 == 1;
            match pk {
                PK::Word | PK::Space | PK::Pre | PK::Tab => {
                    let sp = &spans[ls];
                    let rel = ifc.spans[sp.span as usize].rel;
                    let by = base_of(sp.group) + sp.dy + rel.1;
                    let (g0, g1) = match &p.shaped {
                        Some(s) if odd => (s.glyphs.len() as u16 - lf.g1, s.glyphs.len() as u16 - lf.g0),
                        _ => (lf.g0, lf.g1),
                    };
                    // Spaces matter for decorations and selection only.
                    if pk == PK::Word || w > 0.0 {
                        ifc.frags.push(Frag { x: x + rel.0, y: by, w, k: FK::Text { piece: lf.i, g0, g1 } });
                    }
                    extend(ifc, &mut spans, ls, x, x + w);
                }
                PK::Atomic => {
                    let rel = ifc.spans[pspan].rel;
                    let top = base_of(lf.g0 as usize) + lf.x;
                    let m = self.b(bid).margin;
                    let cb_w = r - x0;
                    self.place(bid, x + m[3] + rel.0, top + m[0] + rel.1, cb_w, None);
                    let (bx, by) = (self.b(bid).x, self.b(bid).y);
                    ifc.frags.push(Frag { x: bx, y: by, w, k: FK::Atomic(bid) });
                    extend(ifc, &mut spans, ls, x, x + w);
                }
                PK::Open => {
                    box_frag(ifc, &mut spans, ls);
                    // Only the margin lies outside the box.
                    let s = &ifc.spans[pspan].style;
                    let odd = s.text.direction == Direction::Rtl;
                    let mi = if odd { 1 } else { 3 };
                    let m = if w != 0.0 { s.bx.margin[mi].as_ref().map_or(0.0, |m| lp(m, r - l)) } else { 0.0 };
                    let (a, b) = if odd { (x, x + w - m) } else { (x + m, x + w) };
                    extend_own(&mut spans, ls, a, b);
                    let pa = parent_ls(ifc, &spans, ls);
                    extend(ifc, &mut spans, pa, x, x + w);
                }
                PK::Close => {
                    let s = &ifc.spans[pspan].style;
                    let odd = s.text.direction == Direction::Rtl;
                    let mi = if odd { 3 } else { 1 };
                    let m = if w != 0.0 { s.bx.margin[mi].as_ref().map_or(0.0, |m| lp(m, r - l)) } else { 0.0 };
                    let (a, b) = if odd { (x + m, x + w) } else { (x, x + w - m) };
                    extend_own(&mut spans, ls, a, b);
                    let pa = parent_ls(ifc, &spans, ls);
                    extend(ifc, &mut spans, pa, x, x + w);
                }
                PK::Abs => {
                    let inline = self.b(bid).style.bx.orig_inline;
                    let before = leaves[..k].iter().any(|l| l.extra || !matches!(ifc.items[l.i as usize].k, PK::Abs | PK::Open | PK::Close));
                    let (sx, sy) = if inline { (if odd { x + w } else { x }, y) } else { (if rtl { x0 + (r - x0) } else { x0 }, if before { y + h } else { y }) };
                    let b = self.bm(bid);
                    b.x = sx;
                    b.y = sy;
                }
                _ => {}
            }
        }
        let mut more: Vec<(usize, Frag)> = vec![];
        for k in 1..spans.len() {
            let sp = &spans[k];
            if sp.frag == usize::MAX {
                continue;
            }
            let s = &ifc.spans[sp.span as usize];
            let (bt, bb) = (s.style.bo.w(0), s.style.bo.w(2));
            let cb = r - l;
            let (pt, pb) = (lp(&s.style.bx.padding[0], cb), lp(&s.style.bx.padding[2], cb));
            let base = base_of(sp.group) + sp.dy + s.rel.1;
            let (x0, x1) = if sp.x0 > sp.x1 { (line_x, line_x) } else { (sp.x0, sp.x1) };
            let odd = s.style.text.direction == Direction::Rtl;
            let (st, en) = ((sp.first && s.edge_start) as u8, (sp.last && s.edge_end) as u8);
            let edges = if odd { en | st << 1 } else { st | en << 1 };
            let rel = s.rel;
            let hh = s.m.ascent + s.m.descent + bt + bb + pt + pb;
            // Reordering can split the box into pieces that are not next to each other.
            if mixed {
                let mut runs: Vec<(f32, f32, u8)> = vec![];
                let mut open = false;
                for &v in &order {
                    if !in_span(ifc, &spans, leaves[v].ls as usize, k) {
                        open = false;
                        continue;
                    }
                    let lf = &leaves[v];
                    let own = !lf.extra && lf.ls as usize == k;
                    let kind = ifc.items.get(lf.i as usize).filter(|_| own).map(|p| p.k);
                    let m = |i: usize| s.style.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, cb));
                    let (mut a, mut b) = (xs[v], xs[v] + lf.w);
                    let mut e = 0;
                    match kind {
                        Some(PK::Open) if s.edge_start => {
                            e = if odd { 2 } else { 1 };
                            if odd { b -= m(1) } else { a += m(3) }
                        }
                        Some(PK::Close) if s.edge_end => {
                            e = if odd { 1 } else { 2 };
                            if odd { a += m(3) } else { b -= m(1) }
                        }
                        _ => {}
                    }
                    match runs.last_mut() {
                        Some(r) if open => {
                            r.1 = b;
                            r.2 |= e;
                        }
                        _ => runs.push((a, b, e)),
                    }
                    open = true;
                }
                if runs.len() > 1 {
                    for (n, (a, b, e)) in runs.into_iter().enumerate() {
                        let f = Frag { x: a + rel.0, y: base - s.m.ascent - pt - bt, w: b - a, k: FK::Box { span: sp.span, h: hh, edges: e } };
                        if n == 0 { ifc.frags[sp.frag] = f } else { more.push((sp.frag, f)) }
                    }
                    continue;
                }
            }
            let f = &mut ifc.frags[sp.frag];
            *f = Frag { x: x0 + rel.0, y: base - s.m.ascent - pt - bt, w: x1 - x0, k: FK::Box { span: sp.span, h: hh, edges } };
        }
        more.sort_by_key(|m| m.0);
        for (at, f) in more.into_iter().rev() {
            ifc.frags.insert(at + 1, f);
        }
        if real {
            let f1 = ifc.frags.len() as u32;
            ifc.lines.push(Line { y, h, base: y + asc, x: line_x, w: tw, f0, f1 });
        }
        tw > avail
    }

    /// Intrinsic (min-content, max-content) widths of inline content.
    pub fn ifc_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let ifc = self.bm(b).ifc.take().unwrap();
        let (mut min, mut max) = (0f32, 0f32);
        let indent = lp(&self.b(b).style.text.indent, 0.0);
        let (mut line, mut word) = (indent, indent);
        let (mut trail, mut floats) = (0f32, 0f32);
        let mut any = false;
        for p in &ifc.items {
            let sp = &ifc.spans[p.span as usize];
            if p.flags & BRK != 0 {
                min = min.max(word);
                word = 0.0;
            }
            match p.k {
                PK::Word => {
                    let t = &sp.style.text;
                    let any_break = sp.wraps() && (t.overflow_wrap == OverflowWrap::Anywhere || t.word_break == WordBreak::BreakWord || sp.break_all());
                    if any_break {
                        let sh = p.shaped.as_ref().unwrap();
                        let ls = sp.style.font.letter_spacing;
                        let m = sh.glyphs.iter().map(|g| g.advance + ls).fold(0.0, f32::max);
                        min = min.max(word).max(m);
                        word = 0.0;
                    } else {
                        word += p.w;
                    }
                    line += p.w;
                    trail = 0.0;
                    any = true;
                }
                PK::Space => {
                    if any {
                        line += p.w;
                        trail += p.w;
                        if !sp.wraps() {
                            word += p.w;
                        }
                    }
                }
                PK::Pre | PK::Tab => {
                    let w = if p.k == PK::Tab { Self::tab_width(&ifc, p, line) } else { p.w };
                    line += w;
                    if !sp.wraps() || sp.style.text.ws_collapse == WsCollapse::BreakSpaces {
                        word += w;
                        trail = 0.0;
                    } else {
                        trail += w;
                    }
                    any = true;
                }
                PK::Open | PK::Close => {
                    let e = ifc.edge(p, 0.0);
                    line += e;
                    word += e;
                }
                PK::Atomic => {
                    let (a, z) = self.outer_intrinsic(p.start);
                    word += a;
                    line += z;
                    trail = 0.0;
                    any = true;
                }
                PK::Float => {
                    let (a, z) = self.outer_intrinsic(p.start);
                    min = min.max(a);
                    floats += z;
                }
                PK::Br => {
                    max = max.max(line - trail + floats);
                    min = min.max(word);
                    (line, word, trail, floats) = (0.0, 0.0, 0.0, 0.0);
                    any = false;
                }
                PK::Abs | PK::Zero => {}
            }
        }
        max = max.max(line - trail + floats);
        min = min.max(word);
        self.bm(b).ifc = Some(ifc);
        (min.max(0.0), max.max(min).max(0.0))
    }
}

fn parent_ls(ifc: &Ifc, spans: &[LineSpan], k: usize) -> usize {
    let p = ifc.spans[spans[k].span as usize].parent;
    (0..k).rev().find(|&j| spans[j].span == p).unwrap_or(0)
}
/// Whether line span `j` is `k` or inside it.
fn in_span(ifc: &Ifc, spans: &[LineSpan], mut j: usize, k: usize) -> bool {
    while j > k {
        j = parent_ls(ifc, spans, j);
    }
    j == k
}
fn extend_own(spans: &mut [LineSpan], k: usize, a: f32, b: f32) {
    spans[k].x0 = spans[k].x0.min(a.min(b));
    spans[k].x1 = spans[k].x1.max(a.max(b));
}
/// Grow the line fragment of span `k` and of its ancestors to cover `a..b`.
fn extend(ifc: &Ifc, spans: &mut [LineSpan], mut k: usize, a: f32, b: f32) {
    while k != 0 {
        extend_own(spans, k, a, b);
        k = parent_ls(ifc, spans, k);
    }
}
fn box_frag(ifc: &mut Ifc, spans: &mut [LineSpan], k: usize) {
    let s = &ifc.spans[spans[k].span as usize];
    if s.decorated() || s.style.bx.position != Position::Static || !s.style.fx.transform.is_empty() {
        spans[k].frag = ifc.frags.len();
        ifc.frags.push(Frag { x: 0.0, y: 0.0, w: 0.0, k: FK::Box { span: spans[k].span, h: 0.0, edges: 0 } });
    }
}

#[allow(unused)]
fn _assert(_: &Floats) {}
