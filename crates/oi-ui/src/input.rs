//! Text editing: state that lives on elements.
use crate::{
    Str,
    animate::clocks,
    element::*,
    indent::{self, Change},
    layout::val,
    paint::{Item, Rect},
    reactive::Signal,
    text::{Shaped, reshape, scale, word_around, word_from},
    theme::{Color, Palette, TextStyle},
};
use alloc::{
    format,
    rc::{Rc, Weak},
    vec::Vec,
};
use core::{
    cell::{Cell, RefCell},
    ops::Range,
};

/// Caret and selection of one text field, as byte offsets into its value.
pub struct Edit {
    /// Where the selection was started, and where the caret is. An app that binds `selection` has it too.
    pub at: Signal<(usize, usize)>,
    /// How far the text has moved left to show what doesn't fit.
    pub(crate) shift: Signal<f32>,
    /// How many fingers and glides are moving it, and may take it past an edge.
    pub(crate) moved: Signal<u32>,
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
struct History {
    past: Vec<Step>,
    future: Vec<Step>,
    /// The value as we left it. If the app changed it since, there's nothing to go back to.
    left: Str,
    /// Where typing goes on, which is undone a word at a time. Not if the caret has been elsewhere.
    typing: Option<usize>,
}
/// What was put somewhere and what for, and where the caret was before and after.
struct Step {
    at: usize,
    old: Str,
    new: Str,
    carets: (usize, usize),
}
impl History {
    const MOST: usize = 1000;
}

impl Edit {
    pub(crate) fn new(at: Option<Signal<(usize, usize)>>) -> Self {
        Edit {
            at: at.unwrap_or_else(|| Signal::new((0, 0))),
            shift: Signal::new(0.0),
            moved: Signal::new(0),
            goal: Cell::new(None),
            marked: Signal::new((0, 0)),
            history: Default::default(),
            set: RefCell::new(None),
        }
    }
    pub fn select(&self, anchor: usize, focus: usize) {
        self.goal.set(None);
        if *self.at.peek() != (anchor, focus) {
            self.at.set((anchor, focus))
        }
        clocks().blink.set(true);
    }
    fn range(&self) -> Range<usize> {
        let (a, b) = self.at.get();
        a.min(b)..a.max(b)
    }
    pub(crate) fn shape(&self, text: Str, style: TextStyle) -> Shaped {
        let (mut set, scale) = (self.set.borrow_mut(), scale());
        let s = reshape(
            &text,
            style,
            &[],
            set.as_ref()
                .filter(|s| (s.1, s.2) == (style, scale))
                .map(|s| (&*s.0, &s.3)),
        );
        *set = Some((text, style, scale, s.clone()));
        s
    }
}

local!(static WANTED: RefCell<Option<Weak<El>>> = RefCell::new(None));

/// The id of the focused element.
pub(crate) fn focused() -> Signal<Option<u32>> {
    clocks().focused
}
pub(crate) fn request_focus(el: &Weak<El>) {
    WANTED.with(|w| *w.borrow_mut() = Some(el.clone()))
}
pub(crate) fn is_asked() -> bool {
    WANTED.with(|w| w.borrow().is_some())
}
pub(crate) fn take_request() -> Option<Rc<El>> {
    WANTED.with(|w| w.borrow_mut().take()).and_then(|w| w.upgrade())
}

impl El {
    pub(crate) fn text_value(&self) -> Str {
        self.style.value().map(|v| (*v.peek()).clone()).unwrap_or_default()
    }

