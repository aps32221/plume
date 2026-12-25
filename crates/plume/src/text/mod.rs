//! Fonts: matching, metrics, shaping (with a word cache) and glyph rasterization.
pub mod db;

use crate::atom::{Atom, FxMap};
use crate::css::props::{Caps, Family, FontS, FontStyle, Generic, Kerning, Ligatures, Synth};
use crate::css::sheet::{FontFace, FontSrc};
use db::{FontDb, FontFile};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::shape::{Direction as ShDir, ShapeContext};
use swash::text::Codepoint;
use swash::zeno::{Format, Transform, Vector};
use swash::{tag_from_bytes, FontRef, Setting};

/// Vertical and basic horizontal metrics in pixels. Ascent and descent are rounded, as browsers do.
#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub zero_advance: f32,
    pub space: f32,
    pub underline_pos: f32,
    pub underline_size: f32,
    pub strike_pos: f32,
}
impl Metrics {
    pub fn line_height(&self) -> f32 {
        self.ascent + self.descent + self.line_gap
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u16,
    pub face: u16,
    pub advance: f32,
    pub x: f32,
    pub y: f32,
    /// Byte offset of the cluster in the shaped text.
    pub cluster: u16,
    /// First glyph of its cluster (letter-spacing applies once per cluster).
    pub first: bool,
    /// Drawn at the synthesized small-caps size.
    pub small: bool,
}
#[derive(Debug)]
pub struct Shaped {
    /// In visual order.
    pub glyphs: Box<[Glyph]>,
    pub width: f32,
    pub clusters: u16,
    /// Extents of fallback faces, which enlarge `line-height: normal` lines (0 when unused).
    pub fb_ascent: f32,
    pub fb_descent: f32,
}

pub struct GlyphImage {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    /// RGBA (premultiplied) instead of coverage.
    pub color: bool,
    pub data: Box<[u8]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FontId(u32);

struct Face {
    file: Arc<FontFile>,
    offset: u32,
    key: swash::CacheKey,
    /// Weight/width axes to set, and synthetic styles.
    vars: Vec<(u32, f32)>,
    bold: bool,
    skew: bool,
}
impl Face {
    fn font(&self) -> FontRef<'_> {
        FontRef { data: self.file.data(), offset: self.offset, key: self.key }
    }
}

struct Instance {
    size: f32,
    weight: u16,
    style: FontStyle,
    stretch: u16,
    families: Rc<[Family]>,
    caps: Caps,
    kerning: bool,
    liga: bool,
    /// Bold and slanted faces may be made up.
    fake: (bool, bool),
    /// Faces resolved so far, in family order.
    primary: u16,
    chain: Vec<u16>,
    chain_done: usize,
    metrics: Metrics,
    words: FxMap<Box<str>, Rc<Shaped>>,
    words_rtl: FxMap<Box<str>, Rc<Shaped>>,
}

#[derive(PartialEq, Eq, Hash)]
struct FontKey(Rc<[Family]>, u32, u16, u8, u16, u8, bool, bool, (bool, bool));

struct WebFace {
    face: FontFace,
    /// Loaded sfnt data, per source tried.
    file: Option<Arc<FontFile>>,
    failed: bool,
}

#[derive(PartialEq, Eq, Hash)]
struct FaceKey(usize, u32, u16, u16, bool);

#[derive(PartialEq, Eq, Hash)]
struct GlyphKey(u16, u16, u32, u8);

struct Inner {
    /// The installed fonts, shared by the documents of a page.
    db: Rc<RefCell<FontDb>>,
    faces: Vec<Face>,
    face_ids: FxMap<FaceKey, u16>,
    instances: Vec<Instance>,
    ids: FxMap<FontKey, FontId>,
    web: Vec<WebFace>,
    wanted: Vec<usize>,
    shape: ShapeContext,
    scale: ScaleContext,
    glyphs: FxMap<GlyphKey, Option<Arc<GlyphImage>>>,
    glyph_bytes: usize,
    word_count: usize,
    fallback: FxMap<(u32, u8), Option<u16>>,
}

pub struct FontCx {
    inner: RefCell<Inner>,
}
impl Default for FontCx {
    fn default() -> Self {
        Self::new()
    }
}

/// Upper bounds for the caches; both are simply cleared when exceeded.
const MAX_WORDS: usize = 40_000;
const MAX_GLYPH_BYTES: usize = 4 << 20;

impl FontCx {
    pub fn new() -> Self {
        Self::with(Rc::new(RefCell::new(FontDb::new())))
    }
    /// Fonts for another document: the same installed ones, but `@font-face` rules of its own.
    pub fn sibling(&self) -> Self {
        Self::with(self.inner.borrow().db.clone())
    }
    fn with(db: Rc<RefCell<FontDb>>) -> Self {
        FontCx {
            inner: RefCell::new(Inner {
                db,
                faces: vec![],
                face_ids: Default::default(),
                instances: vec![],
                ids: Default::default(),
                web: vec![],
                wanted: vec![],
                shape: ShapeContext::new(),
                scale: ScaleContext::with_max_entries(4),
                glyphs: Default::default(),
                glyph_bytes: 0,
                word_count: 0,
                fallback: Default::default(),
            }),
        }
    }

