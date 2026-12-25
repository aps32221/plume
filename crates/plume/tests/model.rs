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
