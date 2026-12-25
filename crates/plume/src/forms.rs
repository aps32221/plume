//! Form controls: values, activation, submission and text editing.
use crate::atom::t;
use crate::dom::*;
use crate::layout::build::option_value;
use crate::page::Page;
use url::Url;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    None,
    /// href, target, download
    Navigate(String, String, bool),
    /// form, submitter
    Submit(NodeId, Option<NodeId>),
    Reset(NodeId),
    /// A label: click this control next.
    Click(NodeId),
    /// Checkbox or radio changed: fire `input` and `change`.
    Changed(NodeId),
    /// `<select>` wants its list shown.
    Pick(NodeId),
    /// `<input type=file>` wants a file.
    File(NodeId),
    Toggle(NodeId),
}
pub struct Submission {
    pub url: Url,
    pub post: Option<(Vec<u8>, String)>,
    pub target: String,
}

pub fn input_type(e: &Element) -> String {
    let ty = e.attr(t::type_).unwrap_or("text").trim().to_ascii_lowercase();
    match &*ty {
        "button" | "checkbox" | "color" | "date" | "datetime-local" | "email" | "file" | "hidden" | "image" | "month" | "number" | "password" | "radio" | "range" | "reset" | "search" | "submit" | "tel" | "time" | "url" | "week" => ty,
        _ => "text".into(),
    }
}

