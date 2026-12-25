//! A loaded page: document, style sheets, images, layout and painting, without any I/O of its own.
//! The host takes [`Request`]s and hands back their data.
use crate::anim::{Anim, Step};
use crate::atom::{t, FxMap, FxSet};
use crate::css::media::MediaEnv;
use crate::css::selector::Interaction;
use crate::css::sheet::{media_matches, parse_sheet, Sheet};
use crate::dom::*;
use crate::layout::{self, build, ImageState, Kind, Layout, LayoutEnv, Rect};
use crate::paint::build::{paint, Options, PaintEnv};
use crate::paint::list::{Bitmap, IRect, List};
use crate::paint::raster;
use crate::style::damage::{Damage, Memo};
use crate::style::{Styler, Stylist};
use crate::svg::Scene;
use crate::text::FontCx;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Res {
    Sheet,
    Image,
    Font(usize),
}
#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    pub kind: Res,
    /// Which of a tab's documents asks; for the program around the page.
    pub document: u32,
}
pub struct Response {
    pub bytes: Vec<u8>,
    pub content_type: String,
    /// After redirects.
    pub url: String,
}

enum ImgData {
    None,
    Raster(Arc<[u8]>),
    /// The scene, and its source when it depends on the size drawn at.
    Svg(Rc<Scene>, Option<Rc<str>>),
}
struct Img {
    state: ImageState,
    data: ImgData,
    scaled: Vec<Scaled>,
}
struct Scaled {
    w: u32,
    h: u32,
    nearest: bool,
    bmp: Arc<Bitmap>,
    used: u64,
}

/// Images by URL. Encoded data is kept; pixels exist only at the sizes last drawn, within a budget.
pub struct Images {
    map: RefCell<FxMap<Rc<str>, Img>>,
    wanted: RefCell<Vec<Rc<str>>>,
    bytes: Cell<usize>,
    clock: Cell<u64>,
    pub budget: Cell<usize>,
    fonts: Rc<FontCx>,
    pub canvases: RefCell<FxMap<NodeId, crate::canvas::Canvas>>,
    /// Pictures of the documents in `<iframe>`s.
    pub frames: RefCell<FxMap<NodeId, Arc<Bitmap>>>,
    pub videos: RefCell<FxMap<NodeId, Video>>,
    /// Images that move, once they have been drawn.
    anims: RefCell<FxMap<Rc<str>, Anim>>,
    /// Files that turned out to hold a single picture.
    stills: RefCell<FxSet<Rc<str>>>,
    /// Where moving images were drawn the last time, in device pixels.
    areas: RefCell<Vec<(Rc<str>, IRect)>>,
    /// The whole view is being painted: note the above.
    noting: Cell<bool>,
}
/// What a media element shows.
#[derive(Clone, Default)]
pub struct Video {
    pub size: Option<(f32, f32)>,
    pub picture: Option<Arc<Bitmap>>,
    /// The controls, in device pixels, along the bottom.
    pub bar: Option<Arc<Bitmap>>,
}
impl Images {
    fn new(fonts: Rc<FontCx>) -> Images {
        Images { map: Default::default(), wanted: Default::default(), bytes: Cell::new(0), clock: Cell::new(0), budget: Cell::new(48 << 20), fonts, canvases: Default::default(), frames: Default::default(), videos: Default::default(), anims: Default::default(), stills: Default::default(), areas: Default::default(), noting: Cell::new(false) }
    }
    fn provide(&self, url: &str, data: Option<(Vec<u8>, &str)>) {
        let img = data.and_then(|(d, ct)| self.load(d, ct)).unwrap_or(Img { state: ImageState::Failed, data: ImgData::None, scaled: vec![] });
        self.anims.borrow_mut().remove(url);
        self.stills.borrow_mut().remove(url);
        self.map.borrow_mut().insert(url.into(), img);
    }
    /// The current picture of an image that moves.
    fn moving(&self, url: &str, d: &Arc<[u8]>) -> Option<Arc<Bitmap>> {
        if let Some(a) = self.anims.borrow().get(url) {
            return Some(a.now.clone());
        }
        if !crate::anim::moves(d) || self.stills.borrow().contains(url) {
            return None;
        }
        let Some(a) = Anim::new(d.clone()) else {
            self.stills.borrow_mut().insert(url.into());
            return None;
        };
        let b = a.now.clone();
        self.anims.borrow_mut().insert(url.into(), a);
        Some(b)
    }
    fn unscale(&self, url: &str) {
        if let Some(i) = self.map.borrow_mut().get_mut(url) {
            for s in i.scaled.drain(..) {
                self.bytes.set(self.bytes.get().saturating_sub(s.bmp.px.len() * 4));
            }
        }
    }
    /// Time until an image on the screen moves on.
    pub fn next_move(&self) -> Option<Duration> {
        let (v, a) = (self.areas.borrow(), self.anims.borrow());
        if v.is_empty() {
            return None;
        }
        let now = Instant::now();
        v.iter().filter_map(|(u, _)| a.get(u)?.due(now)).min()
    }
    /// Move on the images on the screen. Returns what to paint again, in device pixels.
    pub fn advance(&self) -> Option<IRect> {
        if self.areas.borrow().is_empty() {
            return None;
        }
        let now = Instant::now();
        let mut done: Vec<Rc<str>> = vec![];
        let mut changed: Vec<Rc<str>> = vec![];
        for (u, _) in self.areas.borrow().iter() {
            if done.contains(u) {
                continue;
            }
            done.push(u.clone());
            let step = self.anims.borrow_mut().get_mut(u).map(|a| a.step(now));
            match step {
                Some(Step::Changed) => {
                    self.unscale(u);
                    changed.push(u.clone());
                }
                Some(Step::Still) => {
                    self.anims.borrow_mut().remove(u);
                    self.stills.borrow_mut().insert(u.clone());
                }
                _ => {}
            }
        }
        self.areas.borrow().iter().filter(|a| changed.contains(&a.0)).map(|a| a.1).reduce(|a, b| IRect::new(a.x0.min(b.x0), a.y0.min(b.y0), a.x1.max(b.x1), a.y1.max(b.y1)))
    }
    /// Give up everything that can be made again.
    pub fn release(&self) {
        for i in self.map.borrow_mut().values_mut() {
            i.scaled = vec![];
        }
        self.bytes.set(0);
        self.anims.borrow_mut().clear();
        self.areas.borrow_mut().clear();
    }
    fn load(&self, d: Vec<u8>, ct: &str) -> Option<Img> {
        let head = &d[..d.len().min(512)];
        let svg = ct.contains("svg") || (!ct.starts_with("image/") || ct.is_empty()) && head.windows(4).any(|w| w == b"<svg") || head.starts_with(b"<svg") || head.starts_with(b"<?xml");
        if svg {
            let text = crate::html::encoding::decode(&d, Some("utf-8"));
            let (scene, size) = crate::svg::load(&text, &self.fonts, None)?;
            let src = (scene.view.is_none() && text.contains('%')).then(|| text.as_str().into());
            return Some(Img { state: ImageState::Ready(size.0, size.1, size.2), data: ImgData::Svg(Rc::new(scene), src), scaled: vec![] });
        }
        use image::ImageDecoder;
        let r = image::ImageReader::new(std::io::Cursor::new(&d)).with_guessed_format().ok()?;
        let mut dec = r.into_decoder().ok()?;
        let (mut w, mut h) = dec.dimensions();
        use image::metadata::Orientation as O;
        if matches!(dec.orientation().unwrap_or(O::NoTransforms), O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH) {
            std::mem::swap(&mut w, &mut h);
        }
        drop(dec);
        Some(Img { state: ImageState::Ready(Some(w as f32), Some(h as f32), None), data: ImgData::Raster(d.into()), scaled: vec![] })
    }
    pub fn heap_bytes(&self) -> usize {
        let enc: usize = self.map.borrow().values().map(|i| if let ImgData::Raster(d) = &i.data { d.len() } else { 0 }).sum();
        enc + self.bytes.get() + self.anims.borrow().values().map(|a| a.heap_bytes()).sum::<usize>()
    }
    fn trim(&self) {
        let mut m = self.map.borrow_mut();
        while self.bytes.get() > self.budget.get() {
            let mut best: Option<(Rc<str>, usize, u64)> = None;
            for (k, i) in m.iter() {
                for (j, s) in i.scaled.iter().enumerate() {
                    if s.used < self.clock.get() && best.as_ref().is_none_or(|b| s.used < b.2) {
                        best = Some((k.clone(), j, s.used));
                    }
                }
            }
            let Some((k, j, _)) = best else { break };
            let s = m.get_mut(&k).unwrap().scaled.remove(j);
            self.bytes.set(self.bytes.get() - s.bmp.px.len() * 4);
        }
    }
}

