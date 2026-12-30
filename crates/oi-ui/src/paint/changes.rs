//! Shows over everything what a frame drew again: `Window::show_changes`.
use super::*;

/// What was drawn again, and what was moved instead.
const DRAWN: Color = Color::rgb(0xff2d78);
const MOVED: Color = Color::rgb(0x2d8cff);
const LINE: f32 = 0.25;

/// How to get from one frame to the next.
pub(crate) type Changes = (Option<Moved>, Vec<Rect>);

impl Frame {
    /// The same with `new` drawn over it if that's to `show`, and what has to be drawn for that. What's over what scrolls would be moved along with it, so all of
    /// that's drawn instead. `last` is what was drawn over the one before, which goes.
    pub(crate) fn with_changes(&self, new: &Changes, show: bool, last: &[Rect], screen: Rect) -> (Frame, Vec<Rect>) {
        let mut out = self.clone();
        let moved = new.0.iter().map(|m| (m.area, MOVED, 0.0));
        let all = moved.chain(new.1.iter().map(|r| (*r, DRAWN, 0.12)));
        for (rect, color, fill) in all.filter(|_| show) {
            let one = |color, stroke| Item::Box {
                rect,
                r: 0.0,
                color,
                stroke,
                blur: 0.0,
                smooth: 0.0,
            };
            out.found.push(Rc::new(Cmd {
                id: u32::MAX,
                items: Rc::new([one(color.alpha(fill), 0.0), one(color, LINE)].into_iter().collect()),
                x: 0.0,
                y: 0.0,
                clip: Clip {
                    rect: screen,
                    shape: screen,
                    r: 0.0,
                    smooth: 0.0,
                },
                opacity: 1.0,
                bounds: rect,
                layer: None,
                whole: None,
                spread: 0.0,
            }))
        }
        let mut dirty = Dirty::new(screen);
        dirty.slack = self.scrolls();
        dirty.extend(new.0.iter().map(|m| m.area).chain(new.1.iter().chain(last).copied()));
        let all = dirty.with(|| self.wholes());
        (out, all)
    }
}
