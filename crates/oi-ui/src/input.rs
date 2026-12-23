//! Text editing and scrolling: state that lives on elements.
use crate::{Str, animate::clocks, element::*, layout::val, paint::{Item, Rect}, reactive::Signal, text::{Shaped, reshape, scale, word_around, word_from}, theme::{Color, Palette, TextStyle}, window::Live};
use alloc::{format, rc::{Rc, Weak}, string::String, vec::Vec};
use core::{cell::{Cell, RefCell}, ops::Range};

/// Caret and selection of one text field, as byte offsets into its value.
pub struct Edit {
    /// Where the selection was started, and where the caret is. An app that binds `selection` has it too.
    pub at: Signal<(usize, usize)>,
    /// How far the text has moved left to show what doesn't fit.
    shift: Signal<f32>,
    /// How far along the caret wants to be while it goes up and down.
    goal: Cell<Option<f32>>,
    /// What an input method is still working on, which is underlined.
    marked: Signal<(usize, usize)>,
    history: RefCell<History>,
    /// The text as it was last set, and how, so an edit only sets the lines it changed.
    set: RefCell<Option<(Str, TextStyle, f32, Shaped)>>,
}
/// Undo and redo, for hosts without a native text input.
#[derive(Default)]
struct History { past: Vec<(Str, usize)>, future: Vec<(Str, usize)>, /** The value as we left it. If the app changed it since, there's nothing to go back to. */ left: Str, /** Whether the last change was typing, which is undone a word at a time. */ typing: bool }

impl Edit {
    pub(crate) fn new(at: Option<Signal<(usize, usize)>>) -> Self { Edit { at: at.unwrap_or_else(|| Signal::new((0, 0))), shift: Signal::new(0.0), goal: Cell::new(None), marked: Signal::new((0, 0)), history: Default::default(), set: RefCell::new(None) } }
    pub fn select(&self, anchor: usize, focus: usize) {
        self.goal.set(None);
        if *self.at.peek() != (anchor, focus) { self.at.set((anchor, focus)) }
        clocks().blink.set(true);
    }
    fn range(&self) -> Range<usize> { let (a, b) = self.at.get(); a.min(b)..a.max(b) }
    pub(crate) fn shape(&self, text: Str, style: TextStyle) -> Shaped {
        let (mut set, scale) = (self.set.borrow_mut(), scale());
        let s = reshape(&text, style, set.as_ref().filter(|s| (s.1, s.2) == (style, scale)).map(|s| (&*s.0, &s.3)));
        *set = Some((text, style, scale, s.clone()));
        s
    }
}

local!(static WANTED: RefCell<Option<Weak<El>>> = RefCell::new(None));
local!(static SCROLLING: Cell<u32> = Cell::new(0));

/// The id of the focused element.
pub(crate) fn focused() -> Signal<Option<u32>> { clocks().focused }
pub(crate) fn request_focus(el: &Weak<El>) { WANTED.with(|w| *w.borrow_mut() = Some(el.clone())) }
pub(crate) fn take_request() -> Option<Rc<El>> { WANTED.with(|w| w.borrow_mut().take()).and_then(|w| w.upgrade()) }

impl El {
    pub(crate) fn text_value(&self) -> Str { self.style.value().map(|v| (*v.peek()).clone()).unwrap_or_default() }

