//! Running pages with script from disk, and web-platform-tests' script tests.
use crate::loader;
use plume::css::media::MediaEnv;
use plume::html::encoding;
use plume::page::{Page, Request};
use plume::text::FontCx;
use plume_js::{Host, Initiator, NetReq, NetResp, View};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use url::Url;

#[derive(Default)]
pub struct FileHost {
    root: Option<PathBuf>,
    quiet: bool,
    net: RefCell<Vec<(u32, Result<NetResp, String>)>>,
    res: RefCell<Vec<Request>>,
    store: RefCell<Vec<(bool, String, String)>>,
    pub report: RefCell<Option<String>>,
}
impl FileHost {
    fn load(&self, r: &NetReq) -> Result<NetResp, String> {
        let d = match plume::page::data_url(&r.url) {
            Some((b, ct)) => Some(plume::page::Response { bytes: b, content_type: ct, url: r.url.clone() }),
            None => loader::fetch(&r.url, self.root.as_deref()),
        };
        let d = d.ok_or("not found")?;
        // The test server's `?pipe=status(404)`.
        let status = r.url.split_once("status(").and_then(|s| s.1.split(')').next()?.parse().ok()).unwrap_or(200);
        Ok(NetResp { status, status_text: "OK".into(), url: d.url, headers: vec![("content-type".into(), d.content_type)], body: d.bytes, opaque: false })
    }
}
impl Host for FileHost {
    fn fetch(&self, id: u32, req: NetReq) {
        let r = self.load(&req);
        self.net.borrow_mut().push((id, r));
    }
    fn fetch_sync(&self, req: NetReq) -> Option<NetResp> {
        // The harness's reporting script is replaced by ours.
        if self.root.is_some() && req.url.ends_with("/resources/testharnessreport.js") {
            let js = "add_completion_callback((t, s) => console.log('\\u0001' + JSON.stringify([s.status, s.message, t.map(x => [x.status, x.name, x.message])])));setup({output:false});";
            return Some(NetResp { status: 200, url: req.url, body: js.into(), ..Default::default() });
        }
        self.load(&req).ok()
    }
    fn request(&self, r: Request, _: Option<&Initiator>) {
        self.res.borrow_mut().push(r);
    }
    fn storage(&self, session: bool, _: &str, op: u8, k: &str, v: &str) -> Option<String> {
        let mut s = self.store.borrow_mut();
        let i = s.iter().position(|x| x.0 == session && x.1 == k);
        match op {
            0 => return i.map(|i| s[i].2.clone()),
            1 => match i {
                Some(i) => s[i].2 = v.into(),
                None => s.push((session, k.into(), v.into())),
            },
            2 => drop(i.map(|i| s.remove(i))),
            _ => s.retain(|x| x.0 != session),
        }
        None
    }
    fn storage_keys(&self, session: bool, _: &str) -> Vec<String> {
        self.store.borrow().iter().filter(|x| x.0 == session).map(|x| x.1.clone()).collect()
    }
    fn log(&self, level: u8, msg: &str) {
        if let Some(j) = msg.strip_prefix('\u{1}') {
            *self.report.borrow_mut() = Some(j.into());
        } else if !self.quiet {
            println!("{}{msg}", ["· ", "", "! ", "✗ "][level.min(3) as usize]);
        }
    }
}

pub fn open(url: Url, html: Vec<u8>, ct: &str, root: Option<&Path>, quiet: bool, env: MediaEnv, fonts: Rc<FontCx>) -> (View, Rc<FileHost>) {
    let host = Rc::new(FileHost { root: root.map(Into::into), quiet, ..Default::default() });
    let page = Page::new(plume::dom::Document::new(), url, fonts, env);
    let v = View::new(page, host.clone(), true);
    if ct.contains("xhtml") || ct.contains("svg") || ct.contains("xml") {
        v.parse_xml(&encoding::decode(&html, None), ct);
    } else {
        let (t, e) = encoding::decode_named(&html, None);
        v.set_encoding(e);
        v.parse(t);
    }
    (v, host)
}

