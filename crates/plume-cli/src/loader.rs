//! Loads pages and their resources from disk. Web-platform-test URLs map into the checkout.
use plume::css::media::MediaEnv;
use plume::page::{Page, Response};
use plume::paint::list::IRect;
use plume::text::FontCx;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use url::Url;

pub fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "xht" | "xhtml" => "application/xhtml+xml",
        "svg" => "image/svg+xml",
        "css" => "text/css",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "xml" => "application/xml",
        _ => "",
    }
}

fn to_path(u: &Url, root: Option<&Path>) -> Option<PathBuf> {
    if u.scheme() == "file" {
        return u.to_file_path().ok();
    }
    Some(root?.join(plume::page::percent(u.path()).trim_start_matches('/')))
}
pub fn fetch(u: &str, root: Option<&Path>) -> Option<Response> {
    // Only the script host looks at error pages.
    if u.contains("status(404)") {
        return None;
    }
    let url = Url::parse(u).ok()?;
    let p = to_path(&url, root)?;
    let bytes = std::fs::read(&p).ok()?;
    let mut ct = mime(&p).to_owned();
    // `.headers` files set response headers in web-platform-tests.
    if root.is_some() {
        let mut h = p.into_os_string();
        h.push(".headers");
        if let Ok(h) = std::fs::read_to_string(h) {
            if let Some(v) = h.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-type:").map(|v| v.trim().to_owned())) {
                ct = v;
            }
        }
    }
    Some(Response { bytes, content_type: ct, url: u.to_owned() })
}

pub fn open(file: &str, fonts: Rc<FontCx>, env: MediaEnv) -> Option<Page> {
    let p = std::path::absolute(file).ok()?;
    let bytes = std::fs::read(&p).ok()?;
    let url = Url::from_file_path(&p).ok()?;
    Some(Page::from_bytes(&bytes, mime(&p), url, fonts, env, false))
}

/// Lay out, loading whatever is asked for, until nothing more is.
pub fn settle(p: &mut Page, root: Option<&Path>) {
    for _ in 0..12 {
        p.update();
        let rq = p.take_requests();
        if rq.is_empty() {
            return;
        }
        for r in rq {
            let d = fetch(&r.url, root);
            p.deliver(&r, d);
        }
    }
}

/// Render, loading images that only painting asked for (backgrounds, masks).
pub fn render(p: &mut Page, root: Option<&Path>, px: &mut [u32], area: IRect, scale: f32) {
    for _ in 0..4 {
        px.fill(0);
        p.render(px, area, area.w() as usize, scale);
        let rq = p.take_requests();
        if rq.is_empty() {
            return;
        }
        for r in rq {
            let d = fetch(&r.url, root);
            p.deliver(&r, d);
        }
    }
}

pub fn save_png(path: &str, px: &[u32], w: u32, h: u32) {
    let raw: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    if let Err(e) = image::save_buffer(path, &raw, w, h, image::ExtendedColorType::Rgb8) {
        eprintln!("{path}: {e}");
    }
}