pub fn decode_raster(d: &[u8]) -> Option<Bitmap> {
    use image::ImageDecoder;
    let r = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok()?;
    let mut dec = r.into_decoder().ok()?;
    let o = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(dec).ok()?;
    im.apply_orientation(o);
    let (w, h) = (im.width(), im.height());
    let opaque = !im.color().has_alpha();
    let px: Box<[u32]> = if opaque {
        let b = im.into_rgb8();
        b.as_raw().chunks_exact(3).map(|p| 0xff00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect()
    } else {
        let b = im.into_rgba8();
        b.as_raw().chunks_exact(4).map(|p| raster::premul(crate::css::color::Rgba { r: p[0], g: p[1], b: p[2], a: p[3] })).collect()
    };
    Some(Bitmap { w, h, px, opaque })
}

/// Contents of a `data:` URL.
pub fn data_url(u: &str) -> Option<(Vec<u8>, String)> {
    let rest = u.get(..5).filter(|p| p.eq_ignore_ascii_case("data:")).map(|_| &u[5..])?;
    let (meta, body) = rest.split_once(',')?;
    let body = body.split('#').next().unwrap_or("");
    let mut raw = Vec::with_capacity(body.len());
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                raw.push(v);
                i += 3;
                continue;
            }
        }
        raw.push(b[i]);
        i += 1;
    }
    let meta = meta.trim();
    if meta.to_ascii_lowercase().trim_end().ends_with("base64") {
        return Some((base64(&raw)?, meta.split(';').next().unwrap_or("").to_ascii_lowercase()));
    }
    Some((raw, if meta.is_empty() { "text/plain".into() } else { meta.to_ascii_lowercase() }))
}
pub fn base64(s: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut n) = (0u32, 0);
    for &c in s {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    Some(out)
}

impl LayoutEnv for Images {
    fn video_size(&self, n: NodeId) -> Option<(f32, f32)> {
        self.videos.borrow().get(&n)?.size
    }
    fn image_size(&self, url: &str) -> ImageState {
        if let Some(i) = self.map.borrow().get(url) {
            return i.state;
        }
        if url.is_empty() {
            return ImageState::Failed;
        }
        if let Some((d, ct)) = data_url(url) {
            self.provide(url, Some((d, &ct)));
            return self.map.borrow()[url].state;
        }
        self.map.borrow_mut().insert(url.into(), Img { state: ImageState::Pending, data: ImgData::None, scaled: vec![] });
        self.wanted.borrow_mut().push(url.into());
        ImageState::Pending
    }
}
impl PaintEnv for Images {
    fn video(&self, n: NodeId) -> (Option<Arc<Bitmap>>, Option<Arc<Bitmap>>) {
        self.videos.borrow().get(&n).map_or((None, None), |v| (v.picture.clone(), v.bar.clone()))
    }
    fn canvas(&self, n: NodeId) -> Option<Arc<Bitmap>> {
        self.canvases.borrow().get(&n).map(|c| c.bmp.clone())
    }
    fn frame(&self, n: NodeId) -> Option<Arc<Bitmap>> {
        self.frames.borrow().get(&n).cloned()
    }
    fn shown(&self, url: &str, r: IRect) {
        if self.noting.get() && !r.is_empty() && self.anims.borrow().contains_key(url) {
            self.areas.borrow_mut().push((url.into(), r));
        }
    }
    fn spread(&self, r: &IRect, by: i32) {
        for a in self.areas.borrow_mut().iter_mut().filter(|a| !a.1.intersect(r).is_empty()) {
            let q = &mut a.1;
            *q = IRect::new(q.x0 - by, q.y0 - by, q.x1 + by, q.y1 + by);
        }
    }
    fn bitmap(&self, url: &str, w: u32, h: u32, nearest: bool) -> Option<Arc<Bitmap>> {
        let now = self.clock.get();
        let data = {
            let mut m = self.map.borrow_mut();
            let i = m.get_mut(url)?;
            if let Some(s) = i.scaled.iter_mut().find(|s| s.w == w && s.h == h && s.nearest == nearest) {
                s.used = now;
                return Some(s.bmp.clone());
            }
            match &i.data {
                ImgData::Raster(d) => Ok(d.clone()),
                ImgData::Svg(s, None) => Err((s.clone(), false)),
                ImgData::Svg(s, Some(src)) => match crate::svg::load(src, &self.fonts, Some((w as f32, h as f32))) {
                    Some((s, _)) => Err((Rc::new(s), true)),
                    None => Err((s.clone(), false)),
                },
                ImgData::None => return None,
            }
        };
        let bmp = match data {
            Ok(d) => match self.moving(url, &d) {
                // Nothing to keep: the picture is there already.
                Some(b) if b.w == w && b.h == h => return Some(b),
                Some(b) => raster::resize(&b, w, h, nearest),
                None => raster::resize(&decode_raster(&d)?, w, h, nearest),
            },
            Err((s, exact)) => {
                let r = IRect::new(0, 0, w as i32, h as i32);
                let mut list = List::new(r);
                let mut items = vec![];
                let m = match (s.view, s.size) {
                    _ if exact => crate::paint::Mat::ID,
                    (None, (Some(sw), Some(sh))) => crate::paint::Mat::scale(w as f32 / sw, h as f32 / sh),
                    _ => s.fit(w as f32, h as f32),
                };
                s.paint(&mut list, &mut items, 0, &m, self);
                list.items = items;
                raster::to_bitmap(&list, r)
            }
        };
        let bmp = Arc::new(bmp);
        self.bytes.set(self.bytes.get() + bmp.px.len() * 4);
        if let Some(i) = self.map.borrow_mut().get_mut(url) {
            i.scaled.push(Scaled { w, h, nearest, bmp: bmp.clone(), used: now });
        }
        self.trim();
        Some(bmp)
    }
}