/// Drive the page until it is idle or `limit` passes. Returns when `done` says so.
pub fn spin(v: &View, h: &FileHost, limit: Duration, done: impl Fn() -> bool) {
    let t0 = Instant::now();
    while t0.elapsed() < limit && !done() {
        v.update();
        v.settle();
        let mut busy = false;
        for r in h.res.take() {
            let d = loader::fetch(&r.url, h.root.as_deref());
            v.deliver(&r, d);
            busy = true;
        }
        for (id, r) in h.net.take() {
            v.net_done(id, r);
            busy = true;
        }
        // Asked first: what a player did just before it went idle has still to be read.
        let playing = v.playing();
        v.media();
        v.run_timers();
        if v.wants_frame() {
            v.frame();
            busy = true;
        }
        if busy {
            continue;
        }
        match v.next_timer() {
            // Players run in real time.
            d if playing || v.playing() => std::thread::sleep(d.unwrap_or(Duration::MAX).min(Duration::from_millis(3))),
            Some(d) if h.quiet => v.advance(d + Duration::from_micros(10)),
            Some(d) => std::thread::sleep(d.min(Duration::from_millis(16))),
            None if v.complete() => return,
            None => {}
        }
    }
}

/// Wrap `.any.js` and `.window.js` tests the way the WPT server does.
fn wrap(js: &str, url: &str) -> String {
    let mut s = String::from("<!doctype html><meta charset=utf-8>");
    for l in js.lines().take_while(|l| l.starts_with("//")) {
        if let Some(t) = l.strip_prefix("// META: title=") {
            s += &format!("<title>{t}</title>");
        }
    }
    s += "<script src=/resources/testharness.js></script><script src=/resources/testharnessreport.js></script><script>self.GLOBAL={isWindow:()=>true,isWorker:()=>false,isShadowRealm:()=>false}</script>";
    for l in js.lines().take_while(|l| l.starts_with("//")) {
        if let Some(t) = l.strip_prefix("// META: script=") {
            s += &format!("<script src=\"{t}\"></script>");
        }
    }
    s + &format!("<div id=log></div><script src=\"{url}\"></script>")
}

/// One script test: (harness status, [(status, name, message)]).
pub fn test(root: &Path, rel: &str, fonts: &Rc<FontCx>) -> Option<(i64, Vec<(i64, String, String)>)> {
    let p = root.join(rel);
    let raw = std::fs::read(&p).ok()?;
    let url = Url::parse("http://web-platform.test:8000/").unwrap().join(rel).ok()?;
    let slow = raw.windows(4).any(|w| w == b"long");
    let (html, ct) = if rel.ends_with(".js") { (wrap(&String::from_utf8_lossy(&raw), rel.rsplit('/').next()?).into_bytes(), "text/html") } else { (raw, loader::mime(&p)) };
    let env = MediaEnv { width: 800.0, height: 600.0, dppx: 1.0, dark: false };
    let (v, h) = open(url, html, ct, Some(root), true, env, fonts.clone());
    // Browsers run these tests with sound allowed from the start.
    v.touch();
    spin(&v, &h, Duration::from_millis(if slow || rel.starts_with("media") { 12000 } else { 3000 }), || h.report.borrow().is_some());
    let r = h.report.borrow_mut().take()?;
    let j: serde_json::Value = serde_json::from_str(&r).ok()?;
    let t = j[2].as_array()?.iter().map(|x| (x[0].as_i64().unwrap_or(1), x[1].as_str().unwrap_or("").to_owned(), x[2].as_str().unwrap_or("").to_owned())).collect();
    Some((j[0].as_i64()?, t))
}

pub fn worker(root: &str) -> i32 {
    use std::io::{BufRead, Write};
    let fonts = Rc::new(FontCx::new());
    let out = std::io::stdout();
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        let r = test(Path::new(root), &l, &fonts);
        let j = match r {
            Some((s, t)) => serde_json::json!([s, t]),
            None => serde_json::json!([-1, []]),
        };
        let _ = writeln!(out.lock(), "{j}");
        let _ = out.lock().flush();
    }
    0
}

