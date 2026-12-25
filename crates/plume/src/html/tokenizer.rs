//! Pull tokenizer. The whole input is in memory, so each construct is scanned directly instead of
//! stepping a per-character state machine; the observable token stream is the one the spec defines
//! (verified against html5lib-tests).

use super::entities::ENTITIES;
use crate::atom::{t, Atom};
use crate::dom::{Attr, AttrNs};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Data,
    Rcdata,
    Rawtext,
    Script,
    Plaintext,
    Cdata,
}

#[derive(Debug, Clone)]
pub struct Tag {
    pub name: Atom,
    pub attrs: Vec<Attr>,
    pub self_closing: bool,
}

#[derive(Debug, Clone)]
pub struct DoctypeTok {
    pub name: Option<String>,
    pub public: Option<String>,
    pub system: Option<String>,
    pub force_quirks: bool,
}

#[derive(Debug, Clone)]
pub enum Token {
    Doctype(DoctypeTok),
    Start(Tag),
    End(Tag),
    Text(String),
    Comment(String),
    Pi(String, String),
    Eof,
}

pub struct Tokenizer {
    pub input: String,
    pub pos: usize,
    pub state: State,
    /// Name of the last start tag, for the "appropriate end tag" check.
    pub last_start: Atom,
    /// Set by the tree builder while the adjusted current node is foreign.
    pub allow_cdata: bool,
}

#[inline]
fn is_ws(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | b'\x0c' | b' ')
}

impl Tokenizer {
    pub fn new(mut input: String) -> Self {
        if input.as_bytes().contains(&b'\r') {
            input = input.replace("\r\n", "\n").replace('\r', "\n");
        }
        Tokenizer { input, pos: 0, state: State::Data, last_start: t::empty, allow_cdata: false }
    }
    #[inline]
    fn b(&self) -> &[u8] {
        self.input.as_bytes()
    }
    #[inline]
    fn at(&self, i: usize) -> Option<u8> {
        self.b().get(i).copied()
    }

    pub fn next_token(&mut self) -> Token {
        let mut text = String::new();
        loop {
            if self.pos >= self.input.len() {
                return if text.is_empty() { Token::Eof } else { Token::Text(text) };
            }
            let mark = match self.state {
                State::Data => self.scan_data(&mut text),
                State::Plaintext => {
                    push_replacing_nul(&mut text, &self.input[self.pos..]);
                    self.pos = self.input.len();
                    false
                }
                State::Cdata => {
                    let rest = &self.input[self.pos..];
                    let end = rest.find("]]>");
                    text.push_str(&rest[..end.unwrap_or(rest.len())]);
                    self.pos += end.map_or(rest.len(), |e| e + 3);
                    if end.is_some() {
                        self.state = State::Data;
                    }
                    false
                }
                State::Rcdata | State::Rawtext => self.scan_raw(&mut text),
                State::Script => self.scan_script(&mut text),
            };
            if !mark {
                continue;
            }
            // At real markup. Flush text first; the markup is parsed on the next call.
            if !text.is_empty() {
                return Token::Text(text);
            }
            if let Some(tok) = self.markup() {
                return tok;
            }
        }
    }

    /// Accumulate character data; true when stopped at markup.
    fn scan_data(&mut self, text: &mut String) -> bool {
        loop {
            let start = self.pos;
            let b = self.input.as_bytes();
            let mut i = start;
            while i < b.len() && b[i] != b'<' && b[i] != b'&' {
                i += 1;
            }
            text.push_str(&self.input[start..i]);
            self.pos = i;
            match self.at(i) {
                None => return false,
                Some(b'&') => self.char_ref(text, false),
                _ => match self.at(i + 1) {
                    Some(c) if c.is_ascii_alphabetic() || c == b'!' || c == b'?' => return true,
                    Some(b'/') if self.at(i + 2).is_some() => return true,
                    _ => {
                        text.push('<');
                        self.pos += 1;
                    }
                },
            }
        }
    }

    /// Is there an end tag matching the last start tag at `i` (pointing at `<`)?
    fn end_tag_at(&self, i: usize) -> bool {
        let name = self.last_start.as_str().as_bytes();
        let b = &self.b()[i..];
        !name.is_empty()
            && b.len() > name.len() + 2
            && b[1] == b'/'
            && b[2..2 + name.len()].eq_ignore_ascii_case(name)
            && (is_ws(b[2 + name.len()]) || matches!(b[2 + name.len()], b'/' | b'>'))
    }