    /// Install the document's `@font-face` rules, dropping resolved state that depended on old ones.
    pub fn set_web_fonts(&self, faces: &[FontFace]) {
        let mut i = self.inner.borrow_mut();
        let same = i.web.len() == faces.len()
            && i.web.iter().zip(faces).all(|(a, b)| a.face.family == b.family && a.face.weight == b.weight && a.face.style == b.style && a.face.ranges == b.ranges && a.face.sources.len() == b.sources.len()
                && a.face.sources.iter().zip(&b.sources).all(|(x, y)| match (x, y) { (FontSrc::Url(x), FontSrc::Url(y)) => x == y, (FontSrc::Local(x), FontSrc::Local(y)) => x == y, _ => false }));
        if same {
            return;
        }
        i.web = faces.iter().map(|f| WebFace { face: f.clone(), file: None, failed: false }).collect();
        i.wanted.clear();
        i.reset_instances();
    }
    /// Web fonts that text asked for but that are not loaded yet: (index, candidate URLs).
    pub fn take_wanted(&self) -> Vec<(usize, Vec<Rc<str>>)> {
        let mut i = self.inner.borrow_mut();
        let w = std::mem::take(&mut i.wanted);
        w.into_iter()
            .map(|x| (x, i.web[x].face.sources.iter().filter_map(|s| if let FontSrc::Url(u) = s { Some(u.clone()) } else { None }).collect()))
            .collect()
    }
    /// Provide the data of a wanted web font (`None` = every source failed).
    pub fn provide(&self, index: usize, data: Option<Vec<u8>>) {
        let mut i = self.inner.borrow_mut();
        let file = data.and_then(sfnt).map(|d| Arc::new(FontFile::Owned(d))).filter(|f| FontRef::from_index(f.data(), 0).is_some());
        if let Some(w) = i.web.get_mut(index) {
            w.failed = file.is_none();
            w.file = file;
        }
        i.reset_instances();
    }

    pub fn id(&self, f: &FontS) -> FontId {
        self.inner.borrow_mut().id(f)
    }
    pub fn metrics(&self, f: &FontS) -> Metrics {
        let mut i = self.inner.borrow_mut();
        let id = i.id(f);
        i.instances[id.0 as usize].metrics
    }
    pub fn metrics_of(&self, id: FontId) -> Metrics {
        self.inner.borrow().instances.get(id.0 as usize).map_or_else(Metrics::default, |i| i.metrics)
    }
    pub fn shape(&self, id: FontId, text: &str, rtl: bool) -> Rc<Shaped> {
        self.inner.borrow_mut().shape_word(id, text, rtl)
    }
    /// Pixel size at which glyphs of `id` are drawn.
    pub fn size(&self, id: FontId) -> f32 {
        self.inner.borrow().instances.get(id.0 as usize).map_or(0.0, |i| i.size)
    }
    /// Coverage bitmap for a glyph at `size`, with `sub` quarter-pixels of horizontal offset.
    pub fn glyph(&self, face: u16, id: u16, size: f32, sub: u8) -> Option<Arc<GlyphImage>> {
        self.inner.borrow_mut().glyph(face, id, size, sub)
    }
    pub fn outline(&self, face: u16, id: u16, size: f32) -> Vec<OutlineCmd> {
        self.inner.borrow_mut().outline(face, id, size)
    }
    /// Empty the caches.
    pub fn release(&self) {
        let mut i = self.inner.borrow_mut();
        i.glyphs = Default::default();
        (i.glyph_bytes, i.word_count) = (0, 0);
        for x in i.instances.iter_mut() {
            x.words = Default::default();
            x.words_rtl = Default::default();
        }
    }
    pub fn cache_bytes(&self) -> usize {
        let i = self.inner.borrow();
        let words: usize = i
            .instances
            .iter()
            .flat_map(|x| x.words.iter().chain(&x.words_rtl))
            .map(|(k, v)| k.len() + 48 + v.glyphs.len() * std::mem::size_of::<Glyph>())
            .sum();
        i.glyph_bytes + words
    }
}

#[derive(Clone, Copy, Debug)]
pub enum OutlineCmd {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Unwrap WOFF/WOFF2 containers.
fn sfnt(d: Vec<u8>) -> Option<Vec<u8>> {
    match d.get(..4)? {
        b"wOF2" => wuff::decompress_woff2(&d).ok(),
        b"wOFF" => wuff::decompress_woff1(&d).ok(),
        _ => Some(d),
    }
}

fn be16(d: &[u8], o: usize) -> i32 {
    d.get(o..o + 2).map_or(0, |b| i16::from_be_bytes([b[0], b[1]]) as i32)
}

impl Inner {
    fn reset_instances(&mut self) {
        // FontIds held by layouts become stale; callers relayout after font changes.
        self.instances.clear();
        self.ids.clear();
        self.word_count = 0;
        self.fallback.clear();
    }

