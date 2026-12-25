//! Random tests that the engine behaves like the models proved in `proofs/Plume.lean`.
//! The model functions below are transcriptions of the Lean definitions.
use plume::css::media::MediaEnv;
use plume::paint::list::IRect;
use plume::text::FontCx;
use plume::page::Page;
use std::fmt::Write;
use std::rc::Rc;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}
fn page(html: &str, fonts: &Rc<FontCx>, w: f32) -> Page {
    let mut p = Page::from_bytes(html.as_bytes(), "text/html;charset=utf-8", "about:blank".parse().unwrap(), fonts.clone(), MediaEnv { width: w, height: 600.0, dppx: 1.0, dark: false }, false);
    p.update();
    p
}
fn by_id(p: &Page, id: &str) -> plume::dom::NodeId {
    p.doc.descendants(plume::dom::NodeId::DOC).find(|&n| p.doc.elem(n).is_some_and(|e| e.id.as_str() == id)).unwrap()
}

/// `Lines.step`
fn step(w: u64, s: (u64, u64), i: (u64, u64)) -> (u64, u64) {
    if s.1 == 0 {
        (i.1, 1)
    } else if s.0 + i.0 + i.1 <= w {
        (s.0 + i.0 + i.1, s.1)
    } else {
        (i.1, s.1 + 1)
    }
}
#[test]
fn lines() {
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0x9e3779b97f4a7c15));
    for case in 0..400 {
        let w = 40 + r.below(300);
        let items: Vec<(u64, u64)> = (0..1 + r.below(60)).map(|i| { let wide = r.below(12) == 0; (if i > 0 && r.below(4) > 0 { 7 } else { 0 }, 1 + r.below(if wide { w + 40 } else { w / 2 })) }).collect();
        let mut h = format!("<!doctype html><style>div{{font-size:0;line-height:0;word-spacing:7px;width:{w}px}}i{{display:inline-block;height:10px;vertical-align:top}}</style><div id=d>");
        for (g, x) in &items {
            let _ = write!(h, "{}<i style='width:{x}px'></i>", if *g > 0 { " " } else { "" });
        }
        let p = page(&h, &fonts, 800.0);
        let model = items.iter().fold((0, 0), |s, &i| step(w, s, i));
        let got = p.rect_of(by_id(&p, "d")).unwrap().h;
        assert_eq!(got, model.1 as f32 * 10.0, "case {case}: width {w}, items {items:?}");
    }
}

/// `Margins.spec`
fn spec(ms: &[i64]) -> i64 {
    ms.iter().map(|&m| m.max(0)).max().unwrap_or(0) - ms.iter().map(|&m| (-m).max(0)).max().unwrap_or(0)
}
fn nest(r: &mut Rng, depth: u32, h: &mut String, ms: &mut Vec<i64>) {
    let (t, b) = (r.below(61) as i64 - 25, r.below(61) as i64 - 25);
    ms.push(t);
    let _ = write!(h, "<div style='margin:{t}px 0 {b}px'>");
    for _ in 0..if depth == 0 { 0 } else { r.below(4) } {
        nest(r, depth - 1, h, ms);
    }
    h.push_str("</div>");
    ms.push(b);
}
#[test]
fn margins() {
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0xd1b54a32d192ed03));
    for case in 0..400 {
        let mut h = "<!doctype html><section style='overflow:hidden;padding-top:200px'><p id=a style='margin:0;height:10px'></p>".to_string();
        let mut ms = vec![];
        for _ in 0..1 + r.below(3) {
            nest(&mut r, 4, &mut h, &mut ms);
        }
        h.push_str("<p id=b style='margin:0;height:10px'></p></section>");
        let p = page(&h, &fonts, 800.0);
        let (a, b) = (p.rect_of(by_id(&p, "a")).unwrap(), p.rect_of(by_id(&p, "b")).unwrap());
        assert_eq!(b.y - a.y - a.h, spec(&ms) as f32, "case {case}: {h}");
    }
}

