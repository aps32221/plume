//! A small namespace-aware XML 1.0 parser for XHTML and SVG documents. Well-formedness errors
//! end parsing; what was read so far is kept.
use super::entities::ENTITIES;
use crate::atom::Atom;
use crate::dom::*;

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const MATHML: &str = "http://www.w3.org/1998/Math/MathML";

/// Parse a document. `default` is the namespace of elements without a declaration.
pub fn parse(src: &str, default: Ns) -> Document {
    let src = src.trim_start_matches('\u{feff}');
    let mut doc = Document::new();
    let mut p = Xml { s: src, i: 0, ents: vec![] };
    let mut scopes: Vec<(String, Ns, usize)> = vec![];
    // (node, qualified name, scopes to drop)
    let mut open: Vec<(NodeId, &str, usize)> = vec![];
    let _ = run(&mut p, &mut doc, &mut scopes, &mut open, default);
    doc
}

struct Xml<'a> {
    s: &'a str,
    i: usize,
    ents: Vec<(&'a str, &'a str)>,
}
impl<'a> Xml<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }
    fn until(&mut self, end: &str) -> Option<&'a str> {
        let n = self.rest().find(end)?;
        let r = &self.rest()[..n];
        self.i += n + end.len();
        Some(r)
    }
    fn ws(&mut self) -> bool {
        let r = self.rest();
        let n = r.len() - r.trim_start_matches([' ', '\t', '\r', '\n']).len();
        self.i += n;
        n > 0
    }
    fn name(&mut self) -> Option<&'a str> {
        let r = self.rest();
        let n = r.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/' | '=' | '<' | '"' | '\'' | '?' | '[')).unwrap_or(r.len());
        self.i += n;
        (n > 0).then(|| &r[..n])
    }
    fn quoted(&mut self) -> Option<&'a str> {
        let q = self.rest().chars().next().filter(|c| matches!(c, '"' | '\''))?;
        self.i += 1;
        self.until(if q == '"' { "\"" } else { "'" })
    }
    fn expand(&self, t: &str, attr: bool, depth: u8, o: &mut String) {
        let mut r = t;
        while let Some(k) = r.find(['&', '\r']) {
            push(&r[..k], attr, o);
            if r.as_bytes()[k] == b'\r' {
                push("\n", attr, o);
                r = &r[k + 1..];
                r = r.strip_prefix('\n').unwrap_or(r);
                continue;
            }
            r = &r[k + 1..];
            let Some(e) = r.find(';').filter(|e| *e < 40) else {
                o.push('&');
                continue;
            };
            let n = &r[..e];
            r = &r[e + 1..];
            if let Some(num) = n.strip_prefix('#') {
                let v = num.strip_prefix('x').map_or_else(|| num.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
                o.push(v.and_then(char::from_u32).unwrap_or('\u{fffd}'));
            } else if let Some(v) = self.ents.iter().find(|x| x.0 == n).map(|x| x.1) {
                if depth < 4 && o.len() < 1 << 20 {
                    self.expand(v, attr, depth + 1, o);
                }
            } else {
                let key = format!("{n};");
                match ENTITIES.binary_search_by(|x| x.0.cmp(&key)) {
                    Ok(i) => o.push_str(ENTITIES[i].1),
                    Err(_) => {
                        o.push('&');
                        o.push_str(&key);
                    }
                }
            }
        }
        push(r, attr, o);
    }
    fn doctype(&mut self, doc: &mut Document) -> Option<()> {
        self.ws();
        let name = self.name()?.to_owned();
        self.ws();
        let (mut public, mut system) = (None, None);
        if self.rest().starts_with("PUBLIC") {
            self.i += 6;
            self.ws();
            public = self.quoted().map(str::to_owned);
            self.ws();
            system = self.quoted().map(str::to_owned);
        } else if self.rest().starts_with("SYSTEM") {
            self.i += 6;
            self.ws();
            system = self.quoted().map(str::to_owned);
        }
        self.ws();
        if self.rest().starts_with('[') {
            self.i += 1;
            loop {
                self.ws();
                let r = self.rest();
                if r.starts_with(']') {
                    self.i += 1;
                    break;
                }
                if r.starts_with("<!--") {
                    self.until("-->")?;
                } else if r.starts_with("<!ENTITY") {
                    self.i += 8;
                    self.ws();
                    let n = self.name()?;
                    self.ws();
                    if let Some(v) = self.quoted() {
                        self.ents.push((n, v));
                    }
                    self.until(">")?;
                } else {
                    self.until(">")?;
                }
            }
        }
        self.until(">")?;
        let n = doc.create(NodeData::Doctype(Box::new(Doctype { name, public, system })));
        doc.append(NodeId::DOC, n);
        Some(())
    }
}
fn push(t: &str, attr: bool, o: &mut String) {
    if attr {
        o.extend(t.chars().map(|c| if matches!(c, '\n' | '\t') { ' ' } else { c }));
    } else {
        o.push_str(t);
    }
}
fn ns_of(u: &str) -> Ns {
    match u {
        XHTML => Ns::Html,
        SVG => Ns::Svg,
        MATHML => Ns::MathMl,
        _ => Ns::Other,
    }
}