    fn scan_raw(&mut self, text: &mut String) -> bool {
        let rc = self.state == State::Rcdata;
        loop {
            let start = self.pos;
            let b = self.input.as_bytes();
            let mut i = start;
            while i < b.len() && b[i] != b'<' && !(rc && b[i] == b'&') {
                i += 1;
            }
            push_replacing_nul(text, &self.input[start..i]);
            self.pos = i;
            match self.at(i) {
                None => return false,
                Some(b'&') => self.char_ref(text, false),
                _ if self.end_tag_at(i) => {
                    self.state = State::Data;
                    return true;
                }
                _ => {
                    text.push('<');
                    self.pos += 1;
                }
            }
        }
    }

    fn scan_script(&mut self, text: &mut String) -> bool {
        // 0 = script data, 1 = escaped, 2 = double escaped
        let mut esc = 0;
        let mut esc_start = 0;
        let start = self.pos;
        let mut i = start;
        let word = |b: &[u8], at: usize| {
            b.len() > at + 6 && b[at..at + 6].eq_ignore_ascii_case(b"script") && (is_ws(b[at + 6]) || matches!(b[at + 6], b'/' | b'>'))
        };
        loop {
            let b = self.input.as_bytes();
            if i >= b.len() {
                push_replacing_nul(text, &self.input[start..]);
                self.pos = self.input.len();
                return false;
            }
            match b[i] {
                b'<' => {
                    if esc < 2 && self.end_tag_at(i) {
                        push_replacing_nul(text, &self.input[start..i]);
                        self.pos = i;
                        self.state = State::Data;
                        return true;
                    }
                    if esc == 0 && b[i..].starts_with(b"<!--") {
                        esc = 1;
                        esc_start = i + 2;
                        i += 4;
                        continue;
                    }
                    if esc == 1 && word(b, i + 1) {
                        esc = 2;
                    } else if esc == 2 && b.get(i + 1) == Some(&b'/') && word(b, i + 2) {
                        esc = 1;
                    }
                }
                b'>' if esc > 0 && i >= esc_start + 2 && b[i - 1] == b'-' && b[i - 2] == b'-' => esc = 0,
                _ => {}
            }
            i += 1;
        }
    }

    /// Parse the construct at `<`. `None` when it produces no token (`</>`, or EOF inside a tag).
    fn markup(&mut self) -> Option<Token> {
        let p = self.pos;
        match self.at(p + 1) {
            Some(b'!') => {
                let rest = &self.b()[p + 2..];
                if rest.starts_with(b"--") {
                    self.pos = p + 4;
                    return Some(Token::Comment(self.comment()));
                }
                if rest.len() >= 7 && rest[..7].eq_ignore_ascii_case(b"doctype") {
                    self.pos = p + 9;
                    return Some(Token::Doctype(self.doctype()));
                }
                if self.allow_cdata && rest.starts_with(b"[CDATA[") {
                    self.pos = p + 9;
                    self.state = State::Cdata;
                    return None;
                }
                self.pos = p + 2;
                Some(Token::Comment(self.bogus_comment()))
            }
            Some(b'?') => self.pi(),
            Some(b'/') => match self.at(p + 2) {
                Some(c) if c.is_ascii_alphabetic() => {
                    self.pos = p + 2;
                    let mut tag = self.tag()?;
                    tag.attrs.clear();
                    Some(Token::End(tag))
                }
                Some(b'>') => {
                    self.pos = p + 3;
                    None
                }
                _ => {
                    self.pos = p + 2;
                    Some(Token::Comment(self.bogus_comment()))
                }
            },
            _ => {
                self.pos = p + 1;
                let tag = self.tag()?;
                self.last_start = tag.name;
                Some(Token::Start(tag))
            }
        }
    }

    fn bogus_comment(&mut self) -> String {
        let rest = &self.input[self.pos..];
        let end = rest.find('>');
        let mut s = String::new();
        push_replacing_nul(&mut s, &rest[..end.unwrap_or(rest.len())]);
        self.pos += end.map_or(rest.len(), |e| e + 1);
        s
    }

    fn comment(&mut self) -> String {
        let rest = &self.input[self.pos..];
        let b = rest.as_bytes();
        for (pre, n) in [(&b">"[..], 1), (b"->", 2)] {
            if b.starts_with(pre) {
                self.pos += n;
                return String::new();
            }
        }
        let mut i = 0;
        let (end, skip) = loop {
            match b[i..].iter().position(|&c| c == b'-') {
                None => break (b.len(), 0),
                Some(o) => {
                    i += o;
                    if b[i..].starts_with(b"-->") {
                        break (i, 3);
                    }
                    if b[i..].starts_with(b"--!>") {
                        break (i, 4);
                    }
                    i += 1;
                }
            }
        };
        let mut data = &rest[..end];
        if skip == 0 {
            data = data.strip_suffix("--!").or(data.strip_suffix("--")).or(data.strip_suffix('-')).unwrap_or(data);
        }
        let mut s = String::new();
        push_replacing_nul(&mut s, data);
        self.pos += end + skip;
        s
    }

