//! The cascade: rule indexing, matching, inheritance and computed values.
use crate::atom::{t, Atom, FxMap};
use crate::css::media::MediaEnv;
use crate::css::props::*;
use crate::css::selector::*;
use crate::css::sheet::*;
use crate::css::values::{Len, LenCtx, Lp, Unit};
use crate::dom::*;
use crate::text::FontCx;
use std::rc::Rc;

pub mod damage;
pub mod hints;
use damage::*;

const UA_CSS: &str = include_str!("ua.css");
const QUIRKS_CSS: &str = include_str!("quirks.css");

struct RuleRef {
    selectors: Rc<[Selector]>,
    index: u32,
    decls: Rc<DeclBlock>,
    /// Cascade layer rank within the origin; unlayered rules rank highest.
    layer: u32,
    ua: bool,
    order: u32,
    /// What the ancestors must have for the selector to match.
    need: Bloom,
}
impl RuleRef {
    fn sel(&self) -> &Selector {
        &self.selectors[self.index as usize]
    }
    /// Precedence: origin, layer, specificity.
    fn rank(&self) -> u64 {
        ((!self.ua as u64) << 63) | ((self.layer.min(0x3fff_ffff) as u64) << 32) | self.sel().spec as u64
    }
}

#[derive(Default)]
struct Buckets {
    id: FxMap<Atom, Vec<u32>>,
    class: FxMap<Atom, Vec<u32>>,
    tag: FxMap<Atom, Vec<u32>>,
    other: Vec<u32>,
}

/// All active rules, indexed by the most selective part of their subject compound.
pub struct Stylist {
    rules: Vec<RuleRef>,
    main: Buckets,
    pseudo: FxMap<PseudoEl, Buckets>,
    pub env: MediaEnv,
    pub fonts: Vec<FontFace>,
    keyframes: FxMap<Atom, Rc<DeclBlock>>,
    /// The sheets use :hover/:active/:focus, so interaction changes need a restyle.
    pub dynamic: bool,
    pub reach: Rc<Reach>,
}

#[derive(Default)]
struct Layers {
    names: Vec<Vec<Atom>>,
}
impl Layers {
    fn register(&mut self, n: &[Atom]) {
        for i in 1..=n.len() {
            if !self.names.iter().any(|x| x == &n[..i]) {
                // A sublayer sorts before its parent's own rules and after earlier siblings.
                let at = if i == 1 {
                    self.names.len()
                } else {
                    self.names.iter().position(|x| x == &n[..i - 1]).unwrap_or(self.names.len())
                };
                self.names.insert(at, n[..i].to_vec());
            }
        }
    }
    fn rank(&self, n: &[Atom]) -> u32 {
        self.names.iter().position(|x| x == n).map_or(u32::MAX, |i| i as u32)
    }
}

/// Resolves `@import`ed sheets by URL.
pub type ImportFn<'a> = dyn Fn(&str) -> Option<Rc<Sheet>> + 'a;

thread_local! {
    static UA: Rc<Sheet> = Rc::new(parse_sheet(UA_CSS, None));
    static UA_SCRIPT: Rc<Sheet> = Rc::new(parse_sheet("noscript{display:none!important}", None));
    static UA_QUIRKS: Rc<Sheet> = Rc::new(parse_sheet(QUIRKS_CSS, None));
}

impl Stylist {
    pub fn new(sheets: &[Rc<Sheet>], env: MediaEnv, quirks: bool, scripting: bool, import: &ImportFn) -> Stylist {
        let mut s = Stylist {
            rules: vec![],
            main: Default::default(),
            pseudo: Default::default(),
            env,
            fonts: vec![],
            keyframes: Default::default(),
            dynamic: false,
            reach: Default::default(),
        };
        let mut layers = Layers::default();
        let ua = UA.with(|u| u.clone());
        s.add(&ua.rules, true, &[], &mut layers, &mut vec![], import);
        if scripting {
            let q = UA_SCRIPT.with(|u| u.clone());
            s.add(&q.rules, true, &[], &mut layers, &mut vec![], import);
        }
        if quirks {
            let q = UA_QUIRKS.with(|u| u.clone());
            s.add(&q.rules, true, &[], &mut layers, &mut vec![], import);
        }
        let mut pending: Vec<(usize, Vec<Atom>)> = vec![];
        for sh in sheets {
            s.add(&sh.rules, false, &[], &mut layers, &mut pending, import);
        }
        for (i, name) in pending {
            s.rules[i].layer = layers.rank(&name);
        }
        for i in 0..s.rules.len() {
            s.index(i as u32);
        }
        s.reach = Rc::new(Reach::of(&s.rules));
        s
    }