/// Choose the source of an `<img>`, considering `srcset`, `sizes` and `<picture>`.
pub fn pick_image(doc: &Document, n: NodeId, vw: f32) -> Option<String> {
    let env = MediaEnv { width: vw, height: 720.0, dppx: 1.0, dark: false };
    let choose = |set: &str, sizes: Option<&str>| -> Option<String> {
        let mut c: Vec<(String, f32, bool)> = vec![];
        let mut rest = set.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        while !rest.is_empty() {
            let e = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let mut u = &rest[..e];
            rest = &rest[e..];
            let mut desc = "";
            if u.ends_with(',') {
                u = u.trim_end_matches(',');
            } else {
                let e = rest.find(',').unwrap_or(rest.len());
                desc = rest[..e].trim();
                rest = &rest[e..];
            }
            let (v, w) = match desc.char_indices().last() {
                Some((i, 'w')) => (desc[..i].parse().ok(), true),
                Some((i, 'x')) => (desc[..i].parse().ok(), false),
                None => (Some(1.0), false),
                _ => (None, false),
            };
            if let Some(v) = v {
                c.push((u.to_owned(), v, w));
            }
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        }
        let mut slot = vw;
        if let Some(s) = sizes {
            for part in split_top(s) {
                let part = part.trim();
                let cut = split_len(part);
                let (cond, len) = part.split_at(cut);
                if cond.trim().is_empty() || media_matches(cond.trim(), &env) {
                    let toks = crate::css::token::tokenize(len);
                    if let Some(l) = crate::css::values::parse_length(&mut crate::css::token::P::new(&toks, len)) {
                        let lc = crate::css::values::LenCtx { em: 16.0, rem: 16.0, ex: 8.0, ch: 8.0, cap: 11.0, ic: 16.0, lh: 18.0, rlh: 18.0, vw, vh: 720.0 };
                        slot = l.compute_px(&lc).max(1.0);
                        break;
                    }
                }
            }
        }
        for x in &mut c {
            if x.2 {
                x.1 /= slot;
            }
        }
        // The smallest density that is at least 1, else the largest.
        let ok = c.iter().filter(|x| x.1 >= 0.95).min_by(|a, b| a.1.total_cmp(&b.1));
        ok.or(c.iter().max_by(|a, b| a.1.total_cmp(&b.1))).map(|x| x.0.clone())
    };
    let e = doc.elem(n)?;
    let parent = doc.node(n).parent;
    if doc.is_html(parent, t::picture) {
        for s in doc.children(parent) {
            if s == n {
                break;
            }
            let Some(se) = doc.elem(s).filter(|e| e.is(t::source)) else { continue };
            if se.attr(t::media).is_some_and(|m| !media_matches(m, &env)) {
                continue;
            }
            if let Some(ty) = se.attr(t::type_) {
                if !matches!(ty.trim(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/svg+xml" | "image/bmp" | "image/x-icon") {
                    continue;
                }
            }
            if let Some(u) = se.attr(t::srcset).and_then(|s| choose(s, se.attr(t::sizes))) {
                return Some(u);
            }
        }
    }
    if let Some(u) = e.attr(t::srcset).and_then(|s| choose(s, e.attr(t::sizes))) {
        return Some(u);
    }
    e.attr(t::src).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}
fn split_top(s: &str) -> Vec<&str> {
    let (mut d, mut st, mut v) = (0, 0, vec![]);
    for (i, c) in s.char_indices() {
        match c {
            '(' => d += 1,
            ')' => d -= 1,
            ',' if d == 0 => {
                v.push(&s[st..i]);
                st = i + 1;
            }
            _ => {}
        }
    }
    v.push(&s[st..]);
    v
}
/// Start of the trailing length in a `sizes` entry.
fn split_len(s: &str) -> usize {
    let mut d = 0;
    for (i, c) in s.char_indices().rev() {
        match c {
            ')' => d += 1,
            '(' => d -= 1,
            c if c.is_whitespace() && d == 0 => return i + 1,
            _ => {}
        }
    }
    0
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub style_layout_ms: f32,
    pub paint_ms: f32,
    pub raster_ms: f32,
}

pub struct Page {
    /// Layout changed since this was last cleared: what is on the screen is out of date.
    pub unpainted: bool,
    pub doc: Document,
    pub url: Url,
    pub fonts: Rc<FontCx>,
    pub images: Images,
    pub env: MediaEnv,
    pub state: Interaction,
    /// Edited values of form controls.
    pub values: FxMap<NodeId, String>,
    pub scroll: (f32, f32),
    pub scrolls: FxMap<NodeId, (f32, f32)>,
    pub caret: Option<(NodeId, usize)>,
    /// Anchor and caret byte offsets in the focused text field.
    pub sel: (usize, usize),
    /// Selected page text.
    pub selection: Option<(crate::select::Pos, crate::select::Pos)>,
    /// Highlighted find matches and the current one.
    pub marks: (Vec<(crate::select::Pos, crate::select::Pos)>, usize),
    pub select_color: crate::css::color::Rgba,
    pub base_color: crate::css::color::Rgba,
    pub layout: Option<Layout>,
    pub timing: Timing,
    sheets: FxMap<Rc<str>, Option<Rc<Sheet>>>,
    inline: FxMap<NodeId, (u64, Rc<Sheet>)>,
    pending: FxSet<(Rc<str>, Res)>,
    requests: Vec<Request>,
    stylist: Option<Rc<Stylist>>,
    /// The sheets and environment the stylist was built from.
    built: Option<(Vec<Rc<Sheet>>, MediaEnv)>,
    /// Imported sheets still missing when the stylist was built.
    imports: Vec<String>,
    /// Sheet text set by script, replacing the content of a `<style>` or `<link>`.
    pub sheet_text: FxMap<NodeId, String>,
    /// Stands in for the address of `about:srcdoc` when resolving links.
    pub fallback_base: Option<Url>,
    /// Constructed sheets adopted by the document.
    pub adopted: Vec<String>,
    adopted_sheets: Vec<(u64, Rc<Sheet>)>,
    /// First box of each element, built on demand.
    index: RefCell<Option<FxMap<NodeId, u32>>>,
    sheets_dirty: bool,
    dirty: bool,
    version: u32,
    /// Styles kept from the last layout.
    memo: Memo,
    /// Styles scripts asked for of elements without a box, and what they were worked out from.
    asked: (FxMap<NodeId, Rc<crate::css::props::Style>>, u32, Interaction),
}

/// `PLUME_CHECK=1` checks every update against a full one.
fn checking() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("PLUME_CHECK").is_some())
}