    fn id(&mut self, f: &FontS) -> FontId {
        let key = FontKey(
            f.family.clone(),
            f.size.to_bits(),
            f.weight,
            f.style as u8,
            f.stretch,
            f.small_caps as u8,
            f.kerning != Kerning::None,
            f.ligatures == Ligatures::Normal && f.letter_spacing == 0.0,
            (f.fake_bold == Synth::Auto, f.fake_slant == Synth::Auto),
        );
        if let Some(&i) = self.ids.get(&key) {
            return i;
        }
        let mut inst = Instance {
            size: f.size,
            weight: f.weight,
            style: f.style,
            stretch: f.stretch,
            families: f.family.clone(),
            caps: f.small_caps,
            kerning: key.6,
            liga: key.7,
            fake: key.8,
            primary: u16::MAX,
            chain: vec![],
            chain_done: 0,
            metrics: Metrics::default(),
            words: Default::default(),
            words_rtl: Default::default(),
        };
        // The first available font defines metrics.
        while inst.chain.is_empty() && self.extend_chain(&mut inst, ' ') {}
        if inst.chain.is_empty() {
            if let Some(x) = self.any_face(&inst) {
                inst.chain.push(x);
            }
        }
        if let Some(&p) = inst.chain.first() {
            inst.primary = p;
            inst.metrics = self.face_metrics(p, f.size);
        }
        let id = FontId(self.instances.len() as u32);
        self.instances.push(inst);
        self.ids.insert(key, id);
        id
    }

    /// Resolve the next family in the list. False when the list is exhausted.
    fn extend_chain(&mut self, inst: &mut Instance, c: char) -> bool {
        let Some(fam) = inst.families.get(inst.chain_done).cloned() else { return false };
        inst.chain_done += 1;
        match fam {
            Family::Generic(g) => {
                let name = match g {
                    Generic::Serif => "times new roman",
                    Generic::SansSerif => "arial",
                    Generic::Monospace => "consolas",
                    Generic::Cursive => "comic sans ms",
                    Generic::Fantasy => "impact",
                    Generic::SystemUi => "segoe ui",
                    Generic::Emoji => "segoe ui emoji",
                    Generic::Math => "cambria math",
                };
                if let Some(x) = self.local_face(name, inst.weight, inst.style, inst.stretch, inst.fake) {
                    inst.chain.push(x);
                }
            }
            Family::Named(n) => {
                // All web faces of the family that cover the wanted weight/style best.
                let web = self.web_faces(n, inst, c);
                if web.0 {
                    inst.chain.extend(web.1);
                } else if let Some(x) = self.local_face(n.as_str(), inst.weight, inst.style, inst.stretch, inst.fake) {
                    inst.chain.push(x);
                }
            }
        }
        true
    }

