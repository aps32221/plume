//! System font lookup. Common families resolve through a static table without touching the rest of
//! the font directory; anything else triggers one scan that reads only `name`/`OS/2` headers.
use crate::atom::FxMap;
use super::weight_distance;
use std::path::PathBuf;
use std::sync::Arc;

pub enum FontFile {
    Mapped(memmap2::Mmap),
    Owned(Vec<u8>),
}
impl FontFile {
    pub fn data(&self) -> &[u8] {
        match self {
            FontFile::Mapped(m) => m,
            FontFile::Owned(v) => v,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub weight: u16,
    pub italic: bool,
    pub stretch: u16,
    pub variable: bool,
}
#[derive(Clone)]
struct Entry {
    path: Arc<PathBuf>,
    index: u32,
    info: Info,
}

pub struct FontDb {
    families: FxMap<String, Vec<Entry>>,
    files: FxMap<PathBuf, Option<Arc<FontFile>>>,
    scanned: bool,
}

/// family, [(file, collection index, weight, italic)]
type Known = (&'static str, &'static [(&'static str, u32, u16, bool)]);
#[rustfmt::skip]
static KNOWN: &[Known] = &[
    ("arial", &[("arial.ttf",0,400,false),("arialbd.ttf",0,700,false),("ariali.ttf",0,400,true),("arialbi.ttf",0,700,true),("ariblk.ttf",0,900,false)]),
    ("arial black", &[("ariblk.ttf",0,900,false)]),
    ("times new roman", &[("times.ttf",0,400,false),("timesbd.ttf",0,700,false),("timesi.ttf",0,400,true),("timesbi.ttf",0,700,true)]),
    ("courier new", &[("cour.ttf",0,400,false),("courbd.ttf",0,700,false),("couri.ttf",0,400,true),("courbi.ttf",0,700,true)]),
    ("consolas", &[("consola.ttf",0,400,false),("consolab.ttf",0,700,false),("consolai.ttf",0,400,true),("consolaz.ttf",0,700,true)]),
    ("segoe ui", &[("segoeui.ttf",0,400,false),("segoeuib.ttf",0,700,false),("segoeuii.ttf",0,400,true),("segoeuiz.ttf",0,700,true),("segoeuil.ttf",0,300,false),("seguisb.ttf",0,600,false),("seguisbi.ttf",0,600,true),("seguili.ttf",0,300,true),("segoeuisl.ttf",0,350,false),("seguisli.ttf",0,350,true),("seguibl.ttf",0,900,false),("seguibli.ttf",0,900,true)]),
    ("georgia", &[("georgia.ttf",0,400,false),("georgiab.ttf",0,700,false),("georgiai.ttf",0,400,true),("georgiaz.ttf",0,700,true)]),
    ("verdana", &[("verdana.ttf",0,400,false),("verdanab.ttf",0,700,false),("verdanai.ttf",0,400,true),("verdanaz.ttf",0,700,true)]),
    ("tahoma", &[("tahoma.ttf",0,400,false),("tahomabd.ttf",0,700,false)]),
    ("trebuchet ms", &[("trebuc.ttf",0,400,false),("trebucbd.ttf",0,700,false),("trebucit.ttf",0,400,true),("trebucbi.ttf",0,700,true)]),
    ("comic sans ms", &[("comic.ttf",0,400,false),("comicbd.ttf",0,700,false),("comici.ttf",0,400,true),("comicz.ttf",0,700,true)]),
    ("impact", &[("impact.ttf",0,400,false)]),
    ("cambria", &[("cambria.ttc",0,400,false),("cambriab.ttf",0,700,false),("cambriai.ttf",0,400,true),("cambriaz.ttf",0,700,true)]),
    ("cambria math", &[("cambria.ttc",1,400,false)]),
    ("calibri", &[("calibri.ttf",0,400,false),("calibrib.ttf",0,700,false),("calibrii.ttf",0,400,true),("calibriz.ttf",0,700,true)]),
    ("segoe ui emoji", &[("seguiemj.ttf",0,400,false)]),
    ("segoe ui symbol", &[("seguisym.ttf",0,400,false)]),
    ("microsoft jhenghei", &[("msjh.ttc",0,400,false),("msjhbd.ttc",0,700,false),("msjhl.ttc",0,300,false)]),
    ("microsoft jhenghei ui", &[("msjh.ttc",1,400,false),("msjhbd.ttc",1,700,false),("msjhl.ttc",1,300,false)]),
    ("microsoft yahei", &[("msyh.ttc",0,400,false),("msyhbd.ttc",0,700,false),("msyhl.ttc",0,300,false)]),
    ("microsoft yahei ui", &[("msyh.ttc",1,400,false),("msyhbd.ttc",1,700,false),("msyhl.ttc",1,300,false)]),
    ("malgun gothic", &[("malgun.ttf",0,400,false),("malgunbd.ttf",0,700,false)]),
    ("nirmala ui", &[("nirmala.ttc",0,400,false),("nirmala.ttf",0,400,false),("nirmalab.ttf",0,700,false)]),
    ("leelawadee ui", &[("leelawui.ttf",0,400,false),("leelauib.ttf",0,700,false)]),
];

fn alias(n: &str) -> &str {
    // Windows' own FontSubstitutes entries plus localized names.
    match n {
        "helvetica" => "arial",
        "times" | "tms rmn" => "times new roman",
        "courier" => "courier new",
        "ms shell dlg" | "ms sans serif" | "ms shell dlg 2" => "tahoma",
        "微軟正黑體" => "microsoft jhenghei",
        "微软雅黑" | "微軟雅黑體" => "microsoft yahei",
        n => n,
    }
}

fn dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if cfg!(windows) {
        v.push(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
        }
    } else {
        for d in ["/usr/share/fonts", "/usr/local/share/fonts", "/System/Library/Fonts", "/Library/Fonts"] {
            v.push(d.into());
        }
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(&h).join(".fonts"));
            v.push(PathBuf::from(h).join(".local/share/fonts"));
        }
    }
    v
}

/// The installed faces of a family in the table.
fn known(family: &str) -> Option<Vec<Entry>> {
    let k = KNOWN.iter().find(|k| cfg!(windows) && k.0 == family)?;
    let dir = &dirs()[0];
    let face = |&(f, index, weight, italic): &(&str, u32, u16, bool)| {
        let p = dir.join(f);
        p.exists().then(|| Entry { path: Arc::new(p), index, info: Info { weight, italic, stretch: 100, variable: false } })
    };
    Some(k.1.iter().filter_map(face).collect::<Vec<_>>()).filter(|v| !v.is_empty())
}

type Found = ((Arc<FontFile>, u32), Info);

impl FontDb {
    pub fn new() -> Self {
        FontDb { families: Default::default(), files: Default::default(), scanned: false }
    }

    pub fn find(&mut self, family: &str, weight: u16, italic: bool, stretch: u16) -> Option<Found> {
        let family = alias(family.trim());
        if !self.families.contains_key(family) {
            match known(family) {
                Some(v) => drop(self.families.insert(family.to_owned(), v)),
                None => self.scan(),
            }
        }
        let faces = self.families.get(family)?;
        let best = faces.iter().min_by_key(|e| {
            let w = if e.info.variable { 0 } else { weight_distance(weight, e.info.weight, e.info.weight) };
            (e.info.stretch.abs_diff(stretch), (e.info.italic != italic) as u32, w)
        })?;
        let (path, index, info) = (best.path.clone(), best.index, best.info);
        Some(((self.file(&path)?, index), info))
    }

    fn file(&mut self, p: &PathBuf) -> Option<Arc<FontFile>> {
        self.files
            .entry(p.clone())
            .or_insert_with(|| {
                let f = std::fs::File::open(p).ok()?;
                // SAFETY: system font files are not modified in place while mapped.
                let m = unsafe { memmap2::Mmap::map(&f).ok()? };
                Some(Arc::new(FontFile::Mapped(m)))
            })
            .clone()
    }

    pub fn any(&mut self) -> Option<String> {
        self.scan();
        self.families.keys().next().cloned()
    }

    fn scan(&mut self) {
        if std::mem::replace(&mut self.scanned, true) {
            return;
        }
        // The table comes first, so that what a family contains never depends on when the scan ran.
        for k in KNOWN {
            if !self.families.contains_key(k.0) {
                if let Some(v) = known(k.0) {
                    self.families.insert(k.0.to_owned(), v);
                }
            }
        }
        let tabled: Vec<String> = KNOWN.iter().map(|k| k.0.to_owned()).filter(|k| self.families.contains_key(k)).collect();
        let mut stack = dirs();
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let ext = p.extension().map(|e| e.to_ascii_lowercase());
                if matches!(ext.as_ref().and_then(|e| e.to_str()), Some("ttf" | "otf" | "ttc" | "otc")) {
                    let _ = self.index_file(p, &tabled);
                }
            }
        }
    }

