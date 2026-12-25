//! Box tree and layout. Boxes live in one arena and refer to each other by index.
pub mod abs;
pub mod block;
pub mod build;
pub mod flex;
pub mod grid;
pub mod inline;
pub mod lists;
pub mod table;

use crate::css::props::*;
use crate::css::values::Lp;
use crate::dom::*;
use crate::text::FontCx;
use std::rc::Rc;

pub type BoxId = u32;
pub const NO_BOX: BoxId = u32::MAX;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect { x, y, w: (self.right().min(o.right()) - x).max(0.0), h: (self.bottom().min(o.bottom()) - y).max(0.0) }
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn offset(&self, x: f32, y: f32) -> Rect {
        Rect { x: self.x + x, y: self.y + y, ..*self }
    }
    pub fn inflate(&self, t: f32, r: f32, b: f32, l: f32) -> Rect {
        Rect { x: self.x - l, y: self.y - t, w: self.w + l + r, h: self.h + t + b }
    }
    pub fn inset(&self, e: &[f32; 4]) -> Rect {
        Rect { x: self.x + e[3], y: self.y + e[0], w: (self.w - e[1] - e[3]).max(0.0), h: (self.h - e[0] - e[2]).max(0.0) }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
}

#[derive(Clone, Debug)]
pub enum Rep {
    Image(Rc<str>),
    Svg(Rc<crate::svg::Scene>),
    /// checked, disabled
    Checkbox(bool, bool),
    Radio(bool, bool),
    /// Fraction 0..=1.
    Range(f32),
    Color(crate::css::color::Rgba),
    Progress(f32),
    Meter(f32),
    Canvas(NodeId),
    Frame(NodeId),
    /// The element, and its poster image.
    Video(NodeId, Option<Rc<str>>),
    /// A plain box of the given intrinsic size.
    Plain,
    /// List bullet shapes.
    Bullet(ListKw),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Block container: either block-level children or an inline formatting context.
    Block,
    Flex,
    Grid,
    Table,
    RowGroup,
    Row,
    Cell,
    Caption,
    Column,
    ColumnGroup,
    Replaced(Rep),
}

impl PartialEq for Rep {
    fn eq(&self, o: &Rep) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(o)
    }
}