    /// (family is defined by @font-face, usable faces). Requests loading of missing ones.
    fn web_faces(&mut self, family: Atom, inst: &Instance, _c: char) -> (bool, Vec<u16>) {
        let mut best: Vec<(u32, usize)> = vec![];
        for (i, w) in self.web.iter().enumerate() {
            if w.face.family.as_str().eq_ignore_ascii_case(family.as_str()) && !w.failed {
                let (lo, hi) = w.face.weight;
                let wd = weight_distance(inst.weight, lo, hi);
                let sd = ((w.face.style == FontStyle::Normal) != (inst.style == FontStyle::Normal)) as u32 * 10_000;
                best.push((sd + wd, i));
            }
        }
        if best.is_empty() {
            return (false, vec![]);
        }
        let min = best.iter().map(|b| b.0).min().unwrap();
        let mut out = vec![];
        for (_, i) in best.into_iter().filter(|b| b.0 == min) {
            if self.web[i].file.is_none() {
                // local() sources need no loading.
                let local = self.web[i].face.sources.iter().find_map(|s| match s {
                    FontSrc::Local(n) => Some(n.to_lowercase()),
                    _ => None,
                });
                if let Some(n) = local {
                    if let Some((f, _)) = self.db.borrow_mut().find(&n, 400, false, 100) {
                        self.web[i].file = Some(f.0);
                    }
                }
            }
            match &self.web[i].file {
                Some(f) => {
                    let (f, face) = (f.clone(), &self.web[i].face);
                    let (fw, italic) = (face.weight, face.style != FontStyle::Normal);
                    let bold = inst.fake.0 && inst.weight >= 600 && fw.1 < 600;
                    let skew = inst.fake.1 && inst.style != FontStyle::Normal && !italic;
                    out.push(self.add_face(f, 0, inst.weight.clamp(fw.0, fw.1), inst.stretch, bold, skew));
                }
                None => {
                    // Subset faces (unicode-range) are only fetched when a character needs them.
                    if self.web[i].face.sources.iter().any(|s| matches!(s, FontSrc::Url(_))) && !self.wanted.contains(&i) {
                        self.wanted.push(i);
                    }
                }
            }
        }
        (true, out)
    }

    fn local_face(&mut self, name: &str, weight: u16, style: FontStyle, stretch: u16, fake: (bool, bool)) -> Option<u16> {
        let italic = style != FontStyle::Normal;
        let ((file, index), info) = self.db.borrow_mut().find(name, weight, italic, stretch)?;
        let bold = fake.0 && weight >= 600 && info.weight < 600 && !info.variable;
        let skew = fake.1 && italic && !info.italic;
        Some(self.add_face(file, index, weight, stretch, bold, skew))
    }
    fn any_face(&mut self, inst: &Instance) -> Option<u16> {
        for n in ["times new roman", "arial", "segoe ui", "dejavu sans", "liberation sans", "noto sans", "helvetica"] {
            if let Some(x) = self.local_face(n, inst.weight, inst.style, inst.stretch, inst.fake) {
                return Some(x);
            }
        }
        let n = self.db.borrow_mut().any()?;
        self.local_face(&n, inst.weight, inst.style, inst.stretch, inst.fake)
    }

    fn add_face(&mut self, file: Arc<FontFile>, index: u32, weight: u16, stretch: u16, bold: bool, skew: bool) -> u16 {
        let key = FaceKey(Arc::as_ptr(&file) as *const () as usize, index, weight * 2 + bold as u16, stretch, skew);
        if let Some(&i) = self.face_ids.get(&key) {
            return i;
        }
        let Some(fr) = FontRef::from_index(file.data(), index as usize).or_else(|| FontRef::from_index(file.data(), 0)) else { return 0 };
        let mut vars = vec![];
        for v in fr.variations() {
            let t = v.tag();
            let val = if t == tag_from_bytes(b"wght") {
                weight as f32
            } else if t == tag_from_bytes(b"wdth") {
                stretch as f32
            } else {
                continue;
            };
            vars.push((t, val.clamp(v.min_value(), v.max_value())));
        }
        let bold = bold && vars.iter().all(|v| v.0 != tag_from_bytes(b"wght"));
        let (offset, ckey) = (fr.offset, fr.key);
        let id = self.faces.len() as u16;
        self.faces.push(Face { file, offset, key: ckey, vars, bold, skew });
        self.face_ids.insert(key, id);
        id
    }

    fn face_metrics(&self, face: u16, size: f32) -> Metrics {
        let f = &self.faces[face as usize];
        let font = f.font();
        let m = font.metrics(&[]);
        let upem = (m.units_per_em as f32).max(1.0);
        let k = size / upem;
        let os2 = font.table(tag_from_bytes(b"OS/2")).unwrap_or(&[]);
        let hhea = font.table(tag_from_bytes(b"hhea")).unwrap_or(&[]);
        let (ha, hd, hg) = (be16(hhea, 4), -be16(hhea, 6), be16(hhea, 8));
        // Same choice DirectWrite makes: typo metrics when flagged, otherwise the Windows clip metrics.
        let (a, d, g) = if os2.len() >= 78 {
            let typo = be16(os2, 62) & 0x80 != 0;
            let (wa, wd) = (be16(os2, 74) as u16 as i32, be16(os2, 76) as u16 as i32);
            if typo {
                (be16(os2, 68), -be16(os2, 70), be16(os2, 72))
            } else if wa + wd > 0 {
                (wa, wd, (hg - ((wa + wd) - (ha + hd))).max(0))
            } else {
                (ha, hd, hg)
            }
        } else {
            (ha, hd, hg)
        };
        let gm = font.glyph_metrics(&[]).scale(size);
        let cm = font.charmap();
        let adv = |c: char, or: f32| match cm.map(c) {
            0 => or,
            g => gm.advance_width(g),
        };
        let or = |v: f32, d: f32| if v > 0.0 { v * k } else { d };
        let x_height = or(m.x_height, size * 0.5);
        Metrics {
            ascent: (a as f32 * k).round(),
            descent: (d as f32 * k).round(),
            line_gap: (g as f32 * k).max(0.0).round(),
            x_height,
            cap_height: or(m.cap_height, size * 0.7),
            zero_advance: adv('0', size * 0.5),
            space: adv(' ', size * 0.25),
            underline_pos: -m.underline_offset * k,
            underline_size: (m.stroke_size * k).max(size / 24.0),
            strike_pos: if m.strikeout_offset > 0.0 { m.strikeout_offset * k } else { x_height / 2.0 },
        }
    }