    fn add(&mut self, rules: &[Rule], ua: bool, layer: &[Atom], layers: &mut Layers, pending: &mut Vec<(usize, Vec<Atom>)>, import: &ImportFn) {
        for r in rules {
            match r {
                Rule::Style(r) => {
                    for i in 0..r.selectors.len() {
                        if !layer.is_empty() {
                            pending.push((self.rules.len(), layer.to_vec()));
                        }
                        self.rules.push(RuleRef {
                            selectors: r.selectors.clone(),
                            index: i as u32,
                            decls: r.decls.clone(),
                            layer: u32::MAX,
                            ua,
                            need: Bloom::needed(&r.selectors[i]),
                            order: self.rules.len() as u32,
                        });
                    }
                }
                Rule::Media(q, inner) => {
                    if media_matches(q, &self.env) {
                        self.add(inner, ua, layer, layers, pending, import);
                    }
                }
                Rule::Layer(n, inner) => {
                    let full = [layer, n].concat();
                    layers.register(&full);
                    self.add(inner, ua, &full, layers, pending, import);
                }
                Rule::LayerOrder(v) => {
                    for n in v {
                        layers.register(&[layer, n].concat());
                    }
                }
                Rule::Import { url, media, layer: l } => {
                    if !media_matches(media, &self.env) {
                        continue;
                    }
                    let full = match l {
                        Some(l) => {
                            let f = [layer, l].concat();
                            layers.register(&f);
                            f
                        }
                        None => layer.to_vec(),
                    };
                    if let Some(sh) = import(url) {
                        self.add(&sh.rules, ua, &full, layers, pending, import);
                    }
                }
                Rule::FontFace(f) => self.fonts.push(f.clone()),
                Rule::Keyframes(n, d) => {
                    self.keyframes.insert(*n, d.clone());
                }
            }
        }
    }

    fn index(&mut self, i: u32) {
        let r = &self.rules[i as usize];
        let sel = &r.selectors[r.index as usize];
        fn dynamic(s: &Selector) -> bool {
            s.parts.iter().any(|p| {
                p.1.iter().any(|c| match c {
                    Comp::Pc(Pc::Hover | Pc::Active | Pc::Focus | Pc::FocusVisible | Pc::FocusWithin) => true,
                    Comp::Is(l) | Comp::Where(l) | Comp::Not(l) => l.iter().any(dynamic),
                    Comp::Has(l) => l.iter().any(|x| dynamic(&x.1)),
                    _ => false,
                })
            })
        }
        if !r.ua && dynamic(sel) {
            self.dynamic = true;
        }
        let (mut id, mut class, mut tag) = (None, None, None);
        for c in &sel.parts[0].1 {
            match c {
                Comp::Id(a) => id = Some(*a),
                Comp::Class(a) => class = Some(*a),
                Comp::Tag(l, o) if l == o => tag = Some(*l),
                _ => {}
            }
        }
        let b = match sel.pseudo {
            None => &mut self.main,
            Some(PseudoEl::Unknown) => return,
            Some(p) => self.pseudo.entry(p).or_default(),
        };
        if let Some(a) = id {
            b.id.entry(a).or_default().push(i);
        } else if let Some(a) = class {
            b.class.entry(a).or_default().push(i);
        } else if let Some(a) = tag {
            b.tag.entry(a).or_default().push(i);
        } else {
            b.other.push(i);
        }
    }

    pub fn has_pseudo(&self, p: PseudoEl) -> bool {
        self.pseudo.contains_key(&p)
    }

    /// Matching rules for `n`, lowest precedence first (ignoring importance).
    fn collect(&self, b: &Buckets, m: &MatchCtx, n: NodeId, out: &mut Vec<(u64, u32)>) {
        let e = m.doc.elem(n).unwrap();
        let mut up = None;
        let mut run = |v: &[u32]| {
            for &i in v {
                let r = &self.rules[i as usize];
                if (r.need.is_empty() || up.get_or_insert_with(|| m.up(n)).has(&r.need)) && m.matches(r.sel(), n) {
                    out.push((r.rank(), r.order));
                }
            }
        };
        if !e.id.is_empty() {
            if let Some(v) = b.id.get(&e.id) {
                run(v);
            }
        }
        for (i, c) in e.classes.iter().enumerate() {
            if !e.classes[..i].contains(c) {
                if let Some(v) = b.class.get(c) {
                    run(v);
                }
            }
        }
        if let Some(v) = b.tag.get(&e.name) {
            run(v);
        }
        run(&b.other);
        out.sort_unstable();
    }
}