    fn pi(&mut self) -> Option<Token> {
        let p = self.pos + 2;
        let b = self.b();
        let mut i = p;
        if b.get(i).is_none() {
            self.pos = b.len();
            return None;
        }
        if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b'_')) {
                i += 1;
            }
            if i >= b.len() {
                self.pos = b.len();
                return None;
            }
            let target = &self.input[p..i];
            let ok = is_ws(b[i]) || matches!(b[i], b'?' | b'>');
            if ok && !target.eq_ignore_ascii_case("xml") && !target.eq_ignore_ascii_case("xml-stylesheet") {
                while i < b.len() && is_ws(b[i]) {
                    i += 1;
                }
                let Some(e) = b[i..].iter().position(|&c| c == b'>') else {
                    self.pos = b.len();
                    return None;
                };
                let mut data = &self.input[i..i + e];
                data = data.strip_suffix('?').unwrap_or(data);
                let tok = Token::Pi(target.to_owned(), data.to_owned());
                self.pos = i + e + 1;
                return Some(tok);
            }
        }
        self.pos += 1; // the bogus comment keeps the '?'
        Some(Token::Comment(self.bogus_comment()))
    }

    fn skip_ws(&mut self) {
        while self.at(self.pos).is_some_and(is_ws) {
            self.pos += 1;
        }
    }

    /// Tag name and attributes; `None` at EOF (the partial tag is dropped).
    fn tag(&mut self) -> Option<Tag> {
        let s = self.pos;
        let b = self.b();
        let mut i = s;
        while i < b.len() && !is_ws(b[i]) && b[i] != b'/' && b[i] != b'>' {
            i += 1;
        }
        let name = intern_lower(&self.input[s..i]);
        self.pos = i;
        let mut tag = Tag { name, attrs: Vec::new(), self_closing: false };
        loop {
            self.skip_ws();
            match self.at(self.pos) {
                None => return None,
                Some(b'>') => {
                    self.pos += 1;
                    return Some(tag);
                }
                Some(b'/') => {
                    self.pos += 1;
                    if self.at(self.pos) == Some(b'>') {
                        self.pos += 1;
                        tag.self_closing = true;
                        return Some(tag);
                    }
                    if self.at(self.pos).is_none() {
                        return None;
                    }
                }
                _ => self.attribute(&mut tag.attrs),
            }
        }
    }

    fn attribute(&mut self, attrs: &mut Vec<Attr>) {
        let s = self.pos;
        let b = self.b();
        let mut i = s + 1; // the first character is part of the name even when it is '='
        while i < b.len() && !is_ws(b[i]) && !matches!(b[i], b'/' | b'>' | b'=') {
            i += 1;
        }
        let name = intern_lower(&self.input[s..i]);
        self.pos = i;
        let mut value = String::new();
        self.skip_ws();
        if self.at(self.pos) == Some(b'=') {
            self.pos += 1;
            self.skip_ws();
            match self.at(self.pos) {
                Some(q @ (b'"' | b'\'')) => {
                    self.pos += 1;
                    self.attr_value(&mut value, |c| c == q);
                    self.pos = (self.pos + 1).min(self.input.len());
                }
                Some(b'>') | None => {}
                _ => self.attr_value(&mut value, |c| is_ws(c) || c == b'>'),
            }
        }
        if !attrs.iter().any(|a| a.name == name) {
            attrs.push(Attr { name, ns: AttrNs::None, value: value.into_boxed_str() });
        }
    }

    fn attr_value(&mut self, out: &mut String, stop: impl Fn(u8) -> bool) {
        loop {
            let s = self.pos;
            let b = self.input.as_bytes();
            let mut i = s;
            while i < b.len() && b[i] != b'&' && !stop(b[i]) {
                i += 1;
            }
            push_replacing_nul(out, &self.input[s..i]);
            self.pos = i;
            if self.at(i) == Some(b'&') {
                self.char_ref(out, true);
            } else {
                return;
            }
        }
    }

    fn doctype(&mut self) -> DoctypeTok {
        let mut d = DoctypeTok { name: None, public: None, system: None, force_quirks: false };
        self.skip_ws();
        let s = self.pos;
        while self.at(self.pos).is_some_and(|c| !is_ws(c) && c != b'>') {
            self.pos += 1;
        }
        if self.pos > s {
            d.name = Some(self.input[s..self.pos].to_ascii_lowercase().replace('\0', "\u{fffd}"));
        } else {
            d.force_quirks = true;
        }
        self.skip_ws();
        let rest = &self.b()[self.pos..];
        let kw = |k: &[u8]| rest.len() >= 6 && rest[..6].eq_ignore_ascii_case(k);
        let (public, system) = (kw(b"PUBLIC"), kw(b"SYSTEM"));
        if public || system {
            self.pos += 6;
            self.skip_ws();
            let mut ok = true;
            if public {
                d.public = self.doctype_id();
                ok = d.public.is_some() && !std::mem::take(&mut d.force_quirks);
                if !ok {
                    d.force_quirks = true;
                } else if self.at(self.pos.wrapping_sub(1)) == Some(b'>') {
                    // Id terminated abruptly by '>'.
                    d.force_quirks = true;
                    return d;
                }
                self.skip_ws();
            }
            if ok {
                let quoted = matches!(self.at(self.pos), Some(b'"' | b'\''));
                if quoted {
                    d.system = self.doctype_id();
                    if self.at(self.pos.wrapping_sub(1)) == Some(b'>') {
                        d.force_quirks = true;
                        return d;
                    }
                    self.skip_ws();
                } else if system || !matches!(self.at(self.pos), Some(b'>')) {
                    d.force_quirks = true;
                }
            }
        } else if !matches!(self.at(self.pos), Some(b'>') | None) {
            d.force_quirks = true;
        }
        if self.at(self.pos).is_none() {
            d.force_quirks = true;
        }
        while let Some(c) = self.at(self.pos) {
            self.pos += 1;
            if c == b'>' {
                break;
            }
        }
        d
    }

    /// Quoted identifier. Leaves `pos` after the closing quote, or after an early '>'.
    fn doctype_id(&mut self) -> Option<String> {
        let q = self.at(self.pos).filter(|c| matches!(c, b'"' | b'\''))?;
        self.pos += 1;
        let s = self.pos;
        while self.at(self.pos).is_some_and(|c| c != q && c != b'>') {
            self.pos += 1;
        }
        let v = self.input[s..self.pos].replace('\0', "\u{fffd}");
        if self.pos < self.input.len() {
            self.pos += 1;
        }
        Some(v)
    }

    /// Character reference at `&`.
    fn char_ref(&mut self, out: &mut String, in_attr: bool) {
        let p = self.pos;
        let b = self.input.as_bytes();
        self.pos += 1;
        match b.get(p + 1) {
            Some(b'#') => {
                let hex = matches!(b.get(p + 2), Some(b'x' | b'X'));
                let ds = p + if hex { 3 } else { 2 };
                let mut i = ds;
                let mut n: u32 = 0;
                while let Some(d) = b.get(i).and_then(|&c| (c as char).to_digit(if hex { 16 } else { 10 })) {
                    n = n.saturating_mul(if hex { 16 } else { 10 }).saturating_add(d).min(0x11_0000);
                    i += 1;
                }
                if i == ds {
                    out.push('&');
                    return;
                }
                if b.get(i) == Some(&b';') {
                    i += 1;
                }
                self.pos = i;
                out.push(numeric_ref(n));
            }
            Some(c) if c.is_ascii_alphanumeric() => {
                let (mut lo, mut hi) = (0usize, ENTITIES.len());
                let mut best = None;
                let mut n = 0;
                while let Some(&c) = b.get(p + 1 + n) {
                    if !(c.is_ascii_alphanumeric() || c == b';') {
                        break;
                    }
                    let key = |e: &(&str, &str)| e.0.as_bytes().get(n).copied().unwrap_or(0);
                    let r = &ENTITIES[lo..hi];
                    let l = r.partition_point(|e| key(e) < c);
                    let h = r.partition_point(|e| key(e) <= c);
                    if l == h {
                        break;
                    }
                    (lo, hi) = (lo + l, lo + h);
                    n += 1;
                    if ENTITIES[lo].0.len() == n {
                        best = Some((lo, n));
                    }
                }
                let Some((idx, n)) = best else {
                    out.push('&');
                    return;
                };
                let next = b.get(p + 1 + n);
                if in_attr && b[p + n] != b';' && next.is_some_and(|&c| c == b'=' || c.is_ascii_alphanumeric()) {
                    out.push('&');
                    return;
                }
                self.pos = p + 1 + n;
                out.push_str(ENTITIES[idx].1);
            }
            _ => out.push('&'),
        }
    }
}

fn numeric_ref(n: u32) -> char {
    const C1: [u32; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F,
        0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    let n = if (0x80..0xA0).contains(&n) { C1[n as usize - 0x80] } else { n };
    if n == 0 {
        return '\u{fffd}';
    }
    char::from_u32(n).unwrap_or('\u{fffd}')
}

fn push_replacing_nul(out: &mut String, s: &str) {
    if s.as_bytes().contains(&0) {
        out.push_str(&s.replace('\0', "\u{fffd}"));
    } else {
        out.push_str(s);
    }
}

fn intern_lower(s: &str) -> Atom {
    if s.bytes().any(|c| c.is_ascii_uppercase() || c == 0) {
        Atom::new(&s.to_ascii_lowercase().replace('\0', "\u{fffd}"))
    } else {
        Atom::new(s)
    }
}