    fn has(&self, face: u16, c: char) -> bool {
        self.faces[face as usize].font().charmap().map(c) != 0
    }

    /// Face to use for `c`, extending the family chain and falling back to system fonts.
    fn face_for(&mut self, id: FontId, c: char, prev: Option<u16>) -> u16 {
        let ii = id.0 as usize;
        let ignorable = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{ad}' | '\u{fe00}'..='\u{fe0f}') || c.is_control();
        let primary = self.instances[ii].primary;
        if ignorable(c) {
            return prev.unwrap_or(primary);
        }
        let emoji = is_emoji(c);
        let mut k = 0;
        loop {
            if let Some(&f) = self.instances[ii].chain.get(k) {
                k += 1;
                if !emoji && self.has(f, c) && self.in_range(f, c) {
                    return f;
                }
                if emoji && self.has(f, c) && self.is_color(f) {
                    return f;
                }
                continue;
            }
            // Take the instance out to extend it without aliasing `self`.
            let mut inst = std::mem::replace(&mut self.instances[ii], Instance::placeholder());
            let more = self.extend_chain(&mut inst, c);
            self.instances[ii] = inst;
            if !more {
                break;
            }
        }
        // Combining marks prefer the base character's font.
        if let Some(p) = prev {
            if self.has(p, c) {
                return p;
            }
        }
        let (w, st, sr, fake) = { let i = &self.instances[ii]; (i.weight, i.style, i.stretch, i.fake) };
        let look = (w >= 600) as u8 | ((st != FontStyle::Normal) as u8) << 1 | (fake.0 as u8) << 2 | (fake.1 as u8) << 3;
        let block = if emoji { u32::MAX } else { c as u32 };
        if let Some(f) = self.fallback.get(&(block, look)) {
            return f.unwrap_or(primary);
        }
        let mut r = None;
        for n in fallback_families(c, emoji) {
            if let Some(f) = self.local_face(n, w, st, sr, fake) {
                if self.has(f, c) {
                    r = Some(f);
                    break;
                }
            }
        }
        self.fallback.insert((block, look), r);
        r.unwrap_or(primary)
    }
    fn is_color(&self, f: u16) -> bool {
        let f = self.faces[f as usize].font();
        [b"COLR", b"CBDT", b"sbix"].iter().any(|t| f.table(tag_from_bytes(t)).is_some())
    }
    fn in_range(&self, f: u16, c: char) -> bool {
        let p = &self.faces[f as usize].file;
        match self.web.iter().find(|w| w.file.as_ref().is_some_and(|x| Arc::ptr_eq(x, p))) {
            Some(w) => w.face.ranges.is_empty() || w.face.ranges.iter().any(|r| (r.0..=r.1).contains(&(c as u32))),
            None => true,
        }
    }

    fn shape_word(&mut self, id: FontId, text: &str, rtl: bool) -> Rc<Shaped> {
        if id.0 as usize >= self.instances.len() {
            // The fonts changed since the layout was made; a new one is on its way.
            return Rc::new(Shaped { glyphs: Box::new([]), width: 0.0, clusters: 0, fb_ascent: 0.0, fb_descent: 0.0 });
        }
        {
            let inst = &self.instances[id.0 as usize];
            let m = if rtl { &inst.words_rtl } else { &inst.words };
            if let Some(s) = m.get(text) {
                return s.clone();
            }
        }
        if self.word_count > MAX_WORDS {
            for i in &mut self.instances {
                i.words.clear();
                i.words_rtl.clear();
            }
            self.word_count = 0;
        }
        let s = Rc::new(self.shape_uncached(id, text, rtl));
        self.word_count += 1;
        let inst = &mut self.instances[id.0 as usize];
        let m = if rtl { &mut inst.words_rtl } else { &mut inst.words };
        m.insert(text.into(), s.clone());
        s
    }

