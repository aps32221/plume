//! css-syntax-3 tokenizer and a small cursor over the token list.
use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok<'a> {
    Ident(Cow<'a, str>),
    Function(Cow<'a, str>),
    At(Cow<'a, str>),
    /// `true` when the hash is a valid identifier (usable as an id selector).
    Hash(Cow<'a, str>, bool),
    Str(Cow<'a, str>),
    BadStr,
    Url(Cow<'a, str>),
    BadUrl,
    Delim(char),
    /// value, is-integer
    Num(f32, bool),
    Pct(f32),
    Dim(f32, Cow<'a, str>, bool),
    Ws,
    Colon,
    Semi,
    Comma,
    OpenSq,
    CloseSq,
    OpenParen,
    CloseParen,
    OpenCurly,
    CloseCurly,
    Cdo,
    Cdc,
}

#[derive(Clone, Debug)]
pub struct Token<'a> {
    pub t: Tok<'a>,
    pub start: u32,
    pub end: u32,
}

struct Lexer<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

fn name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}
fn name_char(c: u8) -> bool {
    name_start(c) || c.is_ascii_digit() || c == b'-'
}
fn ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// Tokenize `s`. Comments are dropped.
pub fn tokenize(s: &str) -> Vec<Token<'_>> {
    let mut l = Lexer { s, b: s.as_bytes(), i: 0 };
    let mut out = Vec::with_capacity(s.len() / 4);
    while l.i < l.b.len() {
        let start = l.i;
        if let Some(t) = l.next() {
            out.push(Token { t, start: start as u32, end: l.i as u32 });
        }
    }
    out
}

impl<'a> Lexer<'a> {
    fn at(&self, i: usize) -> u8 {
        self.b.get(i).copied().unwrap_or(0)
    }
    fn valid_escape(&self, i: usize) -> bool {
        self.at(i) == b'\\' && i + 1 < self.b.len() && !matches!(self.at(i + 1), b'\n' | b'\r' | b'\x0c')
    }
    fn ident_start(&self, i: usize) -> bool {
        match self.at(i) {
            b'-' => name_start(self.at(i + 1)) || self.at(i + 1) == b'-' || self.valid_escape(i + 1),
            b'\\' => self.valid_escape(i),
            c => i < self.b.len() && name_start(c),
        }
    }
    fn num_start(&self, i: usize) -> bool {
        match self.at(i) {
            b'+' | b'-' => self.at(i + 1).is_ascii_digit() || (self.at(i + 1) == b'.' && self.at(i + 2).is_ascii_digit()),
            b'.' => self.at(i + 1).is_ascii_digit(),
            c => c.is_ascii_digit(),
        }
    }
    /// Escape at `\`; returns the char and leaves `i` after it.
    fn escape(&mut self) -> char {
        self.i += 1;
        let s = self.i;
        while self.i < s + 6 && self.at(self.i).is_ascii_hexdigit() {
            self.i += 1;
        }
        if self.i > s {
            let v = u32::from_str_radix(&self.s[s..self.i], 16).unwrap_or(0);
            if ws(self.at(self.i)) {
                self.i += if self.at(self.i) == b'\r' && self.at(self.i + 1) == b'\n' { 2 } else { 1 };
            }
            return char::from_u32(v).filter(|&c| c != '\0').unwrap_or('\u{fffd}');
        }
        match self.s[self.i..].chars().next() {
            Some(c) => {
                self.i += c.len_utf8();
                if c == '\0' {
                    '\u{fffd}'
                } else {
                    c
                }
            }
            None => '\u{fffd}',
        }
    }
    fn name(&mut self) -> Cow<'a, str> {
        let s = self.i;
        while name_char(self.at(self.i)) && self.i < self.b.len() {
            self.i += 1;
        }
        if !self.valid_escape(self.i) && self.at(self.i) != 0 || self.i >= self.b.len() {
            return Cow::Borrowed(&self.s[s..self.i]);
        }
        let mut o = self.s[s..self.i].to_owned();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if name_char(c) {
                let s = self.i;
                while self.i < self.b.len() && name_char(self.b[self.i]) {
                    self.i += 1;
                }
                o.push_str(&self.s[s..self.i]);
            } else if self.valid_escape(self.i) {
                let c = self.escape();
                o.push(c);
            } else if c == 0 {
                o.push('\u{fffd}');
                self.i += 1;
            } else {
                break;
            }
        }
        Cow::Owned(o)
    }
    fn number(&mut self) -> (f32, bool) {
        let s = self.i;
        let mut int = true;
        if matches!(self.at(self.i), b'+' | b'-') {
            self.i += 1;
        }
        while self.at(self.i).is_ascii_digit() {
            self.i += 1;
        }
        if self.at(self.i) == b'.' && self.at(self.i + 1).is_ascii_digit() {
            int = false;
            self.i += 1;
            while self.at(self.i).is_ascii_digit() {
                self.i += 1;
            }
        }
        if matches!(self.at(self.i), b'e' | b'E') {
            let k = if matches!(self.at(self.i + 1), b'+' | b'-') { 2 } else { 1 };
            if self.at(self.i + k).is_ascii_digit() {
                int = false;
                self.i += k;
                while self.at(self.i).is_ascii_digit() {
                    self.i += 1;
                }
            }
        }
        let v: f64 = self.s[s..self.i].parse().unwrap_or(0.0);
        ((v.clamp(-3.0e38, 3.0e38)) as f32, int)
    }
    fn string(&mut self, q: u8) -> Tok<'a> {
        self.i += 1;
        let s = self.i;
        let mut owned: Option<String> = None;
        let mut run = s;
        loop {
            let c = self.at(self.i);
            if self.i >= self.b.len() || c == q {
                let tail = &self.s[run..self.i];
                self.i = (self.i + 1).min(self.b.len());
                return Tok::Str(match owned {
                    Some(o) => Cow::Owned(o + tail),
                    None => Cow::Borrowed(tail),
                });
            }
            match c {
                b'\n' | b'\r' | b'\x0c' => return Tok::BadStr,
                b'\\' => {
                    let mut o = owned.take().unwrap_or_default();
                    o.push_str(&self.s[run..self.i]);
                    if self.i + 1 >= self.b.len() {
                        self.i += 1;
                    } else if matches!(self.at(self.i + 1), b'\n' | b'\x0c' | b'\r') {
                        self.i += if self.at(self.i + 1) == b'\r' && self.at(self.i + 2) == b'\n' { 3 } else { 2 };
                    } else {
                        o.push(self.escape());
                    }
                    run = self.i;
                    owned = Some(o);
                }
                _ => self.i += 1,
            }
        }
    }
    fn url(&mut self) -> Tok<'a> {
        while ws(self.at(self.i)) {
            self.i += 1;
        }
        let mut o = String::new();
        loop {
            if self.i >= self.b.len() {
                return Tok::Url(o.into());
            }
            let c = self.b[self.i];
            match c {
                b')' => {
                    self.i += 1;
                    return Tok::Url(o.into());
                }
                _ if ws(c) => {
                    while ws(self.at(self.i)) {
                        self.i += 1;
                    }
                    if self.i >= self.b.len() || self.at(self.i) == b')' {
                        self.i = (self.i + 1).min(self.b.len());
                        return Tok::Url(o.into());
                    }
                    return self.bad_url();
                }
                b'"' | b'\'' | b'(' | 0..=8 | 0xb | 0xe..=0x1f | 0x7f => return self.bad_url(),
                b'\\' => {
                    if !self.valid_escape(self.i) {
                        return self.bad_url();
                    }
                    let c = self.escape();
                    o.push(c);
                }
                _ => {
                    let c = self.s[self.i..].chars().next().unwrap();
                    o.push(c);
                    self.i += c.len_utf8();
                }
            }
        }
    }
    fn bad_url(&mut self) -> Tok<'a> {
        while self.i < self.b.len() {
            if self.b[self.i] == b')' {
                self.i += 1;
                break;
            }
            if self.valid_escape(self.i) {
                self.escape();
            } else {
                self.i += 1;
            }
        }
        while !self.s.is_char_boundary(self.i) {
            self.i += 1;
        }
        Tok::BadUrl
    }
    fn next(&mut self) -> Option<Tok<'a>> {
        let c = self.b[self.i];
        let single = |l: &mut Self, t| {
            l.i += 1;
            Some(t)
        };
        match c {
            b'/' if self.at(self.i + 1) == b'*' => {
                self.i = self.s[self.i + 2..].find("*/").map_or(self.b.len(), |e| self.i + 2 + e + 2);
                None
            }
            _ if ws(c) => {
                while ws(self.at(self.i)) {
                    self.i += 1;
                }
                Some(Tok::Ws)
            }
            b'"' | b'\'' => Some(self.string(c)),
            b'#' if name_char(self.at(self.i + 1)) || self.valid_escape(self.i + 1) => {
                self.i += 1;
                let id = self.ident_start(self.i);
                Some(Tok::Hash(self.name(), id))
            }
            b'(' => single(self, Tok::OpenParen),
            b')' => single(self, Tok::CloseParen),
            b'[' => single(self, Tok::OpenSq),
            b']' => single(self, Tok::CloseSq),
            b'{' => single(self, Tok::OpenCurly),
            b'}' => single(self, Tok::CloseCurly),
            b',' => single(self, Tok::Comma),
            b':' => single(self, Tok::Colon),
            b';' => single(self, Tok::Semi),
            b'-' if self.b[self.i..].starts_with(b"-->") => {
                self.i += 3;
                Some(Tok::Cdc)
            }
            b'<' if self.b[self.i..].starts_with(b"<!--") => {
                self.i += 4;
                Some(Tok::Cdo)
            }
            b'@' if self.ident_start(self.i + 1) => {
                self.i += 1;
                Some(Tok::At(self.name()))
            }
            _ if self.num_start(self.i) => {
                let (v, int) = self.number();
                if self.at(self.i) == b'%' {
                    self.i += 1;
                    Some(Tok::Pct(v))
                } else if self.ident_start(self.i) {
                    Some(Tok::Dim(v, self.name(), int))
                } else {
                    Some(Tok::Num(v, int))
                }
            }
            _ if self.ident_start(self.i) => {
                let n = self.name();
                if self.at(self.i) != b'(' {
                    return Some(Tok::Ident(n));
                }
                self.i += 1;
                if n.eq_ignore_ascii_case("url") {
                    let mut j = self.i;
                    while ws(self.at(j)) {
                        j += 1;
                    }
                    if !matches!(self.at(j), b'"' | b'\'') {
                        return Some(self.url());
                    }
                }
                Some(Tok::Function(n))
            }
            _ => {
                let c = self.s[self.i..].chars().next().unwrap();
                self.i += c.len_utf8();
                Some(Tok::Delim(c))
            }
        }
    }
}

