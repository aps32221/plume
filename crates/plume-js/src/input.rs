//! User input: dispatches DOM events and performs the browser's default actions.
use crate::*;
use plume::select::Pos;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}
/// A key press: DOM `key` and `code`, the legacy key code, and the text it types.
#[derive(Clone, Debug, Default)]
pub struct Key {
    pub key: String,
    pub code: String,
    pub num: u32,
    pub text: Option<String>,
    pub repeat: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
    Wait,
    Move,
    Cross,
    NotAllowed,
    ResizeH,
    ResizeV,
    Grab,
}
/// What is under a point, for context menus and the link preview.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub link: Option<String>,
    pub image: Option<String>,
    pub selection: String,
    pub editable: bool,
}
#[derive(Default)]
enum Drag {
    #[default]
    No,
    Field(usize),
    Text(Pos),
    Range(NodeId),
    Media(NodeId),
}
#[derive(Default)]
pub struct State {
    down: Option<NodeId>,
    last: Option<(Instant, f32, f32, u32)>,
    pos: (f32, f32),
    buttons: u32,
    drag: Drag,
    /// The frame a button was pressed in, and the one the pointer is over.
    pub capture: Option<NodeId>,
    pub over: Option<NodeId>,
    /// The focused field changed since it got focus.
    dirty: bool,
}

impl View {
    /// Style, layout and delayed sheet edits brought up to date.
    pub fn update(&self) {
        self.s.layout();
        self.fit_frames();
    }
    fn mouse(&self, n: Option<NodeId>, ty: &str, x: f32, y: f32, b: u32, m: Mods, detail: u32, rel: Option<NodeId>) -> bool {
        let class = if ty.starts_with("pointer") { "PointerEvent" } else { "MouseEvent" };
        let bubbles = !ty.ends_with("enter") && !ty.ends_with("leave");
        let buttons = self.s.input.borrow().buttons;
        let Some(n) = n.or_else(|| self.s.page.borrow().doc.root_element()) else { return true };
        self.s.event(Some(n), class, ty, bubbles, bubbles, &[
            ("clientX", V::N(x as f64)), ("clientY", V::N(y as f64)), ("screenX", V::N(x as f64)), ("screenY", V::N(y as f64)), ("button", V::N(b as f64)), ("buttons", V::N(buttons as f64)), ("detail", V::N(detail as f64)),
            ("ctrlKey", V::B(m.ctrl)), ("shiftKey", V::B(m.shift)), ("altKey", V::B(m.alt)), ("metaKey", V::B(m.meta)), ("relatedTarget", V::El(rel)),
        ])
    }
    fn hit(&self, x: f32, y: f32) -> Option<NodeId> {
        self.s.layout();
        self.s.page.borrow().hit(x, y)
    }
    /// The page needs repainting although no style or layout changed (canvas drawing).
    pub fn take_repaint(&self) -> bool {
        let laid = std::mem::take(&mut self.s.page.borrow_mut().unpainted);
        self.s.repaint.replace(false) || laid || self.stale_frames()
    }