    fn shape_uncached(&mut self, id: FontId, text: &str, rtl: bool) -> Shaped {
        if self.instances[id.0 as usize].size <= 0.0 {
            return Shaped { glyphs: Box::new([]), width: 0.0, clusters: 0, fb_ascent: 0.0, fb_descent: 0.0 };
        }
        // Brackets and the like are mirrored in right-to-left runs.
        let mirrored: String;
        let mut text = text;
        if rtl && text.chars().any(|c| c.mirror().is_some()) {
            mirrored = text.chars().map(|c| c.mirror().filter(|m| m.len_utf8() == c.len_utf8()).unwrap_or(c)).collect();
            text = &mirrored;
        }
        // Split into runs of one face (and one case, for synthesized small caps).
        let caps = self.instances[id.0 as usize].caps;
        let mut runs: Vec<(usize, usize, u16, bool)> = vec![];
        let mut prev = None;
        for (i, c) in text.char_indices() {
            let small = match caps {
                Caps::Normal => false,
                Caps::SmallCaps => c.is_lowercase(),
                Caps::AllSmallCaps => c.is_alphabetic(),
            };
            let lookup = if small { c.to_uppercase().next().unwrap_or(c) } else { c };
            let face = if c == '\u{200d}' || (prev.is_some() && c.script() == swash::text::Script::Inherited && self.has(prev.unwrap(), c)) {
                prev.unwrap_or(self.instances[id.0 as usize].primary)
            } else {
                self.face_for(id, lookup, prev)
            };
            prev = Some(face);
            let end = i + c.len_utf8();
            match runs.last_mut() {
                Some(r) if r.2 == face && r.3 == small => r.1 = end,
                _ => runs.push((i, end, face, small)),
            }
        }
        if rtl {
            runs.reverse();
        }
        let (size, kern, liga) = { let i = &self.instances[id.0 as usize]; (i.size, i.kerning, i.liga) };
        let mut glyphs: Vec<Glyph> = Vec::with_capacity(text.len());
        let mut width = 0.0;
        let mut clusters = 0u16;
        for (s, e, face, small) in runs {
            if face as usize >= self.faces.len() {
                continue;
            }
            let upper;
            let part = &text[s..e];
            let run = if small {
                upper = part.to_uppercase();
                &upper
            } else {
                part
            };
            let f = &self.faces[face as usize];
            let px = if small { size * 0.7 } else { size };
            let script = run.chars().map(|c| c.script()).find(|s| !matches!(s, swash::text::Script::Common | swash::text::Script::Inherited | swash::text::Script::Unknown));
            let mut b = self.shape.builder(f.font()).size(px).script(script.unwrap_or(swash::text::Script::Latin)).direction(if rtl { ShDir::RightToLeft } else { ShDir::LeftToRight });
            if !f.vars.is_empty() {
                b = b.variations(f.vars.iter().map(|v| Setting { tag: v.0, value: v.1 }));
            }
            if !kern {
                b = b.features([Setting { tag: tag_from_bytes(b"kern"), value: 0u16 }]);
            }
            if !liga {
                b = b.features([b"liga", b"clig"].map(|t| Setting { tag: tag_from_bytes(t), value: 0u16 }));
            }
            let mut sh = b.build();
            sh.add_str(run);
            let start = glyphs.len();
            let mut ends = vec![];
            sh.shape_with(|c| {
                let mut first = true;
                for g in c.glyphs {
                    let src = if small { 0 } else { c.source.start as usize };
                    glyphs.push(Glyph { id: g.id, face, advance: g.advance, x: g.x, y: g.y, cluster: (s + src).min(65535) as u16, first, small });
                    width += g.advance;
                    first = false;
                }
                if !c.glyphs.is_empty() {
                    clusters = clusters.saturating_add(1);
                }
                ends.push(glyphs.len());
            });
            if rtl {
                // Clusters arrive in logical order; reverse them but keep each cluster intact.
                let mut out = Vec::with_capacity(glyphs.len() - start);
                let mut e = glyphs.len();
                for w in (0..ends.len()).rev() {
                    let b = if w == 0 { start } else { ends[w - 1] };
                    out.extend_from_slice(&glyphs[b..e]);
                    e = b;
                }
                glyphs.truncate(start);
                glyphs.extend(out);
            }
        }
        let primary = self.instances[id.0 as usize].primary;
        let (mut fa, mut fd) = (0f32, 0f32);
        let mut seen = primary;
        for g in &glyphs {
            if g.face != primary && g.face != seen {
                seen = g.face;
                let m = self.face_metrics(g.face, size);
                fa = fa.max(m.ascent + m.line_gap / 2.0);
                fd = fd.max(m.descent + m.line_gap / 2.0);
            }
        }
        Shaped { glyphs: glyphs.into_boxed_slice(), width, clusters, fb_ascent: fa, fb_descent: fd }
    }

