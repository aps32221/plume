//! Web-platform reftests: render a test and its reference and compare pixels.
use crate::{loader, Args};
use plume::atom::t;
use plume::css::media::MediaEnv;
use plume::dom::NodeId;
use plume::page::Page;
use plume::paint::list::IRect;
use plume::text::FontCx;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use url::Url;

const W: i32 = 800;
const H: i32 = 600;

#[derive(Clone, Debug, PartialEq)]
enum Out {
    Pass,
    /// Passed with an all-white rendering: proves little.
    Blank,
    Fail(u32, u32),
    Skip(&'static str),
    Crash,
    Timeout,
}

fn files(d: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let mut v: Vec<_> = rd.flatten().collect();
    v.sort_by_key(|e| e.file_name());
    for e in v {
        let p = e.path();
        let n = e.file_name().to_string_lossy().into_owned();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if !matches!(&*n, "support" | "resources" | "tools" | "reference" | "references" | "crashtests") {
                files(&p, out);
            }
        } else if matches!(p.extension().and_then(|e| e.to_str()), Some("html" | "htm" | "xht" | "xhtml")) && !n.contains("-ref.") && !n.contains("-manual.") {
            out.push(p);
        }
    }
}

fn load(path: &Path, frag: Option<&str>, root: &Path, fonts: &Rc<FontCx>) -> Option<Page> {
    let bytes = std::fs::read(path).ok()?;
    let rel = path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let mut url = Url::parse("http://web-platform.test:8000/").unwrap().join(&rel).ok()?;
    url.set_fragment(frag);
    let env = MediaEnv { width: W as f32, height: H as f32, dppx: 1.0, dark: false };
    Some(Page::from_bytes(&bytes, loader::mime(path), url, fonts.clone(), env, false))
}
fn scripted(p: &Page) -> bool {
    p.doc.descendants(NodeId::DOC).any(|n| p.doc.elem(n).is_some_and(|e| e.name == t::script))
}
fn shot(mut p: Page, root: &Path) -> Vec<u32> {
    loader::settle(&mut p, Some(root));
    if p.url.fragment().is_some() {
        let f = p.url.fragment().unwrap().to_owned();
        p.go_to_fragment(&f);
        loader::settle(&mut p, Some(root));
    }
    let mut px = vec![0u32; (W * H) as usize];
    loader::render(&mut p, Some(root), &mut px, IRect::new(0, 0, W, H), 1.0);
    px
}
/// (largest channel difference, differing pixels)
fn diff(a: &[u32], b: &[u32]) -> (u32, u32) {
    let (mut m, mut n) = (0, 0);
    for (a, b) in a.iter().zip(b) {
        if (a ^ b) & 0xffffff != 0 {
            n += 1;
            for s in [0, 8, 16] {
                m = m.max((a >> s & 255).abs_diff(b >> s & 255));
            }
        }
    }
    (m, n)
}
fn range(s: &str) -> Option<(u32, u32)> {
    let s = s.rsplit('=').next()?.trim();
    match s.split_once('-') {
        Some((a, b)) => Some((a.trim().parse().ok()?, b.trim().parse().ok()?)),
        None => s.parse().ok().map(|v| (v, v)),
    }
}