    /// The app may have shortened the text since the caret was last moved. Everything that edits starts with this.
    fn bring_caret_back(&self) {
        let Some(edit) = &self.edit else { return };
        let (text, (from, to)) = (self.text_value(), *edit.at.peek());
        let nearest = |at: usize| text.floor_char_boundary(at);
        if (nearest(from), nearest(to)) != (from, to) {
            edit.select(nearest(from), nearest(to))
        }
    }
    /// Replaces the selection.
    pub(crate) fn insert(self: &Rc<Self>, text: &str) {
        let (Some(edit), Some(value)) = (&self.edit, self.style.value()) else {
            return;
        };
        self.bring_caret_back();
        let (old, r) = (self.text_value(), edit.range());
        let new: Str = format!("{}{}{}", &old[..r.start], text, &old[r.end..]).into();
        if new != old && edit.marked.peek().0 == edit.marked.peek().1 {
            let mut h = edit.history.borrow_mut();
            if h.left != old {
                *h = History::default()
            }
            let typing = r.is_empty() && text.chars().count() == 1 && !text.starts_with([' ', '\n']);
            let end = r.start + text.len();
            let goes_on = typing && h.typing == Some(r.start);
            match h.past.last_mut() {
                Some(s) if goes_on => (s.new, s.carets.1) = (format!("{}{text}", s.new).into(), end),
                _ => h.past.push(Step {
                    at: r.start,
                    old: old[r.clone()].into(),
                    new: text.into(),
                    carets: (edit.at.peek().1, end),
                }),
            }
            if h.past.len() > History::MOST {
                h.past.remove(0);
            }
            h.typing = typing.then_some(end);
            h.future.clear();
            h.left = new.clone();
        }
        value.set(new);
        edit.select(r.start + text.len(), r.start + text.len());
    }
    /// Says something else altogether.
    pub(crate) fn rewrite(self: &Rc<Self>, text: &str, caret: usize) {
        let old = self.text_value();
        if text == &*old {
            return;
        }
        // An app may be wrong about where that is.
        let caret = text.floor_char_boundary(caret);
        // Only what's different, so that undoing it goes back to there.
        let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
            a.take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum()
        };
        let start = same(&mut old.chars().zip(text.chars()));
        let end = same(&mut old[start..].chars().rev().zip(text[start..].chars().rev()));
        self.change(Change {
            range: start..old.len() - end,
            text: text[start..text.len() - end].into(),
            select: (caret, caret),
        })
    }
    fn change(self: &Rc<Self>, c: Change) {
        let Some(edit) = &self.edit else { return };
        edit.select(c.range.start, c.range.end);
        self.insert(&c.text);
        edit.select(c.select.0, c.select.1);
    }
    /// Leaves whatever is being composed as it is.
    pub(crate) fn settle(&self) {
        let Some(edit) = &self.edit else { return };
        let (from, to) = *edit.marked.peek();
        if from == to {
            return;
        }
        edit.marked.set((0, 0));
        // It stays, so it can be undone like anything that was typed, unless the app changed the text meanwhile.
        let text = self.text_value();
        let (Some(before), Some(composed), Some(after)) = (text.get(..from), text.get(from..to), text.get(to..)) else {
            return;
        };
        let mut history = edit.history.borrow_mut();
        if *history.left != *format!("{before}{after}") {
            return;
        }
        history.past.push(Step {
            at: from,
            old: "".into(),
            new: composed.into(),
            carets: (from, to),
        });
        history.future.clear();
        (history.left, history.typing) = (text.clone(), None);
    }
    fn step_back(&self, redo: bool) {
        self.settle();
        let (Some(edit), Some(value)) = (&self.edit, self.style.value()) else {
            return;
        };
        let (old, at) = (self.text_value(), edit.at.peek().1);
        let mut h = edit.history.borrow_mut();
        if h.left != old {
            *h = History::default()
        }
        let Some(mut s) = (if redo { h.future.pop() } else { h.past.pop() }) else {
            return;
        };
        let (from, by) = if redo { (&s.old, &s.new) } else { (&s.new, &s.old) };
        let text: Str = format!("{}{by}{}", &old[..s.at], &old[s.at + from.len()..]).into();
        let to = if redo { s.carets.1 } else { s.carets.0 };
        if redo {
            s.carets.0 = at;
            h.past.push(s)
        } else {
            s.carets.1 = at;
            h.future.push(s)
        }
        (h.left, h.typing) = (text.clone(), None);
        drop(h);
        value.set(text);
        edit.select(to, to);
    }
    /// Takes up the latest of what an input method is composing.
    pub(crate) fn compose(self: &Rc<Self>, text: &str, at: usize) {
        let Some(edit) = &self.edit else { return };
        let (from, to) = *edit.marked.peek();
        if from == to && text.is_empty() {
            return;
        }
        if from != to {
            edit.select(from, to)
        } else if !edit.range().is_empty() {
            self.insert("")
        }
        let from = edit.range().start;
        // From here to the end of composing, nothing goes into the history.
        edit.marked.set((from, from + text.len().max(1)));
        self.insert(text);
        edit.marked.set((from, from + text.len()));
        edit.select(from + at.min(text.len()), from + at.min(text.len()));
    }
    /// Text from elsewhere, as it goes in here.
    #[cfg(any(target_family = "wasm", target_os = "linux"))]
    pub(crate) fn pasted(&self, text: &str) -> Str {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.multiline() {
            text.into()
        } else {
            text.trim_end_matches('\n').replace('\n', " ").into()
        }
    }
    pub(crate) fn selected(&self) -> Option<Str> {
        let (text, r) = (self.text_value(), self.edit.as_ref()?.range());
        text.get(r).filter(|t| !t.is_empty()).map(Into::into)
    }
    /// The caret, in the element's own coordinates.
    pub(crate) fn caret_rect(self: &Rc<Self>) -> Rect {
        let (s, p) = (self.lines(), self.pad());
        let at = self.edit.as_ref().map_or(0, |e| e.at.peek().1);
        Rect::new(
            p[0] + self.text_start(&s) + s.x_of(at) - self.shift(),
            p[1] + s.row_of(at) as f32 * s.line_height(),
            0.375,
            s.line_height(),
        )
    }