/// Cursor over a token slice. `peek`/`next` skip whitespace; `raw_*` do not.
#[derive(Clone)]
pub struct P<'a, 't> {
    pub t: &'t [Token<'a>],
    pub i: usize,
    pub src: &'a str,
}

impl<'a, 't> P<'a, 't> {
    pub fn new(t: &'t [Token<'a>], src: &'a str) -> Self {
        P { t, i: 0, src }
    }
    pub fn raw_peek(&self) -> Option<&'t Tok<'a>> {
        self.t.get(self.i).map(|t| &t.t)
    }
    pub fn raw_next(&mut self) -> Option<&'t Tok<'a>> {
        let t = self.t.get(self.i)?;
        self.i += 1;
        Some(&t.t)
    }
    pub fn skip_ws(&mut self) {
        while let Some(Tok::Ws) = self.raw_peek() {
            self.i += 1;
        }
    }
    pub fn peek(&mut self) -> Option<&'t Tok<'a>> {
        self.skip_ws();
        self.raw_peek()
    }
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&'t Tok<'a>> {
        self.skip_ws();
        self.raw_next()
    }
    pub fn done(&mut self) -> bool {
        self.peek().is_none()
    }
    pub fn ident(&mut self) -> Option<&'t str> {
        match self.peek()? {
            Tok::Ident(s) => {
                self.i += 1;
                Some(s)
            }
            _ => None,
        }
    }
    /// Consume the identifier `s` (ASCII case-insensitive).
    pub fn kw(&mut self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(x)) if x.eq_ignore_ascii_case(s)) && {
            self.i += 1;
            true
        }
    }
    pub fn delim(&mut self, c: char) -> bool {
        self.peek() == Some(&Tok::Delim(c)) && {
            self.i += 1;
            true
        }
    }
    pub fn comma(&mut self) -> bool {
        self.peek() == Some(&Tok::Comma) && {
            self.i += 1;
            true
        }
    }
    pub fn number(&mut self) -> Option<f32> {
        super::values::parse_number(self)
    }
    pub fn integer(&mut self) -> Option<i32> {
        match self.peek()? {
            Tok::Num(v, true) => {
                self.i += 1;
                Some(*v as i32)
            }
            Tok::Function(_) => super::values::parse_number(self).map(|v| v.round() as i32),
            _ => None,
        }
    }
    /// Run `f`; restore the position when it fails.
    pub fn try_<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let i = self.i;
        let r = f(self);
        if r.is_none() {
            self.i = i;
        }
        r
    }
    /// After consuming an opening bracket/function: the cursor over its contents; moves past the
    /// closing bracket.
    pub fn block(&mut self) -> P<'a, 't> {
        let s = self.i;
        let mut depth = 1;
        while let Some(t) = self.raw_next() {
            match t {
                Tok::OpenParen | Tok::Function(_) | Tok::OpenSq | Tok::OpenCurly => depth += 1,
                Tok::CloseParen | Tok::CloseSq | Tok::CloseCurly => {
                    depth -= 1;
                    if depth == 0 {
                        return P { t: &self.t[s..self.i - 1], i: 0, src: self.src };
                    }
                }
                _ => {}
            }
        }
        P { t: &self.t[s..], i: 0, src: self.src }
    }
    /// If the next token is the function `name`, its arguments.
    pub fn func(&mut self, name: &str) -> Option<P<'a, 't>> {
        match self.peek()? {
            Tok::Function(n) if n.eq_ignore_ascii_case(name) => {
                self.i += 1;
                Some(self.block())
            }
            _ => None,
        }
    }
    pub fn any_func(&mut self) -> Option<(String, P<'a, 't>)> {
        match self.peek()? {
            Tok::Function(n) => {
                self.i += 1;
                Some((n.to_ascii_lowercase(), self.block()))
            }
            _ => None,
        }
    }
    /// Split the remaining tokens on top-level commas.
    pub fn split_commas(&mut self) -> Vec<P<'a, 't>> {
        let mut out = vec![];
        let mut s = self.i;
        let mut depth = 0;
        while self.i < self.t.len() {
            match &self.t[self.i].t {
                Tok::OpenParen | Tok::Function(_) | Tok::OpenSq | Tok::OpenCurly => depth += 1,
                Tok::CloseParen | Tok::CloseSq | Tok::CloseCurly => depth -= 1,
                Tok::Comma if depth == 0 => {
                    out.push(P { t: &self.t[s..self.i], i: 0, src: self.src });
                    s = self.i + 1;
                }
                _ => {}
            }
            self.i += 1;
        }
        out.push(P { t: &self.t[s..], i: 0, src: self.src });
        out
    }
    /// Source text of the remaining tokens, trimmed.
    pub fn text(&self) -> &'a str {
        let r = &self.t[self.i.min(self.t.len())..];
        match (r.first(), r.last()) {
            (Some(a), Some(b)) => self.src[a.start as usize..b.end as usize].trim(),
            _ => "",
        }
    }
}