/// Run script tests in worker processes and summarise.
pub fn run(root: &str, filters: &[&str], verbose: bool, list: Option<&str>) -> i32 {
    use std::io::{BufRead, Write};
    use std::sync::{mpsc, Mutex};
    let mut files = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if !matches!(p.file_name().and_then(|n| n.to_str()), Some("resources" | "support" | "tools")) {
                    walk(&p, out);
                }
            } else {
                out.push(p);
            }
        }
    }
    for f in filters {
        let p = Path::new(root).join(f);
        if p.is_file() { files.push(p) } else { walk(&p, &mut files) }
    }
    let mut rels: Vec<String> = files
        .iter()
        .filter(|p| {
            let n = p.to_string_lossy();
            if n.contains("-ref.") || n.contains("tentative") || n.contains("-manual.") {
                return false;
            }
            if n.ends_with(".any.js") || n.ends_with(".window.js") {
                return true;
            }
            (n.ends_with(".html") || n.ends_with(".xhtml") || n.ends_with(".htm")) && std::fs::read(p).is_ok_and(|b| b.windows(14).any(|w| w == b"testharness.js"))
        })
        .map(|p| p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"))
        .collect();
    rels.sort();
    let total = rels.len();
    let queue = Mutex::new(rels.into_iter());
    let (tx, rx) = mpsc::channel();
    let mut res: Vec<(String, serde_json::Value)> = vec![];
    std::thread::scope(|s| {
        for _ in 0..5 {
            let (tx, queue) = (tx.clone(), &queue);
            s.spawn(move || {
                let mut w: Option<(std::process::Child, mpsc::Receiver<String>)> = None;
                loop {
                    let Some(rel) = queue.lock().unwrap().next() else { break };
                    let (c, r) = w.get_or_insert_with(|| {
                        let mut c = std::process::Command::new(std::env::current_exe().unwrap()).args(["wpt-worker", root]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(if std::env::var_os("PLUME_CHECK").is_some() { std::process::Stdio::inherit() } else { std::process::Stdio::null() }).spawn().unwrap();
                        let o = std::io::BufReader::new(c.stdout.take().unwrap());
                        let (t, r) = mpsc::channel();
                        std::thread::spawn(move || o.lines().map_while(Result::ok).for_each(|l| drop(t.send(l))));
                        (c, r)
                    });
                    let _ = writeln!(c.stdin.as_mut().unwrap(), "{rel}");
                    let v = match r.recv_timeout(Duration::from_secs(20)) {
                        Ok(l) => serde_json::from_str(&l).unwrap_or_default(),
                        Err(e) => {
                            let _ = c.kill();
                            let _ = c.wait();
                            w = None;
                            serde_json::json!([if e == mpsc::RecvTimeoutError::Timeout { -2 } else { -3 }, []])
                        }
                    };
                    let _ = tx.send((rel, v));
                }
                if let Some((mut c, _)) = w {
                    drop(c.stdin.take());
                    let _ = c.wait();
                }
            });
        }
        drop(tx);
        res.extend(rx.iter());
    });
    res.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut ok, mut all, mut clean, mut none, mut hang, mut crash) = (0, 0, 0, 0, 0, 0);
    let mut tsv = String::new();
    for (rel, v) in &res {
        let st = v[0].as_i64().unwrap_or(-3);
        let t = v[1].as_array().cloned().unwrap_or_default();
        let good = t.iter().filter(|x| x[0] == 0).count();
        match st {
            -1 => none += 1,
            -2 => hang += 1,
            -3 => crash += 1,
            _ => {}
        }
        ok += good;
        all += t.len();
        clean += (st == 0 && good == t.len()) as usize;
        tsv += &format!("{rel}\t{st}\t{good}\t{}\n", t.len());
        for x in t.iter().filter(|x| x[0] != 0) {
            tsv += &format!("\t{}\t{}\n", x[1].as_str().unwrap_or("").replace('\n', " "), x[2].as_str().unwrap_or("").replace('\n', " "));
            if verbose {
                println!("{rel}: {} — {}", x[1].as_str().unwrap_or(""), x[2].as_str().unwrap_or(""));
            }
        }
        if verbose && st != 0 {
            println!("{rel}: harness status {st}");
        }
    }
    if let Some(l) = list {
        let _ = std::fs::write(l, tsv);
    }
    println!("files {total}: {clean} fully pass, {none} no result, {hang} hang, {crash} crash; subtests {ok}/{all} ({:.1}%)", ok as f64 * 100.0 / (all.max(1)) as f64);
    0
}