    /// Editing keys, for hosts without a native text input. Returns whether the key was used.
    pub(crate) fn edit_key(self: &Rc<Self>, key: &str, shift: bool, word: bool) -> bool {
        let Some(edit) = &self.edit else { return false };
        self.bring_caret_back();
        let (s, text, (from, at)) = (self.lines(), self.text_value(), *edit.at.peek());
        let go = |to: usize| edit.select(if shift { from } else { to }, to);
        let (multiline, step) = (self.multiline(), self.style.indent().map(|i| i.get()));
        match key {
            "ArrowLeft" | "ArrowRight" if word => go(word_from(&text, at, (key == "ArrowRight") != s.rtl())),
            // Letting go of a selection leaves the caret at that end of it.
            "ArrowLeft" | "ArrowRight" if at != from && !shift => {
                let (a, b) = (from.min(at), from.max(at));
                let first = s.row_of(a) != s.row_of(b) || s.x_of(a) <= s.x_of(b);
                go(if (key == "ArrowLeft") == first { a } else { b })
            }
            "ArrowLeft" | "ArrowRight" => go(s.step(at, key == "ArrowRight", true)),
            "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown" if multiline => {
                let (row, x) = (s.row_of(at), edit.goal.get().unwrap_or_else(|| s.x_of(at)));
                let by = if key.starts_with("Page") {
                    (self.view_h() / s.line_height()) as usize
                } else {
                    1
                }
                .max(1);
                // Up from the first line is its start, and down from the last its end.
                go(if key.ends_with("Up") {
                    row.checked_sub(by).map_or(0, |r| s.at_x(r, x))
                } else if row + by < s.row_count() {
                    s.at_x(row + by, x)
                } else {
                    text.len()
                });
                edit.goal.set(Some(x));
            }
            "Home" | "End" if word || !multiline => go(if key == "Home" { 0 } else { text.len() }),
            "End" => go(s.row_range(s.row_of(at)).end),
            // The first letter, and then the very start.
            "Home" => {
                let r = s.row_range(s.row_of(at));
                let first = r.start + indent::lead(&text[r.clone()]).len();
                go(if at == first { r.start } else { first })
            }
            "a" if word => edit.select(0, text.len()),
            "z" | "Z" | "y" if word => self.step_back(shift || key == "y"),
            "Enter" if multiline && !word => self.change(indent::enter(&text, edit.range(), step.as_deref())),
            "Tab" if !word && let Some(step) = step => self.change(indent::tab(&text, edit.range(), &step, shift)),
            "Backspace" | "Delete" => {
                let on = key == "Delete";
                if at == from {
                    let line = s.row_range(s.row_of(at)).start;
                    let to = match &step {
                        _ if word && shift && !on && line < at => line,
                        _ if word && shift && !on => s.step(at, on, false),
                        _ if word => word_from(&text, at, on),
                        Some(step) if !on && indent::on_a_step(&text, at, step) => at - step.len(),
                        _ => s.step(at, on, false),
                    };
                    edit.select(at, to)
                }
                self.insert("")
            }
            _ => return false,
        }
        true
    }

