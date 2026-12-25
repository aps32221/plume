//! `plume`: render pages to PNG, inspect the engine's data and run web-platform reftests.
mod js;
mod loader;
mod reftest;

use plume::css::media::MediaEnv;
use plume::page::Page;
use plume::paint::list::IRect;
use plume::text::FontCx;
use std::rc::Rc;
use std::time::Instant;

const HELP: &str = "\
plume render <file> [-o out.png] [--size WxH] [--scale N] [--full] [--stats] [--repeat N]
plume run <file> [-e expression] [-o out.png] [--size WxH] [--wait ms] [--root wpt-dir] [--stats]
plume dump dom|layout <file> [--size WxH]
plume reftest <wpt-dir> [filter ...] [--jobs N] [--list out.tsv] [--save dir] [--reverse-list]
plume wpt <wpt-dir> <path ...> [--verbose] [--list out.tsv]
";

fn main() {
    // Layout recurses with the depth of the page, so give the engine a deep (lazily committed) stack.
    let h = std::thread::Builder::new().stack_size(256 << 20).spawn(run).unwrap();
    std::process::exit(h.join().unwrap_or(101));
}

pub struct Args {
    pub free: Vec<String>,
    opts: Vec<(String, String)>,
}
impl Args {
    fn parse() -> Args {
        const FLAGS: [&str; 5] = ["--full", "--stats", "--verbose", "--slow", "--dark"];
        let mut a = Args { free: vec![], opts: vec![] };
        let mut it = std::env::args().skip(1);
        while let Some(x) = it.next() {
            if FLAGS.contains(&&*x) {
                a.opts.push((x, String::new()));
            } else if x.starts_with('-') && x.len() > 1 {
                let v = it.next().unwrap_or_default();
                a.opts.push((x, v));
            } else {
                a.free.push(x);
            }
        }
        a
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.opts.iter().find(|o| o.0 == k).map(|o| &*o.1)
    }
    pub fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
}

fn run() -> i32 {
    let a = Args::parse();
    let free: Vec<&str> = a.free.iter().map(|s| &**s).collect();
    let (w, h) = a.get("--size").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1280.0, 800.0));
    let env = MediaEnv { width: w, height: h, dppx: 1.0, dark: a.has("--dark") };
    match free[..] {
        ["render", file] => {
            let t0 = Instant::now();
            let fonts = Rc::new(FontCx::new());
            let Some(mut page) = loader::open(file, fonts, env) else {
                eprintln!("cannot read {file}");
                return 1;
            };
            let parsed = t0.elapsed();
            loader::settle(&mut page, None);
            let scale: f32 = a.get("--scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
            let ph = if a.has("--full") { page.doc_size().1.max(h).min(16000.0) } else { h };
            let (pw, ph) = ((w * scale).round() as i32, (ph * scale).round() as i32);
            let mut px = vec![0u32; (pw * ph) as usize];
            loader::render(&mut page, None, &mut px, IRect::new(0, 0, pw, ph), scale);
            let total = t0.elapsed();
            if let Some(o) = a.get("-o") {
                loader::save_png(o, &px, pw as u32, ph as u32);
            }
            if a.has("--stats") {
                let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
                let t = page.timing;
                println!("parse {:.2} ms, style+layout {:.2} ms, paint {:.2} ms, raster {:.2} ms, total {:.2} ms", ms(parsed), t.style_layout_ms, t.paint_ms, t.raster_ms, ms(total));
                let m = page.memory();
                println!("dom {} KB, layout {} KB, fonts {} KB, images {} KB; nodes {}, boxes {}", m[0] >> 10, m[1] >> 10, m[2] >> 10, m[3] >> 10, page.doc.nodes.len(), page.layout.as_ref().unwrap().boxes.len());
                println!("document {:?}", page.doc_size());
            }
            let n: usize = a.get("--repeat").and_then(|s| s.parse().ok()).unwrap_or(0);
            if n > 0 {
                let mut v: Vec<[f32; 3]> = vec![];
                for _ in 0..n {
                    page.invalidate();
                    page.render(&mut px, IRect::new(0, 0, pw, ph), pw as usize, scale);
                    v.push([page.timing.style_layout_ms, page.timing.paint_ms, page.timing.raster_ms]);
                }
                let med = |i: usize| {
                    let mut x: Vec<f32> = v.iter().map(|t| t[i]).collect();
                    x.sort_by(f32::total_cmp);
                    x[x.len() / 2]
                };
                println!("median of {n}: style+layout {:.2} ms, paint {:.2} ms, raster {:.2} ms", med(0), med(1), med(2));
            }
            0
        }
        ["run", file] => {
            let p = std::path::absolute(file).unwrap();
            let Ok(bytes) = std::fs::read(&p) else {
                eprintln!("cannot read {file}");
                return 1;
            };
            // With `--root` the file is served as `http://web-platform.test:8000/…`, as the test server would.
            let root = a.get("--root").and_then(|r| std::path::absolute(r).ok());
            let url = match root.as_ref().and_then(|r| p.strip_prefix(r).ok()) {
                Some(rel) => format!("http://web-platform.test:8000/{}", rel.to_string_lossy().replace('\\', "/")).parse().unwrap(),
                None => url::Url::from_file_path(&p).unwrap(),
            };
            let t0 = Instant::now();
            let (v, host) = js::open(url, bytes, loader::mime(&p), root.as_deref(), false, env, Rc::new(FontCx::new()));
            let wait = a.get("--wait").and_then(|s| s.parse().ok()).unwrap_or(5000);
            js::spin(&v, &host, std::time::Duration::from_millis(wait), || false);
            if let Some(e) = a.get("-e") {
                match v.eval(e) {
                    Ok(r) | Err(r) => println!("{r}"),
                }
                js::spin(&v, &host, std::time::Duration::from_millis(wait), || false);
            }
            if let Some(o) = a.get("-o") {
                let mut px = vec![0u32; w as usize * h as usize];
                for _ in 0..4 {
                    v.render(&mut px, IRect::new(0, 0, w as i32, h as i32), w as usize, 1.0);
                    js::spin(&v, &host, std::time::Duration::from_millis(50), || false);
                }
                loader::save_png(o, &px, w as u32, h as u32);
            }
            if a.has("--stats") {
                println!("{:.1} ms, script heap {} KB", t0.elapsed().as_secs_f64() * 1000.0, v.js_memory() >> 10);
            }
            0
        }
        ["wpt-worker", dir] => js::worker(dir),
        ["wpt", dir, ..] => js::run(dir, &free[2..], a.has("--verbose"), a.get("--list")),
        ["dump", what, file] => {
            let Some(mut page) = loader::open(file, Rc::new(FontCx::new()), env) else {
                eprintln!("cannot read {file}");
                return 1;
            };
            if what == "dom" {
                print!("{}", plume::html::serialize::dump(&page.doc, plume::dom::NodeId::DOC));
            } else {
                loader::settle(&mut page, None);
                dump_box(&page, page.layout.as_ref().unwrap().root, 0, 0.0, 0.0);
            }
            0
        }
        ["reftest-worker", dir] => reftest::worker(dir, &a),
        ["reftest", dir, ..] => reftest::run(dir, &free[2..], &a),
        _ => {
            print!("{HELP}");
            2
        }
    }
}