/// `Bands.one_owner`: a picture painted in pieces, cut anywhere, is the picture painted whole.
#[test]
fn bands() {
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0xa0761d6478bd642f));
    let (w, h) = (500usize, 600usize);
    for case in 0..12 {
        let mut s = "<!doctype html><body style='margin:0'>".to_string();
        for i in 0..40 {
            let (x, y, a, b, c) = (r.below(450), r.below(560), 5 + r.below(160), 5 + r.below(160), r.below(360));
            let more = ["border-radius:17px", "box-shadow:3px 5px 12px rgba(0,0,0,.5)", "opacity:.6", "transform:rotate(23deg)", "background:linear-gradient(33deg,red,blue)", "border:3px dashed #0a0", "filter:blur(3px)", "clip-path:circle(40%)"][r.below(8) as usize];
            let _ = write!(s, "<div style='position:absolute;left:{x}px;top:{y}px;width:{a}px;height:{b}px;background:hsl({c} 70% 60%);{more}'>text {i}</div>");
        }
        let mut p = page(&s, &fonts, w as f32);
        let mut whole = vec![0u32; w * h];
        p.render(&mut whole, IRect::new(0, 0, w as i32, h as i32), w, 1.0);
        let mut parts = vec![0u32; w * h];
        let mut y = 0;
        while y < h {
            let k = (1 + r.below(170) as usize).min(h - y);
            p.render(&mut parts[y * w..(y + k) * w], IRect::new(0, y as i32, w as i32, (y + k) as i32), w, 1.0);
            y += k;
        }
        let bad = whole.iter().zip(&parts).filter(|(a, b)| a.to_le_bytes().iter().zip(b.to_le_bytes()).any(|(a, b)| a.abs_diff(b) > 1)).count();
        assert_eq!(bad, 0, "case {case}: pixels that differ");
    }
}

/// `Sharing`: children with the same rules have one style in common, others have not.
#[test]
fn sharing() {
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0xe7037ed1a0b428db));
    for case in 0..40 {
        let mut h = "<!doctype html><style>".to_string();
        for (i, d) in ["color:red", "padding:3px", "z-index:4", "opacity:.5", "font-size:20px", "border:1px solid"].iter().enumerate() {
            let _ = write!(h, ".c{i}{{{d}}}");
        }
        h.push_str("</style><section>");
        let keys: Vec<u64> = (0..1 + r.below(150)).map(|_| r.below(64)).collect();
        for k in &keys {
            let c: Vec<String> = (0..6).filter(|i| k >> i & 1 == 1).map(|i| format!("c{i}")).collect();
            let _ = write!(h, "<div class='{}'></div>", c.join(" "));
        }
        let p = page(&h, &fonts, 800.0);
        let l = p.layout.as_ref().unwrap();
        let got: Vec<usize> = l.boxes.iter().filter(|b| p.doc.elem(b.node).is_some_and(|e| e.name.as_str() == "div")).map(|b| Rc::as_ptr(&b.style) as usize).collect();
        assert_eq!(got.len(), keys.len());
        // `Sharing.run`: the key found, or a new entry.
        let mut table: Vec<(u64, usize)> = vec![];
        for (k, s) in keys.iter().zip(&got) {
            match table.iter().find(|e| e.0 == *k) {
                Some(e) => assert_eq!(e.1, *s, "case {case}: made twice"),
                None => {
                    assert!(table.iter().all(|e| e.1 != *s), "case {case}: shared by different rules");
                    table.push((*k, *s));
                }
            }
        }
    }
}