    /// Replaces the selection.
    pub(crate) fn insert(self: &Rc<Self>, text: &str) {
        let (Some(edit), Some(value)) = (&self.edit, self.style.value()) else { return };
        let (old, r) = (self.text_value(), edit.range());
        // The app may have changed the text since the selection was made.
        let r = old.floor_char_boundary(r.start)..old.floor_char_boundary(r.end);
        let new: Str = format!("{}{}{}", &old[..r.start], text, &old[r.end..]).into();
        if new != old && edit.marked.peek().0 == edit.marked.peek().1 {
            let mut h = edit.history.borrow_mut();
            if h.left != old { *h = History::default() }
            let typing = r.is_empty() && text.chars().count() == 1 && !text.starts_with([' ', '\n']);
            if !(typing && h.typing) { h.past.push((old.clone(), edit.at.peek().1)) }
            h.typing = typing;
            h.future.clear();
            h.left = new.clone();
        }
        value.set(new);
        edit.select(r.start + text.len(), r.start + text.len());
    }
    /// Leaves whatever is being composed as it is.
    pub(crate) fn settle(&self) { if let Some(e) = &self.edit && e.marked.peek().0 != e.marked.peek().1 { e.marked.set((0, 0)) } }
    fn step_back(&self, redo: bool) {
        let (Some(edit), Some(value)) = (&self.edit, self.style.value()) else { return };
        let (old, at) = (self.text_value(), edit.at.peek().1);
        let mut h = edit.history.borrow_mut();
        if h.left != old { *h = History::default() }
        let Some((text, to)) = (if redo { h.future.pop() } else { h.past.pop() }) else { return };
        if redo { h.past.push((old, at)) } else { h.future.push((old, at)) }
        (h.left, h.typing) = (text.clone(), false);
        drop(h);
        value.set(text);
        edit.select(to, to);
    }
    /// Takes up the latest of what an input method is composing.
    pub(crate) fn compose(self: &Rc<Self>, text: &str, at: usize) {
        let Some(edit) = &self.edit else { return };
        let (from, to) = *edit.marked.peek();
        if from == to && text.is_empty() { return }
        if from != to { edit.select(from, to) }
        else if !edit.range().is_empty() { self.insert("") }
        let from = edit.range().start;
        // From here to the end of composing, nothing goes into the history.
        edit.marked.set((from, from + text.len().max(1)));
        self.insert(text);
        edit.marked.set((from, from + text.len()));
        edit.select(from + at.min(text.len()), from + at.min(text.len()));
    }
    pub(crate) fn selected(&self) -> Option<Str> {
        let (text, r) = (self.text_value(), self.edit.as_ref()?.range());
        text.get(r).filter(|t| !t.is_empty()).map(Into::into)
    }
    /// The caret, in the element's own coordinates.
    pub(crate) fn caret_rect(self: &Rc<Self>) -> Rect {
        let (s, p) = (self.lines(), self.pad());
        let at = self.edit.as_ref().map_or(0, |e| e.at.peek().1);
        Rect::new(p[0] + self.text_start(&s) + s.x_of(at) - self.shift(), p[1] + s.row_of(at) as f32 * s.line_height(), 1.5, s.line_height())
    }

