//! Text editing and scrolling: state that lives on elements.
use crate::{Str, animate::clocks, element::*, layout::val, paint::{Item, Rect}, reactive::Signal, theme::{Color, Palette}};
use alloc::{format, rc::{Rc, Weak}, vec::Vec};
use core::{cell::{Cell, RefCell}, ops::Range};
use parley::{Affinity, Cursor as Caret, Selection};

/// Caret and selection of one text field, as byte offsets into its value.
pub struct Edit { pub anchor: Signal<usize>, pub focus: Signal<usize>, shift: Cell<f32> }

impl Edit {
    pub(crate) fn new() -> Self { Edit { anchor: Signal::new(0), focus: Signal::new(0), shift: Cell::new(0.0) } }
    pub fn select(&self, anchor: usize, focus: usize) {
        if *self.anchor.peek() != anchor { self.anchor.set(anchor) }
        if *self.focus.peek() != focus { self.focus.set(focus) }
        clocks().blink.set(true);
    }
    fn range(&self) -> Range<usize> { let (a, b) = (self.anchor.get(), self.focus.get()); a.min(b)..a.max(b) }
}

local!(static WANTED: RefCell<Option<Weak<El>>> = RefCell::new(None));
local!(static SCROLLING: Cell<u32> = Cell::new(0));

/// The id of the focused element.
pub(crate) fn focused() -> Signal<Option<u32>> { clocks().focused }
pub(crate) fn request_focus(el: &Weak<El>) { WANTED.with(|w| *w.borrow_mut() = Some(el.clone())) }
pub(crate) fn take_request() -> Option<Rc<El>> { WANTED.with(|w| w.borrow_mut().take()).and_then(|w| w.upgrade()) }

impl El {
    pub(crate) fn text_value(&self) -> Str { self.style.on.value.map(|v| (*v.peek()).clone()).unwrap_or_default() }

    /// Replaces the selection.
    pub(crate) fn insert(self: &Rc<Self>, text: &str) {
        let (Some(edit), Some(value)) = (&self.edit, self.style.on.value) else { return };
        let (old, r) = (self.text_value(), edit.range());
        // The app may have changed the text since the selection was made.
        let r = old.floor_char_boundary(r.start)..old.floor_char_boundary(r.end);
        value.set(format!("{}{}{}", &old[..r.start], text, &old[r.end..]).into());
        edit.select(r.start + text.len(), r.start + text.len());
    }

    /// Editing keys, for hosts without a native text input. Returns whether the key was used.
    pub(crate) fn edit_key(self: &Rc<Self>, key: &str, shift: bool, word: bool) -> bool {
        let Some(edit) = &self.edit else { return false };
        let layout = self.shaped().layout;
        let caret = |at| Caret::from_byte_index(&*layout, at, Affinity::Downstream);
        let now = Selection::new(caret(*edit.anchor.peek()), caret(*edit.focus.peek()));
        let set = |s: Selection| edit.select(s.anchor().index(), s.focus().index());
        match key {
            "ArrowLeft" if word => set(now.previous_visual_word(&layout, shift)),
            "ArrowRight" if word => set(now.next_visual_word(&layout, shift)),
            "ArrowLeft" => set(now.previous_visual(&layout, shift)),
            "ArrowRight" => set(now.next_visual(&layout, shift)),
            "Home" => set(now.line_start(&layout, shift)),
            "End" => set(now.line_end(&layout, shift)),
            "a" if word => edit.select(0, self.text_value().len()),
            "Backspace" | "Delete" => {
                if now.is_collapsed() {
                    set(match (key, word) {
                        ("Backspace", false) => now.previous_visual(&layout, true),
                        ("Backspace", true) => now.previous_visual_word(&layout, true),
                        (_, false) => now.next_visual(&layout, true),
                        (_, true) => now.next_visual_word(&layout, true),
                    })
                }
                self.insert("")
            }
            _ => return false,
        }
        true
    }

    /// Text offset under a point in the element's own coordinates.
    pub(crate) fn offset_at(self: &Rc<Self>, x: f32) -> usize {
        let shift = self.edit.as_ref().map_or(0.0, |e| e.shift.get());
        Caret::from_point(&*self.shaped().layout, x - self.pad()[0] + shift, 1.0).index()
    }
    pub(crate) fn word_at(self: &Rc<Self>, x: f32) -> Range<usize> {
        let shift = self.edit.as_ref().map_or(0.0, |e| e.shift.get());
        Selection::word_from_point(&*self.shaped().layout, x - self.pad()[0] + shift, 1.0).text_range()
    }

    pub(crate) fn paint_input(self: &Rc<Self>, out: &mut Vec<Item>, left: f32, top: f32, color: Color) {
        let edit = self.edit.as_ref().unwrap();
        let s = self.shaped();
        let focused = focused().it().is_some_and(|f| f == self.id);
        let empty = self.style.on.value.is_none_or(|v| v.it().is_empty());
        let palette = crate::reactive::Scope::run(self.scope, crate::reactive::use_ctx::<Palette>).it();
        let room = (self.w() - left - self.pad()[2]).max(0.0);
        let end = self.shaped().layout.text_len();
        let caret = |at: usize| Caret::from_byte_index(&*s.layout, at.min(end), Affinity::Downstream).geometry(&s.layout, 1.5).x0 as f32;
        let (from, to) = (edit.anchor.get(), edit.focus.get());
        // Scroll the text just enough to keep the caret inside.
        let at = caret(to);
        let shift = if focused { edit.shift.get().clamp((at + 2.0 - room).max(0.0), at.max(0.0)) } else { 0.0 }.min((s.max + 2.0 - room).max(0.0));
        edit.shift.set(shift);
        if focused && from != to {
            let (a, b) = (caret(from.min(to)), caret(from.max(to)));
            let rect = Rect::new(left + a - shift, top, b - a, s.height);
            out.push(Item::Box { rect, r: 3.0, color: palette.primary.alpha(0.25), stroke: 0.0, blur: 0.0, squircle: false });
        }
        if empty {
            let hint = crate::text::shape(&val(&self.style.placeholder, "".into()), self.text_style());
            out.push(Item::Text { text: hint, x: left, y: top, color: palette.on_surface_faint });
        } else {
            out.push(Item::Text { text: s.clone(), x: left - shift, y: top, color });
        }
        if focused && clocks().blink.get() {
            let rect = Rect::new(left + at - shift, top + s.height * 0.1, 1.5, s.height * 0.8);
            out.push(Item::Box { rect, r: 0.75, color: palette.primary, stroke: 0.0, blur: 0.0, squircle: false });
        }
    }
}