/// Collapsing margins: the largest positive and most negative margin seen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strut {
    pub pos: f32,
    pub neg: f32,
}
impl Strut {
    pub fn of(m: f32) -> Strut {
        Strut { pos: m.max(0.0), neg: m.min(0.0) }
    }
    pub fn join(self, o: Strut) -> Strut {
        Strut { pos: self.pos.max(o.pos), neg: self.neg.min(o.neg) }
    }
    pub fn sum(self) -> f32 {
        self.pos + self.neg
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cs {
    /// Containing block width: percentage basis and fill width.
    pub cb_w: f32,
    pub cb_h: Option<f32>,
    /// Border-box size imposed by the parent (flex, grid, abspos, table cells).
    pub fix_w: Option<f32>,
    pub fix_h: Option<f32>,
    /// `width: auto` means shrink-to-fit.
    pub shrink: bool,
}
impl Cs {
    pub fn new(cb_w: f32, cb_h: Option<f32>) -> Cs {
        Cs { cb_w, cb_h, fix_w: None, fix_h: None, shrink: false }
    }
}

/// Position of a box's border box within its block formatting context.
#[derive(Clone, Copy, Debug)]
pub struct Bfc {
    pub id: usize,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Default, Clone)]
pub struct TableInfo {
    pub cap_top: f32,
    pub cap_bottom: f32,
    pub collapsed: bool,
    /// Collapsed borders to paint: rect relative to the table box, side, style, colour.
    pub borders: Vec<table::CBorder>,
    /// Column backgrounds: (box, x, width) plus the vertical extent of the grid.
    pub cols: Vec<(BoxId, f32, f32)>,
    pub grid_y: (f32, f32),
    grid: Option<Rc<table::TGrid>>,
}

#[derive(Debug)]
pub struct LBox {
    pub node: NodeId,
    pub style: Rc<Style>,
    pub kind: Kind,
    pub parent: BoxId,
    pub kids: Vec<BoxId>,
    pub ifc: Option<Box<inline::Ifc>>,
    pub marker: BoxId,
    /// Border box, relative to the parent's border box.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub pad: [f32; 4],
    pub margin: [f32; 4],
    /// Used border widths (these differ from the style in collapsed tables).
    pub border: [f32; 4],
    /// Bottom margin after collapsing with descendants.
    pub mb: Strut,
    /// Baselines from the border-box top; NaN when there is none.
    pub base: f32,
    pub base_last: f32,
    /// Visual overflow relative to the border box.
    pub ov: Rect,
    /// Scrollable content extent (right, bottom) from the padding box origin.
    pub scroll: (f32, f32),
    pub flags: Flags,
    pub tbl: Option<Box<TableInfo>>,
    /// Intrinsic (min, max) content-box widths; NaN = not computed.
    pub intr: (f32, f32),
    pub top_strut: (f32, Strut, bool),
    /// Constraints of the last layout, and whether descendants have their final positions.
    cache: Option<(Cs, bool)>,
    sizes: Vec<(Cs, block::Sz)>,
    /// Intrinsic size of replaced content.
    pub natural: (Option<f32>, Option<f32>, Option<f32>),
    /// colspan, rowspan
    pub spans: (u32, u32),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Flags {
    pub anon: bool,
    /// Atomic inline-level box.
    pub atomic: bool,
    /// Generated by ::before/::after/::marker.
    pub pseudo: bool,
    /// Vertically centre the content (buttons).
    pub center: bool,
    /// For abspos boxes inside inline content: the containing block is this inline element.
    pub inline_cb: bool,
    pub root: bool,
    /// In the top layer.
    pub over: bool,
    /// The body element, whose background may move to the canvas.
    pub body: bool,
    /// Text input, textarea or select.
    pub text_control: bool,
    /// A `<select>` showing its arrow.
    pub dropdown: bool,
    /// Something inside depends on whether the height is definite.
    pub dep_h: bool,
    /// Table or cell whose `border` comes from collapsed borders.
    pub collapsed: bool,
}

/// What layout needs to know about external resources.
pub trait LayoutEnv {
    /// Natural size in CSS pixels, or `None` while unavailable.
    fn image_size(&self, url: &str) -> ImageState;
    /// Size of the video being played, once known.
    fn video_size(&self, _: NodeId) -> Option<(f32, f32)> {
        None
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageState {
    Ready(Option<f32>, Option<f32>, Option<f32>),
    Pending,
    Failed,
}

pub struct Layout {
    pub boxes: Vec<LBox>,
    pub root: BoxId,
    pub vw: f32,
    pub vh: f32,
    pub quirks: bool,
    /// Inline containing blocks: abspos box -> inline element node.
    pub inline_cbs: Vec<(BoxId, NodeId)>,
    /// Containing blocks of abspos grid children, relative to the grid's border box.
    pub grid_areas: crate::atom::FxMap<BoxId, Rect>,
}

pub struct Cx<'a> {
    pub l: Layout,
    pub fonts: &'a FontCx,
    floats: Vec<block::Floats>,
    /// Set when a percentage height met an indefinite containing block.
    indef_pct: bool,
    /// Only sizes are wanted; flex and grid containers skip the final layout of their items.
    measuring: bool,
    /// Such a layout was skipped.
    skipped: bool,
}

impl std::ops::Deref for Cx<'_> {
    type Target = Layout;
    fn deref(&self) -> &Layout {
        &self.l
    }
}
impl std::ops::DerefMut for Cx<'_> {
    fn deref_mut(&mut self) -> &mut Layout {
        &mut self.l
    }
}

impl LBox {
    pub fn new(node: NodeId, style: Rc<Style>, kind: Kind, parent: BoxId) -> LBox {
        LBox {
            node,
            style,
            kind,
            parent,
            kids: vec![],
            ifc: None,
            marker: NO_BOX,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            pad: [0.0; 4],
            margin: [0.0; 4],
            border: [0.0; 4],
            mb: Strut::default(),
            base: f32::NAN,
            base_last: f32::NAN,
            ov: Rect::default(),
            scroll: (0.0, 0.0),
            flags: Flags::default(),
            tbl: None,
            intr: (f32::NAN, f32::NAN),
            top_strut: (f32::NAN, Strut::default(), false),
            cache: None,
            sizes: vec![],
            natural: (None, None, None),
            spans: (1, 1),
        }
    }
    pub fn is_abs(&self) -> bool {
        matches!(self.style.bx.position, Position::Absolute | Position::Fixed)
    }
    pub fn is_float(&self) -> bool {
        self.style.bx.float != Float::None && !self.is_abs()
    }
    pub fn in_flow(&self) -> bool {
        !self.is_abs() && !self.is_float()
    }
    pub fn rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w, self.h)
    }
    /// Border box minus table captions: what backgrounds and borders apply to.
    pub fn paint_rect(&self) -> Rect {
        match &self.tbl {
            Some(t) => Rect::new(0.0, t.cap_top, self.w, (self.h - t.cap_top - t.cap_bottom).max(0.0)),
            None => self.rect(),
        }
    }
    pub fn padding_rect(&self) -> Rect {
        self.paint_rect().inset(&self.border)
    }
    pub fn content_rect(&self) -> Rect {
        self.padding_rect().inset(&self.pad)
    }
    pub fn clips(&self) -> bool {
        self.style.bx.overflow != [Overflow::Visible; 2]
            && !matches!(self.kind, Kind::RowGroup | Kind::Row | Kind::Column | Kind::ColumnGroup)
    }
    pub fn scrolls(&self) -> bool {
        matches!(self.style.bx.overflow[0], Overflow::Auto | Overflow::Scroll | Overflow::Hidden)
            || matches!(self.style.bx.overflow[1], Overflow::Auto | Overflow::Scroll | Overflow::Hidden)
    }
    /// Does this box establish an independent formatting context?
    pub fn is_bfc(&self) -> bool {
        let b = &self.style.bx;
        !matches!(self.kind, Kind::Block)
            || self.flags.root
            || self.flags.atomic
            || self.flags.center
            || b.float != Float::None
            || self.is_abs()
            || matches!(b.display, Display::FlowRoot | Display::InlineBlock | Display::Flex | Display::Grid | Display::InlineFlex | Display::InlineGrid)
            || b.overflow.iter().any(|o| !matches!(o, Overflow::Visible | Overflow::Clip))
            || b.contain.layout
            || b.contain.paint
            || b.contain.size
            || b.col_count.is_some()
            || b.col_width.is_some()
    }
}