fn run<'a>(p: &mut Xml<'a>, doc: &mut Document, scopes: &mut Vec<(String, Ns, usize)>, open: &mut Vec<(NodeId, &'a str, usize)>, default: Ns) -> Option<()> {
    while p.i < p.s.len() {
        let top = open.last().map_or(NodeId::DOC, |o| o.0);
        let r = p.rest();
        if !r.starts_with('<') {
            let n = r.find('<').unwrap_or(r.len());
            p.i += n;
            if !open.is_empty() {
                let mut t = String::with_capacity(n);
                p.expand(&r[..n], false, 0, &mut t);
                doc.insert_text(top, NodeId::NONE, t);
            }
            continue;
        }
        if r.starts_with("<!--") {
            p.i += 4;
            let c = p.until("-->")?;
            let n = doc.create(NodeData::Comment(c.into()));
            doc.append(top, n);
        } else if r.starts_with("<![CDATA[") {
            p.i += 9;
            let c = p.until("]]>")?;
            if !open.is_empty() {
                doc.insert_text(top, NodeId::NONE, c.replace("\r\n", "\n"));
            }
        } else if r.starts_with("<!DOCTYPE") {
            p.i += 9;
            p.doctype(doc)?;
        } else if r.starts_with("<?") {
            p.i += 2;
            let c = p.until("?>")?;
            let (t, d) = c.split_once(char::is_whitespace).unwrap_or((c, ""));
            if t != "xml" {
                let n = doc.create(NodeData::Pi(Box::new((t.to_owned(), d.trim_start().to_owned()))));
                doc.append(top, n);
            }
        } else if r.starts_with("</") {
            p.i += 2;
            let n = p.until(">")?.trim_end();
            let o = open.pop()?;
            if o.1 != n {
                return None;
            }
            scopes.truncate(o.2);
        } else {
            p.i += 1;
            let q = p.name()?;
            let keep = scopes.len();
            let mut attrs: Vec<(&str, String)> = vec![];
            let empty = loop {
                p.ws();
                let r = p.rest();
                if r.starts_with("/>") {
                    p.i += 2;
                    break true;
                }
                if r.starts_with('>') {
                    p.i += 1;
                    break false;
                }
                let n = p.name()?;
                p.ws();
                p.rest().starts_with('=').then_some(())?;
                p.i += 1;
                p.ws();
                let raw = p.quoted()?;
                let mut v = String::with_capacity(raw.len());
                p.expand(raw, true, 0, &mut v);
                if n == "xmlns" {
                    scopes.push((String::new(), ns_of(&v), 0));
                } else if let Some(x) = n.strip_prefix("xmlns:") {
                    scopes.push((x.to_owned(), ns_of(&v), 0));
                }
                attrs.push((n, v));
            };
            let look = |pre: &str| scopes.iter().rev().find(|s| s.0 == pre).map(|s| s.1);
            let (pre, local) = q.split_once(':').unwrap_or(("", q));
            let ns = look(pre).unwrap_or(if pre.is_empty() { default } else { Ns::Other });
            let attrs = attrs
                .into_iter()
                .map(|(n, v)| {
                    let (ns, name) = match n.split_once(':') {
                        Some(("xmlns", _)) => (AttrNs::Xmlns, n),
                        Some(("xml", l)) => (AttrNs::Xml, l),
                        Some((_, l)) if n.contains("href") => (AttrNs::XLink, l),
                        Some((_, l)) => (AttrNs::None, l),
                        None if n == "xmlns" => (AttrNs::Xmlns, n),
                        None => (AttrNs::None, n),
                    };
                    Attr { name: Atom::new(name), ns, value: v.into() }
                })
                .collect();
            let n = doc.create_element(Atom::new(local), ns, attrs);
            doc.append(top, n);
            if empty {
                scopes.truncate(keep);
            } else {
                open.push((n, q, keep));
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn namespaces_cdata_entities() {
        let d = parse("<?xml version='1.0'?><!DOCTYPE html [<!ENTITY x 'y&amp;z'>]><html xmlns='http://www.w3.org/1999/xhtml'><style><![CDATA[a > b{}]]></style><p a='1\n2'>&x;&nbsp;<s:svg xmlns:s='http://www.w3.org/2000/svg'/></p></html>", Ns::Other);
        let r = d.root_element().unwrap();
        assert!(d.is_html(r, crate::atom::t::html));
        assert_eq!(d.text_content(r), "a > b{}y&z\u{a0}");
        let svg = d.descendants(r).find(|&n| d.elem(n).is_some_and(|e| e.name == crate::atom::t::svg)).unwrap();
        assert_eq!(d.elem(svg).unwrap().ns, Ns::Svg);
        assert_eq!(d.attr(d.node(svg).parent, Atom::new("a")), Some("1 2"));
    }
}