/// `Caches.step`: the glyph cache holds what the model says after every single glyph.
#[test]
fn glyph_cache() {
    const CAP: usize = 4 << 20;
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0x8ebc6af09c88c6e3));
    page("<p>text", &fonts, 800.0);
    fonts.release();
    let mut seen = std::collections::HashSet::new();
    let (mut held, mut flushes, mut biggest, mut sum) = (0, 0, 0, 0);
    for _ in 0..2500 {
        let (id, size, sub) = (1 + r.below(200) as u16, 40 + r.below(90) as u32, r.below(4) as u8);
        let new = !seen.contains(&(id, size, sub));
        if new && held > CAP {
            (held, flushes) = (0, flushes + 1);
            seen.clear();
        }
        let s = fonts.glyph(0, id, size as f32, sub).map_or(0, |g| g.data.len()) + 64;
        if new {
            seen.insert((id, size, sub));
            held += s;
            sum += s;
            biggest = biggest.max(s);
        }
        assert_eq!(fonts.cache_bytes(), held);
        assert!(held <= CAP + biggest);
    }
    assert!(flushes > 0 && flushes * (CAP + 1) <= sum, "{flushes} flushes, {sum} bytes");
}

/// `Budget.trim`: pictures drawn in turn leave behind what the model keeps.
#[test]
fn pictures() {
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0x589965cc75374cc3));
    const N: usize = 14;
    for case in 0..6 {
        let sizes: Vec<(usize, usize)> = (0..N).map(|_| (8 + r.below(80) as usize, 8 + r.below(80) as usize)).collect();
        let mut h = "<!doctype html><body style='margin:0'>".to_string();
        for (i, (w, k)) in sizes.iter().enumerate() {
            let _ = write!(h, "<img style='position:absolute;left:0;top:{}px' width={w} height={k} src=\"data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{k}'><rect id='n{i}' width='9' height='9'/></svg>\">", i * 100);
        }
        let mut p = page(&h, &fonts, 100.0);
        let budget = 20_000 + r.below(60_000) as usize;
        p.images.budget.set(budget);
        p.images.release();
        let files = p.images.heap_bytes();
        let mut px = vec![0u32; 100 * 100 * N];
        // (picture, size, frame it was last drawn in)
        let mut kept: Vec<(usize, usize, u32)> = vec![];
        for now in 0..150 {
            // One picture, so that no two were last drawn at the same time.
            let i = r.below(N as u64) as usize;
            p.render(&mut px[..100 * 100], IRect::new(0, i as i32 * 100, 100, i as i32 * 100 + 100), 100, 1.0);
            match kept.iter_mut().find(|k| k.0 == i) {
                Some(k) => k.2 = now,
                None => {
                    kept.push((i, sizes[i].0 * sizes[i].1 * 4, now));
                    while kept.iter().map(|k| k.1).sum::<usize>() > budget {
                        let Some(old) = kept.iter().filter(|k| k.2 < now).min_by_key(|k| k.2).copied() else { break };
                        kept.retain(|k| *k != old);
                    }
                }
            }
            assert_eq!(p.images.heap_bytes() - files, kept.iter().map(|k| k.1).sum::<usize>(), "case {case}, frame {now}");
        }
        // `Budget.ceiling`, with a frame that needs more than the budget.
        p.images.budget.set(9000);
        p.render(&mut px, IRect::new(0, 0, 100, 100 * N as i32), 100, 1.0);
        assert_eq!(p.images.heap_bytes() - files, sizes.iter().map(|s| s.0 * s.1 * 4).sum::<usize>(), "case {case}");
    }
}