    /// Where a field's text starts: against the right if it reads that way and there's room.
    fn text_start(self: &Rc<Self>, s: &Shaped) -> f32 {
        if s.rtl() && !self.wraps_text() {
            (self.room() - s.max - 0.5).max(0.0)
        } else {
            0.0
        }
    }
    pub(crate) fn room(self: &Rc<Self>) -> f32 {
        let p = self.pad();
        (self.w() - p[0] - p[2]).max(0.0)
    }
    /// How tall the part that shows is, inside whatever scrolls it.
    fn view_h(self: &Rc<Self>) -> f32 {
        core::iter::successors(self.parent.upgrade(), |p| p.parent.upgrade())
            .find(|p| p.scroll.is_some())
            .map_or(self.h(), |p| p.h().min(self.h()))
    }
    /// How far the text can move left. The caret takes some room at the end.
    pub(crate) fn shift_max(self: &Rc<Self>) -> f32 {
        if self.wraps_text() {
            0.0
        } else {
            (self.shaped().reach() + 0.5 - self.room()).max(0.0)
        }
    }
    pub(crate) fn shift(self: &Rc<Self>) -> f32 {
        self.edit.as_ref().map_or(0.0, |e| {
            if *e.moved.it() > 0 {
                e.shift.get()
            } else {
                e.shift.get().min(self.shift_max())
            }
        })
    }

    /// Text offset under a point in the element's own coordinates.
    pub(crate) fn offset_at(self: &Rc<Self>, x: f32, y: f32) -> usize {
        let (s, p) = (self.lines(), self.pad());
        s.at_x(s.row_at(y - p[1]), x - p[0] + self.shift() - self.text_start(&s))
    }
    pub(crate) fn word_at(self: &Rc<Self>, x: f32, y: f32) -> Range<usize> {
        word_around(&self.text_value(), self.offset_at(x, y))
    }

    /// The word that's really there, rather than the nearest.
    pub(crate) fn word_under(self: &Rc<Self>, x: f32, y: f32) -> Option<Word> {
        let (s, p, text) = (self.lines(), self.pad(), self.text_value());
        let (left, tall) = (p[0] + self.text_start(&s) - self.shift(), s.line_height());
        let row = s.row_at(y - p[1]);
        let near = s.at_x(row, x - left);
        // That's the nearest place for a caret, which can be on either side of the letter.
        let before = text[..near].char_indices().next_back().map(|c| c.0);
        [Some(near), before].into_iter().flatten().find_map(|at| {
            let word = word_around(&text, at);
            text[word.clone()]
                .chars()
                .next()
                .filter(|c| c.is_alphanumeric() || *c == '_')?;
            let (a, b) = (left + s.x_of(word.start), left + s.x_of(word.end));
            let (from, to) = (a.min(b), a.max(b));
            let top = p[1] + row as f32 * tall;
            let on = s.row_of(word.start) == row && (from..to).contains(&x) && (top..top + tall).contains(&y);
            on.then_some(Word {
                from: word.start,
                to: word.end,
                x: Num(from),
                y: Num(top),
                w: Num(to - from),
                h: Num(tall),
            })
        })
    }

    /// What's written of a word up to the caret, unless something is selected, or an input method has yet to say what it'll be.
    pub(crate) fn word_written(self: &Rc<Self>) -> Option<Word> {
        let edit = self.edit.as_ref()?;
        let (text, (from, at), marked) = (self.text_value(), *edit.at.peek(), *edit.marked.peek());
        let before = text.get(..at).filter(|_| from == at && marked.0 == marked.1)?;
        let start = before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_').len();
        let (s, p) = (self.lines(), self.pad());
        let (left, tall) = (p[0] + self.text_start(&s) - self.shift(), s.line_height());
        let (a, b) = (s.x_of(start), s.x_of(at));
        // One that's broken over two lines is where its first letter is.
        let b = if s.row_of(start) == s.row_of(at) { b } else { a };
        Some(Word {
            from: start,
            to: at,
            x: Num(left + a.min(b)),
            y: Num(p[1] + s.row_of(start) as f32 * tall),
            w: Num((b - a).abs()),
            h: Num(tall),
        })
    }