    fn glyph(&mut self, face: u16, id: u16, size: f32, sub: u8) -> Option<Arc<GlyphImage>> {
        let key = GlyphKey(face, id, size.to_bits(), sub);
        if let Some(g) = self.glyphs.get(&key) {
            return g.clone();
        }
        if self.glyph_bytes > MAX_GLYPH_BYTES {
            self.glyphs.clear();
            self.glyph_bytes = 0;
        }
        if size <= 0.0 {
            return None;
        }
        let f = self.faces.get(face as usize)?;
        let mut b = self.scale.builder(f.font()).size(size).hint(false);
        if !f.vars.is_empty() {
            b = b.variations(f.vars.iter().map(|v| Setting { tag: v.0, value: v.1 }));
        }
        let mut sc = b.build();
        let sources = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
        let mut r = Render::new(&sources);
        r.format(Format::Alpha).offset(Vector::new(sub as f32 / 4.0, 0.0));
        if f.bold {
            r.embolden(size / 48.0);
        }
        if f.skew {
            r.transform(Some(Transform::new(1.0, 0.0, 0.25, 1.0, 0.0, 0.0)));
        }
        let img = r.render(&mut sc, id).filter(|i| i.placement.width > 0 && i.placement.height > 0).map(|i| {
            let color = i.content == swash::scale::image::Content::Color;
            let p = i.placement;
            let mut data = i.data;
            if color {
                for px in data.chunks_exact_mut(4) {
                    let a = px[3] as u32;
                    for c in &mut px[..3] {
                        *c = (*c as u32 * a / 255) as u8;
                    }
                }
            }
            Arc::new(GlyphImage { left: p.left, top: p.top, w: p.width, h: p.height, color, data: data.into() })
        });
        let img = match img {
            Some(i) if boxy(&i) => match self.outline_rect(face, id, size) {
                Some([l, t, r, b]) => {
                    // A plain rectangle: align it with the pixel grid like any other box.
                    let s = sub as f32 / 4.0;
                    let (l, r, t, b) = ((l + s).round() as i32, (r + s).round() as i32, t.round() as i32, b.round() as i32);
                    let (w, h) = ((r - l).max(1) as u32, (t - b).max(1) as u32);
                    Some(Arc::new(GlyphImage { left: l, top: t, w, h, color: false, data: vec![255; (w * h) as usize].into() }))
                }
                None => Some(i),
            },
            i => i,
        };
        self.glyph_bytes += img.as_ref().map_or(0, |g| g.data.len()) + 64;
        self.glyphs.insert(key, img.clone());
        img
    }

    /// Bounds (left, top, right, bottom; y up) of a glyph that is one axis-aligned rectangle.
    fn outline_rect(&mut self, face: u16, id: u16, size: f32) -> Option<[f32; 4]> {
        let mut v: Vec<(f32, f32)> = vec![];
        for c in self.outline(face, id, size) {
            match c {
                OutlineCmd::Move(x, y) if v.is_empty() => v.push((x, y)),
                OutlineCmd::Line(x, y) => v.push((x, y)),
                OutlineCmd::Close => {}
                _ => return None,
            }
        }
        if v.len() == 5 && v[0] == v[4] {
            v.pop();
        }
        if v.len() != 4 || !(0..4).all(|i| (v[i].0 == v[(i + 1) % 4].0) != (v[i].1 == v[(i + 1) % 4].1)) {
            return None;
        }
        let f = |g: fn(f32, f32) -> f32, k: fn(&(f32, f32)) -> f32| v.iter().map(k).reduce(g).unwrap();
        Some([f(f32::min, |p| p.0), f(f32::max, |p| p.1), f(f32::max, |p| p.0), f(f32::min, |p| p.1)])
    }