    pub fn mouse_move(&self, x: f32, y: f32, m: Mods) {
        let inner = self.inner(x, y, true);
        let over = inner.as_ref().map(|i| i.0);
        let was = std::mem::replace(&mut self.s.input.borrow_mut().over, over);
        if was != over {
            if let Some(v) = was.and_then(|n| self.frame_in(n)) {
                v.mouse_leave();
            }
        }
        let dragging = !matches!(self.s.input.borrow().drag, Drag::No);
        if let (Some((_, v, ix, iy)), false) = (inner, dragging) {
            if was != over {
                self.mouse_leave_self(over);
            }
            return v.mouse_move(ix, iy, m);
        }
        let n = self.hit(x, y);
        let old = {
            let mut i = self.s.input.borrow_mut();
            i.pos = (x, y);
            drop(i);
            self.s.page.borrow().state.hover
        };
        if old != n {
            let st = self.s.page.borrow().state;
            if self.s.page.borrow_mut().interact(plume::css::selector::Interaction { hover: n, ..st }) {
                self.s.repaint.set(true);
            }
            if self.has_js() {
                let up = |n: Option<NodeId>| -> Vec<NodeId> {
                    let p = self.s.page.borrow();
                    n.map_or(vec![], |n| std::iter::once(n).chain(p.doc.ancestors(n)).filter(|&a| p.doc.elem(a).is_some()).collect())
                };
                let (a, b) = (up(old), up(n));
                if old.is_some() {
                    self.mouse(old, "pointerout", x, y, 0, m, 0, n);
                    self.mouse(old, "mouseout", x, y, 0, m, 0, n);
                    for e in a.iter().filter(|e| !b.contains(e)) {
                        self.mouse(Some(*e), "pointerleave", x, y, 0, m, 0, n);
                        self.mouse(Some(*e), "mouseleave", x, y, 0, m, 0, n);
                    }
                }
                if n.is_some() {
                    self.mouse(n, "pointerover", x, y, 0, m, 0, old);
                    self.mouse(n, "mouseover", x, y, 0, m, 0, old);
                    for e in b.iter().rev().filter(|e| !a.contains(e)) {
                        self.mouse(Some(*e), "pointerenter", x, y, 0, m, 0, old);
                        self.mouse(Some(*e), "mouseenter", x, y, 0, m, 0, old);
                    }
                }
            }
        }
        self.mouse(n, "pointermove", x, y, 0, m, 0, None);
        self.mouse(n, "mousemove", x, y, 0, m, 0, None);
        // Drags.
        let mut range = None;
        let mut wind = None;
        match self.s.input.borrow().drag {
            Drag::No => {}
            Drag::Field(a) => {
                let mut p = self.s.page.borrow_mut();
                if let Some(f) = p.state.focus {
                    if let Some(o) = p.offset_at(f, x, y) {
                        p.select_range(a, o);
                        self.s.repaint.set(true);
                    }
                }
            }
            Drag::Text(a) => {
                let mut p = self.s.page.borrow_mut();
                if let Some(b) = p.pos_at(x, y) {
                    p.selection = (a != b).then_some((a, b));
                    self.s.repaint.set(true);
                }
            }
            Drag::Range(n) => range = Some(n),
            Drag::Media(n) => wind = Some(n),
        }
        if let Some(n) = range {
            self.set_slider(n, x);
        }
        if let Some(n) = wind {
            if let Some(a) = self.s.media_press(n, x, y, true) {
                self.s.media_act(n, a);
            }
        }
    }
    pub fn mouse_leave(&self) {
        let over = self.s.input.borrow_mut().over.take();
        if let Some(v) = over.and_then(|n| self.frame_in(n)) {
            v.mouse_leave();
        }
        self.mouse_leave_self(None);
    }
    fn mouse_leave_self(&self, to: Option<NodeId>) {
        self.s.input.borrow_mut().pos = (-1.0, -1.0);
        let st = self.s.page.borrow().state;
        if self.s.page.borrow_mut().interact(plume::css::selector::Interaction { hover: to, ..st }) {
            self.s.repaint.set(true);
        }
    }
    pub fn mouse_down(&self, x: f32, y: f32, b: MouseButton, m: Mods) {
        let s = &self.s;
        s.pressed.set(Some(Instant::now()));
        s.touched.set(true);
        if let Some((n, v, x, y)) = self.inner(x, y, false) {
            s.input.borrow_mut().capture = Some(n);
            s.page.borrow_mut().selection = None;
            self.focus(Some(n));
            return v.mouse_down(x, y, b, m);
        }
        let n = self.hit(x, y);
        let (num, bit) = match b {
            MouseButton::Left => (0, 1),
            MouseButton::Middle => (1, 4),
            MouseButton::Right => (2, 2),
        };
        let clicks = {
            let mut i = s.input.borrow_mut();
            i.buttons |= bit;
            i.down = n;
            i.drag = Drag::No;
            let c = match i.last {
                Some((t, lx, ly, c)) if t.elapsed() < Duration::from_millis(500) && (lx - x).abs() < 5.0 && (ly - y).abs() < 5.0 => c % 3 + 1,
                _ => 1,
            };
            i.last = Some((Instant::now(), x, y, c));
            c
        };
        let st = s.page.borrow().state;
        if b == MouseButton::Left && s.page.borrow_mut().interact(plume::css::selector::Interaction { active: n, ..st }) {
            s.repaint.set(true);
        }
        self.mouse(n, "pointerdown", x, y, num, m, 0, None);
        if !self.mouse(n, "mousedown", x, y, num, m, clicks, None) || b == MouseButton::Middle {
            return;
        }
        s.layout();
        let Some(n) = n else { return };
        let f = {
            let p = s.page.borrow();
            let r = std::iter::once(n).chain(p.doc.ancestors(n)).find(|&a| p.focusable(a));
            r
        };
        if b == MouseButton::Right {
            if f.is_some_and(|f| s.page.borrow().is_text_field(f)) {
                self.focus(f);
            }
            return;
        }
        self.focus(f);
        s.repaint.set(true);
        if let Some(a) = s.media_press(n, x, y, false) {
            if matches!(a, media::Press::Seek(_)) {
                s.input.borrow_mut().drag = Drag::Media(n);
            }
            s.media_act(n, a);
            return;
        }
        let field = f.filter(|&f| s.page.borrow().is_text_field(f));
        if let Some(f) = field {
            let mut p = s.page.borrow_mut();
            p.selection = None;
            let Some(o) = p.offset_at(f, x, y) else { return };
            match clicks {
                1 => {
                    let a = if m.shift { p.sel.0 } else { o };
                    p.select_range(a, o);
                    s.input.borrow_mut().drag = Drag::Field(a);
                }
                2 => {
                    let v = p.value(f);
                    let (a, z) = word_at(&v, o);
                    p.select_range(a, z);
                }
                _ => {
                    p.edit("all", false, false);
                }
            }
            return;
        }
        let slider = f.filter(|&f| {
            let p = s.page.borrow();
            p.doc.elem(f).is_some_and(|e| e.is(t::input) && plume::forms::input_type(e) == "range") && !p.disabled(f)
        });
        if let Some(f) = slider {
            s.input.borrow_mut().drag = Drag::Range(f);
            self.set_slider(f, x);
            return;
        }
        let mut p = s.page.borrow_mut();
        if p.computed(n, "user-select") == "none" {
            return;
        }
        let at = p.pos_at(x, y);
        match (at, clicks) {
            (Some(a), 1) => {
                let from = p.selection.filter(|_| m.shift).map_or(a, |s| s.0);
                p.selection = (m.shift && from != a).then_some((from, a));
                s.input.borrow_mut().drag = Drag::Text(from);
            }
            (Some(a), c) => p.select_unit(a, c == 3),
            _ => p.selection = None,
        }
    }
    pub fn mouse_up(&self, x: f32, y: f32, b: MouseButton, m: Mods) {
        let s = &self.s;
        if s.input.borrow().capture.is_some() {
            let i = self.inner(x, y, true);
            s.input.borrow_mut().capture = None;
            if let Some((_, v, x, y)) = i {
                v.mouse_up(x, y, b, m);
            }
            return;
        }
        let n = self.hit(x, y);
        let (num, bit) = match b {
            MouseButton::Left => (0, 1),
            MouseButton::Middle => (1, 4),
            MouseButton::Right => (2, 2),
        };
        let (down, clicks, drag) = {
            let mut i = s.input.borrow_mut();
            i.buttons &= !bit;
            (i.down.take(), i.last.map_or(1, |l| l.3), std::mem::take(&mut i.drag))
        };
        let st = s.page.borrow().state;
        if s.page.borrow_mut().interact(plume::css::selector::Interaction { active: None, ..st }) {
            s.repaint.set(true);
        }
        self.mouse(n, "pointerup", x, y, num, m, 0, None);
        self.mouse(n, "mouseup", x, y, num, m, clicks, None);
        if let Drag::Range(r) = drag {
            s.simple(Some(r), "change");
        }
        let (Some(d), Some(n)) = (down, n) else { return };
        // The click goes to the nearest common ancestor of press and release.
        let common = {
            let p = s.page.borrow();
            if p.doc.elem(d).is_none() {
                return;
            }
            let up: Vec<NodeId> = std::iter::once(d).chain(p.doc.ancestors(d)).collect();
            let r = std::iter::once(n).chain(p.doc.ancestors(n)).find(|a| up.contains(a) && p.doc.elem(*a).is_some());
            r
        };
        let Some(c) = common else { return };
        match b {
            MouseButton::Left => {
                if s.page.borrow().selection.is_some() && d != n {
                    return;
                }
                s.click(c, x, y, m, clicks);
                if clicks == 2 {
                    self.mouse(Some(c), "dblclick", x, y, 0, m, 2, None);
                }
            }
            MouseButton::Middle => {
                if self.mouse(Some(c), "auxclick", x, y, 1, m, 1, None) {
                    if let Some(u) = self.target(x, y).link {
                        s.host.open(&u);
                    }
                }
            }
            MouseButton::Right => {}
        }
    }
    /// Fires `contextmenu`; false when the page shows its own menu.
    pub fn context_menu(&self, x: f32, y: f32, m: Mods) -> bool {
        if let Some((_, v, x, y)) = self.inner(x, y, false) {
            return v.context_menu(x, y, m);
        }
        let n = self.hit(x, y);
        self.mouse(n, "contextmenu", x, y, 2, m, 0, None)
    }
    pub fn wheel(&self, x: f32, y: f32, dx: f32, dy: f32, m: Mods) -> bool {
        if let Some((_, v, x, y)) = self.inner(x, y, false) {
            if v.wheel(x, y, dx, dy, m) {
                v.s.repaint.set(true);
                return true;
            }
        }
        let n = self.hit(x, y);
        if self.has_js() {
            let ok = self.s.event(n, "WheelEvent", "wheel", true, true, &[
                ("clientX", V::N(x as f64)), ("clientY", V::N(y as f64)), ("deltaX", V::N(dx as f64)), ("deltaY", V::N(dy as f64)), ("ctrlKey", V::B(m.ctrl)), ("shiftKey", V::B(m.shift)),
            ]);
            if !ok {
                return false;
            }
            self.s.layout();
        }
        let before = self.s.page.borrow().scroll;
        let moved = self.s.page.borrow_mut().wheel(x, y, dx, dy);
        if moved {
            let page = self.s.page.borrow().scroll != before;
            if page || n.is_none() {
                self.s.simple(Some(NodeId::DOC), "scroll");
            } else {
                let boxes: Vec<NodeId> = {
                    let p = self.s.page.borrow();
                    let n = n.unwrap();
                    std::iter::once(n).chain(p.doc.ancestors(n)).filter(|a| p.scrolls.contains_key(a)).take(1).collect()
                };
                for b in boxes {
                    self.s.simple(Some(b), "scroll");
                }
            }
            if self.s.wants_observers() {
                self.s.want_frame.set(true);
            }
        }
        moved
    }
    pub fn cursor(&self, x: f32, y: f32) -> Cursor {
        if let Some((_, v, x, y)) = self.inner(x, y, true) {
            return v.cursor(x, y);
        }
        let Some(n) = self.hit(x, y) else { return Cursor::Arrow };
        let mut p = self.s.page.borrow_mut();
        let c = p.computed(n, "cursor");
        match &*c {
            "pointer" => Cursor::Hand,
            "text" | "vertical-text" => Cursor::Text,
            "wait" | "progress" => Cursor::Wait,
            "move" | "all-scroll" => Cursor::Move,
            "crosshair" | "cell" => Cursor::Cross,
            "not-allowed" | "no-drop" => Cursor::NotAllowed,
            "col-resize" | "ew-resize" | "e-resize" | "w-resize" => Cursor::ResizeH,
            "row-resize" | "ns-resize" | "n-resize" | "s-resize" => Cursor::ResizeV,
            "grab" | "grabbing" => Cursor::Grab,
            "auto" => {
                if std::iter::once(n).chain(p.doc.ancestors(n)).any(|a| p.doc.elem(a).is_some_and(|e| e.is(t::a) && e.attr(t::href).is_some())) {
                    Cursor::Hand
                } else if p.is_text_field(n) || p.doc.children(n).any(|c| p.doc.text(c).is_some_and(|t| !t.trim().is_empty())) && p.pos_at(x, y).is_some() && !p.doc.elem(n).is_some_and(|e| matches!(e.name, t::button | t::select | t::option | t::summary | t::label)) {
                    Cursor::Text
                } else {
                    Cursor::Arrow
                }
            }
            _ => Cursor::Arrow,
        }
    }
    pub fn target(&self, x: f32, y: f32) -> Target {
        if let Some((_, v, x, y)) = self.inner(x, y, false) {
            return v.target(x, y);
        }
        let n = self.hit(x, y);
        let p = self.s.page.borrow();
        let mut r = Target { selection: p.field_selection().unwrap_or_else(|| p.selection_text()), ..Default::default() };
        let Some(n) = n else { return r };
        for a in std::iter::once(n).chain(p.doc.ancestors(n)) {
            let Some(e) = p.doc.elem(a) else { continue };
            if e.is(t::img) && r.image.is_none() {
                r.image = p.image_url(a);
            }
            if e.name == t::a && r.link.is_none() {
                r.link = e.attr(t::href).or(e.attr(t::xlink_href)).and_then(|h| p.base().join(h.trim()).ok()).map(String::from);
            }
            r.editable |= p.editable(a);
        }
        r
    }