    fn index_file(&mut self, p: PathBuf, tabled: &[String]) -> Option<()> {
        let f = std::fs::File::open(&p).ok()?;
        // SAFETY: as in `file`.
        let m = unsafe { memmap2::Mmap::map(&f).ok()? };
        let d: &[u8] = &m;
        let u16at = |o: usize| d.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
        let u32at = |o: usize| d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let offsets: Vec<usize> = if d.get(..4)? == b"ttcf" { (0..u32at(8)?.min(64)).filter_map(|i| u32at(12 + i * 4)).collect() } else { vec![0] };
        let path = Arc::new(p.clone());
        for (index, off) in offsets.into_iter().enumerate() {
            let n = u16at(off + 4)? as usize;
            let table = |tag: &[u8]| (0..n).find_map(|i| (d.get(off + 12 + i * 16..off + 16 + i * 16)? == tag).then(|| u32at(off + 20 + i * 16))?);
            let mut info = Info { weight: 400, italic: false, stretch: 100, variable: table(b"fvar").is_some() };
            if let Some(o) = table(b"OS/2") {
                info.weight = u16at(o + 4)?.clamp(1, 1000);
                info.stretch = *[100, 50, 62, 75, 87, 100, 112, 125, 150, 200].get(u16at(o + 6)? as usize).unwrap_or(&100);
                info.italic = u16at(o + 62)? & 1 != 0;
            }
            let Some(name) = table(b"name") else { continue };
            let (cnt, strs) = (u16at(name + 2)? as usize, name + u16at(name + 4)? as usize);
            let mut names: Vec<String> = vec![];
            for i in 0..cnt {
                let r = name + 6 + i * 12;
                let (plat, id) = (u16at(r)?, u16at(r + 6)?);
                if !matches!(id, 1 | 4 | 16) || !matches!(plat, 0 | 3) {
                    continue;
                }
                let (len, o) = (u16at(r + 8)? as usize, strs + u16at(r + 10)? as usize);
                let Some(raw) = d.get(o..o + len) else { continue };
                let s: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect();
                let s = String::from_utf16_lossy(&s).to_lowercase();
                if !names.contains(&s) {
                    names.push(s);
                }
            }
            for s in names {
                if tabled.contains(&s) {
                    continue;
                }
                self.families.entry(s).or_default().push(Entry { path: path.clone(), index: index as u32, info });
            }
        }
        Some(())
    }
}
