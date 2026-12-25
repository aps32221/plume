//! `innerHTML`-style serialization and the html5lib tree dump format.
use crate::atom::t;
use crate::dom::*;

pub fn dump(doc: &Document, root: NodeId) -> String {
    let mut out = String::new();
    for c in doc.children(root) {
        dump_node(doc, c, 0, &mut out);
    }
    out
}

fn dump_node(doc: &Document, id: NodeId, depth: usize, out: &mut String) {
    let pad = |out: &mut String, d: usize| {
        out.push_str("| ");
        for _ in 0..d {
            out.push_str("  ");
        }
    };
    pad(out, depth);
    match &doc.node(id).data {
        NodeData::Doctype(d) => {
            out.push_str("<!DOCTYPE ");
            out.push_str(&d.name);
            if d.public.is_some() || d.system.is_some() {
                out.push_str(&format!(" \"{}\" \"{}\"", d.public.as_deref().unwrap_or(""), d.system.as_deref().unwrap_or("")));
            }
            out.push_str(">\n");
        }
        NodeData::Text(s) => out.push_str(&format!("\"{s}\"\n")),
        NodeData::Comment(s) => out.push_str(&format!("<!-- {s} -->\n")),
        NodeData::Pi(p) => out.push_str(&format!("<?{} {}?>\n", p.0, p.1)),
        NodeData::Element(e) => {
            let ns = match e.ns {
                Ns::Html => "",
                Ns::Svg => "svg ",
                Ns::MathMl => "math ",
                Ns::Other => "",
            };
            out.push_str(&format!("<{}{}>\n", ns, e.name));
            let mut attrs: Vec<(String, &str)> = e
                .attrs
                .iter()
                .map(|a| {
                    let n = a.name.as_str();
                    let n = if a.ns != AttrNs::None { n.replacen(':', " ", 1) } else { n.to_owned() };
                    (n, &*a.value)
                })
                .collect();
            attrs.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            for (n, v) in attrs {
                pad(out, depth + 1);
                out.push_str(&format!("{n}=\"{v}\"\n"));
            }
            if e.template.is_some() {
                pad(out, depth + 1);
                out.push_str("content\n");
                for c in doc.children(e.template) {
                    dump_node(doc, c, depth + 2, out);
                }
            }
        }
        _ => {}
    }
    for c in doc.children(id) {
        dump_node(doc, c, depth + 1, out);
    }
}

fn escape(s: &str, attr: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

pub fn is_void(e: &Element) -> bool {
    e.ns == Ns::Html
        && matches!(
            e.name,
            t::area | t::base | t::basefont | t::bgsound | t::br | t::col | t::embed | t::frame | t::hr | t::img | t::input
                | t::keygen | t::link | t::meta | t::param | t::source | t::track | t::wbr
        )
}

pub fn inner_html(doc: &Document, id: NodeId) -> String {
    let mut out = String::new();
    let from = doc.elem(id).map_or(id, |e| if e.template.is_some() { e.template } else { id });
    for c in doc.children(from) {
        outer(doc, c, &mut out);
    }
    out
}

pub fn outer(doc: &Document, id: NodeId, out: &mut String) {
    match &doc.node(id).data {
        NodeData::Text(s) => {
            let raw = doc.elem(doc.node(id).parent).is_some_and(|e| {
                e.ns == Ns::Html
                    && matches!(e.name, t::style | t::script | t::xmp | t::iframe | t::noembed | t::noframes | t::plaintext)
            });
            if raw {
                out.push_str(s)
            } else {
                escape(s, false, out)
            }
        }
        NodeData::Comment(s) => out.push_str(&format!("<!--{s}-->")),
        NodeData::Pi(p) => out.push_str(&format!("<?{} {}?>", p.0, p.1)),
        NodeData::Doctype(d) => out.push_str(&format!("<!DOCTYPE {}>", d.name)),
        NodeData::Element(e) => {
            out.push('<');
            out.push_str(e.name.as_str());
            for a in &e.attrs {
                out.push(' ');
                out.push_str(a.name.as_str());
                out.push_str("=\"");
                escape(&a.value, true, out);
                out.push('"');
            }
            out.push('>');
            if is_void(e) {
                return;
            }
            out.push_str(&inner_html(doc, id));
            out.push_str("</");
            out.push_str(e.name.as_str());
            out.push('>');
        }
        _ => {
            for c in doc.children(id) {
                outer(doc, c, out);
            }
        }
    }
}