/// Font-relative inputs that do not depend on the element.
#[derive(Clone, Copy)]
pub struct RootMetrics {
    pub rem: f32,
    pub rlh: f32,
}

#[derive(PartialEq, Eq, Hash)]
struct CacheKey {
    /// What the style can depend on: the inherited groups of the parent and whether it makes its
    /// children into items; the whole parent when some declaration asks for more.
    parent: [usize; 5],
    blocks: Vec<(*const DeclBlock, bool)>,
}

/// Computes styles for a document. Keeps a matched-declarations cache: elements that match the same
/// rules under the same parent style share one `Rc<Style>`.
pub struct Styler<'a> {
    pub stylist: &'a Stylist,
    pub m: MatchCtx<'a>,
    pub fonts: &'a FontCx,
    pub root: RootMetrics,
    base: Option<url::Url>,
    cache: FxMap<CacheKey, Rc<Style>>,
    /// Keeps cached parents alive so their addresses stay unique.
    keep: Vec<Rc<Style>>,
    inline: FxMap<NodeId, Rc<DeclBlock>>,
    hint_cache: FxMap<Vec<u64>, Rc<DeclBlock>>,
    /// Blocks with declarations that may read any property of the parent.
    nosy: FxMap<(*const DeclBlock, bool), bool>,
    pub cache_hits: usize,
    pub computed: usize,
    /// Styles of the last layout that still hold.
    memo: Option<Memo>,
}