impl Page {
    pub fn new(doc: Document, url: Url, fonts: Rc<FontCx>, env: MediaEnv) -> Page {
        let mut p = Page {
            unpainted: true,
            doc,
            url,
            images: Images::new(fonts.clone()),
            fonts,
            env,
            state: Default::default(),
            values: Default::default(),
            scroll: (0.0, 0.0),
            scrolls: Default::default(),
            caret: None,
            sel: (0, 0),
            selection: None,
            marks: Default::default(),
            select_color: crate::css::color::Rgba { r: 51, g: 144, b: 255, a: 90 },
            base_color: crate::css::color::Rgba::WHITE,
            layout: None,
            timing: Default::default(),
            sheets: Default::default(),
            inline: Default::default(),
            pending: Default::default(),
            requests: vec![],
            stylist: None,
            built: None,
            imports: vec![],
            sheet_text: Default::default(),
            fallback_base: None,
            adopted: vec![],
            adopted_sheets: vec![],
            index: Default::default(),
            sheets_dirty: true,
            dirty: true,
            version: 0,
            memo: Memo::default(),
            asked: Default::default(),
        };
        p.retarget();
        p
    }
    /// Find the element named by the URL's fragment again.
    pub fn retarget(&mut self) {
        if let Some(f) = self.url.fragment().map(percent) {
            self.state.target = self.doc.element_by_id(&f);
        }
    }
    /// Parse and set up a page from HTML bytes.
    pub fn from_bytes(bytes: &[u8], content_type: &str, url: Url, fonts: Rc<FontCx>, env: MediaEnv, scripting: bool) -> Page {
        let cs = content_type.to_ascii_lowercase().split("charset=").nth(1).map(|c| c.split(';').next().unwrap().trim_matches(['"', '\'', ' ']).to_owned());
        let text = crate::html::encoding::decode(bytes, cs.as_deref());
        let ty = content_type.split(';').next().unwrap().trim().to_ascii_lowercase();
        let doc = if ty == "application/xhtml+xml" || ty.ends_with("/xml") || ty.ends_with("+xml") {
            crate::html::xml::parse(&text, if ty.contains("svg") { Ns::Svg } else { Ns::Other })
        } else {
            crate::html::tree::parse(text, scripting)
        };
        Page::new(doc, url, fonts, env)
    }

    pub fn base(&self) -> Url {
        let own = self.fallback_base.as_ref().unwrap_or(&self.url);
        let b = self.doc.descendants(NodeId::DOC).take(2000).find(|&n| self.doc.is_html(n, t::base) && self.doc.attr(n, t::href).is_some());
        b.and_then(|n| own.join(self.doc.attr(n, t::href).unwrap()).ok()).unwrap_or_else(|| own.clone())
    }

    fn request(&mut self, url: &str, kind: Res) {
        let key: (Rc<str>, Res) = (url.into(), kind);
        if self.pending.insert(key) {
            self.requests.push(Request { url: url.to_owned(), kind, document: 0 });
        }
    }
    pub fn take_requests(&mut self) -> Vec<Request> {
        let w = std::mem::take(&mut *self.images.wanted.borrow_mut());
        for u in w {
            self.request(&u, Res::Image);
        }
        std::mem::take(&mut self.requests)
    }
    pub fn is_loading(&self) -> bool {
        !self.pending.is_empty() || !self.requests.is_empty()
    }
    /// Style sheets still outstanding: painting now would flash unstyled content.
    pub fn blocked(&self) -> bool {
        self.pending.iter().any(|p| p.1 == Res::Sheet)
    }
    pub fn deliver(&mut self, r: &Request, data: Option<Response>) {
        let key: (Rc<str>, Res) = (r.url.as_str().into(), r.kind);
        self.pending.remove(&key);
        match r.kind {
            Res::Sheet => {
                let sheet = data.map(|d| {
                    let cs = d.content_type.to_ascii_lowercase().split("charset=").nth(1).map(|c| c.trim_matches(['"', ' ']).to_owned());
                    let text = sheet_text(&d.bytes, cs.as_deref());
                    Rc::new(parse_sheet(&text, Url::parse(&d.url).ok()))
                });
                self.sheets.insert(key.0, sheet);
                self.sheets_dirty = true;
            }
            Res::Image => {
                self.images.provide(&r.url, data.map(|d| (d.bytes, d.content_type)).as_ref().map(|d| (d.0.clone(), &*d.1)));
            }
            Res::Font(i) => {
                self.fonts.provide(i, data.map(|d| d.bytes));
                self.restyle();
            }
        }
        self.dirty = true;
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        if (self.env.width, self.env.height) != (w, h) {
            self.env.width = w;
            self.env.height = h;
            self.sheets_dirty = true;
            self.dirty = true;
        }
    }
    pub fn set_dark(&mut self, dark: bool) {
        if self.env.dark != dark {
            self.env.dark = dark;
            self.sheets_dirty = true;
        }
    }
    /// Forget all styles.
    fn restyle(&mut self) {
        self.memo.clear();
        self.dirty = true;
    }
    pub fn invalidate(&mut self) {
        self.restyle();
    }
    /// Change :hover/:focus/:active state. Returns whether a repaint is needed.
    pub fn interact(&mut self, s: Interaction) -> bool {
        let changed = s.hover != self.state.hover || s.active != self.state.active || s.focus != self.state.focus;
        if !changed {
            return false;
        }
        let field = s.focus != self.state.focus && [s.focus, self.state.focus].into_iter().flatten().any(|n| self.is_text_field(n));
        self.state = Interaction { target: self.state.target, ..s };
        let Some(st) = self.stylist.clone() else { return false };
        // Every page has a ring around the field with the focus.
        if if self.memo.on { self.memo.moved(&self.doc, &st.reach, &self.state) } else { st.dynamic || field } {
            self.dirty = true;
            return true;
        }
        false
    }