    /// Editing keys, for hosts without a native text input. Returns whether the key was used.
    pub(crate) fn edit_key(self: &Rc<Self>, key: &str, shift: bool, word: bool) -> bool {
        let Some(edit) = &self.edit else { return false };
        let (s, text, (from, at)) = (self.lines(), self.text_value(), *edit.at.peek());
        let go = |to: usize| edit.select(if shift { from } else { to }, to);
        let multiline = self.multiline();
        match key {
            "ArrowLeft" | "ArrowRight" if word => go(word_from(&text, at, (key == "ArrowRight") != s.rtl())),
            // Letting go of a selection leaves the caret at that end of it.
            "ArrowLeft" | "ArrowRight" if at != from && !shift => { let (a, b) = (from.min(at), from.max(at)); let first = s.row_of(a) != s.row_of(b) || s.x_of(a) <= s.x_of(b); go(if (key == "ArrowLeft") == first { a } else { b }) }
            "ArrowLeft" | "ArrowRight" => go(s.step(at, key == "ArrowRight", true)),
            "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown" if multiline => {
                let (row, x) = (s.row_of(at), edit.goal.get().unwrap_or_else(|| s.x_of(at)));
                let by = if key.starts_with("Page") { (self.view_h() / s.line_height()) as usize } else { 1 }.max(1);
                // Up from the first line is its start, and down from the last its end.
                go(if key.ends_with("Up") { row.checked_sub(by).map_or(0, |r| s.at_x(r, x)) } else if row + by < s.row_count() { s.at_x(row + by, x) } else { text.len() });
                edit.goal.set(Some(x));
            }
            "Home" | "End" if word || !multiline => go(if key == "Home" { 0 } else { text.len() }),
            "End" => go(s.row_range(s.row_of(at)).end),
            // The first letter, and then the very start.
            "Home" => { let r = s.row_range(s.row_of(at)); let first = r.start + indent(&text[r.clone()]).len(); go(if at == first { r.start } else { first }) }
            "a" if word => edit.select(0, text.len()),
            "z" | "Z" | "y" if word => self.step_back(shift || key == "y"),
            "Enter" if multiline && !word => {
                let r = edit.range();
                let start = line_start(&text, r.start);
                let mut new = format!("\n{}", indent(&text[start..r.start]));
                if let Some(step) = self.style.indent() {
                    let (opens, closes) = (text[..r.start].ends_with(['{', '(', '[', '>', '=']) && !text[..r.start].ends_with("/>"), text[r.end..].starts_with(['}', ')', ']']) || text[r.end..].starts_with("</"));
                    let outer = new.len();
                    if opens { new.push_str(&step.get()) }
                    if opens && closes {
                        // What closes goes on a line of its own.
                        let caret = r.start + new.len();
                        let outer: Str = new[..outer].into();
                        new.push_str(&outer);
                        self.insert(&new);
                        edit.select(caret, caret);
                        return true
                    }
                }
                self.insert(&new)
            }
            "Tab" if !word && let Some(step) = self.style.indent() => {
                let (step, r) = (step.get(), edit.range());
                if !shift && !text[r.clone()].contains('\n') { self.insert(&step); return true }
                let start = line_start(&text, r.start);
                // A line that's only touched at its start isn't part of it.
                let end = if r.end > r.start && text[..r.end].ends_with('\n') { r.end - 1 } else { r.end };
                let end = text[end..].find('\n').map_or(text.len(), |i| end + i);
                let new: Vec<String> = text[start..end].split('\n').map(|l| if shift { l[indent(l).len().min(step.len())..].into() } else if l.is_empty() { String::new() } else { format!("{step}{l}") }).collect();
                let new = new.join("\n");
                let caret = (r.start + new.len()).saturating_sub(end - start).max(start);
                edit.select(start, end);
                self.insert(&new);
                if r.is_empty() { edit.select(caret, caret) } else { edit.select(start, start + new.len()) }
            }
            "Backspace" | "Delete" => {
                let on = key == "Delete";
                // Back over a step of indent at once.
                let step = self.style.indent().map(|i| i.get()).filter(|i| !on && !i.is_empty() && { let before = &text[line_start(&text, at)..at]; !before.is_empty() && before.len() % i.len() == 0 && before.trim_start().is_empty() });
                if at == from { edit.select(at, if word { word_from(&text, at, on) } else if let Some(i) = step { at - i.len() } else { s.step(at, on, false) }) }
                self.insert("")
            }
            _ => return false,
        }
        true
    }

    /// Where a field's text starts: against the right if it reads that way and there's room.
    fn text_start(self: &Rc<Self>, s: &Shaped) -> f32 { if s.rtl() && !self.wraps_text() { (self.room() - s.max - 2.0).max(0.0) } else { 0.0 } }
    fn room(self: &Rc<Self>) -> f32 { let p = self.pad(); (self.w() - p[0] - p[2]).max(0.0) }
    /// How tall the part that shows is, inside whatever scrolls it.
    fn view_h(self: &Rc<Self>) -> f32 { core::iter::successors(self.parent.upgrade(), |p| p.parent.upgrade()).find(|p| p.scroll.is_some()).map_or(self.h(), |p| p.h().min(self.h())) }
    /// How far the text can move left. The caret takes some room at the end.
    fn shift_max(self: &Rc<Self>) -> f32 { if self.wraps_text() { 0.0 } else { (self.shaped().reach() + 2.0 - self.room()).max(0.0) } }
    pub(crate) fn shift(self: &Rc<Self>) -> f32 { self.edit.as_ref().map_or(0.0, |e| e.shift.get().min(self.shift_max())) }
    /// Moves the text sideways. False if it can't go that way.
    pub(crate) fn shift_by(self: &Rc<Self>, by: f32) -> bool {
        let (Some(edit), old) = (&self.edit, self.shift()) else { return false };
        let new = (old + by).clamp(0.0, self.shift_max());
        if new != old { edit.shift.set(new) }
        new != old
    }