impl Layout {
    #[inline]
    pub fn b(&self, i: BoxId) -> &LBox {
        &self.boxes[i as usize]
    }
    #[inline]
    pub fn bm(&mut self, i: BoxId) -> &mut LBox {
        &mut self.boxes[i as usize]
    }
    /// Offset of a box's border box from the root's origin.
    pub fn abs_pos(&self, mut b: BoxId) -> (f32, f32) {
        let (mut x, mut y) = (0.0, 0.0);
        while b != NO_BOX {
            let bx = self.b(b);
            x += bx.x;
            y += bx.y;
            b = bx.parent;
        }
        (x, y)
    }
    pub fn heap_bytes(&self) -> usize {
        let mut n = self.boxes.capacity() * std::mem::size_of::<LBox>();
        for b in &self.boxes {
            n += b.kids.capacity() * 4;
            if let Some(i) = &b.ifc {
                n += i.heap_bytes();
            }
        }
        n
    }
    /// Document size: the scrollable overflow of the root.
    pub fn doc_size(&self) -> (f32, f32) {
        if self.boxes.is_empty() {
            return (self.vw, self.vh);
        }
        let r = self.b(self.root);
        (r.scroll.0.max(r.x + r.w + r.margin[1].max(0.0)), r.scroll.1.max(r.y + r.h + r.margin[2].max(0.0)))
    }
}