    fn collect_sheets(&mut self) -> Vec<Rc<Sheet>> {
        let mut out = vec![];
        let base = self.base();
        let nodes: Vec<NodeId> = self.doc.descendants(NodeId::DOC).filter(|&n| self.doc.elem(n).is_some_and(|e| e.is(t::link) || e.name == t::style)).collect();
        let mut keep: FxSet<NodeId> = Default::default();
        for n in nodes {
            let e = self.doc.elem(n).unwrap();
            if e.attr(t::media).is_some_and(|m| !media_matches(m, &self.env)) || e.attr(t::disabled).is_some() && e.is(t::link) {
                continue;
            }
            if e.name == t::style || self.sheet_text.contains_key(&n) {
                if e.attr(t::type_).is_some_and(|t| !t.is_empty() && !t.trim().eq_ignore_ascii_case("text/css")) {
                    continue;
                }
                let text = self.sheet_text.get(&n).cloned().unwrap_or_else(|| self.doc.text_content(n));
                let h = hash(&text);
                keep.insert(n);
                let sh = match self.inline.get(&n) {
                    Some((k, s)) if *k == h => s.clone(),
                    _ => {
                        let s = Rc::new(parse_sheet(&text, Some(base.clone())));
                        self.inline.insert(n, (h, s.clone()));
                        s
                    }
                };
                out.push(sh);
                continue;
            }
            let rel = e.attr(t::rel).unwrap_or("").to_ascii_lowercase();
            let mut rels = rel.split_ascii_whitespace();
            if !rels.clone().any(|r| r == "stylesheet") || rels.any(|r| r == "alternate") {
                continue;
            }
            let Some(u) = e.attr(t::href).filter(|h| !h.is_empty()).and_then(|h| base.join(h).ok()) else { continue };
            if let Some(s) = self.sheet(u.as_str()) {
                out.push(s);
            }
        }
        self.inline.retain(|k, _| keep.contains(k));
        let old = std::mem::take(&mut self.adopted_sheets);
        for x in &self.adopted {
            let h = hash(x);
            let sh = old.iter().find(|o| o.0 == h).map_or_else(|| Rc::new(parse_sheet(x, Some(base.clone()))), |o| o.1.clone());
            out.push(sh.clone());
            self.adopted_sheets.push((h, sh));
        }
        out
    }
    fn sheet(&mut self, u: &str) -> Option<Rc<Sheet>> {
        if let Some(s) = self.sheets.get(u) {
            return s.clone();
        }
        if let Some((d, _)) = data_url(u) {
            let s = Rc::new(parse_sheet(&sheet_text(&d, None), None));
            self.sheets.insert(u.into(), Some(s.clone()));
            return Some(s);
        }
        self.request(u, Res::Sheet);
        None
    }

    /// Bring style and layout up to date. Returns true when something was recomputed.
    pub fn update(&mut self) -> bool {
        let r = self.bring_up();
        if checking() {
            self.check();
        }
        r
    }
    /// Compare the layout with one made from nothing, to catch changes that were not taken in.
    fn check(&self) {
        let (Some(l), Some(st)) = (&self.layout, &self.stylist) else { return };
        let mut styler = Styler::new(st, &self.doc, self.state, &self.fonts, Some(self.base()));
        let f = layout::run(build::build(&mut styler, &self.images, &self.values, self.env.width, self.env.height), &self.fonts);
        let what = if f.boxes.len() != l.boxes.len() {
            Some(format!("{} boxes, should be {}", l.boxes.len(), f.boxes.len()))
        } else {
            l.boxes.iter().zip(&f.boxes).find_map(|(a, b)| {
                let (s, t) = (&a.style, &b.style);
                let d = |x: &dyn std::fmt::Debug, y: &dyn std::fmt::Debug| format!("{x:?}") != format!("{y:?}");
                let bad = if a.node != b.node { "node" } else if (a.x, a.y, a.w, a.h) != (b.x, b.y, b.w, b.h) { "place" } else if s.font != t.font { "font" } else if d(&s.text, &t.text) { "text" } else if d(&s.svg, &t.svg) { "svg" } else if d(&s.bx, &t.bx) { "bx" } else if d(&s.fl, &t.fl) { "fl" } else if d(&s.bo, &t.bo) { "bo" } else if d(&s.bg, &t.bg) { "bg" } else if d(&s.fx, &t.fx) { "fx" } else if d(&s.ct, &t.ct) { "ct" } else if s.vars != t.vars { "vars" } else { return None };
                let e = self.doc.elem(a.node);
                Some(format!("{bad} of {:?} {:?} {:?}", e.map(|e| e.name), e.map(|e| e.id), e.map(|e| e.classes.clone())))
            })
        };
        if let Some(w) = what {
            eprintln!("STALE {} {w}", self.url);
        }
    }
    fn bring_up(&mut self) -> bool {
        if self.doc.version != self.version {
            self.version = self.doc.version;
            let d = std::mem::replace(&mut self.doc.damage, Damage::none());
            self.sheets_dirty |= d.all | d.sheets;
            if d.all || self.doc.reach.is_none() {
                self.restyle();
            } else if self.memo.apply(&self.doc, self.doc.reach.as_ref().unwrap(), &d.list) {
                self.dirty = true;
            }
            // What the pointer is on may have gone.
            if let Some(st) = self.stylist.as_ref().filter(|_| self.memo.on) {
                self.dirty |= self.memo.moved(&self.doc, &st.reach, &self.state);
            }
        }
        if !self.dirty && !self.sheets_dirty && self.layout.is_some() {
            return false;
        }
        let t0 = std::time::Instant::now();
        if self.sheets_dirty || self.stylist.is_none() {
            let sheets = self.collect_sheets();
            // Most mutations leave the sheets alone.
            let same = self.stylist.is_some() && self.imports.is_empty() && self.built.as_ref().is_some_and(|(b, e)| *e == self.env && b.len() == sheets.len() && b.iter().zip(&sheets).all(|(a, b)| Rc::ptr_eq(a, b)));
            if !same {
            self.restyle();
            let missing = RefCell::new(vec![]);
            let st = {
                let map = &self.sheets;
                let import = |u: &str| -> Option<Rc<Sheet>> {
                    match map.get(u) {
                        Some(s) => s.clone(),
                        None => {
                            missing.borrow_mut().push(u.to_owned());
                            None
                        }
                    }
                };
                Stylist::new(&sheets, self.env, self.doc.quirks == Quirks::Yes, self.doc.scripting, &import)
            };
            let missing = missing.into_inner();
            self.imports = missing.clone();
            for u in missing {
                if let Some((d, _)) = data_url(&u) {
                    self.sheets.insert(u.as_str().into(), Some(Rc::new(parse_sheet(&sheet_text(&d, None), None))));
                    self.dirty = true;
                    return self.bring_up();
                }
                self.request(&u, Res::Sheet);
            }
            self.fonts.set_web_fonts(&st.fonts);
            self.memo.on = self.doc.scripting || st.dynamic;
            self.doc.reach = Some(st.reach.clone());
            self.stylist = Some(Rc::new(st));
            self.built = Some((sheets, self.env));
            }
        }
        self.sheets_dirty = false;
        if !self.dirty && self.layout.is_some() {
            return false;
        }
        self.unpainted = true;
        self.dirty = false;
        self.asked.0.clear();
        *self.index.borrow_mut() = None;
        self.selection = None;
        self.marks.0.clear();
        for round in 0..3 {
            let st = self.stylist.clone().unwrap();
            let base = self.base();
            let l = {
                let on = self.memo.on;
                let mut styler = Styler::new(&st, &self.doc, self.state, &self.fonts, Some(base)).with_memo(std::mem::take(&mut self.memo));
                let l = build::build(&mut styler, &self.images, &self.values, self.env.width, self.env.height);
                self.memo = styler.take_memo();
                self.memo.on = on;
                l
            };
            self.layout = None;
            self.layout = Some(layout::run(l, &self.fonts));
            // Web fonts: ask for what text needed; data: URLs are available at once.
            let mut again = false;
            for (i, urls) in self.fonts.take_wanted() {
                let mut done = false;
                for u in &urls {
                    if let Some((d, _)) = data_url(u) {
                        self.fonts.provide(i, Some(d));
                        self.memo.clear();
                        again = true;
                        done = true;
                        break;
                    }
                }
                if !done {
                    match urls.first() {
                        Some(u) => self.request(u, Res::Font(i)),
                        None => {
                            self.fonts.provide(i, None);
                            self.memo.clear();
                            again = true;
                        }
                    }
                }
            }
            if !again || round == 2 {
                break;
            }
        }
        self.clamp_scroll();
        self.timing.style_layout_ms = t0.elapsed().as_secs_f32() * 1000.0;
        true
    }