    fn outline(&mut self, face: u16, id: u16, size: f32) -> Vec<OutlineCmd> {
        use swash::zeno::{Command, PathData};
        let Some(f) = self.faces.get(face as usize).filter(|_| size > 0.0) else { return vec![] };
        let mut b = self.scale.builder(f.font()).size(size);
        if !f.vars.is_empty() {
            b = b.variations(f.vars.iter().map(|v| Setting { tag: v.0, value: v.1 }));
        }
        let mut sc = b.build();
        let Some(mut o) = sc.scale_outline(id) else { return vec![] };
        if f.bold {
            o.embolden(size / 48.0, size / 48.0);
        }
        let k = if f.skew { 0.25 } else { 0.0 };
        let p = |v: Vector| (v.x + k * v.y, v.y);
        let path = o.path();
        path.commands()
            .map(|c| match c {
                Command::MoveTo(a) => { let a = p(a); OutlineCmd::Move(a.0, a.1) }
                Command::LineTo(a) => { let a = p(a); OutlineCmd::Line(a.0, a.1) }
                Command::QuadTo(a, b) => { let (a, b) = (p(a), p(b)); OutlineCmd::Quad(a.0, a.1, b.0, b.1) }
                Command::CurveTo(a, b, c) => { let (a, b, c) = (p(a), p(b), p(c)); OutlineCmd::Cubic(a.0, a.1, b.0, b.1, c.0, c.1) }
                Command::Close => OutlineCmd::Close,
            })
            .collect()
    }
}
impl Instance {
    fn placeholder() -> Instance {
        Instance {
            size: 0.0, weight: 0, style: FontStyle::Normal, stretch: 0, families: Rc::new([]), caps: Caps::Normal, kerning: false, liga: false, fake: (true, true),
            primary: 0, chain: vec![], chain_done: 0, metrics: Metrics::default(), words: Default::default(), words_rtl: Default::default(),
        }
    }
}

/// Quick test for a glyph image that could be a filled rectangle.
fn boxy(g: &GlyphImage) -> bool {
    let (w, h) = (g.w as usize, g.h as usize);
    if g.color || w < 3 || h < 3 {
        return false;
    }
    let row = &g.data[h / 2 * w..(h / 2 + 1) * w];
    row[1..w - 1].iter().all(|v| *v == 255) && (1..h - 1).all(|y| g.data[y * w + w / 2] == 255)
}

/// CSS Fonts weight matching expressed as a distance.
pub fn weight_distance(want: u16, lo: u16, hi: u16) -> u32 {
    if (lo..=hi).contains(&want) {
        return 0;
    }
    let have = if want < lo { lo } else { hi } as i32;
    let w = want as i32;
    let d = (have - w).unsigned_abs();
    let penal = match want {
        400..=500 => {
            if have > w && have <= 500 {
                0
            } else if have < w {
                1000
            } else {
                2000
            }
        }
        0..=399 => if have < w { 0 } else { 1000 },
        _ => if have > w { 0 } else { 1000 },
    };
    d + penal
}

pub fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F900..=0x1F9FF | 0x1FA70..=0x1FAFF | 0x1F1E6..=0x1F1FF | 0x1F7E0..=0x1F7EB
        | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693
        | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 | 0x26F5 | 0x26FA
        | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF
        | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55)
}

fn fallback_families(c: char, emoji: bool) -> &'static [&'static str] {
    if emoji {
        return &["segoe ui emoji", "noto color emoji", "apple color emoji", "segoe ui symbol"];
    }
    match c as u32 {
        0x0590..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE => &["segoe ui", "arial", "times new roman", "noto sans arabic", "geeza pro"],
        0x0900..=0x0DFF => &["nirmala ui", "noto sans devanagari", "mangal"],
        0x0E00..=0x0EFF => &["leelawadee ui", "tahoma", "noto sans thai"],
        0x1000..=0x109F => &["myanmar text"],
        0x1200..=0x139F => &["ebrima", "nyala"],
        0x1780..=0x17FF => &["leelawadee ui"],
        0x10A0..=0x10FF | 0x0530..=0x058F => &["sylfaen", "segoe ui", "arial"],
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7FF => &["malgun gothic", "noto sans cjk kr", "apple sd gothic neo", "gulim"],
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => &["yu gothic", "meiryo", "ms gothic", "microsoft jhenghei", "noto sans cjk jp", "hiragino sans"],
        0x2E80..=0x303F | 0x3100..=0x312F | 0x31A0..=0x31EF | 0x3200..=0x9FFF | 0xF900..=0xFAFF | 0xFE10..=0xFE4F | 0xFF00..=0xFFEF => {
            &["microsoft jhenghei", "microsoft yahei", "yu gothic", "simsun", "noto sans cjk tc", "noto sans cjk sc", "pingfang tc"]
        }
        0x20000..=0x3FFFF => &["mingliu-extb", "simsun-extb", "microsoft jhenghei"],
        _ => &["segoe ui", "segoe ui symbol", "arial", "cambria math", "segoe ui historic", "segoe ui emoji", "dejavu sans", "microsoft jhenghei"],
    }
}