#[inline]
pub fn lp(l: &Lp, base: f32) -> f32 {
    l.resolve(base)
}

/// Lay out a built tree in a viewport.
pub fn run(l: Layout, fonts: &FontCx) -> Layout {
    let mut cx = Cx { l, fonts, floats: vec![], indef_pct: false, measuring: false, skipped: false };
    if cx.boxes.is_empty() {
        return cx.l;
    }
    let root = cx.root;
    let (vw, vh) = (cx.vw, cx.vh);
    cx.floats.push(Default::default());
    let mut cs = Cs::new(vw, Some(vh));
    if cx.b(root).is_abs() || cx.b(root).is_float() {
        cs.shrink = true;
    }
    cx.layout(root, &cs, Some(Bfc { id: 0, x: 0.0, y: 0.0 }));
    let m = cx.b(root).margin;
    let (mut x, y) = (m[3], m[0]);
    let style = cx.b(root).style.clone();
    if style.bx.margin[3].is_none() {
        let free = vw - cx.b(root).w - m[1];
        x = if style.bx.margin[1].is_none() { free / 2.0 } else { free }.max(0.0);
    }
    cx.place(root, x, y, vw, Some(vh));
    cx.quirky_heights(root);
    cx.layout_abspos();
    cx.overflow_pass();
    cx.l
}

impl Cx<'_> {
    /// Set a child's position, applying relative positioning.
    pub fn place(&mut self, b: BoxId, x: f32, y: f32, cb_w: f32, cb_h: Option<f32>) {
        let (mut dx, mut dy) = (0.0, 0.0);
        let bx = self.b(b);
        if bx.style.bx.position == Position::Relative {
            (dx, dy) = rel_offset(&bx.style, cb_w, cb_h);
        }
        let bx = self.bm(b);
        bx.x = x + dx;
        bx.y = y + dy;
    }

    /// In quirks mode the body (and html) fill the viewport.
    fn quirky_heights(&mut self, root: BoxId) {
        if !self.quirks {
            return;
        }
        let vh = self.vh;
        let r = self.b(root);
        if r.style.bx.height == Size::Auto {
            let m = r.margin[0] + r.margin[2];
            let h = r.h.max(vh - m);
            self.bm(root).h = h;
            let Some(&body) = self.b(root).kids.iter().find(|&&k| self.b(k).in_flow()) else { return };
            let b = self.b(body);
            if b.style.bx.height == Size::Auto && b.kind == Kind::Block && b.node.is_some() {
                let nh = b.h.max(vh - m - b.margin[0] - b.margin[2]);
                self.bm(body).h = nh;
            }
        }
    }
}

pub fn rel_offset(s: &Style, cb_w: f32, cb_h: Option<f32>) -> (f32, f32) {
    let i = &s.bx.inset;
    let h = |l: &Option<Lp>| l.as_ref().and_then(|l| l.resolve_opt(cb_h));
    let dx = match (&i[3], &i[1]) {
        (Some(_), Some(r)) if s.text.direction == Direction::Rtl => -lp(r, cb_w),
        (Some(l), _) => lp(l, cb_w),
        (None, Some(r)) => -lp(r, cb_w),
        _ => 0.0,
    };
    let dy = match (h(&i[0]), h(&i[2])) {
        (Some(t), _) => t,
        (None, Some(b)) => -b,
        _ => 0.0,
    };
    (dx, dy)
}
