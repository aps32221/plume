//! Encoding sniffing: BOM, then transport charset, then a `<meta>` prescan, then UTF-8/legacy guess.
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

pub fn decode(bytes: &[u8], http_charset: Option<&str>) -> String {
    decode_named(bytes, http_charset).0
}
/// The text and the name of the encoding it was in.
pub fn decode_named(bytes: &[u8], http_charset: Option<&str>) -> (String, &'static str) {
    let mut told = true;
    let enc = if let Some((e, _)) = Encoding::for_bom(bytes) {
        e
    } else if let Some(e) = http_charset.and_then(|c| Encoding::for_label(c.trim().as_bytes())) {
        e
    } else if let Some(e) = prescan(&bytes[..bytes.len().min(4096)]) {
        e
    } else if match std::str::from_utf8(bytes) {
        Ok(_) => true,
        // Tolerate a multi-byte sequence cut off at the very end.
        Err(e) => e.error_len().is_none(),
    }
    {
        told = false;
        UTF_8
    } else {
        WINDOWS_1252
    };
    let name = if !told && bytes.is_ascii() { WINDOWS_1252.name() } else { enc.name() };
    (enc.decode(bytes).0.into_owned(), name)
}

fn prescan(b: &[u8]) -> Option<&'static Encoding> {
    let low = b.to_ascii_lowercase();
    let mut i = 0;
    while i < low.len() {
        if low[i..].starts_with(b"<!--") {
            i += low[i + 2..].windows(3).position(|w| w == b"-->")? + 5;
            continue;
        }
        if low[i..].starts_with(b"<meta") {
            let end = low[i..].iter().position(|&c| c == b'>').map_or(low.len(), |e| i + e);
            let tag = &low[i..end];
            if let Some(p) = tag.windows(7).position(|w| w == b"charset") {
                let mut j = p + 7;
                while j < tag.len() && tag[j].is_ascii_whitespace() {
                    j += 1;
                }
                if tag.get(j) == Some(&b'=') {
                    j += 1;
                    while j < tag.len() && (tag[j].is_ascii_whitespace() || tag[j] == b'"' || tag[j] == b'\'') {
                        j += 1;
                    }
                    let s = j;
                    while j < tag.len() && !matches!(tag[j], b'"' | b'\'' | b';' | b' ' | b'/' | b'\t' | b'\n') {
                        j += 1;
                    }
                    if let Some(e) = Encoding::for_label(&tag[s..j]) {
                        // A document that is readable as ASCII cannot really be UTF-16.
                        return Some(if e.name().starts_with("UTF-16") { UTF_8 } else { e });
                    }
                }
            }
            i = end;
        }
        i += 1;
    }
    None
}
