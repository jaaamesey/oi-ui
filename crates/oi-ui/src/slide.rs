//! How focus is scrolled to where the host moves pixels, after `Stage::slide_to_focus`: going through everything and drawing it takes a slow
//! machine many times as long as a frame of an animation can.
//!
//! So that's done once, for where it's going, before anything moves. From then on only the picture is behind: each frame moves what's on
//! screen, and draws what comes into view from the frame there is already. Whatever changes meanwhile ends it, with what has changed
//! shown where it is.
use crate::{
    element::El,
    layout::Axis,
    paint::{self, Cmd, Frame, Moved, Rect},
    reactive::untrack,
    scroll::{self, Course},
};
use alloc::{collections::BTreeMap, rc::Rc, vec::Vec};
use core::ops::Range;

pub(crate) struct Slide {
    el: Rc<El>,
    axis: Axis,
    /// Where all of it goes on.
    pub area: Rect,
    /// Its commands, and the one after those that's its scroll bars, if there are any.
    inside: Range<usize>,
    bars: Option<usize>,
    /// How far what's on screen is from where it belongs, by whole numbers of `step`, and where that is. And how it goes on, once it has begun.
    behind: f64,
    at: (f64, f64),
    step: f64,
    course: Option<Course>,
    /// What's on screen, but for what's on its way out of view.
    frame: Rc<Frame>,
}
impl Slide {
    /// From one frame to the next, if all that differs is that this has scrolled `by` that much.
    pub fn new(old: &Frame, new: &Rc<Frame>, el: &Rc<El>, axis: Axis, by: f64, step: f64) -> Option<Self> {
        let of = |f: &Frame| {
            let inside = f.laid.scrolled.iter().find(|s| s.0 == el.id)?.1.clone();
            let bars = f.cmds.get(inside.end).is_some_and(|c| c.id == paint::bars_of(el));
            (f.laid.marks.is_empty() && f.laid.layers.is_empty())
                .then_some((inside.clone(), bars.then_some(inside.end)))
        };
        let ((was, had), (inside, bars)) = (of(old)?, of(new)?);
        let area = new
            .cmds
            .get(inside.clone())?
            .iter()
            .map(|c| c.clip.rect)
            .max_by(|a, b| a.area().total_cmp(&b.area()))?;
        let after = |i: usize, bars: Option<usize>| i + bars.is_some() as usize;
        let alike = |a: &[Cmd], b: &[Cmd]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.is(b, (0.0, 0.0)));
        if by.abs() >= if axis == Axis::X { area.w } else { area.h } as f64
            || had.is_some() != bars.is_some()
            || !alike(&old.cmds[..was.start], &new.cmds[..inside.start])
            || !alike(&old.cmds[after(was.end, had)..], &new.cmds[after(inside.end, bars)..])
        {
            return None;
        }
        let before: BTreeMap<u32, &Cmd> = old.cmds[was].iter().map(|c| (c.id, c)).collect();
        let away = Self::along(axis, by);
        let whole = new.cmds[inside.clone()]
            .iter()
            .all(|c| c.whole.is_none() && c.layer.is_none() && before.get(&c.id).is_none_or(|b| c.is(b, away)));
        whole.then(|| {
            let mut s = Slide {
                el: el.clone(),
                axis,
                area,
                inside,
                bars,
                behind: by,
                at: untrack(|| (scroll::drawn(el, Axis::X), scroll::drawn(el, Axis::Y))),
                step,
                course: None,
                frame: new.clone(),
            };
            s.put(new);
            s
        })
    }
    fn along(axis: Axis, by: f64) -> (f32, f32) {
        if axis == Axis::X {
            (by as f32, 0.0)
        } else {
            (0.0, by as f32)
        }
    }
    pub fn frame(&self) -> Rc<Frame> {
        self.frame.clone()
    }
    pub fn is_over(&self) -> bool {
        self.behind == 0.0
    }
    /// Moves on to where it's to be at a time, on the way to where it all is in `to`. That begins the first time it's asked, so what it took to
    /// get here isn't missing from it.
    pub fn go_on(&mut self, to: &Frame, now: f64) -> Option<(Moved, Vec<Rect>)> {
        let course = *self.course.get_or_insert_with(|| Course::shows(now, self.behind));
        let was = core::mem::replace(&mut self.behind, libm::round(course.at(now).0 / self.step) * self.step);
        if was == self.behind {
            return None;
        }
        let (x, y) = Self::along(self.axis, self.behind - was);
        let moved = Moved { area: self.area, x, y };
        let mut damage: Vec<Rect> = moved.uncovers().collect();
        // The bars were moved along with the rest, and are somewhere else now.
        let bars = self
            .bars
            .map(|i| self.frame.cmds[i].bounds.at(x, y).intersect(self.area));
        self.put(to);
        damage.extend(bars.zip(self.bars).map(|(b, i)| b.union(self.frame.cmds[i].bounds)));
        Some((moved, damage))
    }
    fn put(&mut self, to: &Frame) {
        let (x, y) = Self::along(self.axis, self.behind);
        let cmds = &mut Rc::make_mut(&mut self.frame).cmds;
        // Most of them are cut down to the same.
        let (mut all, mut left) = (self.area, self.area);
        for (c, to) in cmds[self.inside.clone()].iter_mut().zip(&to.cmds[self.inside.clone()]) {
            (c.x, c.y, c.bounds) = (to.x + x, to.y + y, to.bounds.at(x, y));
            if to.clip.rect == self.area {
                continue;
            }
            if to.clip.rect != all {
                (all, left) = (to.clip.rect, to.clip.rect.at(x, y).intersect(self.area))
            }
            (c.clip.rect, c.clip.shape) = (left, to.clip.shape.at(x, y))
        }
        if let Some(i) = self.bars {
            let c = &mut cmds[i];
            let at = (self.at.0 - x as f64, self.at.1 - y as f64);
            let items = Rc::new(untrack(|| scroll::bars(&self.el, at)));
            c.bounds = paint::extent(&items, c.x, c.y, 0.0, c.clip.rect).map_or(Rect::new(c.x, c.y, 0.0, 0.0), |e| e.0);
            c.items = items
        }
    }
}
