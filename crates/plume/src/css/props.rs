//! The property table: every supported longhand, its storage in [`Style`], how it is parsed and how
//! specified values become computed values. Shorthands live in `shorthand` below.

use super::color::{parse_color, Color, Rgba};
use super::token::{tokenize, Tok, P};
use super::values::*;
use crate::atom::{Atom, FxMap};
use std::cell::RefCell;
use std::rc::Rc;

// ---------- computed style ----------

/// Computed style. Groups are reference counted, so elements share whatever they did not change.
#[derive(Clone, Debug)]
pub struct Style {
    pub font: Rc<FontS>,
    pub text: Rc<TextS>,
    pub svg: Rc<SvgS>,
    pub bx: Rc<BoxS>,
    pub fl: Rc<FlexS>,
    pub bo: Rc<BorderS>,
    pub bg: Rc<BgS>,
    pub fx: Rc<FxS>,
    pub ct: Rc<ContentS>,
    pub vars: Option<Rc<Vars>>,
}
pub type Vars = FxMap<Atom, Rc<str>>;

#[derive(Clone, Debug, PartialEq)]
pub struct FontS {
    pub family: Rc<[Family]>,
    pub size: f32,
    /// Factor relative to the medium size while the size derives from a keyword; 0 otherwise.
    pub kw: f32,
    pub weight: u16,
    pub style: FontStyle,
    pub stretch: u16,
    pub line_height: LineHeight,
    pub letter_spacing: f32,
    pub word_spacing: Lp,
    pub small_caps: Caps,
    pub kerning: Kerning,
    pub ligatures: Ligatures,
    /// Whether missing bold and slanted faces may be made up.
    pub fake_bold: Synth,
    pub fake_slant: Synth,
}
#[derive(Clone, Debug)]
pub struct TextS {
    pub color: Rgba,
    pub align: TextAlign,
    pub align_last: TextAlignLast,
    pub indent: Lp,
    pub transform: TextTransform,
    pub ws_collapse: WsCollapse,
    pub wrap: TextWrap,
    pub word_break: WordBreak,
    pub overflow_wrap: OverflowWrap,
    pub line_break: LineBreak,
    pub hyphens: Hyphens,
    pub direction: Direction,
    pub writing_mode: WritingMode,
    pub visibility: Visibility,
    pub cursor: Cursor,
    pub list_type: ListType,
    pub list_position: ListPosition,
    pub list_image: Image<Lp>,
    pub collapse: BorderCollapse,
    pub spacing: (f32, f32),
    pub caption_side: CaptionSide,
    pub empty_cells: EmptyCells,
    pub quotes: Quotes,
    pub tab_size: TabSize<f32>,
    pub pointer_events: PointerEvents,
    pub shadow: Rc<[Shadow<f32>]>,
    pub underline_offset: Option<Lp>,
    pub user_select: UserSelect,
}
#[derive(Clone, Debug)]
pub struct SvgS {
    pub fill: Paint,
    pub stroke: Paint,
    pub stroke_width: Lp,
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
    pub fill_rule: FillRule,
    pub clip_rule: FillRule,
    pub linecap: LineCap,
    pub linejoin: LineJoin,
    pub miterlimit: f32,
    pub dasharray: Rc<[Lp]>,
    pub dashoffset: Lp,
    pub text_anchor: TextAnchor,
}
#[derive(Clone, Debug)]
pub struct BoxS {
    pub display: Display,
    pub position: Position,
    pub float: Float,
    pub clear: Clear,
    pub overflow: [Overflow; 2],
    pub width: Size<Lp>,
    pub height: Size<Lp>,
    pub min: [Size<Lp>; 2],
    pub max: [Size<Lp>; 2],
    /// top, right, bottom, left; `None` = auto
    pub margin: [Option<Lp>; 4],
    pub padding: [Lp; 4],
    pub inset: [Option<Lp>; 4],
    pub z: Option<i32>,
    pub sizing: BoxSizing,
    pub valign: VAlign<Lp>,
    pub ratio: AspectRatio,
    pub table_layout: TableLayout,
    pub unicode_bidi: UnicodeBidi,
    pub text_overflow: TextOverflow,
    pub clip: Option<Rc<[Option<f32>; 4]>>,
    pub contain: Contain,
    pub col_count: Option<u32>,
    pub col_width: Option<f32>,
    pub line_clamp: Option<u32>,
    pub appearance: Appearance,
    /// Inline-level before blockification (static position of absolutely positioned boxes).
    pub orig_inline: bool,
}
#[derive(Clone, Debug)]
pub struct FlexS {
    pub direction: FlexDirection,
    pub wrap: FlexWrap,
    pub grow: f32,
    pub shrink: f32,
    pub basis: Size<Lp>,
    pub order: i32,
    pub align_items: Align,
    pub align_self: Align,
    pub align_content: Align,
    pub justify_content: Align,
    pub justify_items: Align,
    pub justify_self: Align,
    /// row, column
    pub gap: [Option<Lp>; 2],
    pub cols: Rc<TrackList<Lp>>,
    pub rows: Rc<TrackList<Lp>>,
    pub areas: Rc<Areas>,
    pub auto_cols: Rc<[Track<Lp>]>,
    pub auto_rows: Rc<[Track<Lp>]>,
    pub flow: GridFlow,
    /// row-start, column-start, row-end, column-end
    pub lines: [GridLine; 4],
}
#[derive(Clone, Debug)]
pub struct BorderS {
    pub width: [f32; 4],
    pub style: [BorderStyle; 4],
    pub color: [Color; 4],
    /// top-left, top-right, bottom-right, bottom-left
    pub radius: [(Lp, Lp); 4],
    pub outline_width: f32,
    pub outline_style: OutlineStyle,
    pub outline_color: Color,
    pub outline_offset: f32,
}
#[derive(Clone, Debug)]
pub struct BgS {
    pub color: Color,
    pub image: Rc<[Image<Lp>]>,
    pub pos_x: Rc<[Lp]>,
    pub pos_y: Rc<[Lp]>,
    pub size: Rc<[BgSize<Lp>]>,
    pub repeat: Rc<[(Repeat, Repeat)]>,
    pub origin: Rc<[BgBox]>,
    pub clip: Rc<[BgBox]>,
    pub attachment: Rc<[Attachment]>,
}
#[derive(Clone, Debug)]
pub struct FxS {
    pub opacity: f32,
    pub transform: Rc<[TOp<Lp>]>,
    pub translate: Option<(Lp, Lp)>,
    pub rotate: Option<f32>,
    pub scale: Option<(f32, f32)>,
    pub origin: (Lp, Lp),
    pub shadow: Rc<[Shadow<f32>]>,
    pub filter: Rc<[Filter]>,
    pub backdrop: Rc<[Filter]>,
    pub clip_path: ClipPath<Lp>,
    pub blend: Blend,
    pub isolation: Isolation,
    pub will_change_sc: bool,
    pub perspective: bool,
    pub object_fit: ObjectFit,
    pub object_pos: (Lp, Lp),
    pub deco_line: u8,
    pub deco_style: DecoStyle,
    pub deco_color: Color,
    pub deco_thickness: Option<Lp>,
    pub mask: BgS,
    pub mask_op: Rc<[MaskOp]>,
    pub clip_box: ShapeBox,
    pub image_rendering: ImageRendering,
}
#[derive(Clone, Debug)]
pub struct ContentS {
    pub content: Content,
    pub reset: Rc<[(Atom, i32)]>,
    pub increment: Rc<[(Atom, i32)]>,
    pub set: Rc<[(Atom, i32)]>,
}

impl BorderS {
    /// Used border width of a side: zero when it has no style.
    #[inline]
    pub fn w(&self, i: usize) -> f32 {
        if matches!(self.style[i], BorderStyle::None | BorderStyle::Hidden) {
            0.0
        } else {
            self.width[i]
        }
    }
    pub fn widths(&self) -> [f32; 4] {
        [self.w(0), self.w(1), self.w(2), self.w(3)]
    }
}

thread_local! {
    static INITIAL: Style = initial_style();
    static BASE: RefCell<Option<url::Url>> = const { RefCell::new(None) };
}
/// The style with every property at its initial value.
pub fn initial() -> Style {
    INITIAL.with(|s| s.clone())
}
/// Set the URL that `url()` references resolve against while parsing.
pub fn with_base<T>(base: Option<url::Url>, f: impl FnOnce() -> T) -> T {
    let old = BASE.with(|b| b.replace(base));
    let r = f();
    BASE.with(|b| b.replace(old));
    r
}
pub fn resolve_url(s: &str) -> Rc<str> {
    BASE.with(|b| match &*b.borrow() {
        Some(b) if !s.is_empty() => b.join(s).map(|u| u.as_str().into()).unwrap_or_else(|_| s.into()),
        _ => s.into(),
    })
}

fn initial_style() -> Style {
    let z = || Lp::ZERO;
    Style {
        font: Rc::new(FontS {
            family: Rc::new([Family::Generic(Generic::Serif)]),
            size: 16.0,
            kw: 1.0,
            weight: 400,
            style: FontStyle::Normal,
            stretch: 100,
            line_height: LineHeight::Normal,
            letter_spacing: 0.0,
            word_spacing: z(),
            small_caps: Caps::Normal,
            kerning: Kerning::Auto,
            ligatures: Ligatures::Normal,
            fake_bold: Synth::Auto,
            fake_slant: Synth::Auto,
        }),
        text: Rc::new(TextS {
            color: Rgba::BLACK,
            align: TextAlign::Start,
            align_last: TextAlignLast::Auto,
            indent: z(),
            transform: TextTransform::None,
            ws_collapse: WsCollapse::Collapse,
            wrap: TextWrap::Wrap,
            word_break: WordBreak::Normal,
            overflow_wrap: OverflowWrap::Normal,
            line_break: LineBreak::Auto,
            hyphens: Hyphens::Manual,
            direction: Direction::Ltr,
            writing_mode: WritingMode::HorizontalTb,
            visibility: Visibility::Visible,
            cursor: Cursor::Auto,
            list_type: ListType::Kw(ListKw::Disc),
            list_position: ListPosition::Outside,
            list_image: Image::None,
            collapse: BorderCollapse::Separate,
            spacing: (0.0, 0.0),
            caption_side: CaptionSide::Top,
            empty_cells: EmptyCells::Show,
            quotes: Quotes::Auto,
            tab_size: TabSize::Num(8.0),
            pointer_events: PointerEvents::Auto,
            shadow: Rc::new([]),
            underline_offset: None,
            user_select: UserSelect::Auto,
        }),
        svg: Rc::new(SvgS {
            fill: Paint::Color(Color::Rgba(Rgba::BLACK)),
            stroke: Paint::None,
            stroke_width: Lp::px(1.0),
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            fill_rule: FillRule::Nonzero,
            clip_rule: FillRule::Nonzero,
            linecap: LineCap::Butt,
            linejoin: LineJoin::Miter,
            miterlimit: 4.0,
            dasharray: Rc::new([]),
            dashoffset: z(),
            text_anchor: TextAnchor::Start,
        }),
        bx: Rc::new(BoxS {
            display: Display::Inline,
            position: Position::Static,
            float: Float::None,
            clear: Clear::None,
            overflow: [Overflow::Visible; 2],
            width: Size::Auto,
            height: Size::Auto,
            min: [Size::Auto, Size::Auto],
            max: [Size::None, Size::None],
            margin: [Some(z()), Some(z()), Some(z()), Some(z())],
            padding: [z(), z(), z(), z()],
            inset: [None, None, None, None],
            z: None,
            sizing: BoxSizing::ContentBox,
            valign: VAlign::Baseline,
            ratio: AspectRatio { auto: true, ratio: None },
            table_layout: TableLayout::Auto,
            unicode_bidi: UnicodeBidi::Normal,
            text_overflow: TextOverflow::Clip,
            clip: None,
            contain: Contain::default(),
            col_count: None,
            col_width: None,
            line_clamp: None,
            appearance: Appearance::None,
            orig_inline: false,
        }),
        fl: Rc::new(FlexS {
            direction: FlexDirection::Row,
            wrap: FlexWrap::Nowrap,
            grow: 0.0,
            shrink: 1.0,
            basis: Size::Auto,
            order: 0,
            align_items: Align::NORMAL,
            align_self: Align::AUTO,
            align_content: Align::NORMAL,
            justify_content: Align::NORMAL,
            justify_items: Align::NORMAL,
            justify_self: Align::AUTO,
            gap: [None, None],
            cols: Rc::new(TrackList::default()),
            rows: Rc::new(TrackList::default()),
            areas: Rc::new(Areas::default()),
            auto_cols: Rc::new([Track::AUTO]),
            auto_rows: Rc::new([Track::AUTO]),
            flow: GridFlow { column: false, dense: false },
            lines: [GridLine::Auto, GridLine::Auto, GridLine::Auto, GridLine::Auto],
        }),
        bo: Rc::new(BorderS {
            width: [3.0; 4],
            style: [BorderStyle::None; 4],
            color: [Color::Current; 4],
            radius: [(z(), z()), (z(), z()), (z(), z()), (z(), z())],
            outline_width: 3.0,
            outline_style: OutlineStyle(BorderStyle::None, false),
            outline_color: Color::Current,
            outline_offset: 0.0,
        }),
        bg: Rc::new(BgS {
            color: Color::Rgba(Rgba::TRANSPARENT),
            image: Rc::new([Image::None]),
            pos_x: Rc::new([z()]),
            pos_y: Rc::new([z()]),
            size: Rc::new([BgSize::Size(None, None)]),
            repeat: Rc::new([(Repeat::Repeat, Repeat::Repeat)]),
            origin: Rc::new([BgBox::PaddingBox]),
            clip: Rc::new([BgBox::BorderBox]),
            attachment: Rc::new([Attachment::Scroll]),
        }),
        fx: Rc::new(FxS {
            opacity: 1.0,
            transform: Rc::new([]),
            translate: None,
            rotate: None,
            scale: None,
            origin: (Lp::pct(50.0), Lp::pct(50.0)),
            shadow: Rc::new([]),
            filter: Rc::new([]),
            backdrop: Rc::new([]),
            clip_path: ClipPath::None,
            blend: Blend::Normal,
            isolation: Isolation::Auto,
            will_change_sc: false,
            perspective: false,
            object_fit: ObjectFit::Fill,
            object_pos: (Lp::pct(50.0), Lp::pct(50.0)),
            deco_line: 0,
            deco_style: DecoStyle::Solid,
            deco_color: Color::Current,
            deco_thickness: None,
            mask: BgS {
                color: Color::Rgba(Rgba::TRANSPARENT),
                image: Rc::new([Image::None]),
                pos_x: Rc::new([Lp::ZERO]),
                pos_y: Rc::new([Lp::ZERO]),
                size: Rc::new([BgSize::Size(None, None)]),
                repeat: Rc::new([(Repeat::Repeat, Repeat::Repeat)]),
                origin: Rc::new([BgBox::BorderBox]),
                clip: Rc::new([BgBox::BorderBox]),
                attachment: Rc::new([Attachment::Scroll]),
            },
            mask_op: Rc::new([MaskOp::Add]),
            clip_box: ShapeBox::BorderBox,
            image_rendering: ImageRendering::Auto,
        }),
        ct: Rc::new(ContentS { content: Content::Normal, reset: Rc::new([]), increment: Rc::new([]), set: Rc::new([]) }),
        vars: None,
    }
}

// ---------- computing ----------