impl<'a> Styler<'a> {
    pub fn new(stylist: &'a Stylist, doc: &'a Document, state: Interaction, fonts: &'a FontCx, base: Option<url::Url>) -> Self {
        Styler {
            stylist,
            m: MatchCtx::new(doc, state),
            fonts,
            root: RootMetrics { rem: 16.0, rlh: 18.0 },
            base,
            cache: Default::default(),
            keep: vec![],
            inline: Default::default(),
            hint_cache: Default::default(),
            nosy: Default::default(),
            cache_hits: 0,
            computed: 0,
            memo: None,
        }
    }
    /// Start from the styles of the last layout; `take_memo` gives them back with the new ones.
    pub fn with_memo(mut self, mut memo: Memo) -> Self {
        if memo.on {
            memo.now += 1;
            self.m.track = Some(Tracker::new(std::mem::take(&mut memo.track)));
            self.memo = Some(memo);
        }
        self
    }
    pub fn take_memo(&mut self) -> Memo {
        let Some(mut m) = self.memo.take() else { return Memo::default() };
        m.track = self.m.track.take().map(|t| t.t.into_inner()).unwrap_or_default();
        m.sweep();
        m
    }
    /// The part of `parent` that a style is made from.
    fn part(parent: &Rc<Style>, nosy: bool) -> [usize; 5] {
        if nosy {
            return [Rc::as_ptr(parent) as usize, 0, 0, 0, 2];
        }
        let item = matches!(parent.bx.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
        [Rc::as_ptr(&parent.font) as usize, Rc::as_ptr(&parent.text) as usize, Rc::as_ptr(&parent.svg) as usize, parent.vars.as_ref().map_or(0, |v| Rc::as_ptr(v) as *const u8 as usize), item as usize]
    }

    fn precedence(&self, l: &[u32]) -> Vec<(u64, u32)> {
        l.iter().map(|&i| (self.stylist.rules[i as usize].rank(), i)).collect()
    }
    fn entry(&self, matched: &[(u64, u32)], hints: Option<Rc<DeclBlock>>, inline: Option<Rc<DeclBlock>>, parent: &Rc<Style>, style: Option<Rc<Style>>, nosy: bool, seen: u32) -> Entry {
        Entry { matched: matched.iter().map(|m| m.1).collect(), hints, inline, nosy, from: Self::part(parent, nosy), parent: parent.clone(), style, seen }
    }

    /// Take `rem` and `rlh` from the style of the root element.
    pub fn units(&mut self, s: &Style) {
        self.root.rem = s.font.size;
        self.root.rlh = line_height_px(&s.font, &self.fonts.metrics(&s.font));
    }

    pub fn style_element(&mut self, n: NodeId, parent: &Rc<Style>) -> Rc<Style> {
        let doc = self.m.doc;
        let is_root = doc.node(n).parent == NodeId::DOC;
        if let Some(mut memo) = self.memo.take() {
            let root = (self.root.rem, self.root.rlh);
            if !is_root && memo.root != root {
                // Everything may be measured in units of the root.
                memo.root = root;
                memo.map.clear();
                memo.pseudo.clear();
            }
            let now = memo.now;
            let mut found = None;
            if let Some(e) = memo.map.get_mut(&n) {
                e.seen = now;
                if e.from == Self::part(parent, e.nosy) {
                    found = e.style.clone();
                } else {
                    let matched = self.precedence(&e.matched);
                    let (s, nosy) = self.compute(&matched, e.hints.clone(), e.inline.clone(), parent, is_root);
                    e.nosy = nosy;
                    e.from = Self::part(parent, nosy);
                    e.parent = parent.clone();
                    e.style = Some(s.clone());
                    found = Some(s);
                }
            }
            self.memo = Some(memo);
            if let Some(s) = found {
                return s;
            }
        }
        let e = doc.elem(n).unwrap();
        let mut matched = vec![];
        self.stylist.collect(&self.stylist.main, &self.m, n, &mut matched);
        let hints = hints::presentational(doc, n, e, self.base.as_ref()).map(|(key, b)| {
            let b = Rc::new(b);
            self.hint_cache.entry(key).or_insert(b).clone()
        });
        let inline = e.attr(t::style).filter(|s| !s.is_empty()).map(|s| {
            let b = Rc::new(parse_inline(s, self.base.clone()));
            self.inline.insert(n, b.clone());
            b
        });
        let (s, nosy) = self.compute(&matched, hints.clone(), inline.clone(), parent, is_root);
        if let Some(mut memo) = self.memo.take() {
            let e = self.entry(&matched, hints, inline, parent, Some(s.clone()), nosy, memo.now);
            memo.map.insert(n, e);
            self.memo = Some(memo);
        }
        s
    }

    pub fn style_pseudo(&mut self, n: NodeId, p: PseudoEl, parent: &Rc<Style>) -> Option<Rc<Style>> {
        let b = self.stylist.pseudo.get(&p)?;
        let old = self.memo.as_mut().and_then(|m| m.pseudo.get_mut(&n)).and_then(|v| v.iter().position(|e| e.0 == p).map(|i| v.swap_remove(i).1));
        let mut e = match old {
            Some(e) if e.style.is_none() || e.from == Self::part(parent, e.nosy) => e,
            old => {
                let matched = match old {
                    Some(e) => self.precedence(&e.matched),
                    None => {
                        let mut v = vec![];
                        self.stylist.collect(b, &self.m, n, &mut v);
                        v
                    }
                };
                let (s, nosy) = if matched.is_empty() { (None, false) } else { let (s, k) = self.compute(&matched, None, None, parent, false); (Some(s), k) };
                self.entry(&matched, None, None, parent, s, nosy, 0)
            }
        };
        let s = e.style.clone();
        if let Some(m) = &mut self.memo {
            e.seen = m.now;
            m.pseudo.entry(n).or_default().push((p, e));
        }
        s
    }

    pub fn has_first_letter(&mut self, n: NodeId) -> bool {
        let Some(b) = self.stylist.pseudo.get(&PseudoEl::FirstLetter) else { return false };
        let mut matched = vec![];
        self.stylist.collect(b, &self.m, n, &mut matched);
        !matched.is_empty()
    }

    pub fn base_url(&self) -> Option<url::Url> {
        self.base.clone()
    }

    /// A style for an anonymous box: inherited properties from `parent`, the rest initial.
    pub fn anonymous(parent: &Style, display: Display) -> Rc<Style> {
        let mut s = inherit_from(parent);
        Rc::make_mut(&mut s.bx).display = display;
        Rc::new(s)
    }

    fn compute(&mut self, matched: &[(u64, u32)], hints: Option<Rc<DeclBlock>>, inline: Option<Rc<DeclBlock>>, parent: &Rc<Style>, is_root: bool) -> (Rc<Style>, bool) {
        let rules = &self.stylist.rules;
        let ua_end = matched.iter().position(|m| !rules[m.1 as usize].ua).unwrap_or(matched.len());
        // Cascade order: UA, hints, author, inline | author !important (layers reversed), inline !important, UA !important.
        let mut blocks: Vec<(*const DeclBlock, bool)> = Vec::with_capacity(matched.len() + 3);
        let mut push = |b: &Rc<DeclBlock>, imp: bool| {
            if !(if imp { &b.important } else { &b.normal }).is_empty() {
                blocks.push((Rc::as_ptr(b), imp));
            }
        };
        let block = |m: &(u64, u32)| &rules[m.1 as usize].decls;
        for m in &matched[..ua_end] {
            push(block(m), false);
        }
        if let Some(h) = &hints {
            push(h, false);
        }
        for m in &matched[ua_end..] {
            push(block(m), false);
        }
        if let Some(i) = &inline {
            push(i, false);
        }
        let author = &matched[ua_end..];
        if author.iter().any(|m| !block(m).important.is_empty()) {
            let mut v: Vec<&(u64, u32)> = author.iter().filter(|m| !block(m).important.is_empty()).collect();
            v.sort_by_key(|m| (std::cmp::Reverse(rules[m.1 as usize].layer), m.0 as u32, m.1));
            for m in v {
                push(block(m), true);
            }
        }
        if let Some(i) = &inline {
            push(i, true);
        }
        for m in &matched[..ua_end] {
            push(block(m), true);
        }

        let nosy = blocks.iter().any(|b| {
            // SAFETY: as below.
            *self.nosy.entry(*b).or_insert_with(|| unsafe { if b.1 { &(*b.0).important } else { &(*b.0).normal } }.iter().any(|d| matches!(d, Decl::Var(_) | Decl::Wide(_, Wide::Inherit | Wide::Unset | Wide::Revert | Wide::RevertLayer)) || matches!(d, Decl::ByDirection(_))))
        });
        let from = Self::part(parent, nosy);
        let key = CacheKey { parent: from, blocks };
        // Inline blocks are freshly allocated, so sharing cannot help there.
        let cacheable = inline.is_none() && !is_root;
        if cacheable {
            if let Some(s) = self.cache.get(&key) {
                self.cache_hits += 1;
                return (s.clone(), nosy);
            }
        }
        self.computed += 1;
        // SAFETY: every pointer comes from an `Rc` held by the stylist, `hints` or `inline`, all of
        // which outlive this call.
        let decls = || key.blocks.iter().flat_map(|(b, imp)| unsafe { let b = &**b; if *imp { b.important.iter() } else { b.normal.iter() } });
        let ua_blocks = blocks_of_ua(&key.blocks, matched, ua_end, rules);
        let s = Rc::new(self.apply(decls, &ua_blocks, parent, is_root));
        if cacheable {
            self.keep.push(parent.clone());
            self.cache.insert(key, s.clone());
        }
        (s, nosy)
    }

    fn apply<'d, I: Iterator<Item = &'d Decl>>(&self, decls: impl Fn() -> I, ua: &[Rc<DeclBlock>], parent: &Style, is_root: bool) -> Style {
        let mut s = inherit_from(parent);
        // 1. Custom properties.
        let mut custom: Vec<(Atom, Option<Rc<str>>)> = vec![];
        for d in decls() {
            if let Decl::Custom(n, v) = d {
                let v = match v {
                    Ok(v) => Some(v.clone()),
                    Err(Wide::Initial) => None,
                    Err(_) => parent.vars.as_ref().and_then(|m| m.get(n).cloned()),
                };
                match custom.iter_mut().find(|c| c.0 == *n) {
                    Some(c) => c.1 = v,
                    None => custom.push((*n, v)),
                }
            }
        }
        if !custom.is_empty() {
            s.vars = Some(Rc::new(resolve_custom(custom, parent.vars.as_deref())));
        }
        // 2. Substitute var() declarations, keeping cascade order.
        let mut subst: Vec<(usize, Vec<Decl>)> = vec![];
        for (i, d) in decls().enumerate() {
            if let Decl::Var(v) = d {
                let mut out = vec![];
                let base = v.base.as_deref().cloned().or_else(|| self.base.clone());
                let text = substitute(&v.raw, s.vars.as_deref(), 0);
                let ok = text.is_some_and(|t| with_base(base, || parse_substituted(v.name, &t, &mut out)));
                if !ok {
                    out = longhands_of(v.name.as_str()).into_iter().map(|id| Decl::Wide(id, Wide::Unset)).collect();
                }
                subst.push((i, out));
            }
        }
        let each = |f: &mut dyn FnMut(&Decl)| {
            let mut k = 0;
            for (i, d) in decls().enumerate() {
                if k < subst.len() && subst[k].0 == i {
                    for d in &subst[k].1 {
                        f(d);
                    }
                    k += 1;
                } else {
                    f(d);
                }
            }
        };
        // 3. Properties others depend on: font, direction, color.
        let pf = &parent.font;
        let mut len = LenCtx {
            em: pf.size, rem: self.root.rem, ex: 0.0, ch: 0.0, cap: 0.0, ic: pf.size, lh: 0.0, rlh: self.root.rlh,
            vw: self.stylist.env.width, vh: self.stylist.env.height,
        };
        let fill_font = |len: &mut LenCtx, s: &Style| {
            let m = self.fonts.metrics(&s.font);
            len.em = s.font.size;
            len.ex = m.x_height;
            len.ch = m.zero_advance;
            len.cap = m.cap_height;
            len.ic = s.font.size;
            len.lh = line_height_px(&s.font, &m);
        };
        fill_font(&mut len, parent);
        if is_root {
            len.rem = 16.0;
        }
        let cx = Cx { len, parent };
        let mut size: Option<FontSizeSpec> = None;
        let mut inherit_size = false;
        each(&mut |d| match d {
            Decl::FontSize(v) => {
                size = Some(v.clone());
                inherit_size = false;
            }
            Decl::Wide(PropId::FontSize, w) => {
                size = match w {
                    Wide::Initial => Some(FontSizeSpec::Kw(1.0)),
                    Wide::Revert => revert_decl(ua, PropId::FontSize).and_then(|d| if let Decl::FontSize(v) = d { Some(v) } else { None }),
                    _ => None,
                };
                inherit_size = size.is_none();
            }
            Decl::FontFamily(_) | Decl::FontWeight(_) | Decl::FontStyleP(_) | Decl::FontStretch(_) | Decl::DirectionP(_) | Decl::ColorP(_) => d.apply(&mut s, &cx),
            Decl::Wide(PropId::FontFamily | PropId::FontWeight | PropId::FontStyleP | PropId::FontStretch | PropId::DirectionP | PropId::ColorP, _) => {
                wide(d, ua, &mut s, &cx)
            }
            _ => {}
        });
        let _ = inherit_size;
        let mono = |f: &FontS| matches!(&f.family[..], [Family::Generic(Generic::Monospace)]);
        let base_px = |m: bool| if m { 13.0 } else { 16.0 };
        let is_mono = mono(&s.font);
        let (px, kw) = match size {
            None if pf.kw > 0.0 && is_mono != mono(pf) => (base_px(is_mono) * pf.kw, pf.kw),
            None => (pf.size, pf.kw),
            Some(FontSizeSpec::Kw(f)) => {
                let v = if is_mono && f < 1.0 { (13.0 * f).round().max(9.0) } else { base_px(is_mono) * f };
                (v, f)
            }
            Some(FontSizeSpec::Larger) => (pf.size * 1.2, pf.kw * 1.2),
            Some(FontSizeSpec::Smaller) => (pf.size / 1.2, pf.kw / 1.2),
            Some(FontSizeSpec::Len(l)) => {
                // Relative sizes scale the keyword size, so a monospace child still gets 13px-based text.
                let rel = match &l {
                    Len::L(v, Unit::Em) => Some(*v),
                    Len::Pct(p) => Some(p / 100.0),
                    _ => None,
                };
                match rel {
                    Some(r) if pf.kw > 0.0 && is_mono != mono(pf) => (base_px(is_mono) * pf.kw * r, pf.kw * r),
                    Some(r) => (pf.size * r, pf.kw * r),
                    None => (l.compute(&len).resolve(pf.size), 0.0),
                }
            }
        };
        if px != s.font.size || kw != s.font.kw {
            let f = Rc::make_mut(&mut s.font);
            f.size = px.clamp(0.0, 10000.0);
            f.kw = kw;
        }
        // 4. Everything else, with this element's font.
        let mut len = cx.len;
        fill_font(&mut len, &s);
        if is_root {
            len.rem = s.font.size;
        }
        let parent_lh = cx.len.lh;
        let cx = Cx { len, parent };
        // line-height first: `lh` units refer to it.
        let mut lh_set = false;
        each(&mut |d| match d {
            Decl::LineHeightP(_) => {
                let mut c = Cx { len: cx.len, parent };
                c.len.lh = parent_lh;
                d.apply(&mut s, &c);
                lh_set = true;
            }
            Decl::Wide(PropId::LineHeightP, _) => {
                wide(d, ua, &mut s, &cx);
                lh_set = true;
            }
            _ => {}
        });
        let mut cx = cx;
        if lh_set {
            let m = self.fonts.metrics(&s.font);
            cx.len.lh = line_height_px(&s.font, &m);
        }
        let rtl = s.text.direction == Direction::Rtl;
        each(&mut |d| {
            let d = match d {
                Decl::ByDirection(p) => {
                    if rtl {
                        &p.1
                    } else {
                        &p.0
                    }
                }
                d => d,
            };
            match d {
                Decl::FontSize(_) | Decl::FontFamily(_) | Decl::FontWeight(_) | Decl::FontStyleP(_) | Decl::FontStretch(_)
                | Decl::DirectionP(_) | Decl::ColorP(_) | Decl::LineHeightP(_) | Decl::Custom(..) | Decl::Var(_) => {}
                Decl::Wide(id, _) => {
                    if !matches!(
                        id,
                        PropId::FontSize | PropId::FontFamily | PropId::FontWeight | PropId::FontStyleP | PropId::FontStretch
                            | PropId::DirectionP | PropId::ColorP | PropId::LineHeightP
                    ) {
                        wide(d, ua, &mut s, &cx)
                    }
                }
                d => d.apply(&mut s, &cx),
            }
        });
        self.fixup(&mut s, parent, is_root);
        s
    }

    /// Computed-value adjustments that depend on several properties.
    fn fixup(&self, s: &mut Style, parent: &Style, is_root: bool) {
        let b = &s.bx;
        let out = matches!(b.position, Position::Absolute | Position::Fixed);
        let pd = parent.bx.display;
        let item = matches!(pd, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
        let blockify = out || b.float != Float::None || is_root || item;
        let fix_overflow = {
            let [x, y] = b.overflow;
            let scrolly = |o| !matches!(o, Overflow::Visible | Overflow::Clip);
            scrolly(x) != scrolly(y)
        };
        let nd = if blockify { b.display.blockify() } else { b.display };
        let nf = if out || item { Float::None } else { b.float };
        if nd != b.display || nf != b.float || fix_overflow {
            let b = Rc::make_mut(&mut s.bx);
            b.orig_inline = b.display.is_inline_level();
            b.display = nd;
            b.float = nf;
            if fix_overflow {
                for o in &mut b.overflow {
                    *o = match *o {
                        Overflow::Visible => Overflow::Auto,
                        Overflow::Clip => Overflow::Hidden,
                        o => o,
                    };
                }
            }
        }
        if s.text.align == TextAlign::MatchParent {
            let a = match (parent.text.align, parent.text.direction) {
                (TextAlign::Start, Direction::Ltr) | (TextAlign::End, Direction::Rtl) => TextAlign::Left,
                (TextAlign::Start, _) | (TextAlign::End, _) => TextAlign::Right,
                (a, _) => a,
            };
            Rc::make_mut(&mut s.text).align = a;
        }
    }
}

fn blocks_of_ua(_: &[(*const DeclBlock, bool)], matched: &[(u64, u32)], ua_end: usize, rules: &[RuleRef]) -> Vec<Rc<DeclBlock>> {
    matched[..ua_end].iter().map(|m| rules[m.1 as usize].decls.clone()).collect()
}
fn revert_decl(ua: &[Rc<DeclBlock>], id: PropId) -> Option<Decl> {
    ua.iter().rev().find_map(|b| b.normal.iter().rev().find(|d| d.id() == Some(id)).cloned())
}
fn wide(d: &Decl, ua: &[Rc<DeclBlock>], s: &mut Style, cx: &Cx) {
    if let Decl::Wide(id, Wide::Revert | Wide::RevertLayer) = d {
        return match revert_decl(ua, *id) {
            Some(d) => d.apply(s, cx),
            None => Decl::Wide(*id, Wide::Unset).apply(s, cx),
        };
    }
    d.apply(s, cx)
}

pub mod computed;

pub fn inherit_from(parent: &Style) -> Style {
    let mut s = initial();
    s.font = parent.font.clone();
    s.text = parent.text.clone();
    s.svg = parent.svg.clone();
    s.vars = parent.vars.clone();
    s
}

pub fn line_height_px(f: &FontS, m: &crate::text::Metrics) -> f32 {
    match f.line_height {
        LineHeight::Normal => m.line_height(),
        LineHeight::Num(n) => n * f.size,
        LineHeight::Px(p) => p,
    }
}

/// Resolve references between custom properties; cycles make the participants invalid.
fn resolve_custom(own: Vec<(Atom, Option<Rc<str>>)>, inherited: Option<&Vars>) -> Vars {
    let mut out: Vars = inherited.cloned().unwrap_or_default();
    let raw: FxMap<Atom, Option<Rc<str>>> = own.iter().cloned().collect();
    fn go(n: Atom, raw: &FxMap<Atom, Option<Rc<str>>>, out: &mut Vars, state: &mut FxMap<Atom, u8>) {
        match state.get(&n) {
            Some(_) => return,
            None => state.insert(n, 1),
        };
        let v = raw.get(&n).cloned().flatten();
        let resolved = v.and_then(|v| {
            if !v.contains("var(") {
                return Some(v);
            }
            let mut deps = vec![];
            var_names(&v, &mut deps);
            for d in &deps {
                if raw.contains_key(d) {
                    if state.get(d) == Some(&1) {
                        state.insert(*d, 3);
                        state.insert(n, 3);
                        return None;
                    }
                    go(*d, raw, out, state);
                }
            }
            if state.get(&n) == Some(&3) {
                return None;
            }
            substitute(&v, Some(out), 0).map(Into::into)
        });
        match resolved {
            Some(v) if state.get(&n) != Some(&3) => {
                out.insert(n, v);
            }
            _ => {
                out.remove(&n);
            }
        }
        state.insert(n, 2);
    }
    // Drop inherited values first so unresolved references do not see stale ones.
    for (n, _) in &own {
        out.remove(n);
    }
    let mut state = FxMap::default();
    for (n, _) in &own {
        go(*n, &raw, &mut out, &mut state);
    }
    out
}
fn var_names(s: &str, out: &mut Vec<Atom>) {
    let mut rest = s;
    while let Some(i) = rest.find("var(") {
        rest = rest[i + 4..].trim_start();
        let e = rest.find([',', ')', ' ']).unwrap_or(rest.len());
        out.push(Atom::new(&rest[..e]));
    }
}

/// Replace `var()`/`env()` in raw token text. `None` when a reference has no value.
fn substitute(s: &str, vars: Option<&Vars>, depth: u32) -> Option<String> {
    use crate::css::token::{tokenize, Tok, P};
    if depth > 16 || s.len() > 1 << 18 {
        return None;
    }
    let toks = tokenize(s);
    let mut out = String::with_capacity(s.len());
    let mut p = P::new(&toks, s);
    let mut last = 0;
    while let Some(t) = p.raw_peek() {
        let start = p.t[p.i].start as usize;
        p.i += 1;
        let is_env = match t {
            Tok::Function(f) if f.eq_ignore_ascii_case("var") => false,
            Tok::Function(f) if f.eq_ignore_ascii_case("env") => true,
            _ => continue,
        };
        out.push_str(&s[last..start]);
        let mut a = p.block();
        let end = p.t.get(p.i.wrapping_sub(1)).map_or(s.len(), |t| t.end as usize);
        let name = Atom::new(a.ident()?);
        let val = if is_env { None } else { vars.and_then(|v| v.get(&name)).cloned() };
        // Comments around the value keep adjacent tokens from merging.
        match val {
            Some(v) => {
                out.push_str("/**/");
                out.push_str(&v);
                out.push_str("/**/");
            }
            None => {
                if !a.comma() {
                    return None;
                }
                out.push_str("/**/");
                out.push_str(&substitute(a.text(), vars, depth + 1)?);
                out.push_str("/**/");
            }
        }
        last = end;
    }
    out.push_str(&s[last..]);
    Some(out)
}

pub fn lp_px(v: f32) -> Lp {
    Lp::px(v)
}