/// How far a scroller's content has moved up, kept in range unless a finger or bounce is moving it.
pub(crate) fn scroll_offset(el: &Rc<El>) -> f32 {
    let Some(s) = el.scroll else { return 0.0 };
    let (at, max) = (s.get(), scroll_max(el));
    if SCROLLING.with(Cell::get) == el.id { at } else { at.clamp(0.0, max) }
}
pub(crate) fn scroll_max(el: &Rc<El>) -> f32 { (el.content_h() - el.h()).max(0.0) }

const BAR_MS: f64 = 900.0;
local!(static BAR: Cell<Option<Signal<(u32, f64)>>> = Cell::new(None));
/// Which scroller moved last, and when. Its bar shows, then fades.
fn bar() -> Signal<(u32, f64)> {
    BAR.with(|f| f.get().filter(|s| s.is_live()).unwrap_or_else(|| { let s = Signal::new((0, 0.0)); f.set(Some(s)); s }))
}
pub(crate) fn scroll_bar(el: &Rc<El>, at: f32) -> Option<Item> {
    el.scroll?;
    let (id, since) = *bar().it();
    if id != el.id { return None }
    let left = BAR_MS - (*clocks().now.peek() - since);
    let max = scroll_max(el);
    if left <= 0.0 || max <= 0.0 { return None }
    clocks().now.it();
    let (w, h) = (el.w(), el.h());
    let size = (h * h / (h + max)).max(28.0);
    let y = (h - size) * (at / max).clamp(0.0, 1.0);
    let color = Color::hex(0x80808aff).alpha((left / 250.0).min(1.0) as f32 * 0.7);
    Some(Item::Box { rect: Rect::new(w - 7.0, y + 3.0, 4.0, size - 6.0), r: 2.0, color, stroke: 0.0, blur: 0.0, squircle: false })
}

/// Finger scrolling with iOS physics: exponential decay, rubber-banded edges, a critically damped return.
pub(crate) struct Fling { pub el: Rc<El>, pub held: bool, raw: f32, velocity: f32, last: f64 }

impl Fling {
    pub fn grab(el: Rc<El>, now: f64) -> Self {
        SCROLLING.with(|s| s.set(el.id));
        Fling { raw: el.scroll.map_or(0.0, |s| *s.peek()), el, held: true, velocity: 0.0, last: now }
    }
    pub fn drag(&mut self, by: f32, now: f64) {
        let dt = ((now - self.last) as f32).max(1.0);
        self.velocity = self.velocity * 0.6 + by / dt * 0.4;
        self.last = now;
        self.raw += by;
        let (max, view) = (scroll_max(&self.el), self.el.h());
        let band = |over: f32| (1.0 - 1.0 / (over * 0.55 / view + 1.0)) * view;
        self.show(if self.raw < 0.0 { -band(-self.raw) } else if self.raw > max { max + band(self.raw - max) } else { self.raw });
    }
    pub fn release(&mut self, now: f64) {
        if now - self.last > 60.0 { self.velocity = 0.0 }
        self.held = false;
        self.last = now;
        self.raw = self.el.scroll.map_or(0.0, |s| *s.peek());
    }
    /// Moves one frame on. False once it has settled.
    pub fn step(&mut self, now: f64) -> bool {
        if self.held { return true }
        let (dt, max) = (((now - self.last) as f32).clamp(0.0, 64.0), scroll_max(&self.el));
        self.last = now;
        let edge = self.raw.clamp(0.0, max);
        let moving = if self.raw != edge {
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
            self.velocity.abs() > 0.02
        };
        self.show(self.raw);
        if !moving { SCROLLING.with(|s| s.set(0)) }
        moving
    }
    fn show(&self, at: f32) { if let Some(s) = self.el.scroll && *s.peek() != at { s.set(at); shown(&self.el) } }
}
impl Drop for Fling { fn drop(&mut self) { SCROLLING.with(|s| if s.get() == self.el.id { s.set(0) }) } }

fn shown(el: &El) { bar().set((el.id, *clocks().now.peek())) }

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

/// Scrolls so `el` is in view.
pub(crate) fn reveal(el: &Rc<El>) {
    let (mut y, mut at) = (0.0, el.clone());
    while let Some(p) = at.parent.upgrade() {
        p.children();
        y += p.positions()[at.index.get()].1;
        if let Some(s) = p.scroll {
            let old = s.peek().clamp(0.0, scroll_max(&p));
            let new = old.clamp((y + el.h() - p.h()).max(0.0), y.max(0.0));
            if new != old { s.set(new); shown(&p) }
            y -= new;
        }
        at = p;
    }
}