    /// Move focus, firing `change` on a field that was edited.
    pub fn focus(&self, n: Option<NodeId>) {
        let old = self.s.page.borrow().state.focus;
        if old == n {
            return;
        }
        if let Some(v) = self.focused() {
            v.focus(None);
        }
        self.commit();
        self.s.focus(n);
        self.s.repaint.set(true);
    }
    fn commit(&self) {
        let dirty = std::mem::take(&mut self.s.input.borrow_mut().dirty);
        let f = self.s.page.borrow().state.focus;
        if let (true, Some(f)) = (dirty, f) {
            self.s.simple(Some(f), "change");
        }
    }
    fn set_slider(&self, n: NodeId, x: f32) {
        let Some([rx, _, w, _]) = self.s.rect(n) else { return };
        let v = {
            let p = self.s.page.borrow();
            let a = |k, d: f64| p.doc.attr(n, k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(d);
            let (lo, hi) = (a(t::min, 0.0), a(t::max, 100.0));
            let step = if p.doc.attr(n, t::step) == Some("any") { 0.0 } else { a(t::step, 1.0) };
            let k = ((x - rx - 8.0) / (w - 16.0).max(1.0)).clamp(0.0, 1.0) as f64;
            let v = lo + k * (hi - lo);
            let v = if step > 0.0 { lo + ((v - lo) / step).round() * step } else { v };
            let v = (v.clamp(lo.min(hi), hi.max(lo)) * 1e6).round() / 1e6;
            v.to_string()
        };
        if self.s.page.borrow().value(n) != v {
            self.s.page.borrow_mut().set_value(n, &v);
            self.s.simple(Some(n), "input");
        }
    }

    fn key_event(&self, ty: &str, k: &Key, m: Mods) -> bool {
        let n = self.s.page.borrow().state.focus.or_else(|| self.s.page.borrow().doc.body());
        self.s.event(n, "KeyboardEvent", ty, true, true, &[
            ("key", V::S(&k.key)), ("code", V::S(&k.code)), ("keyCode", V::N(k.num as f64)), ("which", V::N(k.num as f64)), ("repeat", V::B(k.repeat)),
            ("ctrlKey", V::B(m.ctrl)), ("shiftKey", V::B(m.shift)), ("altKey", V::B(m.alt)), ("metaKey", V::B(m.meta)),
        ])
    }
    /// Returns whether the page used the key; otherwise the host may (scrolling, shortcuts).
    pub fn key_down(&self, k: &Key, m: Mods) -> bool {
        let s = &self.s;
        s.pressed.set(Some(Instant::now()));
        s.touched.set(true);
        if let Some(v) = self.focused() {
            return v.key_down(k, m);
        }
        if !self.key_event("keydown", k, m) {
            return true;
        }
        s.repaint.set(true);
        let focus = s.page.borrow().state.focus;
        let (text, multi) = focus.map_or((false, false), |f| { let p = s.page.borrow(); (p.is_text_field(f), p.doc.is_html(f, t::textarea)) });
        if k.key == "Tab" && !m.ctrl && !m.alt {
            self.tab(m.shift);
            return true;
        }
        if k.key == "Escape" && focus.is_some() {
            self.focus(None);
            return true;
        }
        if text {
            let cmd = match &*k.key {
                "ArrowLeft" => "left",
                "ArrowRight" => "right",
                "ArrowUp" => "up",
                "ArrowDown" => "down",
                "Home" => "home",
                "End" => "end",
                "Backspace" => "back",
                "Delete" => "del",
                "a" | "A" if m.ctrl => "all",
                _ => "",
            };
            if !cmd.is_empty() {
                s.layout();
                let changed = s.page.borrow_mut().edit(cmd, m.shift, m.ctrl);
                if changed && matches!(cmd, "back" | "del") {
                    self.edited(if cmd == "back" { "deleteContentBackward" } else { "deleteContentForward" }, None);
                }
                return true;
            }
            if k.key == "Enter" && !multi {
                self.commit();
                let sub = {
                    let p = s.page.borrow();
                    p.form_of(focus.unwrap()).map(|f| {
                        let by = p.doc.descendants(f).find(|&n| p.doc.elem(n).is_some_and(|e| e.is(t::button) && !matches!(e.attr(t::type_), Some("button" | "reset")) || e.is(t::input) && matches!(&*plume::forms::input_type(e), "submit" | "image")));
                        (f, by)
                    })
                };
                match sub {
                    Some((_, Some(b))) => {
                        s.click(b, 0.0, 0.0, Mods::default(), 0);
                    }
                    Some((f, None)) => s.submit(f, None),
                    None => {}
                }
                return true;
            }
            if k.key == "Enter" {
                self.type_text("\n");
                return true;
            }
            if let Some(x) = k.text.as_ref().filter(|x| !m.ctrl && !m.meta && !x.chars().any(char::is_control)) {
                if self.key_event("keypress", &Key { num: x.chars().next().map_or(0, |c| c as u32), ..k.clone() }, m) {
                    self.type_text(x);
                }
                return true;
            }
            return false;
        }
        if let Some(x) = k.text.as_ref().filter(|x| !m.ctrl && !m.meta && !x.chars().any(char::is_control)) {
            if !self.key_event("keypress", &Key { num: x.chars().next().map_or(0, |c| c as u32), ..k.clone() }, m) {
                return true;
            }
        }
        let Some(f) = focus else { return false };
        let (name, ty) = { let p = s.page.borrow(); p.doc.elem(f).map_or((t::empty, String::new()), |e| (e.name, if e.is(t::input) { plume::forms::input_type(e) } else { String::new() })) };
        match (&*k.key, name) {
            ("Enter", t::a) | ("Enter" | " ", t::button | t::summary) => {
                s.click(f, 0.0, 0.0, m, 0);
                true
            }
            ("Enter" | " ", t::input) => {
                s.click(f, 0.0, 0.0, m, 0);
                true
            }
            ("Enter" | " ", t::select) => {
                s.host.pick(s.no, f);
                true
            }
            ("ArrowDown" | "ArrowUp" | "ArrowLeft" | "ArrowRight", t::select) => {
                let fwd = matches!(&*k.key, "ArrowDown" | "ArrowRight");
                let next = {
                    let p = s.page.borrow();
                    let o: Vec<NodeId> = p.options(f).into_iter().filter(|&o| !p.disabled(o)).collect();
                    let i = o.iter().position(|&x| p.selected(x)).map_or(0, |i| i as i32 + if fwd { 1 } else { -1 });
                    o.get(i.max(0) as usize).copied()
                };
                if let Some(o) = next {
                    self.pick(f, o);
                }
                true
            }
            ("ArrowDown" | "ArrowUp" | "ArrowLeft" | "ArrowRight", t::input) if ty == "range" => {
                let up = matches!(&*k.key, "ArrowUp" | "ArrowRight");
                let v = {
                    let p = s.page.borrow();
                    let a = |k, d: f64| p.doc.attr(f, k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(d);
                    let v = p.value(f).trim().parse::<f64>().unwrap_or((a(t::min, 0.0) + a(t::max, 100.0)) / 2.0);
                    (v + if up { a(t::step, 1.0) } else { -a(t::step, 1.0) }).clamp(a(t::min, 0.0), a(t::max, 100.0)).to_string()
                };
                s.page.borrow_mut().set_value(f, &v);
                s.simple(Some(f), "input");
                s.simple(Some(f), "change");
                true
            }
            _ => false,
        }
    }
    pub fn key_up(&self, k: &Key, m: Mods) {
        if let Some(v) = self.focused() {
            return v.key_up(k, m);
        }
        self.key_event("keyup", k, m);
    }
    /// Text from the keyboard, an input method or the agent.
    pub fn type_text(&self, x: &str) -> bool {
        if let Some(v) = self.focused() {
            return v.type_text(x);
        }
        let s = &self.s;
        let Some(f) = s.page.borrow().state.focus else { return false };
        if !s.page.borrow().editable(f) {
            return false;
        }
        let ty = if x == "\n" { "insertLineBreak" } else { "insertText" };
        if !s.event(Some(f), "InputEvent", "beforeinput", true, true, &[("data", V::S(x)), ("inputType", V::S(ty))]) {
            return false;
        }
        if s.page.borrow_mut().insert_text(x) {
            self.edited(ty, Some(x));
            return true;
        }
        false
    }
    fn edited(&self, ty: &str, data: Option<&str>) {
        self.s.input.borrow_mut().dirty = true;
        let f = self.s.page.borrow().state.focus;
        let mut v = vec![("inputType", V::S(ty))];
        if let Some(d) = data {
            v.push(("data", V::S(d)));
        }
        self.s.event(f, "InputEvent", "input", true, false, &v);
        self.s.layout();
        let mut p = self.s.page.borrow_mut();
        p.sync_caret();
    }
    fn tab(&self, back: bool) {
        self.s.layout();
        let next = {
            let mut p = self.s.page.borrow_mut();
            let all: Vec<NodeId> = p.doc.descendants(NodeId::DOC).filter(|&n| p.focusable(n)).collect();
            let mut v: Vec<(i32, NodeId)> = vec![];
            for n in all {
                let i = p.doc.attr(n, t::tabindex).and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
                if i >= 0 && p.rect_of(n).is_some() && p.computed(n, "visibility") == "visible" {
                    v.push((if i == 0 { i32::MAX } else { i }, n));
                }
            }
            v.sort_by_key(|x| x.0);
            let at = v.iter().position(|x| Some(x.1) == p.state.focus);
            match (at, back) {
                (None, false) => v.first(),
                (None, true) => v.last(),
                (Some(i), false) => v.get(i + 1),
                (Some(i), true) => i.checked_sub(1).and_then(|i| v.get(i)),
            }
            .map(|x| x.1)
        };
        self.focus(next);
        if let Some(n) = next {
            self.s.layout();
            self.s.page.borrow_mut().scroll_into(n, -1.0);
        }
    }

    /// Choose an option of a `<select>`.
    pub fn pick(&self, select: NodeId, option: NodeId) {
        {
            let mut p = self.s.page.borrow_mut();
            if p.doc.elem(select).is_none() || p.doc.elem(option).is_none() || p.disabled(option) {
                return;
            }
            if p.doc.attr(select, t::multiple).is_some() {
                if p.doc.attr(option, t::selected).is_some() { p.doc.remove_attr(option, t::selected) } else { p.doc.set_attr(option, t::selected, "") }
            } else {
                let v = plume::layout::build::option_value(&p.doc, option);
                p.set_value(select, &v);
            }
        }
        self.s.repaint.set(true);
        self.s.simple(Some(select), "input");
        self.s.simple(Some(select), "change");
    }
    pub fn set_files(&self, input: NodeId, files: Vec<(String, String, Vec<u8>)>) {
        if !self.s.boot() {
            return;
        }
        self.s.call::<()>(
            "setFiles",
            |ctx, a| {
                let v = rquickjs::Array::new(ctx.clone())?;
                for (i, (name, ty, data)) in files.into_iter().enumerate() {
                    let o = Object::new(ctx.clone())?;
                    o.set("name", name)?;
                    o.set("type", ty)?;
                    o.set("data", rquickjs::ArrayBuffer::new(ctx.clone(), data)?)?;
                    v.set(i, o)?;
                }
                push!(a, input.0 as i32, v)
            },
            2,
        );
    }

    /// Selected text, after letting the page change what is copied. `cut` also removes it.
    pub fn copy(&self, cut: bool) -> Option<String> {
        if let Some(v) = self.focused() {
            return v.copy(cut);
        }
        let (f, x) = {
            let p = self.s.page.borrow();
            (p.state.focus, p.field_selection().unwrap_or_else(|| p.selection_text()))
        };
        if let Some(x) = self.clip(f, if cut { "cut" } else { "copy" }, None) {
            return Some(x).filter(|x| !x.is_empty());
        }
        if cut && !x.is_empty() && self.s.page.borrow_mut().insert_text("") {
            self.edited("deleteByCut", None);
        }
        Some(x).filter(|x| !x.is_empty())
    }
    pub fn paste(&self, x: &str) {
        if let Some(v) = self.focused() {
            return v.paste(x);
        }
        let f = self.s.page.borrow().state.focus;
        if self.clip(f, "paste", Some(x)).is_none() && self.s.page.borrow_mut().insert_text(x) {
            self.edited("insertFromPaste", Some(x));
        }
    }
    /// `Some` when the page handled the clipboard event itself.
    fn clip(&self, n: Option<NodeId>, ty: &str, x: Option<&str>) -> Option<String> {
        if !self.has_js() || !self.s.wants(ty) {
            return None;
        }
        self.s.call::<Option<String>>("clip", |ctx, a| { push!(a, n.map_or(-1, |n| n.0 as i32), ty)?; match x { Some(x) => a.push_arg(x), None => a.push_arg(Value::new_null(ctx.clone())) } }, 3).flatten()
    }
}

/// Bounds of the word at a byte offset.
fn word_at(v: &str, o: usize) -> (usize, usize) {
    let cls = |c: char| if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' { 1 } else { 2 };
    let o = o.min(v.len());
    let k = v[o..].chars().next().or_else(|| v[..o].chars().next_back()).map_or(0, cls);
    let a = v[..o].char_indices().rev().take_while(|c| cls(c.1) == k).last().map_or(o, |c| c.0);
    let z = v[o..].char_indices().find(|c| cls(c.1) != k).map_or(v.len(), |c| o + c.0);
    (a, z)
}