    pub(crate) fn paint_input(self: &Rc<Self>, out: &mut crate::paint::Items, left: f32, top: f32, color: Color) {
        let edit = self.edit.as_ref().expect("only fields are painted by this");
        let s = self.lines();
        let focused = focused().it().is_some_and(|f| f == self.id);
        let empty = self.style.value().is_none_or(|v| v.it().is_empty());
        let palette = crate::reactive::Scope::run(self.scope, crate::reactive::ctx::<Palette>).it();
        let edge = left;
        // One that's been left shows how it starts, unless there's more of it to look at.
        let left = left + self.text_start(&s) - if focused || self.multiline() { self.shift() } else { 0.0 };
        let line = s.line_height();
        // Room for the caret either side, and for tall glyphs.
        out.push(Item::Clip(Rect::new(edge - 0.5, 0.0, self.room() + 1.0, self.h())));
        let flat = |rect, r, color| Item::Box {
            rect,
            r,
            color,
            stroke: 0.0,
            blur: 0.0,
            smooth: 0.0,
        };
        // The stretch of each line that's inside a range.
        let parts = |r: Range<usize>| {
            let s = s.clone();
            (s.row_of(r.start)..s.row_of(r.end) + 1).map(move |row| {
                let on = s.row_range(row);
                let (a, b) = (s.x_of(r.start.max(on.start)), s.x_of(r.end.min(on.end)));
                // A newline that's selected shows as a sliver.
                (
                    left + a.min(b),
                    top + row as f32 * line,
                    (a - b).abs() + if r.end > on.end { line * 0.25 } else { 0.0 },
                )
            })
        };
        let (from, to) = *edit.at.it();
        let (from, to) = (from.min(s.end()), to.min(s.end()));
        if focused && from != to {
            for (x, y, w) in parts(from.min(to)..from.max(to)) {
                out.push(flat(
                    Rect::new(x, y, w, line),
                    if self.multiline() { 0.0 } else { 0.75 },
                    palette.primary.alpha(0.25),
                ))
            }
        }
        if empty {
            out.push(Item::Text {
                text: self.hint(),
                x: left,
                y: top,
                color: palette.on_surface_faint.into(),
                stroke: 0.0,
                inks: Rc::new([]),
            });
        } else {
            out.push(Item::Text {
                text: s.clone(),
                x: left,
                y: top,
                color: color.into(),
                stroke: 0.0,
                inks: self.inks(),
            });
        }
        for (r, color) in val(self.style.marks(), Rc::new([])).iter() {
            let r = r.start.min(s.end())..r.end.min(s.end());
            for (x, y, w) in parts(r) {
                out.push(flat(Rect::new(x, y + line - 0.5, w.max(line * 0.4), 0.5), 0.25, *color))
            }
        }
        let (a, b) = edit.marked.get();
        if a != b && focused {
            for (x, y, w) in parts(a..b) {
                out.push(flat(Rect::new(x, y + line - 0.5, w, 0.375), 0.0, color))
            }
        }
        if focused && clocks().blink.get() {
            out.push(flat(
                Rect::new(
                    left + s.x_of(to),
                    top + s.row_of(to) as f32 * line + line * 0.1,
                    0.375,
                    line * 0.8,
                ),
                0.1875,
                palette.primary,
            ));
        }
    }
}