impl Page {
    /// Is this a control the user types into?
    pub fn is_text_field(&self, n: NodeId) -> bool {
        let Some(e) = self.doc.elem(n) else { return false };
        e.is(t::textarea) || e.is(t::input) && !matches!(&*input_type(e), "button" | "checkbox" | "color" | "file" | "hidden" | "image" | "radio" | "range" | "reset" | "submit")
    }
    pub fn editable(&self, n: NodeId) -> bool {
        self.is_text_field(n) && !self.disabled(n) && self.doc.attr(n, t::readonly).is_none()
    }
    pub fn disabled(&self, n: NodeId) -> bool {
        let Some(e) = self.doc.elem(n) else { return false };
        if !matches!(e.name, t::input | t::button | t::select | t::textarea | t::option | t::fieldset) {
            return false;
        }
        e.attr(t::disabled).is_some() || self.doc.ancestors(n).any(|a| self.doc.elem(a).is_some_and(|e| e.is(t::fieldset) && e.attr(t::disabled).is_some()))
    }
    pub fn focusable(&self, n: NodeId) -> bool {
        let Some(e) = self.doc.elem(n) else { return false };
        if self.disabled(n) {
            return false;
        }
        match e.name {
            t::input => input_type(e) != "hidden",
            t::a | t::area => e.attr(t::href).is_some(),
            t::button | t::select | t::textarea | t::summary | t::iframe => true,
            _ => e.attr(t::tabindex).is_some() || e.attr(t::contenteditable).is_some_and(|v| v != "false"),
        }
    }
    pub fn value(&self, n: NodeId) -> String {
        if let Some(v) = self.values.get(&n) {
            return v.clone();
        }
        let Some(e) = self.doc.elem(n) else { return String::new() };
        match e.name {
            t::textarea => self.doc.text_content(n).replace("\r\n", "\n"),
            t::select => self.options(n).into_iter().find(|&o| self.selected(o)).map(|o| option_value(&self.doc, o)).unwrap_or_default(),
            _ => e.attr(t::value).unwrap_or("").to_owned(),
        }
    }
    pub fn set_value(&mut self, n: NodeId, v: &str) {
        let v = if self.doc.is_html(n, t::textarea) { v.replace("\r\n", "\n") } else { v.replace(['\n', '\r'], "") };
        if self.values.get(&n) != Some(&v) {
            self.values.insert(n, v.clone());
            self.invalidate();
        }
        if self.state.focus == Some(n) {
            self.sel = (v.len(), v.len());
            self.sync_caret();
        }
    }
    pub fn checked(&self, n: NodeId) -> bool {
        self.doc.is_checked(n)
    }
    pub fn set_checked(&mut self, n: NodeId, on: bool) {
        self.doc.checked.insert(n, on);
        self.doc.checked_changes(n);
    }
    pub fn options(&self, select: NodeId) -> Vec<NodeId> {
        self.doc.descendants(select).filter(|&o| self.doc.is_html(o, t::option)).collect()
    }
    pub fn selected(&self, o: NodeId) -> bool {
        let Some(s) = self.doc.ancestors(o).find(|&a| self.doc.is_html(a, t::select)) else { return self.doc.attr(o, t::selected).is_some() };
        if self.doc.attr(s, t::multiple).is_some() {
            return self.doc.attr(o, t::selected).is_some();
        }
        let all = self.options(s);
        if let Some(v) = self.values.get(&s) {
            let hit = all.iter().find(|&&x| &option_value(&self.doc, x) == v).copied();
            return hit == Some(o);
        }
        match all.iter().rfind(|&&x| self.doc.attr(x, t::selected).is_some()) {
            Some(&x) => x == o,
            None => self.doc.attr(s, t::size).is_none_or(|v| v.trim() == "1") && all.iter().find(|&&x| self.doc.attr(x, t::disabled).is_none()) == Some(&o),
        }
    }
    pub fn reset_value(&mut self, n: NodeId) {
        self.values.remove(&n);
        self.doc.checked.remove(&n);
        self.doc.checked_changes(n);
    }
    pub fn form_of(&self, n: NodeId) -> Option<NodeId> {
        if let Some(f) = self.doc.attr(n, t::form) {
            return self.doc.element_by_id(f).filter(|&f| self.doc.is_html(f, t::form));
        }
        self.doc.ancestors(n).find(|&a| self.doc.is_html(a, t::form))
    }
    fn radio_group(&self, n: NodeId) -> Vec<NodeId> {
        let name = self.doc.attr(n, t::name).unwrap_or("");
        let f = self.form_of(n);
        self.doc
            .descendants(NodeId::DOC)
            .filter(|&o| self.doc.elem(o).is_some_and(|e| e.is(t::input) && input_type(e) == "radio" && !name.is_empty() && e.attr(t::name) == Some(name)) && self.form_of(o) == f)
            .collect()
    }
    /// The element whose activation behaviour a click on `n` triggers.
    pub fn activation_target(&self, n: NodeId) -> Option<NodeId> {
        std::iter::once(n).chain(self.doc.ancestors(n)).find(|&a| {
            self.doc.elem(a).is_some_and(|e| {
                e.ns == Ns::Html
                    && match e.name {
                        t::a | t::area => e.attr(t::href).is_some(),
                        t::input | t::button | t::select | t::textarea | t::label | t::summary => true,
                        _ => false,
                    }
                    || e.ns == Ns::Svg && e.name == t::a
            })
        })
    }
    /// Before a click event is dispatched: toggles checkable controls. Returns how to undo that.
    pub fn pre_click(&mut self, n: NodeId) -> Vec<(NodeId, bool)> {
        let Some(a) = self.activation_target(n) else { return vec![] };
        if self.disabled(a) {
            return vec![];
        }
        let Some(e) = self.doc.elem(a).filter(|e| e.is(t::input)) else { return vec![] };
        match &*input_type(e) {
            "checkbox" => {
                let old = self.checked(a);
                self.set_checked(a, !old);
                vec![(a, old)]
            }
            "radio" => {
                let mut v: Vec<(NodeId, bool)> = self.radio_group(a).into_iter().map(|o| (o, self.checked(o))).collect();
                if !v.iter().any(|x| x.0 == a) {
                    v.push((a, self.checked(a)));
                }
                for &(o, _) in &v {
                    self.set_checked(o, o == a);
                }
                v
            }
            _ => vec![],
        }
    }
    /// The default action of an uncancelled click.
    pub fn action(&mut self, n: NodeId, pre: &[(NodeId, bool)]) -> Action {
        let Some(a) = self.activation_target(n) else { return Action::None };
        if self.disabled(a) {
            return Action::None;
        }
        let e = self.doc.elem(a).unwrap();
        let form = |b: NodeId| self.form_of(b).map_or(Action::None, |f| Action::Submit(f, Some(b)));
        match e.name {
            t::a | t::area => {
                let Some(h) = e.attr(t::href).or(e.attr(t::xlink_href)) else { return Action::None };
                match self.base().join(h.trim()) {
                    Ok(u) => Action::Navigate(u.into(), e.attr(t::target).unwrap_or("").into(), e.attr(t::download).is_some()),
                    _ => Action::None,
                }
            }
            t::button => match e.attr(t::type_).map(str::to_ascii_lowercase).as_deref() {
                Some("button") => Action::None,
                Some("reset") => self.form_of(a).map_or(Action::None, Action::Reset),
                _ => form(a),
            },
            t::input => match &*input_type(e) {
                "submit" | "image" => form(a),
                "reset" => self.form_of(a).map_or(Action::None, Action::Reset),
                "checkbox" | "radio" if pre.iter().any(|p| p.0 == a && p.1 != self.checked(a)) => Action::Changed(a),
                "file" => Action::File(a),
                _ => Action::None,
            },
            t::select => Action::Pick(a),
            t::label => {
                let c = match e.attr(t::for_) {
                    Some(f) => self.doc.element_by_id(f),
                    None => self.doc.descendants(a).find(|&c| self.doc.elem(c).is_some_and(|e| e.ns == Ns::Html && matches!(e.name, t::input | t::select | t::textarea | t::button))),
                };
                c.filter(|&c| c != n && !self.doc.ancestors(n).any(|x| x == c)).map_or(Action::None, Action::Click)
            }
            t::summary => match self.doc.node(a).parent {
                d if self.doc.is_html(d, t::details) => Action::Toggle(d),
                _ => Action::None,
            },
            _ => Action::None,
        }
    }
    pub fn toggle_details(&mut self, d: NodeId) {
        if self.doc.attr(d, t::open).is_some() {
            self.doc.remove_attr(d, t::open);
        } else {
            self.doc.set_attr(d, t::open, "");
        }
    }
    /// Name/value pairs a form would send.
    pub fn form_data(&self, form: NodeId, by: Option<NodeId>) -> Vec<(String, String)> {
        let mut v = vec![];
        for n in self.doc.descendants(NodeId::DOC) {
            let Some(e) = self.doc.elem(n).filter(|e| e.ns == Ns::Html && matches!(e.name, t::input | t::select | t::textarea | t::button)) else { continue };
            if self.form_of(n) != Some(form) || self.disabled(n) {
                continue;
            }
            let name = e.attr(t::name).unwrap_or("").to_owned();
            let ty = if e.name == t::input { input_type(e) } else { String::new() };
            if ty == "image" && by == Some(n) {
                let p = if name.is_empty() { String::new() } else { format!("{name}.") };
                v.push((format!("{p}x"), "0".into()));
                v.push((format!("{p}y"), "0".into()));
                continue;
            }
            if name.is_empty() {
                continue;
            }
            match e.name {
                t::button if by != Some(n) => {}
                t::select => {
                    for o in self.options(n) {
                        if self.selected(o) && self.doc.attr(o, t::disabled).is_none() {
                            v.push((name.clone(), option_value(&self.doc, o)));
                        }
                    }
                }
                _ => match &*ty {
                    "submit" if by != Some(n) => {}
                    "button" | "reset" | "image" => {}
                    "file" => v.push((name, String::new())),
                    "checkbox" | "radio" => {
                        if self.checked(n) {
                            v.push((name, e.attr(t::value).unwrap_or("on").to_owned()));
                        }
                    }
                    _ => v.push((name, self.value(n).replace('\n', "\r\n"))),
                },
            }
        }
        v
    }
    pub fn submission(&self, form: NodeId, by: Option<NodeId>) -> Option<Submission> {
        let over = |a: crate::atom::Atom, b: &str| by.and_then(|b2| self.doc.attr(b2, crate::atom::Atom::new(b))).or(self.doc.attr(form, a)).unwrap_or("").trim().to_owned();
        let act = over(t::action, "formaction");
        let mut url = if act.is_empty() { self.url.clone() } else { self.base().join(&act).ok()? };
        let data = self.form_data(form, by);
        let target = over(t::target, "formtarget");
        let enc = |d: &[(String, String)]| url::form_urlencoded::Serializer::new(String::new()).extend_pairs(d).finish();
        if !over(t::method, "formmethod").eq_ignore_ascii_case("post") {
            url.set_query(Some(&enc(&data)));
            url.set_fragment(None);
            return Some(Submission { url, post: None, target });
        }
        let post = match over(crate::atom::Atom::new("enctype"), "formenctype").to_ascii_lowercase().as_str() {
            "multipart/form-data" => {
                let b = format!("----plume{:016x}", crate::page::hash(&format!("{data:?}")));
                let mut s = String::new();
                for (k, v) in &data {
                    s += &format!("--{b}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{v}\r\n", k.replace('"', "%22"));
                }
                s += &format!("--{b}--\r\n");
                (s.into_bytes(), format!("multipart/form-data; boundary={b}"))
            }
            "text/plain" => (data.iter().map(|(k, v)| format!("{k}={v}\r\n")).collect::<String>().into_bytes(), "text/plain".into()),
            _ => (enc(&data).into_bytes(), "application/x-www-form-urlencoded".into()),
        };
        Some(Submission { url, post: Some(post), target })
    }
    /// The first control that stops the form from being sent.
    pub fn first_invalid(&self, form: NodeId) -> Option<NodeId> {
        if self.doc.attr(form, t::novalidate).is_some() {
            return None;
        }
        self.doc.descendants(form).find(|&n| {
            let Some(e) = self.doc.elem(n).filter(|e| e.attr(t::required).is_some()) else { return false };
            if self.disabled(n) {
                return false;
            }
            match (e.name, &*input_type(e)) {
                (t::input, "checkbox") => !self.checked(n),
                (t::input, "radio") => !self.radio_group(n).iter().any(|&o| self.checked(o)),
                (t::input | t::select | t::textarea, _) => self.value(n).is_empty(),
                _ => false,
            }
        })
    }