fn one(path: &Path, root: &Path, save: Option<&str>, fonts: &Rc<FontCx>) -> Option<Out> {
    let p = load(path, None, root, fonts)?;
    let mut refs: Vec<(String, bool)> = vec![];
    let mut fuzzy: Vec<(Option<String>, (u32, u32), (u32, u32))> = vec![];
    for n in p.doc.descendants(NodeId::DOC) {
        let Some(e) = p.doc.elem(n) else { continue };
        if e.name == t::link {
            let rel = e.attr(t::rel).unwrap_or("");
            if let (true, Some(h)) = (matches!(rel, "match" | "mismatch"), e.attr(t::href)) {
                refs.push((h.trim().to_owned(), rel == "match"));
            }
        } else if e.name == t::meta && e.attr(t::name) == Some("fuzzy") {
            let c = e.attr(t::content).unwrap_or("");
            let (r, v) = match c.rsplit_once(':') {
                Some((r, v)) => (Some(r.trim().to_owned()), v),
                None => (None, c),
            };
            if let Some((a, b)) = v.split_once(';') {
                if let (Some(a), Some(b)) = (range(a), range(b)) {
                    fuzzy.push((r, a, b));
                }
            }
        }
    }
    if refs.is_empty() {
        return None;
    }
    if scripted(&p) {
        return Some(Out::Skip("script"));
    }
    let url = p.url.clone();
    let a = shot(p, root);
    let mut worst = Out::Fail(255, 0);
    let mut any_match = !refs.iter().any(|r| r.1);
    for (i, (href, is_match)) in refs.iter().enumerate() {
        let u = url.join(href).ok()?;
        if u.host_str() != url.host_str() {
            return Some(Out::Skip("missing reference"));
        }
        let rp = root.join(plume::page::percent(u.path()).trim_start_matches('/'));
        let Some(r) = load(&rp, u.fragment(), root, fonts) else { return Some(Out::Skip("missing reference")) };
        if scripted(&r) {
            return Some(Out::Skip("script"));
        }
        let b = shot(r, root);
        let (m, n) = diff(&a, &b);
        let f = fuzzy.iter().find(|f| f.0.as_deref().is_some_and(|r| r == href || r.ends_with(href))).or(fuzzy.iter().find(|f| f.0.is_none()));
        let same = n == 0 || f.is_some_and(|f| m <= f.1 .1 && n <= f.2 .1);
        if let Some(d) = save {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            loader::save_png(&format!("{d}/{name}.test.png"), &a, W as u32, H as u32);
            loader::save_png(&format!("{d}/{name}.ref{i}.png"), &b, W as u32, H as u32);
        }
        if *is_match {
            if same {
                any_match = true;
            } else {
                worst = Out::Fail(m, n);
            }
        } else if same {
            return Some(Out::Fail(0, 0));
        }
    }
    if !any_match {
        return Some(worst);
    }
    Some(if a.iter().all(|p| p & 0xffffff == 0xffffff) { Out::Blank } else { Out::Pass })
}

pub fn run(root: &str, filters: &[&str], a: &Args) -> i32 {
    let root: Arc<PathBuf> = Arc::new(std::path::absolute(root).unwrap());
    let mut list = vec![];
    if filters.is_empty() {
        files(&root.join("css"), &mut list);
    }
    for f in filters {
        let p = root.join(f);
        if p.is_file() {
            list.push(p);
        } else {
            files(&p, &mut list);
        }
    }
    if let Some(m) = a.get("--match") {
        list.retain(|p| p.to_string_lossy().contains(m));
    }
    let list = Arc::new(list);
    let save: Option<Arc<str>> = a.get("--save").map(|s| s.into());
    if let Some(d) = &save {
        let _ = std::fs::create_dir_all(&**d);
    }
    let jobs: usize = a.get("--jobs").and_then(|s| s.parse().ok()).unwrap_or(6);
    let next = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel::<(usize, Option<Out>, f32)>();
    for _ in 0..jobs {
        let (list, root, next, tx, save) = (list.clone(), root.clone(), next.clone(), tx.clone(), save.clone());
        let verbose = a.has("--verbose");
        std::thread::spawn(move || {
            let mut child: Option<Worker> = None;
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= list.len() {
                    return;
                }
                let t0 = std::time::Instant::now();
                let w = child.get_or_insert_with(|| Worker::new(&root, save.as_deref(), verbose));
                let r = match w.ask(&list[i]) {
                    Ok(r) => r,
                    Err(o) => {
                        // A hung or dead worker is replaced.
                        let _ = w.child.kill();
                        let _ = w.child.wait();
                        child = None;
                        Some(o)
                    }
                };
                if tx.send((i, r, t0.elapsed().as_secs_f32())).is_err() {
                    return;
                }
            }
        });
    }
    drop(tx);
    let mut res: BTreeMap<usize, Out> = BTreeMap::new();
    let mut slow = vec![];
    for (i, r, t) in rx {
        slow.push((t, i));
        if let Some(r) = r {
            res.insert(i, r);
        }
    }
    if a.has("--slow") {
        slow.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (t, i) in &slow[..slow.len().min(15)] {
            println!("{t:.2}s {}", list[*i].display());
        }
    }
    let rel = |i: usize| list[i].strip_prefix(&*root).unwrap().to_string_lossy().replace('\\', "/");
    let mut dirs: BTreeMap<String, [u32; 6]> = BTreeMap::new();
    let mut tsv = String::new();
    for (&i, r) in &res {
        let n = rel(i);
        let mut it = n.split('/');
        let mut key = it.next().unwrap_or("").to_owned();
        let deep = if n.starts_with("css/CSS2/") { 2 } else { 1 };
        for p in it.take(deep) {
            key = format!("{key}/{p}");
        }
        let (c, s) = match r {
            Out::Pass => (0, "PASS".to_owned()),
            Out::Blank => (1, "BLANK".into()),
            Out::Fail(m, c) => (2, format!("FAIL\tmax {m} px {c}")),
            Out::Crash => (3, "CRASH".into()),
            Out::Timeout => (4, "TIMEOUT".into()),
            Out::Skip(w) => (5, format!("SKIP\t{w}")),
        };
        dirs.entry(key).or_default()[c] += 1;
        tsv += &format!("{n}\t{s}\n");
    }
    if let Some(p) = a.get("--list") {
        let _ = std::fs::write(p, &tsv);
    } else if res.len() <= 40 {
        print!("{tsv}");
    }
    let mut sum = [0; 6];
    println!("{:<34}{:>6}{:>6}{:>6}{:>6}{:>6}{:>6}{:>8}", "directory", "pass", "blank", "fail", "crash", "hang", "skip", "rate");
    for (k, v) in dirs.iter().map(|(k, v)| (&**k, *v)).collect::<Vec<_>>() {
        row(k, &v);
        for i in 0..6 {
            sum[i] += v[i];
        }
    }
    row("total", &sum);
    i32::from(sum[2] + sum[3] + sum[4] > 0)
}
fn row(k: &str, v: &[u32; 6]) {
    let run = v[..5].iter().sum::<u32>();
    println!("{k:<34}{:>6}{:>6}{:>6}{:>6}{:>6}{:>6}{:>7.1}%", v[0], v[1], v[2], v[3], v[4], v[5], (v[0] + v[1]) as f32 * 100.0 / run.max(1) as f32);
}