    /// Text offset under a point in the element's own coordinates.
    pub(crate) fn offset_at(self: &Rc<Self>, x: f32, y: f32) -> usize {
        let (s, p) = (self.lines(), self.pad());
        s.at_x(s.row_at(y - p[1]), x - p[0] + self.shift() - self.text_start(&s))
    }
    pub(crate) fn word_at(self: &Rc<Self>, x: f32, y: f32) -> Range<usize> { word_around(&self.text_value(), self.offset_at(x, y)) }

    pub(crate) fn paint_input(self: &Rc<Self>, out: &mut Vec<Item>, left: f32, top: f32, color: Color) {
        let edit = self.edit.as_ref().unwrap();
        let s = self.lines();
        let focused = focused().it().is_some_and(|f| f == self.id);
        let empty = self.style.value().is_none_or(|v| v.it().is_empty());
        let palette = crate::reactive::Scope::run(self.scope, crate::reactive::use_ctx::<Palette>).it();
        let edge = left;
        // One that's been left shows how it starts, unless there's more of it to look at.
        let left = left + self.text_start(&s) - if focused || self.multiline() { self.shift() } else { 0.0 };
        let line = s.line_height();
        // Room for the caret either side, and for tall glyphs.
        out.push(Item::Clip(Rect::new(edge - 2.0, 0.0, self.room() + 4.0, self.h())));
        let flat = |rect, r, color| Item::Box { rect, r, color, stroke: 0.0, blur: 0.0, squircle: false };
        // The stretch of each line that's inside a range.
        let parts = |r: Range<usize>| {
            let s = s.clone();
            (s.row_of(r.start)..s.row_of(r.end) + 1).map(move |row| {
                let on = s.row_range(row);
                let (a, b) = (s.x_of(r.start.max(on.start)), s.x_of(r.end.min(on.end)));
                // A newline that's selected shows as a sliver.
                (left + a.min(b), top + row as f32 * line, (a - b).abs() + if r.end > on.end { line * 0.25 } else { 0.0 })
            })
        };
        let (from, to) = *edit.at.it();
        let (from, to) = (from.min(s.end()), to.min(s.end()));
        if focused && from != to {
            for (x, y, w) in parts(from.min(to)..from.max(to)) { out.push(flat(Rect::new(x, y, w, line), if self.multiline() { 0.0 } else { 3.0 }, palette.primary.alpha(0.25))) }
        }
        if empty {
            let hint = crate::text::shape(&val(self.style.placeholder(), "".into()), self.text_style());
            out.push(Item::Text { text: hint, x: left, y: top, color: palette.on_surface_faint, inks: Rc::new([]) });
        } else {
            out.push(Item::Text { text: (*s).clone(), x: left, y: top, color, inks: self.inks() });
        }
        for (r, color) in val(self.style.marks(), Rc::new([])).iter() {
            let r = r.start.min(s.end())..r.end.min(s.end());
            for (x, y, w) in parts(r) { out.push(flat(Rect::new(x, y + line - 2.0, w.max(line * 0.4), 2.0), 1.0, *color)) }
        }
        let (a, b) = edit.marked.get();
        if a != b && focused { for (x, y, w) in parts(a..b) { out.push(flat(Rect::new(x, y + line - 2.0, w, 1.5), 0.0, color)) } }
        if focused && clocks().blink.get() {
            out.push(flat(Rect::new(left + s.x_of(to), top + s.row_of(to) as f32 * line + line * 0.1, 1.5, line * 0.8), 0.75, palette.primary));
        }
    }
}
fn line_start(text: &str, at: usize) -> usize { text[..at].rfind('\n').map_or(0, |i| i + 1) }
fn indent(line: &str) -> &str { &line[..line.len() - line.trim_start_matches([' ', '\t']).len()] }