pub struct Cx<'a> {
    pub len: LenCtx,
    pub parent: &'a Style,
}
pub trait Compute {
    type Out;
    fn compute(&self, cx: &Cx) -> Self::Out;
}
macro_rules! identity { ($($t:ty),* $(,)?) => { $(impl Compute for $t { type Out = $t; #[inline] fn compute(&self, _: &Cx) -> $t { self.clone() } })* } }
identity!(f32, u8, u16, u32, i32, bool, Color, Option<i32>, Option<u32>, Option<f32>, Option<(f32, f32)>);
impl Compute for Len {
    type Out = Lp;
    fn compute(&self, cx: &Cx) -> Lp {
        Len::compute(self, &cx.len)
    }
}
impl<T: Compute> Compute for Option<T>
where
    T: LenLike,
{
    type Out = Option<T::Out>;
    fn compute(&self, cx: &Cx) -> Self::Out {
        self.as_ref().map(|v| v.compute(cx))
    }
}
pub trait LenLike {}
impl LenLike for Len {}
impl LenLike for (Len, Len) {}
impl LenLike for PxLen {}
impl<A: Compute, B: Compute> Compute for (A, B) {
    type Out = (A::Out, B::Out);
    fn compute(&self, cx: &Cx) -> Self::Out {
        (self.0.compute(cx), self.1.compute(cx))
    }
}
impl<T: Compute> Compute for Rc<[T]> {
    type Out = Rc<[T::Out]>;
    fn compute(&self, cx: &Cx) -> Self::Out {
        self.iter().map(|v| v.compute(cx)).collect()
    }
}
/// A length without percentages; computes to pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct PxLen(pub Len);
impl Compute for PxLen {
    type Out = f32;
    fn compute(&self, cx: &Cx) -> f32 {
        self.0.compute_px(&cx.len)
    }
}
/// Border/outline width: snapped down to whole pixels, but never to zero.
#[derive(Clone, Debug, PartialEq)]
pub struct LineWidth(pub Len);
impl Compute for LineWidth {
    type Out = f32;
    fn compute(&self, cx: &Cx) -> f32 {
        let v = self.0.compute_px(&cx.len).max(0.0);
        if v > 0.0 && v < 1.0 {
            1.0
        } else {
            v.floor()
        }
    }
}

// ---------- keyword enums ----------

macro_rules! kw {
    ($($name:ident { $($var:ident = $s:literal $(| $alias:literal)*),* $(,)? })*) => { $(
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        #[repr(u8)]
        pub enum $name { $($var),* }
        impl $name {
            pub fn from_kw(s: &str) -> Option<$name> {
                $(if s.eq_ignore_ascii_case($s) $(|| s.eq_ignore_ascii_case($alias))* { return Some($name::$var); })*
                None
            }
            pub fn parse(p: &mut P) -> Option<$name> { p.try_(|p| $name::from_kw(p.ident()?)) }
            pub fn as_str(self) -> &'static str { match self { $($name::$var => $s),* } }
        }
        identity!($name);
    )* }
}
kw! {
    Position { Static = "static", Relative = "relative", Absolute = "absolute", Fixed = "fixed", Sticky = "sticky" | "-webkit-sticky" }
    Float { None = "none", Left = "left", Right = "right", Start = "inline-start", End = "inline-end" }
    Clear { None = "none", Left = "left", Right = "right", Both = "both", Start = "inline-start", End = "inline-end" }
    Overflow { Visible = "visible", Hidden = "hidden", Clip = "clip", Scroll = "scroll", Auto = "auto" | "overlay" }
    BoxSizing { ContentBox = "content-box", BorderBox = "border-box" }
    TableLayout { Auto = "auto", Fixed = "fixed" }
    UnicodeBidi { Normal = "normal", Embed = "embed", Override = "bidi-override", Isolate = "isolate" | "-webkit-isolate", IsolateOverride = "isolate-override", Plaintext = "plaintext" }
    TextOverflow { Clip = "clip", Ellipsis = "ellipsis" }
    TextAlign { Start = "start", End = "end", Left = "left", Right = "right", Center = "center", Justify = "justify", MatchParent = "match-parent", WebkitCenter = "-webkit-center", WebkitLeft = "-webkit-left", WebkitRight = "-webkit-right", JustifyAll = "justify-all" }
    TextAlignLast { Auto = "auto", Start = "start", End = "end", Left = "left", Right = "right", Center = "center", Justify = "justify" }
    WsCollapse { Collapse = "collapse", Preserve = "preserve", PreserveBreaks = "preserve-breaks", BreakSpaces = "break-spaces", PreserveSpaces = "preserve-spaces" }
    TextWrap { Wrap = "wrap" | "auto" | "balance" | "pretty" | "stable", Nowrap = "nowrap" }
    WordBreak { Normal = "normal", BreakAll = "break-all", KeepAll = "keep-all", BreakWord = "break-word", AutoPhrase = "auto-phrase" }
    OverflowWrap { Normal = "normal", BreakWord = "break-word", Anywhere = "anywhere" }
    LineBreak { Auto = "auto", Loose = "loose", Normal = "normal", Strict = "strict", Anywhere = "anywhere" }
    Hyphens { None = "none", Manual = "manual", Auto = "auto" }
    Direction { Ltr = "ltr", Rtl = "rtl" }
    WritingMode { HorizontalTb = "horizontal-tb" | "lr" | "lr-tb" | "rl" | "rl-tb", VerticalRl = "vertical-rl" | "tb" | "tb-rl", VerticalLr = "vertical-lr" | "tb-lr", SidewaysRl = "sideways-rl", SidewaysLr = "sideways-lr" }
    Visibility { Visible = "visible", Hidden = "hidden", Collapse = "collapse" }
    Cursor { Auto = "auto", Default = "default", Pointer = "pointer", Text = "text", None = "none", Move = "move", Wait = "wait", Help = "help", Crosshair = "crosshair", NotAllowed = "not-allowed", Grab = "grab" | "-webkit-grab", Grabbing = "grabbing" | "-webkit-grabbing", Progress = "progress", ColResize = "col-resize", RowResize = "row-resize", EwResize = "ew-resize", NsResize = "ns-resize", NwseResize = "nwse-resize", NeswResize = "nesw-resize", EResize = "e-resize", NResize = "n-resize", SResize = "s-resize", WResize = "w-resize", NeResize = "ne-resize", NwResize = "nw-resize", SeResize = "se-resize", SwResize = "sw-resize", ZoomIn = "zoom-in", ZoomOut = "zoom-out", Copy = "copy", Alias = "alias", Cell = "cell", ContextMenu = "context-menu", NoDrop = "no-drop", AllScroll = "all-scroll", VerticalText = "vertical-text" }
    ListPosition { Outside = "outside", Inside = "inside" }
    BorderCollapse { Separate = "separate", Collapse = "collapse" }
    CaptionSide { Top = "top", Bottom = "bottom" }
    EmptyCells { Show = "show", Hide = "hide" }
    PointerEvents { Auto = "auto", None = "none", Other = "all" | "fill" | "stroke" | "painted" | "visible" | "visiblefill" | "visiblestroke" | "visiblepainted" }
    UserSelect { Auto = "auto", None = "none", Text = "text", All = "all" }
    FlexDirection { Row = "row", RowReverse = "row-reverse", Column = "column", ColumnReverse = "column-reverse" }
    FlexWrap { Nowrap = "nowrap", Wrap = "wrap", WrapReverse = "wrap-reverse" }
    BorderStyle { None = "none", Hidden = "hidden", Dotted = "dotted", Dashed = "dashed", Solid = "solid", Double = "double", Groove = "groove", Ridge = "ridge", Inset = "inset", Outset = "outset" }
    Repeat { Repeat = "repeat", NoRepeat = "no-repeat", Space = "space", Round = "round" }
    BgBox { BorderBox = "border-box", PaddingBox = "padding-box", ContentBox = "content-box", Text = "text" }
    MaskOp { Add = "add" | "source-over", Subtract = "subtract" | "source-out", Intersect = "intersect" | "source-in", Exclude = "exclude" | "xor" }
    ShapeBox { BorderBox = "border-box" | "stroke-box" | "view-box", PaddingBox = "padding-box", ContentBox = "content-box" | "fill-box", MarginBox = "margin-box" }
    Attachment { Scroll = "scroll", Fixed = "fixed", Local = "local" }
    Isolation { Auto = "auto", Isolate = "isolate" }
    ObjectFit { Fill = "fill", Contain = "contain", Cover = "cover", None = "none", ScaleDown = "scale-down" }
    ImageRendering { Auto = "auto" | "smooth" | "high-quality" | "optimizespeed" | "optimizequality", Pixelated = "pixelated" | "-webkit-optimize-contrast", CrispEdges = "crisp-edges" }
    DecoStyle { Solid = "solid", Double = "double", Dotted = "dotted", Dashed = "dashed", Wavy = "wavy" }
    Blend { Normal = "normal", Multiply = "multiply", Screen = "screen", Overlay = "overlay", Darken = "darken", Lighten = "lighten", ColorDodge = "color-dodge", ColorBurn = "color-burn", HardLight = "hard-light", SoftLight = "soft-light", Difference = "difference", Exclusion = "exclusion", Hue = "hue", Saturation = "saturation", Color = "color", Luminosity = "luminosity", PlusLighter = "plus-lighter" }
    FillRule { Nonzero = "nonzero", Evenodd = "evenodd" }
    LineCap { Butt = "butt", Round = "round", Square = "square" }
    LineJoin { Miter = "miter" | "miter-clip" | "arcs", Round = "round", Bevel = "bevel" }
    TextAnchor { Start = "start", Middle = "middle", End = "end" }
    Caps { Normal = "normal", SmallCaps = "small-caps", AllSmallCaps = "all-small-caps" }
    Synth { Auto = "auto", None = "none" }
    Kerning { Auto = "auto", Normal = "normal", None = "none" }
    Ligatures { Normal = "normal" | "common-ligatures", None = "none" | "no-common-ligatures" }
    Generic { Serif = "serif" | "ui-serif", SansSerif = "sans-serif" | "ui-sans-serif", Monospace = "monospace" | "ui-monospace", Cursive = "cursive", Fantasy = "fantasy", SystemUi = "system-ui" | "-apple-system" | "blinkmacsystemfont" | "ui-rounded", Emoji = "emoji", Math = "math" }
    ListKw { None = "none", Disc = "disc", Circle = "circle", Square = "square", Decimal = "decimal", DecimalZero = "decimal-leading-zero", LowerRoman = "lower-roman", UpperRoman = "upper-roman", LowerAlpha = "lower-alpha" | "lower-latin", UpperAlpha = "upper-alpha" | "upper-latin", LowerGreek = "lower-greek", Armenian = "armenian" | "upper-armenian", LowerArmenian = "lower-armenian", Georgian = "georgian", CjkDecimal = "cjk-decimal", CjkIdeographic = "cjk-ideographic" | "trad-chinese-informal", SimpChinese = "simp-chinese-informal", CjkStem = "cjk-heavenly-stem", CjkBranch = "cjk-earthly-branch", Hiragana = "hiragana", Katakana = "katakana", Hebrew = "hebrew", DisclosureOpen = "disclosure-open", DisclosureClosed = "disclosure-closed" }
    Appearance { None = "none", Auto = "auto" | "button" | "checkbox" | "radio" | "textfield" | "menulist" | "menulist-button" | "listbox" | "searchfield" | "textarea" | "meter" | "progress-bar" | "push-button" | "square-button" | "slider-horizontal" | "base-select" }
    TextTransform { None = "none", Uppercase = "uppercase", Lowercase = "lowercase", Capitalize = "capitalize", FullWidth = "full-width" }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Display {
    None,
    Contents,
    Inline,
    Block,
    FlowRoot,
    ListItem,
    InlineListItem,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    InlineTable,
    RowGroup,
    HeaderGroup,
    FooterGroup,
    Row,
    Cell,
    Column,
    ColumnGroup,
    Caption,
}
impl Display {
    pub fn is_inline_level(self) -> bool {
        use Display::*;
        matches!(self, Inline | InlineBlock | InlineFlex | InlineGrid | InlineTable | InlineListItem)
    }
    /// css-display "blockification".
    pub fn blockify(self) -> Display {
        use Display::*;
        match self {
            InlineBlock => FlowRoot,
            Inline | RowGroup | HeaderGroup | FooterGroup | Row | Cell | Column | ColumnGroup | Caption => Block,
            InlineFlex => Flex,
            InlineGrid => Grid,
            InlineTable => Table,
            InlineListItem => ListItem,
            d => d,
        }
    }
    fn parse(p: &mut P) -> Option<Display> {
        use Display::*;
        let mut words = vec![];
        while let Some(s) = p.ident() {
            words.push(s.to_ascii_lowercase());
        }
        let w: Vec<&str> = words.iter().map(|s| &**s).collect();
        if let [one] = w[..] {
            return Some(match one {
                "none" => None,
                "contents" => Contents,
                "inline" | "ruby" | "ruby-base" | "ruby-text" | "ruby-base-container" | "ruby-text-container" | "math" => Inline,
                "block" | "flow" => Block,
                "flow-root" => FlowRoot,
                "list-item" => ListItem,
                "inline-block" => InlineBlock,
                "flex" | "-webkit-flex" | "-webkit-box" => Flex,
                "inline-flex" | "-webkit-inline-flex" | "-webkit-inline-box" => InlineFlex,
                "grid" => Grid,
                "inline-grid" => InlineGrid,
                "table" => Table,
                "inline-table" => InlineTable,
                "table-row-group" => RowGroup,
                "table-header-group" => HeaderGroup,
                "table-footer-group" => FooterGroup,
                "table-row" => Row,
                "table-cell" => Cell,
                "table-column" => Column,
                "table-column-group" => ColumnGroup,
                "table-caption" => Caption,
                _ => return Option::None,
            });
        }
        if w.is_empty() || w.len() > 3 {
            return Option::None;
        }
        let (mut inline, mut outer) = (false, 0);
        let (mut inner, mut li) = ("", false);
        for x in w {
            match x {
                "block" | "inline" => {
                    inline = x == "inline";
                    outer += 1;
                }
                "list-item" if !li => li = true,
                "flow" | "flow-root" | "flex" | "grid" | "table" | "ruby" if inner.is_empty() => inner = x,
                _ => return Option::None,
            }
        }
        if outer > 1 || (li && !matches!(inner, "" | "flow" | "flow-root")) {
            return Option::None;
        }
        Some(match (inner, inline) {
            _ if li => {
                if inline {
                    InlineListItem
                } else {
                    ListItem
                }
            }
            ("flow-root", true) => InlineBlock,
            ("flow-root", false) => FlowRoot,
            ("flex", true) => InlineFlex,
            ("flex", false) => Flex,
            ("grid", true) => InlineGrid,
            ("grid", false) => Grid,
            ("table", true) => InlineTable,
            ("table", false) => Table,
            (_, true) => Inline,
            (_, false) => Block,
        })
    }
}
identity!(Display);

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum Family {
    Generic(Generic),
    Named(Atom),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}
#[derive(Clone, PartialEq, Debug)]
pub enum FontSizeSpec {
    Len(Len),
    Kw(f32),
    Larger,
    Smaller,
}
#[derive(Clone, PartialEq, Debug)]
pub enum LineHeight {
    Normal,
    Num(f32),
    Px(f32),
}
#[derive(Clone, PartialEq, Debug)]
pub enum LineHeightSpec {
    Normal,
    Num(f32),
    Len(Len),
}
impl Compute for LineHeightSpec {
    type Out = LineHeight;
    fn compute(&self, cx: &Cx) -> LineHeight {
        match self {
            LineHeightSpec::Normal => LineHeight::Normal,
            LineHeightSpec::Num(n) => LineHeight::Num(*n),
            LineHeightSpec::Len(l) => LineHeight::Px(Len::compute(l, &cx.len).resolve(cx.len.em).max(0.0)),
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum WeightSpec {
    Abs(u16),
    Bolder,
    Lighter,
}
impl Compute for WeightSpec {
    type Out = u16;
    fn compute(&self, cx: &Cx) -> u16 {
        let w = cx.parent.font.weight;
        match self {
            WeightSpec::Abs(w) => *w,
            WeightSpec::Bolder => match w {
                0..350 => 400,
                350..550 => 700,
                550..900 => 900,
                _ => w,
            },
            WeightSpec::Lighter => match w {
                0..100 => w,
                100..550 => 100,
                550..750 => 400,
                _ => 700,
            },
        }
    }
}
/// `color`: `currentcolor` means the inherited colour.
#[derive(Clone, PartialEq, Debug)]
pub struct TextColor(pub Color);
impl Compute for TextColor {
    type Out = Rgba;
    fn compute(&self, cx: &Cx) -> Rgba {
        self.0.get(cx.parent.text.color)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Size<L> {
    Auto,
    None,
    Lp(L),
    MinContent,
    MaxContent,
    FitContent,
    FitContentTo(L),
    Stretch,
    Content,
}
impl Compute for Size<Len> {
    type Out = Size<Lp>;
    fn compute(&self, cx: &Cx) -> Size<Lp> {
        match self {
            Size::Auto => Size::Auto,
            Size::None => Size::None,
            Size::Lp(l) => Size::Lp(Compute::compute(l, cx)),
            Size::MinContent => Size::MinContent,
            Size::MaxContent => Size::MaxContent,
            Size::FitContent => Size::FitContent,
            Size::FitContentTo(l) => Size::FitContentTo(Compute::compute(l, cx)),
            Size::Stretch => Size::Stretch,
            Size::Content => Size::Content,
        }
    }
}
fn size_common(p: &mut P) -> Option<Size<Len>> {
    if let Some(l) = parse_lp_nonneg(p) {
        return Some(Size::Lp(l));
    }
    if let Some(mut a) = p.func("fit-content") {
        let l = parse_lp_nonneg(&mut a)?;
        return a.done().then_some(Size::FitContentTo(l));
    }
    p.try_(|p| {
        Some(match &*p.ident()?.to_ascii_lowercase() {
            "min-content" | "-webkit-min-content" | "-moz-min-content" => Size::MinContent,
            "max-content" | "-webkit-max-content" | "-moz-max-content" => Size::MaxContent,
            "fit-content" | "-webkit-fit-content" | "-moz-fit-content" => Size::FitContent,
            "stretch" | "-webkit-fill-available" | "-moz-available" => Size::Stretch,
            _ => return None,
        })
    })
}
fn size_auto(p: &mut P) -> Option<Size<Len>> {
    if p.kw("auto") {
        return Some(Size::Auto);
    }
    size_common(p)
}
fn size_max(p: &mut P) -> Option<Size<Len>> {
    if p.kw("none") {
        return Some(Size::None);
    }
    size_common(p)
}
fn flex_basis(p: &mut P) -> Option<Size<Len>> {
    if p.kw("content") {
        return Some(Size::Content);
    }
    size_auto(p)
}

#[derive(Clone, PartialEq, Debug)]
pub enum VAlign<L> {
    Baseline,
    Sub,
    Super,
    Top,
    TextTop,
    Middle,
    Bottom,
    TextBottom,
    Lp(L),
}
impl Compute for VAlign<Len> {
    type Out = VAlign<Lp>;
    fn compute(&self, cx: &Cx) -> VAlign<Lp> {
        match self {
            VAlign::Lp(l) => VAlign::Lp(Compute::compute(l, cx)),
            VAlign::Baseline => VAlign::Baseline,
            VAlign::Sub => VAlign::Sub,
            VAlign::Super => VAlign::Super,
            VAlign::Top => VAlign::Top,
            VAlign::TextTop => VAlign::TextTop,
            VAlign::Middle => VAlign::Middle,
            VAlign::Bottom => VAlign::Bottom,
            VAlign::TextBottom => VAlign::TextBottom,
        }
    }
}
fn valign(p: &mut P) -> Option<VAlign<Len>> {
    if let Some(l) = parse_lp(p) {
        return Some(VAlign::Lp(l));
    }
    Some(match &*p.ident()?.to_ascii_lowercase() {
        "baseline" => VAlign::Baseline,
        "sub" => VAlign::Sub,
        "super" => VAlign::Super,
        "top" => VAlign::Top,
        "text-top" => VAlign::TextTop,
        "middle" | "-webkit-baseline-middle" => VAlign::Middle,
        "bottom" => VAlign::Bottom,
        "text-bottom" => VAlign::TextBottom,
        _ => return None,
    })
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AspectRatio {
    pub auto: bool,
    pub ratio: Option<f32>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Contain {
    pub size: bool,
    pub inline_size: bool,
    pub layout: bool,
    pub paint: bool,
}
identity!(AspectRatio, Contain, FontStyle);

#[derive(Clone, PartialEq, Debug)]
pub enum ListType {
    Kw(ListKw),
    Str(Rc<str>),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Quotes {
    Auto,
    None,
    Pairs(Rc<[(Rc<str>, Rc<str>)]>),
}
identity!(ListType, Quotes);
#[derive(Clone, PartialEq, Debug)]
pub enum TabSize<L> {
    Num(f32),
    Len(L),
}
impl Compute for TabSize<PxLen> {
    type Out = TabSize<f32>;
    fn compute(&self, cx: &Cx) -> TabSize<f32> {
        match self {
            TabSize::Num(n) => TabSize::Num(*n),
            TabSize::Len(l) => TabSize::Len(l.compute(cx)),
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub struct Shadow<L> {
    pub color: Color,
    pub x: L,
    pub y: L,
    pub blur: L,
    pub spread: L,
    pub inset: bool,
}
impl Compute for Shadow<PxLen> {
    type Out = Shadow<f32>;
    fn compute(&self, cx: &Cx) -> Shadow<f32> {
        Shadow {
            color: self.color,
            x: self.x.compute(cx),
            y: self.y.compute(cx),
            blur: self.blur.compute(cx),
            spread: self.spread.compute(cx),
            inset: self.inset,
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum Paint {
    None,
    Color(Color),
    Url(Rc<str>),
}
identity!(Paint);

// ---------- alignment ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Al {
    Auto,
    Normal,
    Stretch,
    Start,
    End,
    Center,
    FlexStart,
    FlexEnd,
    SelfStart,
    SelfEnd,
    Left,
    Right,
    Baseline,
    LastBaseline,
    Between,
    Around,
    Evenly,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Align {
    pub v: Al,
    pub safe: bool,
}
impl Align {
    pub const AUTO: Align = Align { v: Al::Auto, safe: false };
    pub const NORMAL: Align = Align { v: Al::Normal, safe: false };
}
identity!(Align);
#[derive(Clone, Copy, PartialEq)]
enum AlKind {
    Content,
    Items,
    SelfA,
}
fn align(p: &mut P, k: AlKind, justify: bool) -> Option<Align> {
    p.try_(|p| {
        let mut safe = false;
        let mut s = p.ident()?.to_ascii_lowercase();
        let mut over = false;
        if s == "safe" || s == "unsafe" {
            safe = s == "safe";
            over = true;
            s = p.ident()?.to_ascii_lowercase();
        }
        let content = k == AlKind::Content;
        let v = match &*s {
            "start" => Al::Start,
            "end" => Al::End,
            "center" => Al::Center,
            "flex-start" => Al::FlexStart,
            "flex-end" => Al::FlexEnd,
            "self-start" if !content => Al::SelfStart,
            "self-end" if !content => Al::SelfEnd,
            "left" if justify => Al::Left,
            "right" if justify => Al::Right,
            _ if over => return None,
            "auto" if k == AlKind::SelfA => Al::Auto,
            "normal" => Al::Normal,
            "stretch" => Al::Stretch,
            "legacy" if justify && k == AlKind::Items => {
                let _ = p.ident();
                Al::Normal
            }
            "space-between" if content => Al::Between,
            "space-around" if content => Al::Around,
            "space-evenly" if content => Al::Evenly,
            "baseline" if !(content && justify) => Al::Baseline,
            "first" if !(content && justify) && p.kw("baseline") => Al::Baseline,
            "last" if !(content && justify) && p.kw("baseline") => Al::LastBaseline,
            _ => return None,
        };
        Some(Align { v, safe })
    })
}

// ---------- grid ----------

#[derive(Clone, PartialEq, Debug)]
pub enum Breadth<L> {
    Lp(L),
    Fr(f32),
    Auto,
    Min,
    Max,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Track<L> {
    pub min: Breadth<L>,
    pub max: Breadth<L>,
    pub fit: Option<L>,
}
impl<L> Track<L> {
    pub const AUTO: Track<L> = Track { min: Breadth::Auto, max: Breadth::Auto, fit: None };
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RepeatN {
    Fill,
    Fit,
}
#[derive(Clone, PartialEq, Debug)]
pub enum TrackItem<L> {
    Names(Vec<Atom>),
    Track(Track<L>),
    Repeat(RepeatN, Vec<TrackItem<L>>),
}
#[derive(Clone, PartialEq, Debug)]
pub struct TrackList<L> {
    pub items: Vec<TrackItem<L>>,
}
impl<L> Default for TrackList<L> {
    fn default() -> Self {
        TrackList { items: vec![] }
    }
}
fn br(b: &Breadth<Len>, cx: &Cx) -> Breadth<Lp> {
    match b {
        Breadth::Lp(l) => Breadth::Lp(Compute::compute(l, cx)),
        Breadth::Fr(f) => Breadth::Fr(*f),
        Breadth::Auto => Breadth::Auto,
        Breadth::Min => Breadth::Min,
        Breadth::Max => Breadth::Max,
    }
}
impl Compute for Track<Len> {
    type Out = Track<Lp>;
    fn compute(&self, cx: &Cx) -> Track<Lp> {
        Track { min: br(&self.min, cx), max: br(&self.max, cx), fit: self.fit.as_ref().map(|l| Compute::compute(l, cx)) }
    }
}
impl Compute for Rc<TrackList<Len>> {
    type Out = Rc<TrackList<Lp>>;
    fn compute(&self, cx: &Cx) -> Self::Out {
        fn items(v: &[TrackItem<Len>], cx: &Cx) -> Vec<TrackItem<Lp>> {
            v.iter()
                .map(|i| match i {
                    TrackItem::Names(n) => TrackItem::Names(n.clone()),
                    TrackItem::Track(t) => TrackItem::Track(t.compute(cx)),
                    TrackItem::Repeat(n, v) => TrackItem::Repeat(*n, items(v, cx)),
                })
                .collect()
        }
        Rc::new(TrackList { items: items(&self.items, cx) })
    }
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Areas {
    pub cols: usize,
    pub rows: Vec<Vec<Option<Atom>>>,
}
identity!(Rc<Areas>);
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GridFlow {
    pub column: bool,
    pub dense: bool,
}
#[derive(Clone, PartialEq, Debug)]
pub enum GridLine {
    Auto,
    Line(i32, Option<Atom>),
    Span(u32, Option<Atom>),
    Name(Atom),
}
identity!(GridFlow, GridLine);

fn breadth(p: &mut P, fr: bool) -> Option<Breadth<Len>> {
    if let Some(l) = parse_lp_nonneg(p) {
        return Some(Breadth::Lp(l));
    }
    if fr {
        if let Some(Tok::Dim(v, u, _)) = p.peek() {
            if u.eq_ignore_ascii_case("fr") && *v >= 0.0 {
                p.i += 1;
                return Some(Breadth::Fr(*v));
            }
        }
    }
    p.try_(|p| {
        Some(match &*p.ident()?.to_ascii_lowercase() {
            "auto" => Breadth::Auto,
            "min-content" => Breadth::Min,
            "max-content" => Breadth::Max,
            _ => return None,
        })
    })
}
fn track(p: &mut P) -> Option<Track<Len>> {
    if let Some(mut a) = p.func("minmax") {
        let min = breadth(&mut a, false)?;
        a.comma().then_some(())?;
        let max = breadth(&mut a, true)?;
        return a.done().then_some(Track { min, max, fit: None });
    }
    if let Some(mut a) = p.func("fit-content") {
        let l = parse_lp_nonneg(&mut a)?;
        return a.done().then_some(Track { min: Breadth::Auto, max: Breadth::Max, fit: Some(l) });
    }
    let b = breadth(p, true)?;
    let min = if matches!(b, Breadth::Fr(_)) { Breadth::Auto } else { b.clone() };
    Some(Track { min, max: b, fit: None })
}
fn line_names(p: &mut P) -> Option<Vec<Atom>> {
    if p.peek() != Some(&Tok::OpenSq) {
        return None;
    }
    p.i += 1;
    let mut b = p.block();
    let mut v = vec![];
    while let Some(s) = b.ident() {
        if s.eq_ignore_ascii_case("span") || s.eq_ignore_ascii_case("auto") {
            return None;
        }
        v.push(Atom::new(s));
    }
    b.done().then_some(v)
}
fn track_items(p: &mut P, in_repeat: bool) -> Option<Vec<TrackItem<Len>>> {
    let mut v = vec![];
    let mut any = false;
    while !p.done() {
        if p.peek() == Some(&Tok::Delim('/')) {
            break;
        }
        if p.peek() == Some(&Tok::OpenSq) {
            v.push(TrackItem::Names(line_names(p)?));
            continue;
        }
        any = true;
        if let Some(mut a) = p.func("repeat") {
            if in_repeat {
                return None;
            }
            let n = if let Some(n) = a.integer() {
                if n < 1 {
                    return None;
                }
                Err(n.min(1000))
            } else if a.kw("auto-fill") {
                Ok(RepeatN::Fill)
            } else if a.kw("auto-fit") {
                Ok(RepeatN::Fit)
            } else {
                return None;
            };
            a.comma().then_some(())?;
            let inner = track_items(&mut a, true)?;
            if !a.done() {
                return None;
            }
            match n {
                Err(n) => {
                    for _ in 0..n {
                        v.extend(inner.iter().cloned());
                    }
                }
                Ok(r) => v.push(TrackItem::Repeat(r, inner)),
            }
            continue;
        }
        v.push(TrackItem::Track(track(p)?));
    }
    any.then_some(v)
}
fn track_list(p: &mut P) -> Option<Rc<TrackList<Len>>> {
    if p.kw("none") {
        return Some(Rc::default());
    }
    track_items(p, false).map(|items| Rc::new(TrackList { items }))
}
fn auto_tracks(p: &mut P) -> Option<Rc<[Track<Len>]>> {
    let mut v = vec![];
    while !p.done() && p.peek() != Some(&Tok::Delim('/')) {
        v.push(track(p)?);
    }
    (!v.is_empty()).then(|| v.into())
}
fn area_row(s: &str) -> Option<Vec<Option<Atom>>> {
    let mut row = vec![];
    for w in s.split_ascii_whitespace() {
        // Runs of dots form a single null cell; `...a` splits into two tokens.
        let dots = w.len() - w.trim_start_matches('.').len();
        if dots > 0 {
            row.push(None);
        }
        if dots < w.len() {
            row.push(Some(Atom::new(&w[dots..])));
        }
    }
    (!row.is_empty()).then_some(row)
}
fn areas_ok(a: &Areas) -> bool {
    if a.rows.iter().any(|r| r.len() != a.cols) {
        return false;
    }
    let mut seen: FxMap<Atom, (usize, usize, usize, usize, usize)> = FxMap::default();
    for (y, r) in a.rows.iter().enumerate() {
        for (x, c) in r.iter().enumerate() {
            if let Some(n) = c {
                let e = seen.entry(*n).or_insert((x, x, y, y, 0));
                *e = (e.0.min(x), e.1.max(x), e.2.min(y), e.3.max(y), e.4 + 1);
            }
        }
    }
    seen.values().all(|e| (e.1 - e.0 + 1) * (e.3 - e.2 + 1) == e.4)
}
fn grid_areas(p: &mut P) -> Option<Rc<Areas>> {
    if p.kw("none") {
        return Some(Rc::default());
    }
    let mut a = Areas::default();
    while let Some(Tok::Str(s)) = p.peek() {
        p.i += 1;
        a.rows.push(area_row(s)?);
    }
    a.cols = a.rows.first()?.len();
    areas_ok(&a).then(|| Rc::new(a))
}
fn grid_flow(p: &mut P) -> Option<GridFlow> {
    let mut f = GridFlow { column: false, dense: false };
    let mut n = 0;
    let mut dir = false;
    while let Some(s) = p.ident() {
        match &*s.to_ascii_lowercase() {
            "row" if !dir => dir = true,
            "column" if !dir => {
                dir = true;
                f.column = true;
            }
            "dense" if !f.dense => f.dense = true,
            _ => return None,
        }
        n += 1;
    }
    (n > 0).then_some(f)
}
fn grid_line(p: &mut P) -> Option<GridLine> {
    let (mut span, mut n, mut name) = (false, None, None);
    let mut count = 0;
    while !p.done() && p.peek() != Some(&Tok::Delim('/')) {
        if let Some(i) = p.integer() {
            if n.is_some() || i == 0 {
                return None;
            }
            n = Some(i.clamp(-10000, 10000));
        } else {
            let s = p.ident()?;
            if s.eq_ignore_ascii_case("span") {
                if span {
                    return None;
                }
                span = true;
            } else if s.eq_ignore_ascii_case("auto") {
                return (count == 0).then_some(GridLine::Auto);
            } else if name.replace(Atom::new(s)).is_some() {
                return None;
            }
        }
        count += 1;
    }
    match (span, n, name) {
        (true, None, None) => None,
        (true, n, name) => (n.unwrap_or(1) > 0).then(|| GridLine::Span(n.unwrap_or(1) as u32, name)),
        (false, Some(n), name) => Some(GridLine::Line(n, name)),
        (false, None, Some(name)) => Some(GridLine::Name(name)),
        _ => None,
    }
}

// ---------- images ----------

#[derive(Clone, PartialEq, Debug)]
pub enum Image<L> {
    None,
    Url(Rc<str>),
    Gradient(Rc<Gradient<L>>),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Gradient<L> {
    pub kind: GradKind<L>,
    /// colour, position (`None` = automatic); a stop without colour is an interpolation hint
    pub stops: Vec<(Option<Color>, Option<L>)>,
    pub repeating: bool,
}
#[derive(Clone, PartialEq, Debug)]
pub enum GradKind<L> {
    /// Degrees clockwise from "to top".
    Linear(f32),
    /// Towards a corner: (x, y) in -1/1.
    Corner(f32, f32),
    Radial { circle: bool, size: RadSize<L>, at: (L, L) },
    Conic { from: f32, at: (L, L) },
}
#[derive(Clone, PartialEq, Debug)]
pub enum RadSize<L> {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    FarthestCorner,
    Len(L, L),
}
impl Compute for Image<Len> {
    type Out = Image<Lp>;
    fn compute(&self, cx: &Cx) -> Image<Lp> {
        let c = |l: &Len| Compute::compute(l, cx);
        match self {
            Image::None => Image::None,
            Image::Url(u) => Image::Url(u.clone()),
            Image::Gradient(g) => Image::Gradient(Rc::new(Gradient {
                repeating: g.repeating,
                stops: g.stops.iter().map(|s| (s.0, s.1.as_ref().map(c))).collect(),
                kind: match &g.kind {
                    GradKind::Linear(a) => GradKind::Linear(*a),
                    GradKind::Corner(a, b) => GradKind::Corner(*a, *b),
                    GradKind::Conic { from, at } => GradKind::Conic { from: *from, at: (c(&at.0), c(&at.1)) },
                    GradKind::Radial { circle, size, at } => GradKind::Radial {
                        circle: *circle,
                        at: (c(&at.0), c(&at.1)),
                        size: match size {
                            RadSize::ClosestSide => RadSize::ClosestSide,
                            RadSize::FarthestSide => RadSize::FarthestSide,
                            RadSize::ClosestCorner => RadSize::ClosestCorner,
                            RadSize::FarthestCorner => RadSize::FarthestCorner,
                            RadSize::Len(a, b) => RadSize::Len(c(a), c(b)),
                        },
                    },
                },
            })),
        }
    }
}
pub fn parse_url(p: &mut P) -> Option<Rc<str>> {
    match p.peek()? {
        Tok::Url(s) => {
            p.i += 1;
            Some(resolve_url(s))
        }
        Tok::Function(n) if n.eq_ignore_ascii_case("url") || n.eq_ignore_ascii_case("src") => {
            p.i += 1;
            let mut a = p.block();
            match a.next()? {
                Tok::Str(s) => Some(resolve_url(s)),
                _ => None,
            }
        }
        _ => None,
    }
}
fn image(p: &mut P) -> Option<Image<Len>> {
    p.try_(|p| {
        if p.kw("none") {
            return Some(Image::None);
        }
        if let Some(u) = parse_url(p) {
            return Some(Image::Url(u));
        }
        let (name, mut a) = p.any_func()?;
        if name == "image-set" || name == "-webkit-image-set" {
            let mut best: Option<(f32, Image<Len>)> = None;
            for mut q in a.split_commas() {
                let im = match q.peek()? {
                    Tok::Str(s) => {
                        q.i += 1;
                        Image::Url(resolve_url(s))
                    }
                    _ => image(&mut q)?,
                };
                let mut r = parse_resolution(&mut q).unwrap_or(1.0);
                q.func("type");
                if r == 1.0 {
                    r = parse_resolution(&mut q).unwrap_or(1.0);
                }
                if best.as_ref().is_none_or(|b| (r - 1.0).abs() < (b.0 - 1.0).abs()) {
                    best = Some((r, im));
                }
            }
            return best.map(|b| b.1);
        }
        let base = name.strip_prefix("-webkit-").or(name.strip_prefix("-moz-"));
        let prefixed = base.is_some();
        let base = base.unwrap_or(&name);
        let (repeating, base) = match base.strip_prefix("repeating-") {
            Some(b) => (true, b),
            None => (false, base),
        };
        // `in <colorspace>` is accepted; interpolation itself is always premultiplied sRGB.
        let skip_space = |a: &mut P| {
            if a.kw("in") {
                a.ident();
                for k in ["shorter", "longer", "increasing", "decreasing"] {
                    if a.kw(k) {
                        a.kw("hue");
                    }
                }
            }
        };
        let kind = match base {
            "linear-gradient" => {
                skip_space(&mut a);
                let mut k = GradKind::Linear(180.0);
                let mark = a.i;
                if let Some(d) = parse_angle0(&mut a) {
                    k = GradKind::Linear(if prefixed { 90.0 - d } else { d });
                } else {
                    let to = a.kw("to");
                    let (mut x, mut y) = (0.0, 0.0);
                    while let Some(s) = a.try_(|a| {
                        let s = a.ident()?.to_ascii_lowercase();
                        matches!(&*s, "left" | "right" | "top" | "bottom").then_some(s)
                    }) {
                        match &*s {
                            "left" if x == 0.0 => x = -1.0,
                            "right" if x == 0.0 => x = 1.0,
                            "top" if y == 0.0 => y = -1.0,
                            "bottom" if y == 0.0 => y = 1.0,
                            _ => return None,
                        }
                    }
                    if (x, y) != (0.0, 0.0) {
                        if !to && !prefixed {
                            return None;
                        }
                        if !to {
                            (x, y) = (-x, -y);
                        }
                        k = if x == 0.0 {
                            GradKind::Linear(if y < 0.0 { 0.0 } else { 180.0 })
                        } else if y == 0.0 {
                            GradKind::Linear(if x > 0.0 { 90.0 } else { 270.0 })
                        } else {
                            GradKind::Corner(x, y)
                        };
                    } else if to {
                        return None;
                    }
                }
                skip_space(&mut a);
                if a.i != mark && !a.comma() {
                    return None;
                }
                k
            }
            "radial-gradient" => {
                skip_space(&mut a);
                let mark = a.i;
                let mut circle = None;
                let mut size = None;
                loop {
                    if a.kw("circle") {
                        circle = Some(true);
                    } else if a.kw("ellipse") {
                        circle = Some(false);
                    } else if a.kw("closest-side") || a.kw("contain") {
                        size = Some(RadSize::ClosestSide);
                    } else if a.kw("farthest-side") {
                        size = Some(RadSize::FarthestSide);
                    } else if a.kw("closest-corner") {
                        size = Some(RadSize::ClosestCorner);
                    } else if a.kw("farthest-corner") || a.kw("cover") {
                        size = Some(RadSize::FarthestCorner);
                    } else if let Some(l) = parse_lp_nonneg(&mut a) {
                        match parse_lp_nonneg(&mut a) {
                            Some(m) => {
                                if circle == Some(true) {
                                    return None;
                                }
                                size = Some(RadSize::Len(l, m))
                            }
                            None => {
                                if circle == Some(false) || matches!(l, Len::Pct(_)) {
                                    return None;
                                }
                                circle = Some(true);
                                size = Some(RadSize::Len(l.clone(), l));
                            }
                        }
                    } else {
                        break;
                    }
                }
                let at = if a.kw("at") { position(&mut a)? } else { (Len::Pct(50.0), Len::Pct(50.0)) };
                skip_space(&mut a);
                if a.i != mark && !a.comma() {
                    return None;
                }
                GradKind::Radial { circle: circle.unwrap_or(false), size: size.unwrap_or(RadSize::FarthestCorner), at }
            }
            "conic-gradient" => {
                skip_space(&mut a);
                let mark = a.i;
                let from = if a.kw("from") { parse_angle0(&mut a)? } else { 0.0 };
                let at = if a.kw("at") { position(&mut a)? } else { (Len::Pct(50.0), Len::Pct(50.0)) };
                skip_space(&mut a);
                if a.i != mark && !a.comma() {
                    return None;
                }
                GradKind::Conic { from, at }
            }
            _ => return None,
        };
        let conic = matches!(kind, GradKind::Conic { .. });
        let mut stops = vec![];
        for mut q in a.split_commas() {
            let pos = |q: &mut P| {
                if conic {
                    if let Some(d) = parse_angle0(q) {
                        return Some(Len::Pct(d / 3.6));
                    }
                }
                parse_lp(q)
            };
            let mut at = pos(&mut q);
            let c = parse_color(&mut q);
            if c.is_none() {
                if at.is_none() || !q.done() || stops.is_empty() {
                    return None;
                }
                stops.push((None, at));
                continue;
            }
            if at.is_none() {
                at = pos(&mut q);
            }
            stops.push((c, at));
            if let Some(second) = pos(&mut q) {
                stops.push((c, Some(second)));
            }
            if !q.done() {
                return None;
            }
        }
        let colors = stops.iter().filter(|s| s.0.is_some()).count();
        if colors < 1 || stops.last()?.0.is_none() {
            return None;
        }
        if colors == 1 {
            let s = stops[0].clone();
            stops.push((s.0, None));
        }
        Some(Image::Gradient(Rc::new(Gradient { kind, stops, repeating })))
    })
}

fn from_end(l: Len) -> Len {
    let c = match l {
        Len::L(v, u) => Calc::Len(-v, u),
        Len::Pct(p) => return Len::Pct(100.0 - p),
        Len::Calc(c) => Calc::Mul(Box::new(Calc::Num(-1.0)), Box::new((*c).clone())),
    };
    Len::Calc(Rc::new(Calc::Sum(vec![Calc::Pct(100.0), c])))
}
/// `<position>`, including the edge-offset forms.
pub fn position(p: &mut P) -> Option<(Len, Len)> {
    #[derive(Clone, PartialEq)]
    enum It {
        K(u8), // l r t b c
        L(Len),
    }
    let mut v = vec![];
    while v.len() < 4 {
        if let Some(l) = parse_lp(p) {
            v.push(It::L(l));
            continue;
        }
        let k = p.try_(|p| {
            Some(match &*p.ident()?.to_ascii_lowercase() {
                "left" => b'l',
                "right" => b'r',
                "top" => b't',
                "bottom" => b'b',
                "center" => b'c',
                _ => return None,
            })
        });
        match k {
            Some(k) => v.push(It::K(k)),
            None => break,
        }
    }
    let mid = Len::Pct(50.0);
    let kv = |k: u8| match k {
        b'l' | b't' => Len::Pct(0.0),
        b'r' | b'b' => Len::Pct(100.0),
        _ => Len::Pct(50.0),
    };
    Some(match &v[..] {
        [It::L(l)] => (l.clone(), mid),
        [It::K(k @ (b't' | b'b'))] => (mid, kv(*k)),
        [It::K(k)] => (kv(*k), mid),
        [It::L(a), It::L(b)] => (a.clone(), b.clone()),
        [It::K(k), It::L(b)] if matches!(k, b'l' | b'r' | b'c') => (kv(*k), b.clone()),
        [It::L(a), It::K(k)] if matches!(k, b't' | b'b' | b'c') => (a.clone(), kv(*k)),
        [It::K(a), It::K(b)] => {
            let vert = |k: &u8| matches!(k, b't' | b'b');
            let horz = |k: &u8| matches!(k, b'l' | b'r');
            if (vert(a) && vert(b)) || (horz(a) && horz(b)) {
                return None;
            }
            if vert(a) || horz(b) {
                (kv(*b), kv(*a))
            } else {
                (kv(*a), kv(*b))
            }
        }
        items @ ([_, _, _] | [_, _, _, _]) => {
            let (mut x, mut y) = (None, None);
            let mut i = 0;
            let mut center = false;
            while i < items.len() {
                let It::K(k) = &items[i] else { return None };
                let off = match items.get(i + 1) {
                    Some(It::L(l)) if *k != b'c' => {
                        i += 1;
                        Some(l.clone())
                    }
                    _ => None,
                };
                i += 1;
                let val = match (k, off) {
                    (b'l' | b't', Some(o)) => o,
                    (b'r' | b'b', Some(o)) => from_end(o),
                    (k, _) => kv(*k),
                };
                match k {
                    b'l' | b'r' if x.is_none() => x = Some(val),
                    b't' | b'b' if y.is_none() => y = Some(val),
                    b'c' if !center => center = true,
                    _ => return None,
                }
            }
            if x.is_none() && y.is_none() {
                return None;
            }
            (x.unwrap_or(mid.clone()), y.unwrap_or(mid))
        }
        _ => return None,
    })
}
fn pos_axis(p: &mut P, lo: &str, hi: &str) -> Option<Len> {
    if p.kw("center") {
        return Some(Len::Pct(50.0));
    }
    if p.kw(lo) {
        return Some(parse_lp(p).unwrap_or(Len::Pct(0.0)));
    }
    if p.kw(hi) {
        return Some(parse_lp(p).map_or(Len::Pct(100.0), from_end));
    }
    parse_lp(p)
}

#[derive(Clone, PartialEq, Debug)]
pub enum BgSize<L> {
    Size(Option<L>, Option<L>),
    Cover,
    Contain,
}
impl Compute for BgSize<Len> {
    type Out = BgSize<Lp>;
    fn compute(&self, cx: &Cx) -> BgSize<Lp> {
        match self {
            BgSize::Cover => BgSize::Cover,
            BgSize::Contain => BgSize::Contain,
            BgSize::Size(a, b) => BgSize::Size(Compute::compute(a, cx), Compute::compute(b, cx)),
        }
    }
}
fn bg_size(p: &mut P) -> Option<BgSize<Len>> {
    if p.kw("cover") {
        return Some(BgSize::Cover);
    }
    if p.kw("contain") {
        return Some(BgSize::Contain);
    }
    let one = |p: &mut P| -> Option<Option<Len>> {
        if p.kw("auto") {
            return Some(None);
        }
        parse_lp_nonneg(p).map(Some)
    };
    let a = one(p)?;
    Some(BgSize::Size(a, one(p).unwrap_or(None)))
}
fn bg_repeat(p: &mut P) -> Option<(Repeat, Repeat)> {
    if p.kw("repeat-x") {
        return Some((Repeat::Repeat, Repeat::NoRepeat));
    }
    if p.kw("repeat-y") {
        return Some((Repeat::NoRepeat, Repeat::Repeat));
    }
    let a = Repeat::parse(p)?;
    Some((a, Repeat::parse(p).unwrap_or(a)))
}

/// Comma separated list.
fn list<T>(p: &mut P, f: impl Fn(&mut P) -> Option<T>) -> Option<Rc<[T]>> {
    let mut v = vec![f(p)?];
    while p.comma() {
        v.push(f(p)?);
    }
    Some(v.into())
}

// ---------- effects ----------

#[derive(Clone, PartialEq, Debug)]
pub enum TOp<L> {
    Translate(L, L),
    Scale(f32, f32),
    Rotate(f32),
    Skew(f32, f32),
    Matrix([f32; 6]),
}
impl Compute for TOp<Len> {
    type Out = TOp<Lp>;
    fn compute(&self, cx: &Cx) -> TOp<Lp> {
        match self {
            TOp::Translate(a, b) => TOp::Translate(Compute::compute(a, cx), Compute::compute(b, cx)),
            TOp::Scale(a, b) => TOp::Scale(*a, *b),
            TOp::Rotate(a) => TOp::Rotate(*a),
            TOp::Skew(a, b) => TOp::Skew(*a, *b),
            TOp::Matrix(m) => TOp::Matrix(*m),
        }
    }
}
fn num_pct(p: &mut P) -> Option<f32> {
    if let Some(Tok::Pct(v)) = p.peek() {
        p.i += 1;
        return Some(v / 100.0);
    }
    parse_number(p)
}
fn transform(p: &mut P) -> Option<Rc<[TOp<Len>]>> {
    if p.kw("none") {
        return Some(Rc::new([]));
    }
    let mut v = vec![];
    while !p.done() {
        let (name, mut a) = p.any_func()?;
        let args = a.split_commas();
        let n = args.len();
        let len = |i: usize| args.get(i).cloned().and_then(|mut q| parse_lp(&mut q).filter(|_| q.done()));
        let ang = |i: usize| args.get(i).cloned().and_then(|mut q| parse_angle0(&mut q).filter(|_| q.done()));
        let num = |i: usize| args.get(i).cloned().and_then(|mut q| num_pct(&mut q).filter(|_| q.done()));
        v.push(match (&*name, n) {
            ("translate", 1) => TOp::Translate(len(0)?, Len::ZERO),
            ("translate", 2) => TOp::Translate(len(0)?, len(1)?),
            ("translate3d", 3) => {
                len(2)?;
                TOp::Translate(len(0)?, len(1)?)
            }
            ("translatex", 1) => TOp::Translate(len(0)?, Len::ZERO),
            ("translatey", 1) => TOp::Translate(Len::ZERO, len(0)?),
            ("translatez", 1) => {
                len(0)?;
                TOp::Scale(1.0, 1.0)
            }
            ("scale", 1) => TOp::Scale(num(0)?, num(0)?),
            ("scale", 2) => TOp::Scale(num(0)?, num(1)?),
            ("scale3d", 3) => {
                num(2)?;
                TOp::Scale(num(0)?, num(1)?)
            }
            ("scalex", 1) => TOp::Scale(num(0)?, 1.0),
            ("scaley", 1) => TOp::Scale(1.0, num(0)?),
            ("scalez", 1) => {
                num(0)?;
                TOp::Scale(1.0, 1.0)
            }
            ("rotate" | "rotatez", 1) => TOp::Rotate(ang(0)?),
            // Orthographic projection of 3-D rotations.
            ("rotatex", 1) => TOp::Scale(1.0, ang(0)?.to_radians().cos()),
            ("rotatey", 1) => TOp::Scale(ang(0)?.to_radians().cos(), 1.0),
            ("rotate3d", 4) => {
                let (x, y, z, t) = (num(0)?, num(1)?, num(2)?, ang(3)?.to_radians());
                let l = (x * x + y * y + z * z).sqrt();
                if l == 0.0 {
                    TOp::Scale(1.0, 1.0)
                } else {
                    let (x, y, z) = (x / l, y / l, z / l);
                    let (s, c) = t.sin_cos();
                    let k = 1.0 - c;
                    TOp::Matrix([x * x * k + c, x * y * k + z * s, x * y * k - z * s, y * y * k + c, 0.0, 0.0])
                }
            }
            ("skew", 1) => TOp::Skew(ang(0)?, 0.0),
            ("skew", 2) => TOp::Skew(ang(0)?, ang(1)?),
            ("skewx", 1) => TOp::Skew(ang(0)?, 0.0),
            ("skewy", 1) => TOp::Skew(0.0, ang(0)?),
            ("matrix", 6) => TOp::Matrix([num(0)?, num(1)?, num(2)?, num(3)?, num(4)?, num(5)?]),
            ("matrix3d", 16) => {
                let m: Vec<f32> = (0..16).map(num).collect::<Option<_>>()?;
                TOp::Matrix([m[0], m[1], m[4], m[5], m[12], m[13]])
            }
            ("perspective", 1) => TOp::Scale(1.0, 1.0),
            _ => return None,
        });
    }
    (!v.is_empty()).then(|| v.into())
}
fn transform_origin(p: &mut P) -> Option<(Len, Len)> {
    let r = position(p)?;
    parse_length(p);
    Some(r)
}
fn translate_prop(p: &mut P) -> Option<Option<(Len, Len)>> {
    if p.kw("none") {
        return Some(None);
    }
    let a = parse_lp(p)?;
    let b = parse_lp(p).unwrap_or(Len::ZERO);
    parse_length(p);
    Some(Some((a, b)))
}
fn rotate_prop(p: &mut P) -> Option<Option<f32>> {
    if p.kw("none") {
        return Some(None);
    }
    p.kw("z");
    parse_angle(p).map(Some)
}
fn scale_prop(p: &mut P) -> Option<Option<(f32, f32)>> {
    if p.kw("none") {
        return Some(None);
    }
    let a = num_pct(p)?;
    let b = num_pct(p).unwrap_or(a);
    num_pct(p);
    Some(Some((a, b)))
}

fn shadow(p: &mut P, boxy: bool) -> Option<Shadow<PxLen>> {
    let mut color = None;
    let mut inset = false;
    let mut l: Vec<Len> = vec![];
    while !p.done() && p.peek() != Some(&Tok::Comma) {
        if boxy && !inset && p.kw("inset") {
            inset = true;
        } else if l.is_empty() && matches!(p.peek(), Some(Tok::Num(..) | Tok::Dim(..) | Tok::Function(_))) && parse_length(&mut p.clone()).is_some() {
            while l.len() < if boxy { 4 } else { 3 } {
                match parse_length(p) {
                    Some(x) => l.push(x),
                    None => break,
                }
            }
        } else if color.is_none() {
            color = Some(parse_color(p)?);
        } else {
            return None;
        }
    }
    if l.len() < 2 || matches!(l.get(2), Some(Len::L(v, _)) if *v < 0.0) {
        return None;
    }
    let mut it = l.into_iter().map(PxLen);
    let z = || PxLen(Len::ZERO);
    Some(Shadow {
        color: color.unwrap_or(Color::Current),
        x: it.next()?,
        y: it.next()?,
        blur: it.next().unwrap_or_else(z),
        spread: it.next().unwrap_or_else(z),
        inset,
    })
}
fn shadows(p: &mut P, boxy: bool) -> Option<Rc<[Shadow<PxLen>]>> {
    if p.kw("none") {
        return Some(Rc::new([]));
    }
    list(p, |p| shadow(p, boxy))
}
#[derive(Clone, PartialEq, Debug)]
pub enum Filter {
    Blur(f32),
    Brightness(f32),
    Contrast(f32),
    Grayscale(f32),
    Invert(f32),
    Opacity(f32),
    Saturate(f32),
    Sepia(f32),
    HueRotate(f32),
    DropShadow(f32, f32, f32, Color),
}
identity!(Filter);
fn filters(p: &mut P) -> Option<Rc<[Filter]>> {
    if p.kw("none") {
        return Some(Rc::new([]));
    }
    let fixed = LenCtx { em: 16.0, rem: 16.0, ex: 8.0, ch: 8.0, cap: 11.0, ic: 16.0, lh: 18.0, rlh: 18.0, vw: 1280.0, vh: 720.0 };
    let mut v = vec![];
    while !p.done() {
        if parse_url(p).is_some() {
            continue;
        }
        let (n, mut a) = p.any_func()?;
        let mut amount = |clamp: bool| -> Option<f32> {
            if a.done() {
                return Some(1.0);
            }
            let x = num_pct(&mut a)?;
            (x >= 0.0 && a.done()).then_some(if clamp { x.min(1.0) } else { x })
        };
        v.push(match &*n {
            "blur" => {
                if a.done() {
                    Filter::Blur(0.0)
                } else {
                    Filter::Blur(parse_length_nonneg(&mut a)?.compute_px(&fixed))
                }
            }
            "brightness" => Filter::Brightness(amount(false)?),
            "contrast" => Filter::Contrast(amount(false)?),
            "grayscale" => Filter::Grayscale(amount(true)?),
            "invert" => Filter::Invert(amount(true)?),
            "opacity" => Filter::Opacity(amount(true)?),
            "saturate" => Filter::Saturate(amount(false)?),
            "sepia" => Filter::Sepia(amount(true)?),
            "hue-rotate" => Filter::HueRotate(if a.done() { 0.0 } else { parse_angle0(&mut a)? }),
            "drop-shadow" => {
                let s = shadow(&mut a, false)?;
                let f = |l: &PxLen| l.0.compute_px(&fixed);
                Filter::DropShadow(f(&s.x), f(&s.y), f(&s.blur), s.color)
            }
            _ => return None,
        });
    }
    (!v.is_empty()).then(|| v.into())
}

#[derive(Clone, PartialEq, Debug)]
pub enum ClipPath<L> {
    None,
    Inset(Rc<[L; 4]>, Rc<[(L, L); 4]>),
    Circle(Option<RadSize<L>>, (L, L)),
    Ellipse(Option<RadSize<L>>, (L, L)),
    Polygon(bool, Rc<[(L, L)]>),
    Path(Rc<str>),
    Url(Rc<str>),
}
impl Compute for ClipPath<Len> {
    type Out = ClipPath<Lp>;
    fn compute(&self, cx: &Cx) -> ClipPath<Lp> {
        let c = |l: &Len| Compute::compute(l, cx);
        let two = |l: &(Len, Len)| (c(&l.0), c(&l.1));
        let rad = |r: &Option<RadSize<Len>>| {
            r.as_ref().map(|r| match r {
                RadSize::Len(a, b) => RadSize::Len(c(a), c(b)),
                RadSize::FarthestSide => RadSize::FarthestSide,
                _ => RadSize::ClosestSide,
            })
        };
        match self {
            ClipPath::None => ClipPath::None,
            ClipPath::Inset(i, r) => ClipPath::Inset(
                Rc::new([c(&i[0]), c(&i[1]), c(&i[2]), c(&i[3])]),
                Rc::new([two(&r[0]), two(&r[1]), two(&r[2]), two(&r[3])]),
            ),
            ClipPath::Circle(r, p) => ClipPath::Circle(rad(r), two(p)),
            ClipPath::Ellipse(r, p) => ClipPath::Ellipse(rad(r), two(p)),
            ClipPath::Polygon(e, v) => ClipPath::Polygon(*e, v.iter().map(two).collect()),
            ClipPath::Path(s) => ClipPath::Path(s.clone()),
            ClipPath::Url(s) => ClipPath::Url(s.clone()),
        }
    }
}
fn mask_box(p: &mut P) -> Option<BgBox> {
    Some(match ShapeBox::parse(p)? {
        ShapeBox::PaddingBox => BgBox::PaddingBox,
        ShapeBox::ContentBox => BgBox::ContentBox,
        _ => BgBox::BorderBox,
    })
}
fn clip_path(p: &mut P) -> Option<ClipPath<Len>> {
    if p.kw("none") {
        return Some(ClipPath::None);
    }
    if let Some(u) = parse_url(p) {
        return Some(ClipPath::Url(u));
    }
    let (n, mut a) = p.any_func()?;
    let a = &mut a;
    let mid = || (Len::Pct(50.0), Len::Pct(50.0));
    let r = match &*n {
        "inset" => {
            let s = sides(a, parse_lp)?;
            let r = if a.kw("round") { radii(a)? } else { std::array::from_fn(|_| (Len::ZERO, Len::ZERO)) };
            ClipPath::Inset(Rc::new(s), Rc::new(r))
        }
        "circle" | "ellipse" => {
            let one = |a: &mut P| {
                if a.kw("closest-side") {
                    return Some(RadSize::ClosestSide);
                }
                if a.kw("farthest-side") {
                    return Some(RadSize::FarthestSide);
                }
                parse_lp_nonneg(a).map(|l| RadSize::Len(l.clone(), l))
            };
            let mut r = one(a);
            if n == "ellipse" && r.is_some() {
                let b = one(a)?;
                if let (Some(RadSize::Len(x, _)), RadSize::Len(y, _)) = (&r, &b) {
                    r = Some(RadSize::Len(x.clone(), y.clone()));
                }
            }
            let at = if a.kw("at") { position(a)? } else { mid() };
            if n == "circle" {
                ClipPath::Circle(r, at)
            } else {
                ClipPath::Ellipse(r, at)
            }
        }
        "polygon" => {
            let mut eo = false;
            if let Some(r) = FillRule::parse(a) {
                eo = r == FillRule::Evenodd;
                a.comma().then_some(())?;
            }
            if a.kw("round") {
                parse_length_nonneg(a)?;
                a.comma().then_some(())?;
            }
            let v = list(a, |a| Some((parse_lp(a)?, parse_lp(a)?)))?;
            ClipPath::Polygon(eo, v)
        }
        "path" => match a.next()? {
            Tok::Str(s) => ClipPath::Path((&**s).into()),
            _ => return None,
        },
        _ => return None,
    };
    a.done().then_some(r)
}

#[derive(Clone, PartialEq, Debug)]
pub enum ContentItem {
    Str(Rc<str>),
    Attr(Atom, Rc<str>),
    Counter(Atom, ListType),
    Counters(Atom, Rc<str>, ListType),
    OpenQuote,
    CloseQuote,
    NoOpenQuote,
    NoCloseQuote,
    Image(Image<Lp>),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Content {
    Normal,
    None,
    Items(Rc<[ContentItem]>),
}
identity!(Content);
fn content(p: &mut P) -> Option<Content> {
    if p.kw("normal") {
        return Some(Content::Normal);
    }
    if p.kw("none") {
        return Some(Content::None);
    }
    let mut v = vec![];
    while !p.done() {
        if p.delim('/') {
            // Alternative text: parsed, not rendered.
            p.i = p.t.len();
            break;
        }
        if let Some(im) = image(p) {
            let s = initial();
            let len = LenCtx { em: 16.0, rem: 16.0, ex: 8.0, ch: 8.0, cap: 11.0, ic: 16.0, lh: 18.0, rlh: 18.0, vw: 0.0, vh: 0.0 };
            v.push(ContentItem::Image(im.compute(&Cx { len, parent: &s })));
            continue;
        }
        v.push(match p.next()? {
            Tok::Str(s) => ContentItem::Str((&**s).into()),
            Tok::Ident(s) => match &*s.to_ascii_lowercase() {
                "open-quote" => ContentItem::OpenQuote,
                "close-quote" => ContentItem::CloseQuote,
                "no-open-quote" => ContentItem::NoOpenQuote,
                "no-close-quote" => ContentItem::NoCloseQuote,
                _ => return None,
            },
            Tok::Function(f) => {
                let mut a = p.block();
                match &*f.to_ascii_lowercase() {
                    "attr" => {
                        let n = Atom::new(&a.ident()?.to_ascii_lowercase());
                        let mut fb = "".into();
                        if a.comma() {
                            if let Some(Tok::Str(s)) = a.next() {
                                fb = (&**s).into();
                            }
                        }
                        ContentItem::Attr(n, fb)
                    }
                    "counter" => {
                        let n = Atom::new(a.ident()?);
                        let ty = if a.comma() { list_type(&mut a)? } else { ListType::Kw(ListKw::Decimal) };
                        ContentItem::Counter(n, ty)
                    }
                    "counters" => {
                        let n = Atom::new(a.ident()?);
                        a.comma().then_some(())?;
                        let Tok::Str(s) = a.next()? else { return None };
                        let ty = if a.comma() { list_type(&mut a)? } else { ListType::Kw(ListKw::Decimal) };
                        ContentItem::Counters(n, (&**s).into(), ty)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        });
    }
    (!v.is_empty()).then(|| Content::Items(v.into()))
}
fn list_type(p: &mut P) -> Option<ListType> {
    match p.peek()? {
        Tok::Str(s) => {
            p.i += 1;
            Some(ListType::Str((&**s).into()))
        }
        Tok::Ident(s) => {
            p.i += 1;
            // Unknown counter styles behave as decimal.
            Some(ListType::Kw(ListKw::from_kw(s).unwrap_or(ListKw::Decimal)))
        }
        _ => None,
    }
}
impl Compute for (Atom, i32) {
    type Out = (Atom, i32);
    fn compute(&self, _: &Cx) -> Self::Out {
        *self
    }
}
fn counters(p: &mut P, default: i32) -> Option<Rc<[(Atom, i32)]>> {
    if p.kw("none") {
        return Some(Rc::new([]));
    }
    let mut v = vec![];
    while !p.done() {
        let n = Atom::new(p.ident()?);
        v.push((n, p.integer().unwrap_or(default)));
    }
    (!v.is_empty()).then(|| v.into())
}

// ---------- fonts ----------

pub fn font_family(p: &mut P) -> Option<Rc<[Family]>> {
    list(p, |p| {
        if let Some(Tok::Str(s)) = p.peek() {
            p.i += 1;
            return Some(Family::Named(Atom::new(&s.to_lowercase())));
        }
        let first = p.ident()?;
        let mut s = first.to_owned();
        let mut n = 1;
        while let Some(w) = p.ident() {
            s.push(' ');
            s.push_str(w);
            n += 1;
        }
        if n == 1 {
            if let Some(g) = Generic::from_kw(&s) {
                return Some(Family::Generic(g));
            }
            if matches!(&*s.to_ascii_lowercase(), "inherit" | "initial" | "unset" | "revert" | "default") {
                return None;
            }
        }
        Some(Family::Named(Atom::new(&s.to_lowercase())))
    })
}
impl Compute for Rc<[Family]> {
    type Out = Rc<[Family]>;
    fn compute(&self, _: &Cx) -> Self::Out {
        self.clone()
    }
}
fn font_size(p: &mut P) -> Option<FontSizeSpec> {
    if let Some(l) = parse_lp_nonneg(p) {
        return Some(FontSizeSpec::Len(l));
    }
    Some(match &*p.ident()?.to_ascii_lowercase() {
        "xx-small" => FontSizeSpec::Kw(9.0 / 16.0),
        "x-small" => FontSizeSpec::Kw(10.0 / 16.0),
        "small" => FontSizeSpec::Kw(13.0 / 16.0),
        "medium" => FontSizeSpec::Kw(1.0),
        "large" => FontSizeSpec::Kw(18.0 / 16.0),
        "x-large" => FontSizeSpec::Kw(24.0 / 16.0),
        "xx-large" => FontSizeSpec::Kw(32.0 / 16.0),
        "xxx-large" | "-webkit-xxx-large" => FontSizeSpec::Kw(48.0 / 16.0),
        "larger" => FontSizeSpec::Larger,
        "smaller" => FontSizeSpec::Smaller,
        "math" => FontSizeSpec::Len(Len::Pct(100.0)),
        _ => return None,
    })
}
pub fn font_weight(p: &mut P) -> Option<WeightSpec> {
    if let Some(n) = parse_number(p) {
        return (1.0..=1000.0).contains(&n).then_some(WeightSpec::Abs(n as u16));
    }
    Some(match &*p.ident()?.to_ascii_lowercase() {
        "normal" => WeightSpec::Abs(400),
        "bold" => WeightSpec::Abs(700),
        "bolder" => WeightSpec::Bolder,
        "lighter" => WeightSpec::Lighter,
        _ => return None,
    })
}
pub fn font_style(p: &mut P) -> Option<FontStyle> {
    Some(match &*p.ident()?.to_ascii_lowercase() {
        "normal" => FontStyle::Normal,
        "italic" => FontStyle::Italic,
        "oblique" => {
            parse_angle(p);
            FontStyle::Oblique
        }
        _ => return None,
    })
}
pub fn font_stretch(p: &mut P) -> Option<u16> {
    if let Some(Tok::Pct(v)) = p.peek() {
        p.i += 1;
        return (*v >= 0.0).then_some(*v as u16);
    }
    Some(match &*p.ident()?.to_ascii_lowercase() {
        "ultra-condensed" => 50,
        "extra-condensed" => 62,
        "condensed" => 75,
        "semi-condensed" => 87,
        "normal" => 100,
        "semi-expanded" => 112,
        "expanded" => 125,
        "extra-expanded" => 150,
        "ultra-expanded" => 200,
        _ => return None,
    })
}
fn line_height(p: &mut P) -> Option<LineHeightSpec> {
    if p.kw("normal") {
        return Some(LineHeightSpec::Normal);
    }
    if let Some(n) = p.try_(|p| parse_number(p).filter(|n| *n >= 0.0)) {
        return Some(LineHeightSpec::Num(n));
    }
    parse_lp_nonneg(p).map(LineHeightSpec::Len)
}
fn spacing_px(p: &mut P) -> Option<PxLen> {
    if p.kw("normal") {
        return Some(PxLen(Len::ZERO));
    }
    parse_length(p).map(PxLen)
}

// ---------- small parsers ----------

fn auto_lp(p: &mut P) -> Option<Option<Len>> {
    if p.kw("auto") {
        return Some(None);
    }
    parse_lp(p).map(Some)
}
fn line_width(p: &mut P) -> Option<LineWidth> {
    if let Some(l) = parse_length_nonneg(p) {
        return Some(LineWidth(l));
    }
    p.try_(|p| {
        Some(LineWidth(Len::px(match &*p.ident()?.to_ascii_lowercase() {
            "thin" => 1.0,
            "medium" => 3.0,
            "thick" => 5.0,
            _ => return None,
        })))
    })
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OutlineStyle(pub BorderStyle, pub bool);
identity!(OutlineStyle);
fn outline_style(p: &mut P) -> Option<OutlineStyle> {
    if p.kw("auto") {
        return Some(OutlineStyle(BorderStyle::Solid, true));
    }
    BorderStyle::parse(p).filter(|s| *s != BorderStyle::Hidden).map(|s| OutlineStyle(s, false))
}
fn sides<T: Clone>(p: &mut P, f: impl Fn(&mut P) -> Option<T>) -> Option<[T; 4]> {
    let mut v = vec![f(p)?];
    while v.len() < 4 && !p.done() {
        match f(p) {
            Some(x) => v.push(x),
            None => break,
        }
    }
    let g = |i: usize| v[match (v.len(), i) {
        (1, _) => 0,
        (2, i) => i % 2,
        (3, 3) => 1,
        (_, i) => i,
    }]
    .clone();
    Some([g(0), g(1), g(2), g(3)])
}
fn radii(p: &mut P) -> Option<[(Len, Len); 4]> {
    let h = sides(p, parse_lp_nonneg)?;
    let v = if p.delim('/') { sides(p, parse_lp_nonneg)? } else { h.clone() };
    let mut it = h.into_iter().zip(v);
    Some(std::array::from_fn(|_| it.next().unwrap()))
}
fn radius1(p: &mut P) -> Option<(Len, Len)> {
    let a = parse_lp_nonneg(p)?;
    let b = parse_lp_nonneg(p).unwrap_or(a.clone());
    Some((a, b))
}
fn z_index(p: &mut P) -> Option<Option<i32>> {
    if p.kw("auto") {
        return Some(None);
    }
    p.integer().map(Some)
}
fn aspect_ratio(p: &mut P) -> Option<AspectRatio> {
    let mut auto = p.kw("auto");
    let mut ratio = None;
    if let Some(w) = p.number() {
        let h = if p.delim('/') { p.number()? } else { 1.0 };
        if w < 0.0 || h < 0.0 {
            return None;
        }
        ratio = Some(if w > 0.0 && h > 0.0 { w / h } else { 0.0 }).filter(|r| *r > 0.0);
        if ratio.is_none() {
            auto = true;
        }
        auto |= p.kw("auto");
    } else if !auto {
        return None;
    }
    Some(AspectRatio { auto, ratio })
}
fn opacity(p: &mut P) -> Option<f32> {
    num_pct(p).map(|v| v.clamp(0.0, 1.0))
}
fn paint(p: &mut P) -> Option<Paint> {
    if p.kw("none") {
        return Some(Paint::None);
    }
    if let Some(u) = parse_url(p) {
        let _ = parse_color(p);
        return Some(Paint::Url(u));
    }
    if p.kw("context-fill") || p.kw("context-stroke") {
        return Some(Paint::None);
    }
    parse_color(p).map(Paint::Color)
}
/// SVG lengths may be unitless.
fn svg_len(p: &mut P) -> Option<Len> {
    if let Some(n) = parse_number(p) {
        return Some(Len::px(n));
    }
    parse_lp(p)
}
fn deco_line(p: &mut P) -> Option<u8> {
    if p.kw("none") {
        return Some(0);
    }
    let mut v = 0;
    while let Some(b) = p.try_(|p| {
        Some(match &*p.ident()?.to_ascii_lowercase() {
            "underline" => 1,
            "overline" => 2,
            "line-through" => 4,
            "blink" => 8,
            "spelling-error" | "grammar-error" => 16,
            _ => return None,
        })
    }) {
        if v & b != 0 {
            return None;
        }
        v |= b;
    }
    (v != 0).then_some(v)
}
fn quotes(p: &mut P) -> Option<Quotes> {
    if p.kw("auto") {
        return Some(Quotes::Auto);
    }
    if p.kw("none") {
        return Some(Quotes::None);
    }
    let mut v = vec![];
    while let Some(Tok::Str(a)) = p.peek() {
        p.i += 1;
        let Some(Tok::Str(b)) = p.next() else { return None };
        v.push(((&**a).into(), (&**b).into()));
    }
    (!v.is_empty()).then(|| Quotes::Pairs(v.into()))
}
fn clip_rect(p: &mut P) -> Option<Option<Rc<[Option<PxLen>; 4]>>> {
    if p.kw("auto") {
        return Some(None);
    }
    let mut a = p.func("rect")?;
    let mut v: [Option<PxLen>; 4] = [None, None, None, None];
    for (i, o) in v.iter_mut().enumerate() {
        if i > 0 {
            a.comma();
        }
        if !a.kw("auto") {
            *o = Some(PxLen(parse_length(&mut a)?));
        }
    }
    a.done().then(|| Some(Rc::new(v)))
}
impl Compute for Option<Rc<[Option<PxLen>; 4]>> {
    type Out = Option<Rc<[Option<f32>; 4]>>;
    fn compute(&self, cx: &Cx) -> Self::Out {
        self.as_ref().map(|r| Rc::new([r[0].compute(cx), r[1].compute(cx), r[2].compute(cx), r[3].compute(cx)]))
    }
}
fn cursor(p: &mut P) -> Option<Cursor> {
    while parse_url(p).is_some() {
        p.number();
        p.number();
        p.comma().then_some(())?;
    }
    Cursor::parse(p)
}
fn contain(p: &mut P) -> Option<Contain> {
    let mut c = Contain::default();
    if p.kw("none") {
        return Some(c);
    }
    let mut n = 0;
    while let Some(s) = p.ident() {
        n += 1;
        match &*s.to_ascii_lowercase() {
            "strict" => c = Contain { size: true, inline_size: true, layout: true, paint: true },
            "content" => c = Contain { layout: true, paint: true, ..c },
            "size" => c.size = true,
            "inline-size" => c.inline_size = true,
            "layout" => c.layout = true,
            "paint" => c.paint = true,
            "style" => {}
            _ => return None,
        }
    }
    (n > 0).then_some(c)
}
fn will_change(p: &mut P) -> Option<bool> {
    let v = list(p, |p| {
        Some(matches!(
            &*p.ident()?.to_ascii_lowercase(),
            "transform" | "opacity" | "filter" | "z-index" | "position" | "clip-path" | "mask" | "translate" | "rotate" | "scale" | "perspective" | "isolation" | "mix-blend-mode"
        ))
    })?;
    Some(v.iter().any(|x| *x))
}
fn perspective(p: &mut P) -> Option<bool> {
    if p.kw("none") {
        return Some(false);
    }
    parse_length_nonneg(p).map(|_| true)
}
fn border_spacing(p: &mut P) -> Option<(PxLen, PxLen)> {
    let a = PxLen(parse_length_nonneg(p)?);
    let b = parse_length_nonneg(p).map(PxLen).unwrap_or(a.clone());
    Some((a, b))
}
fn auto_or<T>(p: &mut P, word: &str, f: impl Fn(&mut P) -> Option<T>) -> Option<Option<T>> {
    if p.kw(word) {
        return Some(None);
    }
    f(p).map(Some)
}
fn tab_size(p: &mut P) -> Option<TabSize<PxLen>> {
    if let Some(n) = p.try_(|p| p.number().filter(|n| *n >= 0.0)) {
        return Some(TabSize::Num(n));
    }
    parse_length_nonneg(p).map(|l| TabSize::Len(PxLen(l)))
}
fn dasharray(p: &mut P) -> Option<Rc<[Len]>> {
    if p.kw("none") {
        return Some(Rc::new([]));
    }
    let mut v = vec![];
    while !p.done() {
        v.push(svg_len(p)?);
        p.comma();
    }
    Some(v.into())
}
fn text_transform(p: &mut P) -> Option<TextTransform> {
    let mut r = TextTransform::parse(p);
    while let Some(x) = TextTransform::parse(p) {
        if x != TextTransform::FullWidth {
            r = Some(x);
        }
    }
    r
}
fn text_indent(p: &mut P) -> Option<Len> {
    let l = parse_lp(p)?;
    while p.kw("hanging") || p.kw("each-line") {}
    Some(l)
}

// ---------- the table ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wide {
    Inherit,
    Initial,
    Unset,
    Revert,
    RevertLayer,
}
/// A declaration that contains `var()`; substituted at cascade time.
#[derive(Clone, Debug)]
pub struct VarDecl {
    pub name: Atom,
    pub raw: Rc<str>,
    pub base: Option<Rc<url::Url>>,
}

macro_rules! props {
    ($($id:ident $name:literal $inh:ident [$grp:ident $($f:tt)+] $spec:ty = $parse:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        #[repr(u16)]
        pub enum PropId { $($id),* }
        #[derive(Clone, Debug)]
        pub enum Decl {
            $($id($spec),)*
            Wide(PropId, Wide),
            Var(Rc<VarDecl>),
            Custom(Atom, Result<Rc<str>, Wide>),
            /// (value when left-to-right, value when right-to-left)
            ByDirection(Rc<(Decl, Decl)>),
        }
        pub static LONGHANDS: &[(&str, PropId)] = &[$(($name, PropId::$id)),*];
        impl PropId {
            pub fn inherited(self) -> bool { match self { $(PropId::$id => props!(@inh $inh)),* } }
            pub fn name(self) -> &'static str { match self { $(PropId::$id => $name),* } }
            pub fn parse(self, p: &mut P) -> Option<Decl> {
                match self { $(PropId::$id => { let f: fn(&mut P) -> Option<$spec> = $parse; f(p).map(Decl::$id) }),* }
            }
            pub fn copy(self, from: &Style, to: &mut Style) {
                match self { $(PropId::$id => {
                    if !Rc::ptr_eq(&from.$grp, &to.$grp) { let v = from.$grp $($f)+.clone(); Rc::make_mut(&mut to.$grp) $($f)+ = v; }
                }),* }
            }
        }
        impl Decl {
            pub fn id(&self) -> Option<PropId> {
                match self { $(Decl::$id(_) => Some(PropId::$id),)* Decl::Wide(i, _) => Some(*i), _ => None }
            }
            pub fn apply(&self, s: &mut Style, cx: &Cx) {
                match self {
                    $(Decl::$id(v) => { let v = props!(@compute $id v cx); Rc::make_mut(&mut s.$grp) $($f)+ = v; })*
                    Decl::Wide(id, w) => {
                        let inherit = match w { Wide::Inherit => true, Wide::Initial => false, _ => id.inherited() };
                        if inherit { id.copy(cx.parent, s) } else { INITIAL.with(|i| id.copy(i, s)) }
                    }
                    _ => {}
                }
            }
        }
    };
    (@inh y) => { true };
    (@inh n) => { false };
    (@compute $id:ident $v:ident $cx:ident) => { Compute::compute($v, $cx) };
}

impl Compute for FontSizeSpec {
    type Out = f32;
    // Used only as a fallback; the cascade resolves font-size itself to track keyword sizes.
    fn compute(&self, cx: &Cx) -> f32 {
        let p = cx.parent.font.size;
        match self {
            FontSizeSpec::Len(l) => Len::compute(l, &cx.len).resolve(p).max(0.0),
            FontSizeSpec::Kw(f) => 16.0 * f,
            FontSizeSpec::Larger => p * 1.2,
            FontSizeSpec::Smaller => p / 1.2,
        }
    }
}

props! {
    // inherited: font
    FontFamily "font-family" y [font .family] Rc<[Family]> = font_family;
    FontSize "font-size" y [font .size] FontSizeSpec = font_size;
    FontWeight "font-weight" y [font .weight] WeightSpec = font_weight;
    FontStyleP "font-style" y [font .style] FontStyle = font_style;
    FontStretch "font-stretch" y [font .stretch] u16 = font_stretch;
    FontCaps "font-variant-caps" y [font .small_caps] Caps = Caps::parse;
    FontKerning "font-kerning" y [font .kerning] Kerning = Kerning::parse;
    FontSynthesisWeight "font-synthesis-weight" y [font .fake_bold] Synth = Synth::parse;
    FontSynthesisStyle "font-synthesis-style" y [font .fake_slant] Synth = Synth::parse;
    FontLigatures "font-variant-ligatures" y [font .ligatures] Ligatures = Ligatures::parse;
    LineHeightP "line-height" y [font .line_height] LineHeightSpec = line_height;
    LetterSpacing "letter-spacing" y [font .letter_spacing] PxLen = spacing_px;
    WordSpacing "word-spacing" y [font .word_spacing] Len = |p| if p.kw("normal") { Some(Len::ZERO) } else { parse_lp(p) };
    // inherited: text
    ColorP "color" y [text .color] TextColor = |p| parse_color(p).map(TextColor);
    TextAlignP "text-align" y [text .align] TextAlign = TextAlign::parse;
    TextAlignLastP "text-align-last" y [text .align_last] TextAlignLast = TextAlignLast::parse;
    TextIndent "text-indent" y [text .indent] Len = text_indent;
    TextTransformP "text-transform" y [text .transform] TextTransform = text_transform;
    WhiteSpaceCollapse "white-space-collapse" y [text .ws_collapse] WsCollapse = WsCollapse::parse;
    TextWrapMode "text-wrap-mode" y [text .wrap] TextWrap = TextWrap::parse;
    WordBreakP "word-break" y [text .word_break] WordBreak = WordBreak::parse;
    OverflowWrapP "overflow-wrap" y [text .overflow_wrap] OverflowWrap = OverflowWrap::parse;
    LineBreakP "line-break" y [text .line_break] LineBreak = LineBreak::parse;
    HyphensP "hyphens" y [text .hyphens] Hyphens = Hyphens::parse;
    DirectionP "direction" y [text .direction] Direction = Direction::parse;
    WritingModeP "writing-mode" y [text .writing_mode] WritingMode = WritingMode::parse;
    VisibilityP "visibility" y [text .visibility] Visibility = Visibility::parse;
    CursorP "cursor" y [text .cursor] Cursor = cursor;
    ListStyleType "list-style-type" y [text .list_type] ListType = list_type;
    ListStylePosition "list-style-position" y [text .list_position] ListPosition = ListPosition::parse;
    ListStyleImage "list-style-image" y [text .list_image] Image<Len> = image;
    BorderCollapseP "border-collapse" y [text .collapse] BorderCollapse = BorderCollapse::parse;
    BorderSpacing "border-spacing" y [text .spacing] (PxLen, PxLen) = border_spacing;
    CaptionSideP "caption-side" y [text .caption_side] CaptionSide = CaptionSide::parse;
    EmptyCellsP "empty-cells" y [text .empty_cells] EmptyCells = EmptyCells::parse;
    QuotesP "quotes" y [text .quotes] Quotes = quotes;
    TabSizeP "tab-size" y [text .tab_size] TabSize<PxLen> = tab_size;
    PointerEventsP "pointer-events" y [text .pointer_events] PointerEvents = PointerEvents::parse;
    TextShadow "text-shadow" y [text .shadow] Rc<[Shadow<PxLen>]> = |p| shadows(p, false);
    UnderlineOffset "text-underline-offset" y [text .underline_offset] Option<Len> = auto_lp;
    UserSelectP "user-select" y [text .user_select] UserSelect = UserSelect::parse;
    // inherited: svg
    Fill "fill" y [svg .fill] Paint = paint;
    Stroke "stroke" y [svg .stroke] Paint = paint;
    StrokeWidth "stroke-width" y [svg .stroke_width] Len = svg_len;
    FillOpacity "fill-opacity" y [svg .fill_opacity] f32 = opacity;
    StrokeOpacity "stroke-opacity" y [svg .stroke_opacity] f32 = opacity;
    FillRuleP "fill-rule" y [svg .fill_rule] FillRule = FillRule::parse;
    ClipRuleP "clip-rule" y [svg .clip_rule] FillRule = FillRule::parse;
    StrokeLinecap "stroke-linecap" y [svg .linecap] LineCap = LineCap::parse;
    StrokeLinejoin "stroke-linejoin" y [svg .linejoin] LineJoin = LineJoin::parse;
    StrokeMiterlimit "stroke-miterlimit" y [svg .miterlimit] f32 = parse_number;
    StrokeDasharray "stroke-dasharray" y [svg .dasharray] Rc<[Len]> = dasharray;
    StrokeDashoffset "stroke-dashoffset" y [svg .dashoffset] Len = svg_len;
    TextAnchorP "text-anchor" y [svg .text_anchor] TextAnchor = TextAnchor::parse;
    // box
    DisplayP "display" n [bx .display] Display = Display::parse;
    PositionP "position" n [bx .position] Position = Position::parse;
    FloatP "float" n [bx .float] Float = Float::parse;
    ClearP "clear" n [bx .clear] Clear = Clear::parse;
    OverflowX "overflow-x" n [bx .overflow[0]] Overflow = Overflow::parse;
    OverflowY "overflow-y" n [bx .overflow[1]] Overflow = Overflow::parse;
    Width "width" n [bx .width] Size<Len> = size_auto;
    Height "height" n [bx .height] Size<Len> = size_auto;
    MinWidth "min-width" n [bx .min[0]] Size<Len> = size_auto;
    MinHeight "min-height" n [bx .min[1]] Size<Len> = size_auto;
    MaxWidth "max-width" n [bx .max[0]] Size<Len> = size_max;
    MaxHeight "max-height" n [bx .max[1]] Size<Len> = size_max;
    MarginTop "margin-top" n [bx .margin[0]] Option<Len> = auto_lp;
    MarginRight "margin-right" n [bx .margin[1]] Option<Len> = auto_lp;
    MarginBottom "margin-bottom" n [bx .margin[2]] Option<Len> = auto_lp;
    MarginLeft "margin-left" n [bx .margin[3]] Option<Len> = auto_lp;
    PaddingTop "padding-top" n [bx .padding[0]] Len = parse_lp_nonneg;
    PaddingRight "padding-right" n [bx .padding[1]] Len = parse_lp_nonneg;
    PaddingBottom "padding-bottom" n [bx .padding[2]] Len = parse_lp_nonneg;
    PaddingLeft "padding-left" n [bx .padding[3]] Len = parse_lp_nonneg;
    Top "top" n [bx .inset[0]] Option<Len> = auto_lp;
    Right "right" n [bx .inset[1]] Option<Len> = auto_lp;
    Bottom "bottom" n [bx .inset[2]] Option<Len> = auto_lp;
    Left "left" n [bx .inset[3]] Option<Len> = auto_lp;
    ZIndex "z-index" n [bx .z] Option<i32> = z_index;
    BoxSizingP "box-sizing" n [bx .sizing] BoxSizing = BoxSizing::parse;
    VerticalAlign "vertical-align" n [bx .valign] VAlign<Len> = valign;
    AspectRatioP "aspect-ratio" n [bx .ratio] AspectRatio = aspect_ratio;
    TableLayoutP "table-layout" n [bx .table_layout] TableLayout = TableLayout::parse;
    UnicodeBidiP "unicode-bidi" n [bx .unicode_bidi] UnicodeBidi = UnicodeBidi::parse;
    TextOverflowP "text-overflow" n [bx .text_overflow] TextOverflow = |p| { let a = TextOverflow::parse(p)?; Some(TextOverflow::parse(p).unwrap_or(a)) };
    Clip "clip" n [bx .clip] Option<Rc<[Option<PxLen>; 4]>> = clip_rect;
    ContainP "contain" n [bx .contain] Contain = contain;
    ColumnCount "column-count" n [bx .col_count] Option<u32> = |p| auto_or(p, "auto", |p| p.integer().filter(|n| *n > 0).map(|n| n as u32));
    ColumnWidth "column-width" n [bx .col_width] Option<PxLen> = |p| auto_or(p, "auto", |p| parse_length_nonneg(p).map(PxLen));
    LineClamp "-webkit-line-clamp" n [bx .line_clamp] Option<u32> = |p| auto_or(p, "none", |p| p.integer().filter(|n| *n > 0).map(|n| n as u32));
    AppearanceP "appearance" n [bx .appearance] Appearance = Appearance::parse;
    // flex / grid / alignment
    FlexDirectionP "flex-direction" n [fl .direction] FlexDirection = FlexDirection::parse;
    FlexWrapP "flex-wrap" n [fl .wrap] FlexWrap = FlexWrap::parse;
    FlexGrow "flex-grow" n [fl .grow] f32 = |p| parse_number(p).filter(|v| *v >= 0.0);
    FlexShrink "flex-shrink" n [fl .shrink] f32 = |p| parse_number(p).filter(|v| *v >= 0.0);
    FlexBasis "flex-basis" n [fl .basis] Size<Len> = flex_basis;
    Order "order" n [fl .order] i32 = |p| p.integer();
    AlignItems "align-items" n [fl .align_items] Align = |p| align(p, AlKind::Items, false);
    AlignSelf "align-self" n [fl .align_self] Align = |p| align(p, AlKind::SelfA, false);
    AlignContent "align-content" n [fl .align_content] Align = |p| align(p, AlKind::Content, false);
    JustifyContent "justify-content" n [fl .justify_content] Align = |p| align(p, AlKind::Content, true);
    JustifyItems "justify-items" n [fl .justify_items] Align = |p| align(p, AlKind::Items, true);
    JustifySelf "justify-self" n [fl .justify_self] Align = |p| align(p, AlKind::SelfA, true);
    RowGap "row-gap" n [fl .gap[0]] Option<Len> = |p| auto_or(p, "normal", parse_lp_nonneg);
    ColumnGap "column-gap" n [fl .gap[1]] Option<Len> = |p| auto_or(p, "normal", parse_lp_nonneg);
    GridTemplateColumns "grid-template-columns" n [fl .cols] Rc<TrackList<Len>> = track_list;
    GridTemplateRows "grid-template-rows" n [fl .rows] Rc<TrackList<Len>> = track_list;
    GridTemplateAreas "grid-template-areas" n [fl .areas] Rc<Areas> = grid_areas;
    GridAutoColumns "grid-auto-columns" n [fl .auto_cols] Rc<[Track<Len>]> = auto_tracks;
    GridAutoRows "grid-auto-rows" n [fl .auto_rows] Rc<[Track<Len>]> = auto_tracks;
    GridAutoFlow "grid-auto-flow" n [fl .flow] GridFlow = grid_flow;
    GridRowStart "grid-row-start" n [fl .lines[0]] GridLine = grid_line;
    GridColumnStart "grid-column-start" n [fl .lines[1]] GridLine = grid_line;
    GridRowEnd "grid-row-end" n [fl .lines[2]] GridLine = grid_line;
    GridColumnEnd "grid-column-end" n [fl .lines[3]] GridLine = grid_line;
    // borders
    BorderTopWidth "border-top-width" n [bo .width[0]] LineWidth = line_width;
    BorderRightWidth "border-right-width" n [bo .width[1]] LineWidth = line_width;
    BorderBottomWidth "border-bottom-width" n [bo .width[2]] LineWidth = line_width;
    BorderLeftWidth "border-left-width" n [bo .width[3]] LineWidth = line_width;
    BorderTopStyle "border-top-style" n [bo .style[0]] BorderStyle = BorderStyle::parse;
    BorderRightStyle "border-right-style" n [bo .style[1]] BorderStyle = BorderStyle::parse;
    BorderBottomStyle "border-bottom-style" n [bo .style[2]] BorderStyle = BorderStyle::parse;
    BorderLeftStyle "border-left-style" n [bo .style[3]] BorderStyle = BorderStyle::parse;
    BorderTopColor "border-top-color" n [bo .color[0]] Color = parse_color;
    BorderRightColor "border-right-color" n [bo .color[1]] Color = parse_color;
    BorderBottomColor "border-bottom-color" n [bo .color[2]] Color = parse_color;
    BorderLeftColor "border-left-color" n [bo .color[3]] Color = parse_color;
    BorderTopLeftRadius "border-top-left-radius" n [bo .radius[0]] (Len, Len) = radius1;
    BorderTopRightRadius "border-top-right-radius" n [bo .radius[1]] (Len, Len) = radius1;
    BorderBottomRightRadius "border-bottom-right-radius" n [bo .radius[2]] (Len, Len) = radius1;
    BorderBottomLeftRadius "border-bottom-left-radius" n [bo .radius[3]] (Len, Len) = radius1;
    OutlineWidth "outline-width" n [bo .outline_width] LineWidth = line_width;
    OutlineStyleP "outline-style" n [bo .outline_style] OutlineStyle = outline_style;
    OutlineColor "outline-color" n [bo .outline_color] Color = |p| if p.kw("auto") || p.kw("invert") { Some(Color::Current) } else { parse_color(p) };
    OutlineOffset "outline-offset" n [bo .outline_offset] PxLen = |p| parse_length(p).map(PxLen);
    // background
    BackgroundColor "background-color" n [bg .color] Color = parse_color;
    BackgroundImage "background-image" n [bg .image] Rc<[Image<Len>]> = |p| list(p, image);
    BackgroundPositionX "background-position-x" n [bg .pos_x] Rc<[Len]> = |p| list(p, |p| pos_axis(p, "left", "right"));
    BackgroundPositionY "background-position-y" n [bg .pos_y] Rc<[Len]> = |p| list(p, |p| pos_axis(p, "top", "bottom"));
    BackgroundSize "background-size" n [bg .size] Rc<[BgSize<Len>]> = |p| list(p, bg_size);
    BackgroundRepeat "background-repeat" n [bg .repeat] Rc<[(Repeat, Repeat)]> = |p| list(p, bg_repeat);
    BackgroundOrigin "background-origin" n [bg .origin] Rc<[BgBox]> = |p| list(p, |p| BgBox::parse(p).filter(|b| *b != BgBox::Text));
    BackgroundClip "background-clip" n [bg .clip] Rc<[BgBox]> = |p| list(p, BgBox::parse);
    BackgroundAttachment "background-attachment" n [bg .attachment] Rc<[Attachment]> = |p| list(p, Attachment::parse);
    // effects
    Opacity "opacity" n [fx .opacity] f32 = opacity;
    Transform "transform" n [fx .transform] Rc<[TOp<Len>]> = transform;
    Translate "translate" n [fx .translate] Option<(Len, Len)> = translate_prop;
    Rotate "rotate" n [fx .rotate] Option<f32> = rotate_prop;
    Scale "scale" n [fx .scale] Option<(f32, f32)> = scale_prop;
    TransformOrigin "transform-origin" n [fx .origin] (Len, Len) = transform_origin;
    BoxShadow "box-shadow" n [fx .shadow] Rc<[Shadow<PxLen>]> = |p| shadows(p, true);
    FilterP "filter" n [fx .filter] Rc<[Filter]> = filters;
    BackdropFilter "backdrop-filter" n [fx .backdrop] Rc<[Filter]> = filters;
    ClipPathP "-plume-clip-shape" n [fx .clip_path] ClipPath<Len> = clip_path;
    MixBlendMode "mix-blend-mode" n [fx .blend] Blend = Blend::parse;
    IsolationP "isolation" n [fx .isolation] Isolation = Isolation::parse;
    WillChange "will-change" n [fx .will_change_sc] bool = will_change;
    Perspective "perspective" n [fx .perspective] bool = perspective;
    ObjectFitP "object-fit" n [fx .object_fit] ObjectFit = ObjectFit::parse;
    ObjectPosition "object-position" n [fx .object_pos] (Len, Len) = position;
    TextDecorationLine "text-decoration-line" n [fx .deco_line] u8 = deco_line;
    TextDecorationStyle "text-decoration-style" n [fx .deco_style] DecoStyle = DecoStyle::parse;
    TextDecorationColor "text-decoration-color" n [fx .deco_color] Color = parse_color;
    TextDecorationThickness "text-decoration-thickness" n [fx .deco_thickness] Option<Len> = |p| if p.kw("from-font") { Some(None) } else { auto_lp(p) };
    MaskImage "mask-image" n [fx .mask .image] Rc<[Image<Len>]> = |p| list(p, image);
    MaskPositionX "mask-position-x" n [fx .mask .pos_x] Rc<[Len]> = |p| list(p, |p| pos_axis(p, "left", "right"));
    MaskPositionY "mask-position-y" n [fx .mask .pos_y] Rc<[Len]> = |p| list(p, |p| pos_axis(p, "top", "bottom"));
    MaskSize "mask-size" n [fx .mask .size] Rc<[BgSize<Len>]> = |p| list(p, bg_size);
    MaskRepeat "mask-repeat" n [fx .mask .repeat] Rc<[(Repeat, Repeat)]> = |p| list(p, bg_repeat);
    MaskOrigin "mask-origin" n [fx .mask .origin] Rc<[BgBox]> = |p| list(p, mask_box);
    MaskClip "mask-clip" n [fx .mask .clip] Rc<[BgBox]> = |p| list(p, |p| if p.kw("no-clip") { Some(BgBox::Text) } else { mask_box(p) });
    MaskComposite "mask-composite" n [fx .mask_op] Rc<[MaskOp]> = |p| list(p, MaskOp::parse);
    ClipPathBox "-plume-clip-box" n [fx .clip_box] ShapeBox = ShapeBox::parse;
    ImageRenderingP "image-rendering" n [fx .image_rendering] ImageRendering = ImageRendering::parse;
    // generated content
    ContentP "content" n [ct .content] Content = content;
    CounterReset "counter-reset" n [ct .reset] Rc<[(Atom, i32)]> = |p| counters(p, 0);
    CounterIncrement "counter-increment" n [ct .increment] Rc<[(Atom, i32)]> = |p| counters(p, 1);
    CounterSet "counter-set" n [ct .set] Rc<[(Atom, i32)]> = |p| counters(p, 0);
}

// ---------- declarations and shorthands ----------

thread_local! {
    static NAMES: FxMap<&'static str, PropId> = LONGHANDS.iter().copied().collect();
}

fn alias(n: &str) -> &str {
    match n {
        "word-wrap" => "overflow-wrap",
        "grid-gap" => "gap",
        "grid-row-gap" => "row-gap",
        "grid-column-gap" => "column-gap",
        "font-width" => "font-stretch",
        "-webkit-text-decoration" => "text-decoration",
        "-moz-tab-size" => "tab-size",
        "line-clamp" => "-webkit-line-clamp",
        "margin-block-start" => "margin-top",
        "margin-block-end" => "margin-bottom",
        "padding-block-start" => "padding-top",
        "padding-block-end" => "padding-bottom",
        "inset-block-start" => "top",
        "inset-block-end" => "bottom",
        "border-block-start" => "border-top",
        "border-block-end" => "border-bottom",
        "border-block-start-width" => "border-top-width",
        "border-block-end-width" => "border-bottom-width",
        "border-block-start-style" => "border-top-style",
        "border-block-end-style" => "border-bottom-style",
        "border-block-start-color" => "border-top-color",
        "border-block-end-color" => "border-bottom-color",
        "inline-size" => "width",
        "block-size" => "height",
        "min-inline-size" => "min-width",
        "min-block-size" => "min-height",
        "max-inline-size" => "max-width",
        "max-block-size" => "max-height",
        "overflow-inline" => "overflow-x",
        "overflow-block" => "overflow-y",
        n => match n.strip_prefix("-webkit-") {
            Some(r)
                if r.starts_with("flex")
                    || r.starts_with("align")
                    || r.starts_with("justify")
                    || r.starts_with("transform")
                    || r.starts_with("border-")
                    || r.starts_with("mask")
                    || matches!(r, "order" | "box-shadow" | "box-sizing" | "filter" | "backdrop-filter" | "clip-path" | "user-select" | "background-size" | "background-clip" | "background-origin" | "appearance" | "opacity" | "hyphens" | "columns" | "column-count" | "column-width" | "column-gap" | "perspective" | "line-break" | "print-color-adjust") =>
            {
                r
            }
            _ => match n.strip_prefix("-moz-") {
                Some(r) if matches!(r, "user-select" | "appearance" | "box-sizing" | "hyphens" | "transform" | "column-count" | "column-width" | "column-gap" | "columns") => r,
                _ => n,
            },
        },
    }
}

/// Inline-direction logical properties: (left-to-right name, right-to-left name).
fn logical(n: &str) -> Option<(&'static str, &'static str)> {
    Some(match n {
        "margin-inline-start" => ("margin-left", "margin-right"),
        "margin-inline-end" => ("margin-right", "margin-left"),
        "padding-inline-start" => ("padding-left", "padding-right"),
        "padding-inline-end" => ("padding-right", "padding-left"),
        "inset-inline-start" => ("left", "right"),
        "inset-inline-end" => ("right", "left"),
        "border-inline-start" => ("border-left", "border-right"),
        "border-inline-end" => ("border-right", "border-left"),
        "border-inline-start-width" => ("border-left-width", "border-right-width"),
        "border-inline-end-width" => ("border-right-width", "border-left-width"),
        "border-inline-start-style" => ("border-left-style", "border-right-style"),
        "border-inline-end-style" => ("border-right-style", "border-left-style"),
        "border-inline-start-color" => ("border-left-color", "border-right-color"),
        "border-inline-end-color" => ("border-right-color", "border-left-color"),
        "border-start-start-radius" => ("border-top-left-radius", "border-top-right-radius"),
        "border-start-end-radius" => ("border-top-right-radius", "border-top-left-radius"),
        "border-end-start-radius" => ("border-bottom-left-radius", "border-bottom-right-radius"),
        "border-end-end-radius" => ("border-bottom-right-radius", "border-bottom-left-radius"),
        _ => return None,
    })
}

pub fn wide_kw(s: &str) -> Option<Wide> {
    Some(match &*s.to_ascii_lowercase() {
        "inherit" => Wide::Inherit,
        "initial" => Wide::Initial,
        "unset" => Wide::Unset,
        "revert" => Wide::Revert,
        "revert-layer" => Wide::RevertLayer,
        _ => return None,
    })
}

fn shorthand_ids(n: &str) -> Option<&'static [PropId]> {
    use PropId::*;
    Some(match n {
        "margin" => &[MarginTop, MarginRight, MarginBottom, MarginLeft],
        "margin-block" => &[MarginTop, MarginBottom],
        "margin-inline" => &[MarginLeft, MarginRight],
        "padding" => &[PaddingTop, PaddingRight, PaddingBottom, PaddingLeft],
        "padding-block" => &[PaddingTop, PaddingBottom],
        "padding-inline" => &[PaddingLeft, PaddingRight],
        "inset" => &[Top, Right, Bottom, Left],
        "inset-block" => &[Top, Bottom],
        "inset-inline" => &[Left, Right],
        "border-width" => &[BorderTopWidth, BorderRightWidth, BorderBottomWidth, BorderLeftWidth],
        "border-style" => &[BorderTopStyle, BorderRightStyle, BorderBottomStyle, BorderLeftStyle],
        "border-color" => &[BorderTopColor, BorderRightColor, BorderBottomColor, BorderLeftColor],
        "border-block-width" => &[BorderTopWidth, BorderBottomWidth],
        "border-inline-width" => &[BorderLeftWidth, BorderRightWidth],
        "border-block-style" => &[BorderTopStyle, BorderBottomStyle],
        "border-inline-style" => &[BorderLeftStyle, BorderRightStyle],
        "border-block-color" => &[BorderTopColor, BorderBottomColor],
        "border-inline-color" => &[BorderLeftColor, BorderRightColor],
        "border-top" => &[BorderTopWidth, BorderTopStyle, BorderTopColor],
        "border-right" => &[BorderRightWidth, BorderRightStyle, BorderRightColor],
        "border-bottom" => &[BorderBottomWidth, BorderBottomStyle, BorderBottomColor],
        "border-left" => &[BorderLeftWidth, BorderLeftStyle, BorderLeftColor],
        "border-block" => &[BorderTopWidth, BorderTopStyle, BorderTopColor, BorderBottomWidth, BorderBottomStyle, BorderBottomColor],
        "border-inline" => &[BorderLeftWidth, BorderLeftStyle, BorderLeftColor, BorderRightWidth, BorderRightStyle, BorderRightColor],
        "border" => &[
            BorderTopWidth, BorderTopStyle, BorderTopColor, BorderRightWidth, BorderRightStyle, BorderRightColor, BorderBottomWidth,
            BorderBottomStyle, BorderBottomColor, BorderLeftWidth, BorderLeftStyle, BorderLeftColor,
        ],
        "border-radius" => &[BorderTopLeftRadius, BorderTopRightRadius, BorderBottomRightRadius, BorderBottomLeftRadius],
        "outline" => &[OutlineWidth, OutlineStyleP, OutlineColor],
        "overflow" => &[OverflowX, OverflowY],
        "flex" => &[FlexGrow, FlexShrink, FlexBasis],
        "flex-flow" => &[FlexDirectionP, FlexWrapP],
        "gap" => &[RowGap, ColumnGap],
        "place-content" => &[AlignContent, JustifyContent],
        "place-items" => &[AlignItems, JustifyItems],
        "place-self" => &[AlignSelf, JustifySelf],
        "grid-row" => &[GridRowStart, GridRowEnd],
        "grid-column" => &[GridColumnStart, GridColumnEnd],
        "grid-area" => &[GridRowStart, GridColumnStart, GridRowEnd, GridColumnEnd],
        "grid-template" => &[GridTemplateRows, GridTemplateColumns, GridTemplateAreas],
        "grid" => &[GridTemplateRows, GridTemplateColumns, GridTemplateAreas, GridAutoRows, GridAutoColumns, GridAutoFlow],
        "columns" => &[ColumnWidth, ColumnCount],
        "list-style" => &[ListStyleType, ListStylePosition, ListStyleImage],
        "text-decoration" => &[TextDecorationLine, TextDecorationStyle, TextDecorationColor, TextDecorationThickness],
        "white-space" => &[WhiteSpaceCollapse, TextWrapMode],
        "text-wrap" => &[TextWrapMode],
        "background-position" => &[BackgroundPositionX, BackgroundPositionY],
        "background" => &[
            BackgroundImage, BackgroundPositionX, BackgroundPositionY, BackgroundSize, BackgroundRepeat, BackgroundAttachment,
            BackgroundOrigin, BackgroundClip, BackgroundColor,
        ],
        "mask-position" => &[MaskPositionX, MaskPositionY],
        "mask" => &[MaskImage, MaskPositionX, MaskPositionY, MaskSize, MaskRepeat, MaskOrigin, MaskClip, MaskComposite],
        "clip-path" => &[ClipPathP, ClipPathBox],
        "font-variant" => &[FontCaps, FontLigatures],
        "font-synthesis" => &[FontSynthesisWeight, FontSynthesisStyle],
        "font" => &[FontStyleP, FontCaps, FontLigatures, FontKerning, FontWeight, FontStretch, FontSize, LineHeightP, FontFamily],
        "all" => &[],
        _ => return None,
    })
}

/// Is `name` a property this engine understands?
pub fn known(name: &str) -> bool {
    let n = alias(name);
    name.starts_with("--") || logical(n).is_some() || shorthand_ids(n).is_some() || NAMES.with(|m| m.contains_key(n)) || ignored(n)
}
/// Properties that are recognised but have no effect here (no animation, printing, scroll snap...).
fn ignored(n: &str) -> bool {
    n.starts_with("animation") || n.starts_with("transition") || n.starts_with("scroll-") || n.starts_with("page-break") || matches!(n, "orphans" | "widows" | "speak" | "touch-action" | "caret-color" | "accent-color" | "color-scheme" | "resize" | "break-inside" | "break-before" | "break-after")
}

fn has_var(p: &P) -> bool {
    p.t[p.i.min(p.t.len())..].iter().any(|t| matches!(&t.t, Tok::Function(f) if f.eq_ignore_ascii_case("var") || f.eq_ignore_ascii_case("env")))
}

/// Parse one declaration's value into `out`. Returns false (leaving `out` unchanged) when invalid.
pub fn parse_decl(name: &str, p: &mut P, out: &mut Vec<Decl>) -> bool {
    let mark = out.len();
    if name.starts_with("--") {
        let v = match (p.clone().ident().and_then(wide_kw), p.t.iter().filter(|t| t.t != Tok::Ws).count()) {
            (Some(w), 1) => Err(w),
            _ => Ok(p.text().into()),
        };
        out.push(Decl::Custom(Atom::new(name), v));
        return true;
    }
    let lname = name.to_ascii_lowercase();
    let n = alias(&lname);
    if has_var(p) {
        if !known(n) {
            return false;
        }
        let base = BASE.with(|b| b.borrow().clone()).map(Rc::new);
        out.push(Decl::Var(Rc::new(VarDecl { name: Atom::new(n), raw: p.text().into(), base })));
        return true;
    }
    if parse_value(n, p, out) && p.done() {
        return true;
    }
    out.truncate(mark);
    false
}

/// Re-parse a substituted `var()` declaration.
pub fn parse_substituted(name: Atom, text: &str, out: &mut Vec<Decl>) -> bool {
    let toks = tokenize(text);
    let mut p = P::new(&toks, text);
    let mark = out.len();
    if parse_value(name.as_str(), &mut p, out) && p.done() {
        return true;
    }
    out.truncate(mark);
    false
}

/// All longhands set by `name` (for invalid-at-computed-value-time handling).
pub fn longhands_of(name: &str) -> Vec<PropId> {
    if let Some((a, _)) = logical(name) {
        return longhands_of(a);
    }
    if let Some(s) = shorthand_ids(name) {
        return s.to_vec();
    }
    NAMES.with(|m| m.get(name).copied()).into_iter().collect()
}

fn parse_value(n: &str, p: &mut P, out: &mut Vec<Decl>) -> bool {
    if let Some((ltr, rtl)) = logical(n) {
        let mut a = vec![];
        let mut b = vec![];
        let mut q = p.clone();
        if !parse_value(ltr, &mut q, &mut a) || !parse_value(rtl, p, &mut b) {
            return false;
        }
        out.extend(a.into_iter().zip(b).map(|x| Decl::ByDirection(Rc::new(x))));
        return true;
    }
    if let Some(w) = p.clone().ident().and_then(wide_kw) {
        p.ident();
        if n == "all" {
            for (name, id) in LONGHANDS {
                if !matches!(*name, "direction" | "unicode-bidi") {
                    out.push(Decl::Wide(*id, w));
                }
            }
            return true;
        }
        let ids = longhands_of(n);
        out.extend(ids.iter().map(|i| Decl::Wide(*i, w)));
        return !ids.is_empty();
    }
    if let Some(id) = NAMES.with(|m| m.get(n).copied()) {
        return match id.parse(p) {
            Some(d) => {
                out.push(d);
                true
            }
            None => false,
        };
    }
    shorthand(n, p, out).is_some()
}

fn init(id: PropId) -> Decl {
    Decl::Wide(id, Wide::Initial)
}
fn dir2(out: &mut Vec<Decl>, l: impl Fn(bool) -> Decl, r: impl Fn(bool) -> Decl) {
    // l/r build the start/end declaration for the physical left (true) or right (false) side.
    out.push(Decl::ByDirection(Rc::new((l(true), l(false)))));
    out.push(Decl::ByDirection(Rc::new((r(false), r(true)))));
}

fn shorthand(n: &str, p: &mut P, out: &mut Vec<Decl>) -> Option<()> {
    use Decl as D;
    use PropId as I;
    macro_rules! four {
        ($f:expr, $a:ident $b:ident $c:ident $d:ident) => {{
            let [a, b, c, d] = sides(p, $f)?;
            out.extend([D::$a(a), D::$b(b), D::$c(c), D::$d(d)]);
        }};
    }
    macro_rules! two {
        ($f:expr) => {{
            let a = ($f)(p)?;
            let b = if p.done() { a.clone() } else { ($f)(p)? };
            (a, b)
        }};
    }
    macro_rules! inline2 {
        ($f:expr, $l:ident $r:ident) => {{
            let (a, b) = two!($f);
            dir2(out, |x| if x { D::$l(a.clone()) } else { D::$r(a.clone()) }, |x| if x { D::$l(b.clone()) } else { D::$r(b.clone()) });
        }};
    }
    match n {
        "margin" => four!(auto_lp, MarginTop MarginRight MarginBottom MarginLeft),
        "padding" => four!(parse_lp_nonneg, PaddingTop PaddingRight PaddingBottom PaddingLeft),
        "inset" => four!(auto_lp, Top Right Bottom Left),
        "border-width" => four!(line_width, BorderTopWidth BorderRightWidth BorderBottomWidth BorderLeftWidth),
        "border-style" => four!(BorderStyle::parse, BorderTopStyle BorderRightStyle BorderBottomStyle BorderLeftStyle),
        "border-color" => four!(parse_color, BorderTopColor BorderRightColor BorderBottomColor BorderLeftColor),
        "margin-block" => {
            let (a, b) = two!(auto_lp);
            out.extend([D::MarginTop(a), D::MarginBottom(b)]);
        }
        "padding-block" => {
            let (a, b) = two!(parse_lp_nonneg);
            out.extend([D::PaddingTop(a), D::PaddingBottom(b)]);
        }
        "inset-block" => {
            let (a, b) = two!(auto_lp);
            out.extend([D::Top(a), D::Bottom(b)]);
        }
        "border-block-width" => {
            let (a, b) = two!(line_width);
            out.extend([D::BorderTopWidth(a), D::BorderBottomWidth(b)]);
        }
        "border-block-style" => {
            let (a, b) = two!(BorderStyle::parse);
            out.extend([D::BorderTopStyle(a), D::BorderBottomStyle(b)]);
        }
        "border-block-color" => {
            let (a, b) = two!(parse_color);
            out.extend([D::BorderTopColor(a), D::BorderBottomColor(b)]);
        }
        "margin-inline" => inline2!(auto_lp, MarginLeft MarginRight),
        "padding-inline" => inline2!(parse_lp_nonneg, PaddingLeft PaddingRight),
        "inset-inline" => inline2!(auto_lp, Left Right),
        "border-inline-width" => inline2!(line_width, BorderLeftWidth BorderRightWidth),
        "border-inline-style" => inline2!(BorderStyle::parse, BorderLeftStyle BorderRightStyle),
        "border-inline-color" => inline2!(parse_color, BorderLeftColor BorderRightColor),
        "border-top" | "border-right" | "border-bottom" | "border-left" | "border" | "border-block" | "border-inline" | "outline" => {
            let outline = n == "outline";
            let (mut w, mut s, mut c, mut os) = (None, None, None, None);
            let mut cnt = 0;
            while !p.done() {
                cnt += 1;
                if w.is_none() {
                    w = line_width(p);
                    if w.is_some() {
                        continue;
                    }
                }
                if outline && os.is_none() {
                    os = p.try_(outline_style);
                    if os.is_some() {
                        continue;
                    }
                } else if !outline && s.is_none() {
                    s = BorderStyle::parse(p);
                    if s.is_some() {
                        continue;
                    }
                }
                if c.is_none() {
                    c = Some(if outline && p.kw("invert") { Color::Current } else { parse_color(p)? });
                    continue;
                }
                return None;
            }
            if cnt == 0 {
                return None;
            }
            let w = w.unwrap_or(LineWidth(Len::px(3.0)));
            let c = c.unwrap_or(Color::Current);
            if outline {
                out.extend([D::OutlineWidth(w), D::OutlineStyleP(os.unwrap_or(OutlineStyle(BorderStyle::None, false))), D::OutlineColor(c)]);
                return Some(());
            }
            let s = s.unwrap_or(BorderStyle::None);
            let all = n == "border";
            if all || n == "border-top" || n == "border-block" {
                out.extend([D::BorderTopWidth(w.clone()), D::BorderTopStyle(s), D::BorderTopColor(c)]);
            }
            if all || n == "border-right" || n == "border-inline" {
                out.extend([D::BorderRightWidth(w.clone()), D::BorderRightStyle(s), D::BorderRightColor(c)]);
            }
            if all || n == "border-bottom" || n == "border-block" {
                out.extend([D::BorderBottomWidth(w.clone()), D::BorderBottomStyle(s), D::BorderBottomColor(c)]);
            }
            if all || n == "border-left" || n == "border-inline" {
                out.extend([D::BorderLeftWidth(w), D::BorderLeftStyle(s), D::BorderLeftColor(c)]);
            }
        }
        "border-radius" => {
            let [a, b, c, d] = radii(p)?;
            out.extend([D::BorderTopLeftRadius(a), D::BorderTopRightRadius(b), D::BorderBottomRightRadius(c), D::BorderBottomLeftRadius(d)]);
        }
        "overflow" => {
            let (a, b) = two!(Overflow::parse);
            out.extend([D::OverflowX(a), D::OverflowY(b)]);
        }
        "flex" => {
            if p.kw("none") {
                out.extend([D::FlexGrow(0.0), D::FlexShrink(0.0), D::FlexBasis(Size::Auto)]);
                return Some(());
            }
            let (mut g, mut s, mut b) = (None, None, None);
            while !p.done() {
                if g.is_none() {
                    if let Some(x) = p.try_(|p| parse_number(p).filter(|v| *v >= 0.0)) {
                        g = Some(x);
                        s = p.try_(|p| parse_number(p).filter(|v| *v >= 0.0));
                        continue;
                    }
                }
                if b.is_some() {
                    return None;
                }
                b = Some(flex_basis(p)?);
            }
            if g.is_none() && b.is_none() {
                return None;
            }
            out.extend([
                D::FlexGrow(g.unwrap_or(1.0)),
                D::FlexShrink(s.unwrap_or(1.0)),
                D::FlexBasis(b.unwrap_or(Size::Lp(Len::ZERO))),
            ]);
        }
        "flex-flow" => {
            let (mut d, mut w) = (None, None);
            while !p.done() {
                if d.is_none() {
                    d = FlexDirection::parse(p);
                    if d.is_some() {
                        continue;
                    }
                }
                if w.is_some() {
                    return None;
                }
                w = Some(FlexWrap::parse(p)?);
            }
            out.extend([D::FlexDirectionP(d.unwrap_or(FlexDirection::Row)), D::FlexWrapP(w.unwrap_or(FlexWrap::Nowrap))]);
        }
        "gap" => {
            let (a, b) = two!(|p: &mut P| auto_or(p, "normal", parse_lp_nonneg));
            out.extend([D::RowGap(a), D::ColumnGap(b)]);
        }
        "place-content" | "place-items" | "place-self" => {
            let k = match n {
                "place-content" => AlKind::Content,
                "place-items" => AlKind::Items,
                _ => AlKind::SelfA,
            };
            let a = align(p, k, false)?;
            let mut b = if p.done() { a } else { align(p, k, true)? };
            if k == AlKind::Content && matches!(b.v, Al::Baseline | Al::LastBaseline) {
                b = Align { v: Al::Start, safe: false };
            }
            out.extend(match k {
                AlKind::Content => [D::AlignContent(a), D::JustifyContent(b)],
                AlKind::Items => [D::AlignItems(a), D::JustifyItems(b)],
                AlKind::SelfA => [D::AlignSelf(a), D::JustifySelf(b)],
            });
        }
        "grid-row" | "grid-column" | "grid-area" => {
            let mut v = vec![grid_line(p)?];
            while p.delim('/') {
                v.push(grid_line(p)?);
            }
            let max = if n == "grid-area" { 4 } else { 2 };
            if v.len() > max {
                return None;
            }
            let other = |i: usize| -> GridLine {
                match &v[i.min(v.len() - 1)] {
                    GridLine::Name(a) => GridLine::Name(*a),
                    _ => GridLine::Auto,
                }
            };
            match n {
                "grid-row" => {
                    let e = v.get(1).cloned().unwrap_or_else(|| other(0));
                    out.extend([D::GridRowStart(v[0].clone()), D::GridRowEnd(e)]);
                }
                "grid-column" => {
                    let e = v.get(1).cloned().unwrap_or_else(|| other(0));
                    out.extend([D::GridColumnStart(v[0].clone()), D::GridColumnEnd(e)]);
                }
                _ => {
                    let cs = v.get(1).cloned().unwrap_or_else(|| other(0));
                    let re = v.get(2).cloned().unwrap_or_else(|| other(0));
                    let ce = v.get(3).cloned().unwrap_or_else(|| match &cs {
                        GridLine::Name(a) => GridLine::Name(*a),
                        _ => GridLine::Auto,
                    });
                    out.extend([D::GridRowStart(v[0].clone()), D::GridColumnStart(cs), D::GridRowEnd(re), D::GridColumnEnd(ce)]);
                }
            }
        }
        "grid-template" | "grid" => {
            let grid = n == "grid";
            if grid {
                // `<rows> / [auto-flow && dense?] <auto-columns>?` and its transpose.
                let r = p.try_(|p| {
                    let flow = |p: &mut P| -> Option<bool> {
                        let (mut af, mut d) = (false, false);
                        loop {
                            if !af && p.kw("auto-flow") {
                                af = true;
                            } else if !d && p.kw("dense") {
                                d = true;
                            } else {
                                break;
                            }
                        }
                        af.then_some(d)
                    };
                    if let Some(d) = p.try_(flow) {
                        let ar = if p.peek() == Some(&Tok::Delim('/')) { None } else { Some(auto_tracks(p)?) };
                        p.delim('/').then_some(())?;
                        let cols = track_list(p)?;
                        return Some(vec![
                            init(I::GridTemplateRows),
                            D::GridTemplateColumns(cols),
                            init(I::GridTemplateAreas),
                            ar.map_or(init(I::GridAutoRows), D::GridAutoRows),
                            init(I::GridAutoColumns),
                            D::GridAutoFlow(GridFlow { column: false, dense: d }),
                        ]);
                    }
                    let rows = track_list(p)?;
                    p.delim('/').then_some(())?;
                    let d = flow(p)?;
                    let ac = if p.done() { None } else { Some(auto_tracks(p)?) };
                    Some(vec![
                        D::GridTemplateRows(rows),
                        init(I::GridTemplateColumns),
                        init(I::GridTemplateAreas),
                        init(I::GridAutoRows),
                        ac.map_or(init(I::GridAutoColumns), D::GridAutoColumns),
                        D::GridAutoFlow(GridFlow { column: true, dense: d }),
                    ])
                });
                if let Some(v) = r {
                    out.extend(v);
                    return Some(());
                }
                out.extend([init(I::GridAutoRows), init(I::GridAutoColumns), init(I::GridAutoFlow)]);
            }
            if p.kw("none") {
                out.extend([init(I::GridTemplateRows), init(I::GridTemplateColumns), init(I::GridTemplateAreas)]);
                return Some(());
            }
            if p.t[p.i..].iter().any(|t| matches!(t.t, Tok::Str(_))) {
                let mut items = vec![];
                let mut a = Areas::default();
                while !p.done() && p.peek() != Some(&Tok::Delim('/')) {
                    if p.peek() == Some(&Tok::OpenSq) {
                        items.push(TrackItem::Names(line_names(p)?));
                    }
                    let Some(Tok::Str(s)) = p.peek() else {
                        if p.done() || p.peek() == Some(&Tok::Delim('/')) {
                            break;
                        }
                        return None;
                    };
                    p.i += 1;
                    a.rows.push(area_row(s)?);
                    let t = match p.peek() {
                        None | Some(Tok::Str(_) | Tok::OpenSq | Tok::Delim('/')) => Track::AUTO,
                        _ => track(p)?,
                    };
                    items.push(TrackItem::Track(t));
                }
                a.cols = a.rows.first()?.len();
                if !areas_ok(&a) {
                    return None;
                }
                let cols = if p.delim('/') { track_list(p)? } else { Rc::default() };
                out.extend([
                    D::GridTemplateRows(Rc::new(TrackList { items })),
                    D::GridTemplateColumns(cols),
                    D::GridTemplateAreas(Rc::new(a)),
                ]);
                return Some(());
            }
            let rows = track_list(p)?;
            p.delim('/').then_some(())?;
            let cols = track_list(p)?;
            out.extend([D::GridTemplateRows(rows), D::GridTemplateColumns(cols), init(I::GridTemplateAreas)]);
        }
        "columns" => {
            let (mut w, mut c) = (None, None);
            while !p.done() {
                if p.kw("auto") {
                    continue;
                }
                if let Some(i) = p.try_(|p| p.integer().filter(|i| *i > 0)) {
                    c = Some(i as u32);
                } else {
                    w = Some(PxLen(parse_length_nonneg(p)?));
                }
            }
            out.extend([D::ColumnWidth(w), D::ColumnCount(c)]);
        }
        "list-style" => {
            let (mut ty, mut pos, mut im) = (None, None, None);
            let mut none = 0;
            while !p.done() {
                if p.kw("none") {
                    none += 1;
                } else if pos.is_none() && matches!(p.peek(), Some(Tok::Ident(s)) if ListPosition::from_kw(s).is_some()) {
                    pos = ListPosition::parse(p);
                } else if let (true, Some(i)) = (im.is_none(), image(p)) {
                    im = Some(i);
                } else if ty.is_none() {
                    ty = Some(list_type(p)?);
                } else {
                    return None;
                }
            }
            if none > 0 && ty.is_none() {
                ty = Some(ListType::Kw(ListKw::None));
            }
            out.extend([
                D::ListStyleType(ty.unwrap_or(ListType::Kw(ListKw::Disc))),
                D::ListStylePosition(pos.unwrap_or(ListPosition::Outside)),
                D::ListStyleImage(im.unwrap_or(Image::None)),
            ]);
        }
        "text-decoration" => {
            let (mut l, mut s, mut c, mut th) = (None, None, None, None);
            while !p.done() {
                if l.is_none() {
                    l = p.try_(deco_line);
                    if l.is_some() {
                        continue;
                    }
                }
                if s.is_none() {
                    s = DecoStyle::parse(p);
                    if s.is_some() {
                        continue;
                    }
                }
                if th.is_none() {
                    th = if p.kw("auto") || p.kw("from-font") { Some(None) } else { parse_lp(p).map(Some) };
                    if th.is_some() {
                        continue;
                    }
                }
                if c.is_some() {
                    return None;
                }
                c = Some(parse_color(p)?);
            }
            out.extend([
                D::TextDecorationLine(l.unwrap_or(0)),
                D::TextDecorationStyle(s.unwrap_or(DecoStyle::Solid)),
                D::TextDecorationColor(c.unwrap_or(Color::Current)),
                D::TextDecorationThickness(th.unwrap_or(None)),
            ]);
        }
        "white-space" => {
            let (c, w) = match &*p.ident()?.to_ascii_lowercase() {
                "normal" => (WsCollapse::Collapse, TextWrap::Wrap),
                "nowrap" => (WsCollapse::Collapse, TextWrap::Nowrap),
                "pre" => (WsCollapse::Preserve, TextWrap::Nowrap),
                "pre-wrap" => (WsCollapse::Preserve, TextWrap::Wrap),
                "pre-line" => (WsCollapse::PreserveBreaks, TextWrap::Wrap),
                "break-spaces" => (WsCollapse::BreakSpaces, TextWrap::Wrap),
                s => {
                    let mut c = WsCollapse::from_kw(s);
                    let mut w = TextWrap::from_kw(s);
                    if c.is_none() && w.is_none() {
                        return None;
                    }
                    if let Some(s) = p.ident() {
                        if c.is_none() {
                            c = Some(WsCollapse::from_kw(s)?);
                        } else {
                            w = Some(TextWrap::from_kw(s)?);
                        }
                    }
                    (c.unwrap_or(WsCollapse::Collapse), w.unwrap_or(TextWrap::Wrap))
                }
            };
            out.extend([D::WhiteSpaceCollapse(c), D::TextWrapMode(w)]);
        }
        "text-wrap" => {
            let mut w = TextWrap::parse(p)?;
            if let Some(x) = TextWrap::parse(p) {
                if x == TextWrap::Nowrap {
                    w = x;
                }
            }
            out.push(D::TextWrapMode(w));
        }
        "background-position" => {
            let v = list(p, position)?;
            out.push(D::BackgroundPositionX(v.iter().map(|x| x.0.clone()).collect()));
            out.push(D::BackgroundPositionY(v.iter().map(|x| x.1.clone()).collect()));
        }
        "background" => {
            let layers = p.split_commas();
            let cnt = layers.len();
            let mut color = None;
            let (mut im, mut px, mut py, mut sz, mut rp, mut at, mut og, mut cl) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
            for (i, mut q) in layers.into_iter().enumerate() {
                let (mut a, mut b, mut c, mut d, mut e) = (None, None, None, None, None);
                let mut boxes = vec![];
                if q.done() {
                    return None;
                }
                while !q.done() {
                    if a.is_none() {
                        a = image(&mut q);
                        if a.is_some() {
                            continue;
                        }
                    }
                    if d.is_none() {
                        d = q.try_(bg_repeat);
                        if d.is_some() {
                            continue;
                        }
                    }
                    if e.is_none() {
                        e = Attachment::parse(&mut q);
                        if e.is_some() {
                            continue;
                        }
                    }
                    if boxes.len() < 2 {
                        if let Some(x) = BgBox::parse(&mut q) {
                            boxes.push(x);
                            continue;
                        }
                    }
                    if b.is_none() {
                        b = q.try_(position);
                        if b.is_some() {
                            if q.delim('/') {
                                c = Some(bg_size(&mut q)?);
                            }
                            continue;
                        }
                    }
                    if color.is_none() && i == cnt - 1 {
                        color = Some(parse_color(&mut q)?);
                        continue;
                    }
                    return None;
                }
                im.push(a.unwrap_or(Image::None));
                let b = b.unwrap_or((Len::Pct(0.0), Len::Pct(0.0)));
                px.push(b.0);
                py.push(b.1);
                sz.push(c.unwrap_or(BgSize::Size(None, None)));
                rp.push(d.unwrap_or((Repeat::Repeat, Repeat::Repeat)));
                at.push(e.unwrap_or(Attachment::Scroll));
                og.push(boxes.first().copied().filter(|b| *b != BgBox::Text).unwrap_or(BgBox::PaddingBox));
                cl.push(boxes.last().copied().unwrap_or(BgBox::BorderBox));
            }
            out.extend([
                D::BackgroundImage(im.into()),
                D::BackgroundPositionX(px.into()),
                D::BackgroundPositionY(py.into()),
                D::BackgroundSize(sz.into()),
                D::BackgroundRepeat(rp.into()),
                D::BackgroundAttachment(at.into()),
                D::BackgroundOrigin(og.into()),
                D::BackgroundClip(cl.into()),
                D::BackgroundColor(color.unwrap_or(Color::Rgba(Rgba::TRANSPARENT))),
            ]);
        }
        "mask-position" => {
            let v = list(p, position)?;
            out.push(D::MaskPositionX(v.iter().map(|x| x.0.clone()).collect()));
            out.push(D::MaskPositionY(v.iter().map(|x| x.1.clone()).collect()));
        }
        "mask" => {
            let (mut im, mut px, mut py, mut sz, mut rp, mut op, mut og, mut cl) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
            for mut q in p.split_commas() {
                let (mut a, mut b, mut c, mut d, mut e) = (None, None, None, None, None);
                let mut boxes = vec![];
                if q.done() {
                    return None;
                }
                while !q.done() {
                    if a.is_none() {
                        a = image(&mut q);
                        if a.is_some() {
                            continue;
                        }
                    }
                    if d.is_none() {
                        d = q.try_(bg_repeat);
                        if d.is_some() {
                            continue;
                        }
                    }
                    if e.is_none() {
                        e = MaskOp::parse(&mut q);
                        if e.is_some() {
                            continue;
                        }
                    }
                    if boxes.len() < 2 {
                        if let Some(x) = q.try_(mask_box) {
                            boxes.push(x);
                            continue;
                        }
                        if q.kw("no-clip") {
                            boxes.push(BgBox::Text);
                            continue;
                        }
                    }
                    if q.kw("alpha") || q.kw("luminance") || q.kw("match-source") {
                        continue;
                    }
                    if b.is_none() {
                        b = q.try_(position);
                        if b.is_some() {
                            if q.delim('/') {
                                c = Some(bg_size(&mut q)?);
                            }
                            continue;
                        }
                    }
                    return None;
                }
                im.push(a.unwrap_or(Image::None));
                let b = b.unwrap_or((Len::Pct(0.0), Len::Pct(0.0)));
                px.push(b.0);
                py.push(b.1);
                sz.push(c.unwrap_or(BgSize::Size(None, None)));
                rp.push(d.unwrap_or((Repeat::Repeat, Repeat::Repeat)));
                op.push(e.unwrap_or(MaskOp::Add));
                og.push(boxes.iter().copied().find(|b| *b != BgBox::Text).unwrap_or(BgBox::BorderBox));
                cl.push(boxes.last().copied().unwrap_or(BgBox::BorderBox));
            }
            out.extend([
                D::MaskImage(im.into()),
                D::MaskPositionX(px.into()),
                D::MaskPositionY(py.into()),
                D::MaskSize(sz.into()),
                D::MaskRepeat(rp.into()),
                D::MaskOrigin(og.into()),
                D::MaskClip(cl.into()),
                D::MaskComposite(op.into()),
            ]);
        }
        "clip-path" => {
            let mut b = p.try_(ShapeBox::parse);
            if p.done() && b.is_some() {
                out.extend([D::ClipPathP(ClipPath::Inset(Rc::new(std::array::from_fn(|_| Len::ZERO)), Rc::new(std::array::from_fn(|_| (Len::Pct(-1.0), Len::ZERO))))), D::ClipPathBox(b?)]);
                return Some(());
            }
            let c = clip_path(p)?;
            if b.is_none() {
                b = p.try_(ShapeBox::parse);
            }
            if b.is_some() && matches!(c, ClipPath::None | ClipPath::Url(_)) {
                return None;
            }
            out.extend([D::ClipPathP(c), D::ClipPathBox(b.unwrap_or(ShapeBox::BorderBox))]);
        }
        "font-variant" => {
            let (mut c, mut l) = (Caps::Normal, Ligatures::Normal);
            if p.kw("none") {
                l = Ligatures::None;
            } else {
                while let Some(s) = p.ident() {
                    match Caps::from_kw(s) {
                        Some(x) => c = x,
                        None => match Ligatures::from_kw(s) {
                            Some(x) => l = x,
                            None if s.starts_with("petite") || s.ends_with("nums") || s.ends_with("fractions") || s.ends_with("ligatures") || matches!(s, "all-petite-caps" | "unicase" | "titling-caps" | "ordinal" | "slashed-zero" | "ruby" | "contextual" | "no-contextual" | "full-width" | "proportional-width" | "traditional" | "simplified" | "jis78" | "jis83" | "jis90" | "jis04" | "sub" | "super") => {}
                            None => return None,
                        },
                    }
                }
            }
            out.extend([D::FontCaps(c), D::FontLigatures(l)]);
        }
        "font-synthesis" => {
            let mut on = [Synth::None; 4];
            if !p.kw("none") {
                while let Some(s) = p.ident() {
                    let i = ["weight", "style", "small-caps", "position"].iter().position(|k| s.eq_ignore_ascii_case(k))?;
                    if on[i] == Synth::Auto {
                        return None;
                    }
                    on[i] = Synth::Auto;
                }
                if on == [Synth::None; 4] {
                    return None;
                }
            }
            out.extend([D::FontSynthesisWeight(on[0]), D::FontSynthesisStyle(on[1])]);
        }
        "font" => {
            if let Some(s) = p.clone().ident() {
                if matches!(&*s.to_ascii_lowercase(), "caption" | "icon" | "menu" | "message-box" | "small-caption" | "status-bar") {
                    p.ident();
                    out.extend([
                        D::FontStyleP(FontStyle::Normal), D::FontCaps(Caps::Normal), D::FontLigatures(Ligatures::Normal), D::FontKerning(Kerning::Auto),
                        D::FontWeight(WeightSpec::Abs(400)), D::FontStretch(100), D::FontSize(FontSizeSpec::Len(Len::px(12.0))),
                        D::LineHeightP(LineHeightSpec::Normal), D::FontFamily(Rc::new([Family::Generic(Generic::SystemUi)])),
                    ]);
                    return Some(());
                }
            }
            let (mut st, mut v, mut w, mut sc) = (None, None, None, None);
            let mut normals = 0;
            loop {
                if p.kw("normal") {
                    normals += 1;
                    continue;
                }
                if st.is_none() {
                    st = p.try_(font_style);
                    if st.is_some() {
                        continue;
                    }
                }
                if v.is_none() && p.kw("small-caps") {
                    v = Some(Caps::SmallCaps);
                    continue;
                }
                if w.is_none() {
                    w = p.try_(font_weight);
                    if w.is_some() {
                        continue;
                    }
                }
                if sc.is_none() && matches!(p.peek(), Some(Tok::Ident(_))) {
                    sc = p.try_(font_stretch);
                    if sc.is_some() {
                        continue;
                    }
                }
                break;
            }
            if normals + st.is_some() as i32 + v.is_some() as i32 + w.is_some() as i32 + sc.is_some() as i32 > 4 {
                return None;
            }
            let size = font_size(p)?;
            let lh = if p.delim('/') { line_height(p)? } else { LineHeightSpec::Normal };
            let fam = font_family(p)?;
            out.extend([
                D::FontStyleP(st.unwrap_or(FontStyle::Normal)),
                D::FontCaps(v.unwrap_or(Caps::Normal)),
                D::FontLigatures(Ligatures::Normal),
                D::FontKerning(Kerning::Auto),
                D::FontWeight(w.unwrap_or(WeightSpec::Abs(400))),
                D::FontStretch(sc.unwrap_or(100)),
                D::FontSize(size),
                D::LineHeightP(lh),
                D::FontFamily(fam),
            ]);
        }
        _ => return None,
    }
    Some(())
}