/// The three radii `blur_plane` uses for a deviation.
fn boxes(s: f32) -> [usize; 3] {
    let w = ((4.0 * s * s + 1.0).sqrt().floor() as i32 - 1) / 2 * 2 + 1;
    let m = ((12.0 * s * s - (3 * w * w + 12 * w + 9) as f32) / (-4 * w - 4) as f32).round() as i32;
    std::array::from_fn(|i| ((if (i as i32) < m { w } else { w + 2 }).max(1) as usize - 1) / 2)
}
/// `Blur.same`: the running sum gives the average over every window, three times over.
#[test]
fn blur() {
    let mut r = Rng(0x1d8e4e27c47d124f);
    for case in 0..60 {
        let (n, s) = (1 + r.below(300) as usize, 0.6 + r.below(400) as f32 / 10.0);
        let src: Vec<f32> = (0..n).map(|_| r.below(256) as f32).collect();
        let mut got = src.clone();
        plume::paint::raster::blur_plane(&mut got, n, 1, s);
        let mut want: Vec<f64> = src.iter().map(|v| *v as f64).collect();
        for k in boxes(s) {
            want = (0..n).map(|i| (i.saturating_sub(k)..(i + k + 1).min(n)).map(|j| want[j]).sum::<f64>() / (2 * k + 1) as f64).collect();
        }
        for i in 0..n {
            // The columns, of height one, are blurred as well: only the middle sample counts.
            let c = boxes(s).iter().fold(1.0, |a, k| a / (2 * k + 1) as f64);
            assert!((got[i] as f64 - want[i] * c).abs() < 0.01, "case {case}: sample {i} of {n}, deviation {s}");
        }
    }
}

/// `Restyle.same`: a page changed step by step is the page made from its last state.
#[test]
fn restyle() {
    let (fonts, mut r) = (Rc::new(FontCx::new()), Rng(0xeb44accab455d165));
    let css = "<!doctype html><style>.a{color:red}.b .c{font-size:1.1em}.d>*{padding-left:3px}.a+div{margin-top:4px}.b~.d{color:blue}.c{--x:7px}.e{width:var(--x,50%)}.a:not(.b) i{letter-spacing:2px}.f{display:flex}.d:first-child{opacity:.4}.e.a{font-weight:700}:is(.a,.f) .d{border:1px solid}</style>";
    fn tree(r: &mut Rng, depth: u32, h: &mut String) {
        let c = names(r);
        let _ = write!(h, "<div class='{c}'><i>x</i>");
        for _ in 0..if depth == 0 { 0 } else { 1 + r.below(3) } {
            tree(r, depth - 1, h);
        }
        h.push_str("</div>");
    }
    fn names(r: &mut Rng) -> String {
        (0..r.below(4)).map(|_| ["a", "b", "c", "d", "e", "f"][r.below(6) as usize]).collect::<Vec<_>>().join(" ")
    }
    let open = |h: &str| {
        let mut p = Page::from_bytes(h.as_bytes(), "text/html;charset=utf-8", "about:blank".parse().unwrap(), fonts.clone(), MediaEnv { width: 700.0, height: 600.0, dppx: 1.0, dark: false }, true);
        p.update();
        p
    };
    for case in 0..12 {
        let mut h = css.to_string();
        tree(&mut r, 4, &mut h);
        let mut p = open(&h);
        let divs: Vec<_> = p.doc.descendants(plume::dom::NodeId::DOC).filter(|&n| p.doc.elem(n).is_some_and(|e| e.name.as_str() == "div")).collect();
        for step in 0..12 {
            for _ in 0..1 + r.below(3) {
                let n = divs[r.below(divs.len() as u64) as usize];
                p.doc.set_attr(n, plume::atom::t::class, &names(&mut r));
            }
            p.update();
            let mut h = css.to_string();
            fn write(p: &Page, n: plume::dom::NodeId, h: &mut String) {
                let _ = write!(h, "<div class='{}'><i>x</i>", p.doc.attr(n, plume::atom::t::class).unwrap());
                for c in p.doc.children(n).skip(1) {
                    write(p, c, h);
                }
                h.push_str("</div>");
            }
            write(&p, divs[0], &mut h);
            let q = open(&h);
            let list = |p: &Page| -> Vec<String> { p.layout.as_ref().unwrap().boxes.iter().map(|b| format!("{:?}", (b.x, b.y, b.w, b.h, &b.style))).collect() };
            assert!(list(&p) == list(&q), "case {case}, step {step}: {h}");
        }
    }
}