/// How far a scroller's content has moved up, kept in range unless a finger or bounce is moving it.
pub(crate) fn scroll_offset(el: &Rc<El>) -> f32 {
    let Some(s) = el.scroll else { return 0.0 };
    let (at, max) = (s.get(), scroll_max(el));
    if SCROLLING.with(Cell::get) == el.id { at } else { at.clamp(0.0, max) }
}
pub(crate) fn scroll_max(el: &Rc<El>) -> f32 { (el.content_h() - el.h()).max(0.0) }

const BAR_MS: f64 = 900.0;
/// Top and length of the scroll bar's thumb, and how far the content moves for each pixel it does.
fn thumb(el: &Rc<El>, at: f32) -> Option<(f32, f32, f32)> {
    let (h, max) = (el.h(), scroll_max(el));
    let size = (h * h / (h + max)).max(28.0);
    (max > 0.0 && h > size).then(|| ((h - size) * (at / max).clamp(0.0, 1.0), size, max / (h - size)))
}
pub(crate) fn scroll_bar(el: &Rc<El>, at: f32) -> Option<Item> {
    el.scroll?;
    let (id, since) = *clocks().scrolled.it();
    let (held, from, on) = *clocks().grabbed.it();
    let now = || *clocks().now.peek();
    // Thickens in hand.
    let t = if held == el.id { ((now() - from) as f32 / 120.0).min(1.0) } else { 1.0 };
    let (held, thick) = if held == el.id { (on, if on { t } else { 1.0 - t }) } else { (false, 0.0) };
    // With a mouse or trackpad it's always there. Fingers cover little and know they can scroll.
    let always = !Live::touch();
    if id != el.id && !held && !always { return None }
    let left = if held || always { BAR_MS } else { BAR_MS - (now() - since) };
    if left <= 0.0 { return None }
    let (y, size, _) = thumb(el, at)?;
    if !(held || always) || t < 1.0 { clocks().now.it(); }
    let w = 4.0 + 4.0 * thick;
    let color = Color::hex(0x80808aff).alpha((left / 250.0).min(1.0) as f32 * (0.7 + 0.2 * thick));
    Some(Item::Box { rect: Rect::new(el.w() - 3.0 - w, y + 3.0, w, size - 6.0), r: w / 2.0, color, stroke: 0.0, blur: 0.0, squircle: false })
}
/// Whether a point in the element's own coordinates is on its scroll bar, while a finger has that showing.
pub(crate) fn on_bar(el: &Rc<El>, x: f32, y: f32, touch: bool) -> bool {
    let (id, since) = *clocks().scrolled.peek();
    if el.scroll.is_none() || touch && (id != el.id || *clocks().now.peek() - since >= BAR_MS) { return false }
    let (reach, slack) = if touch { (28.0, 12.0) } else { (12.0, 0.0) };
    x >= el.w() - reach && thumb(el, scroll_offset(el)).is_some_and(|(top, size, _)| y >= top - slack && y <= top + size + slack)
}
/// Takes hold of a scroll bar, or lets go.
pub(crate) fn grab_bar(el: &Rc<El>, on: bool) { shown(el); clocks().grabbed.set((el.id, *clocks().now.peek(), on)) }
/// Finger scrolling with iOS physics: exponential decay, rubber-banded edges, a critically damped return.
pub(crate) struct Fling { pub el: Rc<El>, pub held: bool, /** Whether this is a trackpad's, which bounces as macOS has it. */ pub pad: bool, raw: f32, velocity: f32, last: f64, /** How far the content goes for each pixel of the finger, which is more than one by the scroll bar. */ ratio: f32, /** Where the finger has been lately: when, and how far it had pulled. */ trail: Vec<(f64, f32)> }

/// Speed comes from this much of the finger's path, so one uneven event can't throw the list.
const TRAIL_MS: f64 = 80.0;
/// How far past an edge the content shows when pulled `over` beyond it, and back.
fn band(over: f32, view: f32) -> f32 { (1.0 - 1.0 / (over * 0.55 / view + 1.0)) * view }
fn unband(shown: f32, view: f32) -> f32 { (1.0 / (1.0 - (shown / view).min(0.99)) - 1.0) * view / 0.55 }