/// Text someone changed from `base` into `theirs` while it had already become `ours`: that, with their change in it. It says where some places
/// in theirs are in there. The first two come with what was selected.
#[cfg(any(target_family = "wasm", test))]
pub(crate) fn rebase(
    (base, had): (&str, (usize, usize)),
    (ours, have): (&str, (usize, usize)),
    theirs: &str,
    at: [usize; 2],
) -> (alloc::string::String, [usize; 2]) {
    // What's typed goes where the caret is, and that's wherever it has been put since.
    fn around(text: &str, (a, b): (usize, usize)) -> Option<(&str, &str)> {
        Some((text.get(..a.min(b))?, text.get(a.max(b)..)?))
    }
    if theirs != base
        && let Some(((before, after), (front, back))) = around(base, had).zip(around(ours, have))
        && let Some(typed) = theirs.strip_prefix(before).and_then(|t| t.strip_suffix(after))
        && !typed.is_empty()
        && at == [before.len() + typed.len(); 2]
    {
        return ([front, typed, back].concat(), [front.len() + typed.len(); 2]);
    }
    if ours == base {
        return (theirs.into(), at);
    }
    // Which part of the base each has something else for, and how long that is.
    let change = |new: &str| {
        let same = |(a, b): &(char, char)| a == b;
        let long = |n: usize, (c, _): (char, char)| n + c.len_utf8();
        let from = base.chars().zip(new.chars()).take_while(same).fold(0, long);
        let end = base[from..]
            .chars()
            .rev()
            .zip(new[from..].chars().rev())
            .take_while(same)
            .fold(0, long);
        (from, base.len() - end, new.len() - end - from)
    };
    let ((a, b, r), (c, d, s)) = (change(ours), change(theirs));
    // Where a place in the base has gone. What's put in the same place as ours comes after it.
    let go = |p: usize| {
        if p < a {
            p
        } else if p >= b {
            p - b + a + r
        } else {
            a + r
        }
    };
    let (from, to) = (go(c), go(d).max(go(c)));
    let places = at.map(|p| {
        if p <= c {
            go(p).min(from)
        } else if p <= c + s {
            from + p - c
        } else {
            go(p - s - c + d) + s + from - to
        }
    });
    ([&ours[..from], &theirs[c..c + s], &ours[to..]].concat(), places)
}
#[cfg(test)]
mod tests {
    use super::rebase;
    #[test]
    fn what_was_typed_meanwhile_stays() {
        // Enter was ours to handle, and more was typed before the page had the new line.
        assert_eq!(
            rebase(("ab", (2, 2)), ("ab\n  ", (5, 5)), "abc", [3, 3]),
            ("ab\n  c".into(), [6, 6])
        );
        // A suggestion was taken, which put the caret between its brackets, and something else selected.
        assert_eq!(
            rebase(("ma;", (2, 2)), ("max();", (4, 4)), "ma2;", [3, 3]),
            ("max(2);".into(), [5, 5])
        );
        assert_eq!(
            rebase(("a b", (3, 2)), ("a = b", (5, 4)), "a cd", [4, 4]),
            ("a = cd".into(), [6, 6])
        );
        // Moving the caret off what's selected isn't typing that.
        assert_eq!(
            rebase(("abc", (0, 3)), ("abc", (3, 3)), "abc", [3, 3]),
            ("abc".into(), [3, 3])
        );
        // All of it had been selected meanwhile, so it's typed in place of that.
        assert_eq!(
            rebase(("one two", (7, 7)), ("one two", (0, 7)), "one twox", [8, 8]),
            ("x".into(), [1, 1])
        );
        assert_eq!(
            rebase(("ab", (0, 0)), ("ab", (0, 0)), "abc", [3, 3]),
            ("abc".into(), [3, 3])
        );
        // Somewhere else, before it and after it.
        assert_eq!(
            rebase(("one two", (0, 0)), ("One two", (0, 0)), "one two!", [8, 8]),
            ("One two!".into(), [8, 8])
        );
        assert_eq!(
            rebase(("one two", (0, 0)), ("one two three", (0, 0)), "1 two", [1, 1]),
            ("1 two three".into(), [1, 1])
        );
        // It was emptied, as a field is that sends what's in it.
        assert_eq!(
            rebase(("hello", (0, 0)), ("", (0, 0)), "hello!", [6, 6]),
            ("!".into(), [1, 1])
        );
        assert_eq!(
            rebase(("hello", (0, 0)), ("", (0, 0)), "hell", [4, 4]),
            ("".into(), [0, 0])
        );
        // Letters of more than one byte that begin alike.
        assert_eq!(
            rebase(("é", (0, 0)), ("éa", (0, 0)), "éè", [4, 4]),
            ("éaè".into(), [5, 5])
        );
        assert_eq!(
            rebase(("ab", (0, 0)), ("xab", (0, 0)), "ab", [0, 2]),
            ("xab".into(), [1, 3])
        )
    }
}