    // ---- text editing ----

    pub fn set_focus(&mut self, n: Option<NodeId>) {
        if self.state.focus == n {
            return;
        }
        self.interact(crate::css::selector::Interaction { focus: n, ..self.state });
        if let Some(f) = n.filter(|&n| self.is_text_field(n)) {
            let l = self.value(f).len();
            self.sel = (0, l);
            if self.doc.is_html(f, t::textarea) {
                self.sel = (0, 0);
            }
        }
        self.sync_caret();
    }
    pub fn sync_caret(&mut self) {
        self.caret = self.state.focus.filter(|&n| self.is_text_field(n)).map(|n| {
            let at = self.sel.1;
            let pw = self.doc.elem(n).is_some_and(|e| e.is(t::input) && input_type(e) == "password");
            // Password text is shown as three-byte bullets.
            (n, if pw { self.value(n)[..at.min(self.value(n).len())].chars().count() * 3 } else { at })
        });
    }
    pub fn select_range(&mut self, a: usize, b: usize) {
        let Some(n) = self.state.focus else { return };
        let v = self.value(n);
        let fix = |mut i: usize| {
            i = i.min(v.len());
            while !v.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        self.sel = (fix(a), fix(b));
        self.sync_caret();
    }
    pub fn field_selection(&self) -> Option<String> {
        let n = self.state.focus.filter(|&n| self.is_text_field(n))?;
        let (a, b) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
        self.value(n).get(a..b).filter(|s| !s.is_empty()).map(str::to_owned)
    }
    /// Replace the selection in the focused field. Returns false when it cannot be edited.
    pub fn insert_text(&mut self, s: &str) -> bool {
        let Some(n) = self.state.focus.filter(|&n| self.editable(n)) else { return false };
        let mut v = self.value(n);
        let (a, b) = (self.sel.0.min(self.sel.1).min(v.len()), self.sel.0.max(self.sel.1).min(v.len()));
        let mut s = if self.doc.is_html(n, t::textarea) { s.replace("\r\n", "\n") } else { s.replace(['\n', '\r'], " ") };
        if let Some(m) = self.doc.attr(n, t::maxlength).and_then(|m| m.trim().parse::<usize>().ok()) {
            let room = m.saturating_sub(v.encode_utf16().count() - v[a..b].encode_utf16().count());
            while s.encode_utf16().count() > room {
                s.pop();
            }
        }
        v.replace_range(a..b, &s);
        self.values.insert(n, v);
        self.sel = (a + s.len(), a + s.len());
        self.sync_caret();
        self.invalidate();
        true
    }
    /// Move or extend the caret, or delete. `cmd`: left, right, home, end, up, down, all, back, del; word-wise when `word`.
    pub fn edit(&mut self, cmd: &str, shift: bool, word: bool) -> bool {
        let Some(n) = self.state.focus.filter(|&n| self.is_text_field(n)) else { return false };
        let v = self.value(n);
        let (a, b) = self.sel;
        let step = |i: usize, fwd: bool| -> usize {
            let cls = |c: char| if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' { 1 } else { 2 };
            if fwd {
                let mut it = v[i..].char_indices();
                let Some((_, c)) = it.next() else { return i };
                if !word {
                    return i + it.next().map_or(v.len() - i, |x| x.0);
                }
                let k = cls(c);
                let mut space = k == 0;
                for (j, d) in it {
                    if cls(d) == 0 {
                        space = true;
                    } else if space || cls(d) != k {
                        return i + j;
                    }
                }
                v.len()
            } else {
                let mut it = v[..i].char_indices().rev().peekable();
                if !word {
                    return it.next().map_or(0, |x| x.0);
                }
                while it.next_if(|x| x.1.is_whitespace()).is_some() {}
                let Some((mut j, c)) = it.next() else { return 0 };
                while let Some((k, _)) = it.next_if(|x| cls(x.1) == cls(c)) {
                    j = k;
                }
                j
            }
        };
        let to = match cmd {
            "back" | "del" => {
                if !self.editable(n) {
                    return false;
                }
                if a == b {
                    let o = step(b, cmd == "del");
                    self.sel = (a, o);
                }
                if self.sel.0 == self.sel.1 {
                    return false;
                }
                return self.insert_text("");
            }
            "all" => {
                self.sel = (0, v.len());
                self.sync_caret();
                return true;
            }
            "left" if a != b && !shift => a.min(b),
            "right" if a != b && !shift => a.max(b),
            "left" => step(b, false),
            "right" => step(b, true),
            "home" => v[..b].rfind('\n').map_or(0, |i| i + 1),
            "end" => v[b..].find('\n').map_or(v.len(), |i| b + i),
            "up" | "down" => {
                let Some((bx, by, h)) = self.caret_rect() else { return false };
                let ny = if cmd == "up" { by - h * 0.5 } else { by + h * 1.5 };
                match self.offset_at(n, bx, ny) {
                    Some(o) if o != b => o,
                    _ if cmd == "up" => 0,
                    _ => v.len(),
                }
            }
            _ => return false,
        };
        self.sel = (if shift { a } else { to }, to);
        self.sync_caret();
        true
    }
}