/// How macOS brings a stretched list back: `(stretch + speed * KICK * t) * exp(-PULL * t)`, from Apple's
/// `ScrollElasticityController` (stiffness 20, period 1.6, amplitude 0.31), in milliseconds.
const PAD_PULL: f32 = 20.0 / 1.6 / 1000.0;
const PAD_KICK: f32 = 0.31;

impl Fling {
    pub fn grab(el: Rc<El>) -> Self {
        let mut f = Fling { el, held: true, pad: false, raw: 0.0, velocity: 0.0, last: 0.0, ratio: 1.0, trail: Vec::new() };
        f.catch();
        f
    }
    pub fn grab_pad(el: Rc<El>) -> Self { let mut f = Self::grab(el); f.pad = true; f }
    /// Stops dead, exactly where the content is on screen, past an edge or not.
    pub fn catch(&mut self) {
        SCROLLING.with(|s| s.set(self.el.id));
        (self.held, self.velocity, self.ratio) = (true, 0.0, 1.0);
        self.trail.clear();
        let (at, max, view) = (self.el.scroll.map_or(0.0, |s| *s.peek()), scroll_max(&self.el), self.el.h());
        self.raw = if at < 0.0 { -unband(-at, view) } else if at > max { max + unband(at - max, view) } else { at };
    }
    pub fn drag(&mut self, by: f32, now: f64) {
        self.raw += by;
        let pulled = self.trail.last().map_or(0.0, |t| t.1) + by;
        self.trail.retain(|t| now - t.0 <= TRAIL_MS);
        self.trail.push((now, pulled));
        let (max, view) = (scroll_max(&self.el), self.el.h());
        self.show(if self.raw < 0.0 { -band(-self.raw, view) } else if self.raw > max { max + band(self.raw - max, view) } else { self.raw });
    }
    /// The same by the scroll bar: further for each pixel, and never past an edge.
    pub fn drag_bar(&mut self, by: f32, now: f64) {
        self.ratio = thumb(&self.el, 0.0).map_or(1.0, |t| t.2);
        self.drag((self.raw + by * self.ratio).clamp(0.0, scroll_max(&self.el)) - self.raw, now)
    }
    pub fn release(&mut self, now: f64) {
        self.trail.retain(|t| now - t.0 <= TRAIL_MS);
        self.velocity = match (self.trail.first(), self.trail.last()) { (Some(a), Some(b)) if b.0 - a.0 >= 8.0 => (b.1 - a.1) / (now - a.0) as f32, _ => 0.0 };
        // Letting go of the bar glides at the finger's own speed, as in iOS. At the list's it would fly to the end.
        self.velocity /= self.ratio;
        self.held = false;
        self.last = now;
        self.raw = self.el.scroll.map_or(0.0, |s| *s.peek());
        if self.pad && self.raw != self.raw.clamp(0.0, scroll_max(&self.el)) { self.velocity *= PAD_KICK }
    }
    /// Goes no further, except back from past an edge.
    pub fn stop(&mut self) { self.velocity = 0.0 }
    /// Goes along with a trackpad's own glide. True when that runs into an edge, where this lets go to bounce.
    pub fn coast(&mut self, by: f32, now: f64) -> bool {
        let max = scroll_max(&self.el);
        let inside = self.raw == self.raw.clamp(0.0, max);
        self.drag(by, now);
        if self.raw == self.raw.clamp(0.0, max) { return false }
        if inside { self.raw = self.raw.clamp(0.0, max); self.show(self.raw) }
        self.release(now);
        true
    }
    /// Moves one frame on. False once it has settled.
    pub fn step(&mut self, now: f64) -> bool {
        if self.held { return true }
        let (dt, max) = (((now - self.last) as f32).clamp(0.0, 64.0), scroll_max(&self.el));
        self.last = now;
        let edge = self.raw.clamp(0.0, max);
        let moving = if self.raw != edge && self.pad {
            let decay = libm::expf(-PAD_PULL * dt);
            let (x, next) = (self.raw - edge, (self.raw - edge + self.velocity * dt) * decay);
            self.velocity *= decay;
            self.raw = if next.abs() < 0.5 && self.velocity.abs() < 0.05 || next * x < 0.0 { edge } else { edge + next };
            self.raw != edge
        } else if self.raw != edge {
            const STIFF: f32 = 0.012;
            let (x, decay) = (self.raw - edge, libm::expf(-STIFF * dt));
            let c = self.velocity + STIFF * x;
            self.velocity = (self.velocity - STIFF * c * dt) * decay;
            let next = (x + c * dt) * decay;
            // Settle at the edge rather than crossing back over it.
            self.raw = if next.abs() < 0.3 || next * x < 0.0 { edge } else { edge + next };
            self.raw != edge
        } else {
            let decay = libm::powf(0.998, dt);
            self.raw += self.velocity * (decay - 1.0) / libm::logf(0.998);
            self.velocity *= decay;
            let over = self.raw - self.raw.clamp(0.0, max);
            if self.pad && over != 0.0 { self.raw += over * (PAD_KICK - 1.0); self.velocity *= PAD_KICK }
            over != 0.0 || self.velocity.abs() > 0.02
        };
        self.show(self.raw);
        if !moving { SCROLLING.with(|s| s.set(0)) }
        moving
    }
    fn show(&self, at: f32) { if let Some(s) = self.el.scroll && *s.peek() != at { s.set(at); shown(&self.el) } }
}
impl Drop for Fling { fn drop(&mut self) { SCROLLING.with(|s| if s.get() == self.el.id { s.set(0) }) } }