struct Worker {
    child: std::process::Child,
    to: std::process::ChildStdin,
    from: mpsc::Receiver<String>,
}
impl Worker {
    fn new(root: &Path, save: Option<&str>, verbose: bool) -> Worker {
        use std::process::{Command, Stdio};
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.arg("reftest-worker").arg(root).stdin(Stdio::piped()).stdout(Stdio::piped());
        if let Some(s) = save {
            c.args(["--save", s]);
        }
        if !verbose {
            c.stderr(Stdio::null());
        }
        let mut child = c.spawn().unwrap();
        let to = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, from) = mpsc::channel();
        std::thread::spawn(move || {
            for l in std::io::BufRead::lines(std::io::BufReader::new(out)).map_while(Result::ok) {
                let _ = tx.send(l);
            }
        });
        Worker { child, to, from }
    }
    fn ask(&mut self, p: &Path) -> Result<Option<Out>, Out> {
        use std::io::Write;
        writeln!(self.to, "{}", p.display()).map_err(|_| Out::Crash)?;
        match self.from.recv_timeout(Duration::from_secs(8)) {
            Ok(l) => {
                let v: Vec<&str> = l.split(' ').collect();
                Ok(match v[0] {
                    "none" => None,
                    "pass" => Some(Out::Pass),
                    "blank" => Some(Out::Blank),
                    "fail" => Some(Out::Fail(v[1].parse().unwrap_or(0), v[2].parse().unwrap_or(0))),
                    "script" => Some(Out::Skip("script")),
                    "noref" => Some(Out::Skip("missing reference")),
                    _ => Some(Out::Crash),
                })
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Err(Out::Timeout),
            Err(_) => Err(Out::Crash),
        }
    }
}

/// Child process: reads test paths, answers one line each.
pub fn worker(root: &str, a: &Args) -> i32 {
    let root = PathBuf::from(root);
    let mut fonts = Rc::new(FontCx::new());
    for l in std::io::stdin().lines().map_while(Result::ok) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| one(Path::new(&l), &root, a.get("--save"), &fonts)));
        let r = r.unwrap_or_else(|_| {
            fonts = Rc::new(FontCx::new());
            Some(Out::Crash)
        });
        match r {
            None => println!("none"),
            Some(Out::Pass) => println!("pass"),
            Some(Out::Blank) => println!("blank"),
            Some(Out::Fail(a, b)) => println!("fail {a} {b}"),
            Some(Out::Skip("script")) => println!("script"),
            Some(Out::Skip(_)) => println!("noref"),
            _ => println!("crash"),
        }
    }
    0
}