    pub fn doc_size(&self) -> (f32, f32) {
        self.layout.as_ref().map_or((self.env.width, self.env.height), |l| l.doc_size())
    }
    pub fn max_scroll(&self) -> (f32, f32) {
        let (w, h) = self.doc_size();
        ((w - self.env.width).max(0.0).floor(), (h - self.env.height).max(0.0).floor())
    }
    fn clamp_scroll(&mut self) {
        let m = self.max_scroll();
        self.scroll = (self.scroll.0.clamp(0.0, m.0), self.scroll.1.clamp(0.0, m.1));
    }
    pub fn scroll_to(&mut self, x: f32, y: f32) -> bool {
        let old = self.scroll;
        self.scroll = (x.round(), y.round());
        self.clamp_scroll();
        old != self.scroll
    }
    /// Scroll the innermost scroller under a point that can still move, else the page.
    pub fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let target = self.hit(x, y);
        if let (Some(n), Some(l)) = (target, &self.layout) {
            let mut b = l.boxes.iter().position(|b| b.node == n).map(|b| b as u32);
            if b.is_none() {
                // Inline element: find the box that holds it.
                b = self.doc.ancestors(n).find_map(|a| l.boxes.iter().position(|b| b.node == a)).map(|b| b as u32);
            }
            while let Some(i) = b.filter(|&i| i != layout::NO_BOX && i != l.root) {
                let bx = l.b(i);
                use crate::css::props::Overflow;
                if bx.node.is_some() && bx.clips() && bx.style.bx.overflow.iter().any(|o| matches!(o, Overflow::Auto | Overflow::Scroll)) {
                    let p = bx.padding_rect();
                    let max = ((bx.scroll.0 - p.w).max(0.0), (bx.scroll.1 - p.h).max(0.0));
                    let old = self.scrolls.get(&bx.node).copied().unwrap_or((0.0, 0.0));
                    let new = ((old.0 + dx).clamp(0.0, max.0).round(), (old.1 + dy).clamp(0.0, max.1).round());
                    if new != old {
                        self.scrolls.insert(bx.node, new);
                        return true;
                    }
                }
                b = Some(bx.parent);
            }
        }
        self.scroll_to(self.scroll.0 + dx, self.scroll.1 + dy)
    }

    fn paint_opts(&self, scale: f32, hits: bool) -> Options<'_> {
        let base = self.base_color;
        Options { scroll: self.scroll, scrolls: &self.scrolls, scale, caret: self.caret, base, hits }
    }
    /// Paint `area` (device pixels within the viewport) into `px`, whose rows start at `area.x0`.
    pub fn render(&mut self, px: &mut [u32], area: IRect, stride: usize, scale: f32) {
        self.update();
        self.images.clock.set(self.images.clock.get() + 1);
        let whole = area.x0 <= 0 && area.y0 <= 0 && area.x1 as f32 + 1.0 >= self.env.width * scale && area.y1 as f32 + 1.0 >= self.env.height * scale;
        if whole {
            self.images.areas.borrow_mut().clear();
        }
        self.images.noting.set(whole);
        let t0 = std::time::Instant::now();
        let l = self.layout.as_ref().unwrap();
        let mut list = paint(l, &self.fonts, &self.images, &self.paint_opts(scale, false), area);
        self.images.noting.set(false);
        self.highlights(&mut list, scale);
        let t1 = std::time::Instant::now();
        raster::render(&list, px, area, stride);
        self.timing.paint_ms = (t1 - t0).as_secs_f32() * 1000.0;
        self.timing.raster_ms = t1.elapsed().as_secs_f32() * 1000.0;
    }
    fn highlights(&self, list: &mut List, scale: f32) {
        use crate::css::color::Rgba;
        use crate::paint::list::{snap, Brush, Item, Op, Shape};
        let mut add = |rs: Vec<Rect>, c: Rgba| {
            for r in rs {
                let q = snap(&Rect::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale));
                list.items.push(Item { clip: 0, op: Op::Fill(Shape::Rect(q), Brush::Solid(c)) });
            }
        };
        for (i, m) in self.marks.0.iter().enumerate() {
            add(self.range_rects(m.0, m.1), if i == self.marks.1 { Rgba { r: 255, g: 130, b: 0, a: 130 } } else { Rgba { r: 255, g: 220, b: 0, a: 100 } });
        }
        if let Some((a, b)) = self.selection {
            add(self.range_rects(a, b), self.select_color);
        }
        if let Some((n, at)) = self.caret.filter(|_| self.sel.0 != self.sel.1) {
            if let (Some(b), false) = (self.field_box(n), self.value(n).is_empty()) {
                let k = if at == self.sel.1 { self.sel.0 } else { self.value(n)[..self.sel.0.min(self.value(n).len())].chars().count() * 3 };
                add(self.range_rects(crate::select::Pos(b, k), crate::select::Pos(b, at)), self.select_color);
            }
        }
    }
    /// The content box in viewport coordinates.
    pub fn content_rect(&self, n: NodeId) -> Option<Rect> {
        let b = self.box_of(n)?;
        Some(self.place(b, false).0.bounds(&self.layout.as_ref()?.b(b).content_rect()))
    }
    /// Where the picture of a video goes, in viewport coordinates, and whether it is axis-aligned.
    pub fn video_rect(&self, n: NodeId) -> Option<Rect> {
        let (b, l) = (self.box_of(n)?, self.layout.as_ref()?);
        let bx = l.b(b);
        let c = bx.content_rect();
        let r = crate::paint::build::object_rect(&bx.style, bx.natural, &c);
        Some(self.place(b, false).0.bounds(&r))
    }
    /// The element under a viewport point.
    pub fn hit(&self, x: f32, y: f32) -> Option<NodeId> {
        let l = self.layout.as_ref()?;
        let (xi, yi) = (x.floor() as i32, y.floor() as i32);
        let r = IRect::new(xi, yi, xi + 1, yi + 1);
        paint(l, &self.fonts, &self.images, &self.paint_opts(1.0, true), r).hit(xi, yi)
    }

    /// The first box generated by an element.
    pub fn box_of(&self, n: NodeId) -> Option<u32> {
        let l = self.layout.as_ref()?;
        let mut ix = self.index.borrow_mut();
        let m = ix.get_or_insert_with(|| {
            let mut m: FxMap<NodeId, u32> = Default::default();
            for (i, b) in l.boxes.iter().enumerate() {
                if b.node.is_some() && !b.flags.pseudo && !matches!(b.kind, Kind::Column | Kind::ColumnGroup) {
                    m.entry(b.node).or_insert(i as u32);
                }
            }
            m
        });
        m.get(&n).copied()
    }
    /// The computed style of an element, whether or not it has a box.
    pub fn style_of(&mut self, n: NodeId) -> Option<Rc<crate::css::props::Style>> {
        self.update();
        if let Some(b) = self.box_of(n) {
            return Some(self.layout.as_ref()?.b(b).style.clone());
        }
        if self.asked.1 != self.version || self.asked.2 != self.state {
            self.asked = (FxMap::default(), self.version, self.state);
        }
        if let Some(s) = self.asked.0.get(&n) {
            return Some(s.clone());
        }
        let r = self.boxless(n, true);
        let plain = |s: &Option<Rc<crate::css::props::Style>>| s.as_ref().map(|s| (s.vars.clone(), format!("{:?}", crate::css::props::Style { vars: None, ..(**s).clone() })));
        if checking() && plain(&r) != plain(&self.boxless(n, false)) {
            eprintln!("STALE {} style of an element without a box", self.url);
        }
        r
    }
    /// Work out the style of an element without a box: down from the nearest one whose style is known, or from the root.
    fn boxless(&mut self, n: NodeId, short: bool) -> Option<Rc<crate::css::props::Style>> {
        let st = self.stylist.clone()?;
        let mut styler = Styler::new(&st, &self.doc, self.state, &self.fonts, Some(self.base()));
        let of = |n: NodeId| Some(self.layout.as_ref()?.b(self.box_of(n)?).style.clone());
        let mut chain = vec![];
        let mut s = None;
        for a in std::iter::once(n).chain(self.doc.ancestors(n)).filter(|&a| self.doc.elem(a).is_some()) {
            s = if short { self.asked.0.get(&a).cloned().or_else(|| of(a)) } else { None };
            if s.is_some() {
                break;
            }
            chain.push(a);
        }
        let root = self.doc.root_element()?;
        if s.is_some() {
            if let Some(r) = of(root).or_else(|| self.asked.0.get(&root).cloned()) {
                styler.units(&r);
            }
        } else if chain.last() != Some(&root) {
            return None;
        }
        let mut s = s.unwrap_or_else(|| Rc::new(crate::css::props::initial()));
        let mut got = vec![];
        while let Some(e) = chain.pop() {
            s = styler.style_element(e, &s);
            if e == root {
                styler.units(&s);
            }
            got.push((e, s.clone()));
        }
        if short {
            self.asked.0.extend(got);
        }
        Some(s)
    }
    /// Computed value of a property as text.
    pub fn computed(&mut self, n: NodeId, prop: &str) -> String {
        let Some(s) = self.style_of(n) else { return String::new() };
        let used = self.box_of(n).map(|i| {
            let b = self.layout.as_ref().unwrap().b(i);
            let c = b.content_rect();
            if s.bx.sizing == crate::css::props::BoxSizing::BorderBox { (b.w, b.h) } else { (c.w, c.h) }
        });
        crate::style::computed::get(&s, prop, used)
    }
    /// Client rect (left border, top border, width, height), scroll size and scroll offset.
    pub fn client(&self, n: NodeId) -> Option<[f32; 8]> {
        let l = self.layout.as_ref()?;
        let i = self.box_of(n)?;
        let b = l.b(i);
        if i == l.root {
            let d = l.doc_size();
            return Some([0.0, 0.0, self.env.width, self.env.height, d.0.max(self.env.width), d.1.max(self.env.height), self.scroll.0, self.scroll.1]);
        }
        let p = b.padding_rect();
        let s = self.scrolls.get(&n).copied().unwrap_or((0.0, 0.0));
        Some([b.border[3], b.border[0], p.w, p.h, b.scroll.0.max(p.w), b.scroll.1.max(p.h), s.0, s.1])
    }
    /// Scroll a scroll container; returns whether it moved.
    pub fn scroll_box(&mut self, n: NodeId, x: f32, y: f32) -> bool {
        if self.box_of(n).is_some_and(|b| b == self.layout.as_ref().unwrap().root) {
            return self.scroll_to(x, y);
        }
        let Some(c) = self.client(n) else { return false };
        if !self.box_of(n).is_some_and(|b| self.layout.as_ref().unwrap().b(b).scrolls()) {
            return false;
        }
        let v = (x.clamp(0.0, (c[4] - c[2]).max(0.0)).round(), y.clamp(0.0, (c[5] - c[3]).max(0.0)).round());
        self.scrolls.insert(n, v);
        v != (c[6], c[7])
    }
    /// Bring an element into view. `at`: 0 top, 0.5 centre, 1 bottom, negative = only as far as needed.
    pub fn scroll_into(&mut self, n: NodeId, at: f32) -> bool {
        let Some(mut r) = self.rect_of(n) else { return false };
        let mut moved = false;
        let up: Vec<NodeId> = self.doc.ancestors(n).collect();
        for a in up {
            let Some(b) = self.box_of(a) else { continue };
            let l = self.layout.as_ref().unwrap();
            if b == l.root || !l.b(b).scrolls() {
                continue;
            }
            let (ox, oy) = l.abs_pos(b);
            let p = l.b(b).padding_rect().offset(ox, oy);
            let c = self.scrolls.get(&a).copied().unwrap_or((0.0, 0.0));
            let y = Self::align(r.y - p.y, r.h, c.1, p.h, at);
            let x = Self::align(r.x - p.x, r.w, c.0, p.w, -1.0);
            moved |= self.scroll_box(a, x, y);
            let c = self.scrolls.get(&a).copied().unwrap_or((0.0, 0.0));
            r = r.offset(-c.0, -c.1);
        }
        let y = Self::align(r.y, r.h, self.scroll.1, self.env.height, at);
        let x = Self::align(r.x, r.w, self.scroll.0, self.env.width, -1.0);
        self.scroll_to(x, y) || moved
    }
    fn align(pos: f32, size: f32, now: f32, view: f32, at: f32) -> f32 {
        if at >= 0.0 {
            pos - (view - size) * at
        } else if pos < now {
            pos
        } else if pos + size > now + view {
            (pos + size - view).min(pos)
        } else {
            now
        }
    }
    /// Sum of the scroll offsets of the scroll containers around an element (not the page itself).
    pub fn inner_scroll(&self, n: NodeId) -> (f32, f32) {
        let mut o = (0.0, 0.0);
        if !self.scrolls.is_empty() {
            for a in self.doc.ancestors(n) {
                if let Some(s) = self.scrolls.get(&a) {
                    o = (o.0 + s.0, o.1 + s.1);
                }
            }
        }
        o
    }
    /// The URL an `<img>` shows.
    pub fn image_url(&self, n: NodeId) -> Option<String> {
        let u = pick_image(&self.doc, n, self.env.width)?;
        self.base().join(&u).ok().map(String::from)
    }
    /// Whether an image is ready and its natural size; starts loading it if needed.
    pub fn image_state(&self, n: NodeId) -> ImageState {
        self.image_url(n).map_or(ImageState::Failed, |u| self.images.image_size(&u))
    }
    /// An image at its natural size.
    pub fn image_bitmap(&self, n: NodeId) -> Option<Arc<Bitmap>> {
        if let Some(b) = self.images.canvas(n) {
            return Some(b);
        }
        let u = self.image_url(n)?;
        let ImageState::Ready(w, h, _) = self.images.image_size(&u) else { return None };
        // Of an image that moves, scripts get the first picture.
        if self.images.anims.borrow().contains_key(&*u) {
            let d = if let Some(Img { data: ImgData::Raster(d), .. }) = self.images.map.borrow().get(&*u) { Some(d.clone()) } else { None };
            return d.and_then(|d| decode_raster(&d)).map(Arc::new);
        }
        self.images.bitmap(&u, w.unwrap_or(300.0).round().max(1.0) as u32, h.unwrap_or(150.0).round().max(1.0) as u32, false)
    }
    /// State of a `<link>` style sheet: `None` while loading, else whether it succeeded.
    pub fn sheet_state(&self, n: NodeId) -> Option<bool> {
        let u = self.doc.attr(n, t::href).and_then(|h| self.base().join(h).ok())?;
        self.sheets.get(u.as_str()).map(|s| s.is_some())
    }
    /// Forget per-node state of released nodes.
    pub fn forget(&mut self, v: &[NodeId]) {
        for x in [&mut self.state.hover, &mut self.state.active, &mut self.state.focus, &mut self.state.target] {
            if x.is_some_and(|n| v.contains(&n)) {
                *x = None;
            }
        }
        if self.caret.is_some_and(|c| v.contains(&c.0)) {
            self.caret = None;
        }
        for n in v {
            self.values.remove(n);
            self.scrolls.remove(n);
            self.doc.checked.remove(n);
            self.sheet_text.remove(n);
            self.images.canvases.borrow_mut().remove(n);
            self.images.frames.borrow_mut().remove(n);
            self.images.videos.borrow_mut().remove(n);
        }
    }

    /// Bounding box of an element in document coordinates.
    pub fn rect_of(&self, n: NodeId) -> Option<Rect> {
        let l = self.layout.as_ref()?;
        if let Some(i) = self.box_of(n) {
            let (x, y) = l.abs_pos(i);
            return Some(l.b(i).rect().offset(x, y));
        }
        let mut r: Option<Rect> = None;
        self.inline_rects(n, |b, q| {
            let (x, y) = l.abs_pos(b);
            let q = q.offset(x, y);
            r = Some(r.map_or(q, |r| r.union(&q)));
        });
        r
    }
    /// The pieces of an inline element: the box each is in, and its place there.
    pub(crate) fn inline_rects(&self, n: NodeId, mut f: impl FnMut(u32, Rect)) {
        use layout::inline::FK;
        let Some(l) = self.layout.as_ref() else { return };
        for (i, b) in l.boxes.iter().enumerate() {
            let Some(ifc) = &b.ifc else { continue };
            if !ifc.spans.iter().any(|s| s.node == n) {
                continue;
            }
            for g in &ifc.frags {
                let (mut span, y0, h) = match g.k {
                    FK::Text { piece, .. } => {
                        let s = ifc.items[piece as usize].span;
                        let m = &ifc.spans[s as usize].m;
                        (s, g.y - m.ascent, m.ascent + m.descent)
                    }
                    FK::Box { span, h, .. } => (span, g.y, h),
                    _ => continue,
                };
                while span != 0 && ifc.spans[span as usize].node != n {
                    span = ifc.spans[span as usize].parent;
                }
                if span != 0 {
                    f(i as u32, Rect::new(g.x, y0, g.w, h));
                }
            }
        }
    }
    /// Scroll to the element a fragment names.
    pub fn go_to_fragment(&mut self, f: &str) -> bool {
        let f = percent(f);
        if f.is_empty() {
            return self.scroll_to(0.0, 0.0);
        }
        let n = self.doc.element_by_id(&f).or_else(|| self.doc.descendants(NodeId::DOC).find(|&n| self.doc.is_html(n, t::a) && self.doc.attr(n, t::name) == Some(&f)));
        self.state.target = n;
        self.restyle();
        self.update();
        match n.and_then(|n| self.rect_of(n)) {
            Some(r) => self.scroll_to(self.scroll.0, r.y),
            None => f.eq_ignore_ascii_case("top") && self.scroll_to(0.0, 0.0),
        }
    }

    /// Give up what can be made again: scaled pictures, glyphs and measured words.
    pub fn release(&mut self) {
        self.images.release();
        self.fonts.release();
    }
    /// Live heap use by part, in bytes: (dom, layout, fonts, images).
    pub fn memory(&self) -> [usize; 4] {
        [self.doc.heap_bytes(), self.layout.as_ref().map_or(0, |l| l.heap_bytes()), self.fonts.cache_bytes(), self.images.heap_bytes()]
    }
}

pub(crate) fn hash(s: &str) -> u64 {
    use std::hash::Hasher;
    let mut h = crate::atom::Fx::default();
    h.write(s.as_bytes());
    h.finish()
}
fn sheet_text(b: &[u8], cs: Option<&str>) -> String {
    // BOM, then the header, then @charset, then UTF-8.
    let at = b.strip_prefix(b"@charset \"").and_then(|r| r.iter().position(|c| *c == b'"').map(|i| String::from_utf8_lossy(&r[..i]).into_owned()));
    let label = cs.map(str::to_owned).or(at).unwrap_or_else(|| "utf-8".into());
    let enc = encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::UTF_8);
    enc.decode(b).0.into_owned()
}
pub fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                o.push(v);
                i += 3;
                continue;
            }
        }
        o.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}