fn dump_box(p: &Page, b: u32, depth: usize, x: f32, y: f32) {
    use plume::layout::inline::FK;
    let l = p.layout.as_ref().unwrap();
    let bx = l.b(b);
    let name = |n: plume::dom::NodeId| p.doc.elem(n).map_or("#anon".into(), |e| match e.attr(plume::atom::t::id) {
        Some(i) => format!("{}#{i}", e.name.as_str()),
        None => match e.attr(plume::atom::t::class) {
            Some(c) => format!("{}.{}", e.name.as_str(), c.replace(' ', ".")),
            None => e.name.to_string(),
        },
    });
    let (x, y) = (x + bx.x, y + bx.y);
    println!("{:w$}{:?} {} [{x:.2} {y:.2} {:.2}x{:.2}] m{:?} p{:?} b{:?}", "", bx.kind, name(bx.node), bx.w, bx.h, bx.margin, bx.pad, bx.border, w = depth * 2);
    if let Some(i) = &bx.ifc {
        for (n, ln) in i.lines.iter().enumerate() {
            println!("{:w$}line {n} y{:.2} h{:.2} base{:.2} x{:.2} w{:.2}", "", y + ln.y, ln.h, y + ln.base, x + ln.x, ln.w, w = depth * 2 + 2);
            for f in &i.frags[ln.f0 as usize..ln.f1 as usize] {
                match f.k {
                    FK::Text { piece, .. } => {
                        let it = &i.items[piece as usize];
                        println!("{:w$}text x{:.2} base{:.2} w{:.2} span{} @{}", "", x + f.x, y + f.y, f.w, it.span, it.start, w = depth * 2 + 4);
                    }
                    FK::Box { span, h, edges } => println!("{:w$}<{}> [{:.2} {:.2} {:.2}x{h:.2}] edges{edges}", "", name(i.spans[span as usize].node), x + f.x, y + f.y, f.w, w = depth * 2 + 4),
                    FK::Atomic(b) => {
                        println!("{:w$}atomic {b}", "", w = depth * 2 + 4);
                        dump_box(p, b, depth + 3, x, y);
                    }
                    FK::Extra(_) => println!("{:w$}extra", "", w = depth * 2 + 4),
                }
            }
        }
    }
    for &k in &bx.kids {
        dump_box(p, k, depth + 1, x, y);
    }
}