fn shown(el: &El) { clocks().scrolled.set((el.id, *clocks().now.peek())) }

/// Scrolls the nearest scroller that can still move, starting at `el`.
pub(crate) fn scroll_by(el: &Rc<El>, by: f32) -> bool {
    let mut at = Some(el.clone());
    while let Some(e) = at {
        if let Some(s) = e.scroll {
            let old = s.peek().clamp(0.0, scroll_max(&e));
            let new = (old + by).clamp(0.0, scroll_max(&e));
            if new != old { s.set(new); shown(&e); return true }
        }
        at = e.parent.upgrade();
    }
    false
}

/// The scroller a trackpad moves: the nearest that can go that way, or else the nearest there is.
pub(crate) fn under(el: &Rc<El>, by: f32) -> Option<Rc<El>> {
    let (mut at, mut first) = (Some(el.clone()), None);
    while let Some(e) = at {
        if let Some(s) = e.scroll && scroll_max(&e) > 0.0 {
            let now = *s.peek();
            if if by > 0.0 { now < scroll_max(&e) } else { now > 0.0 } { return Some(e) }
            first.get_or_insert(e.clone());
        }
        at = e.parent.upgrade();
    }
    first
}

/// Scrolls so `el` is in view, or if that's a text field, its caret.
pub(crate) fn reveal(el: &Rc<El>) {
    let (mut top, mut h) = (0.0, el.h());
    if let Some(edit) = &el.edit {
        let (c, room, left) = (el.caret_rect(), el.room(), el.pad()[0]);
        let (x, shift) = (c.x - left + el.shift(), el.shift());
        // Just enough to keep the caret inside.
        let to = shift.clamp((x + 2.0 - room).max(0.0), x.max(0.0)).min(el.shift_max());
        if *edit.shift.peek() != to { edit.shift.set(to) }
        // The line it's on, with one more either side.
        if el.multiline() { (top, h) = ((c.y - c.h).max(0.0), (c.y + c.h * 2.0).min(el.h())); h -= top }
    }
    let (mut y, mut at) = (top, el.clone());
    while let Some(p) = at.parent.upgrade() {
        y += at.offset().1;
        if let Some(s) = p.scroll {
            let old = s.peek().clamp(0.0, scroll_max(&p));
            let new = old.clamp((y + h - p.h()).max(0.0).min(y.max(0.0)), y.max(0.0));
            if new != old { s.set(new); shown(&p) }
            y -= new;
        }
        at = p;
    }
}
