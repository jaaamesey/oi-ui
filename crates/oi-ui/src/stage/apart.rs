//! Scrolling that goes on while the app is busy.
//!
//! A host that can move a picture without asking the app gets the largest list there is as a picture of its own, along with one of what's
//! behind it and one of what's in front: see [`Apart`]. It scrolls that by itself, tells the app how far with [`Event::Scrolled`], and is
//! handed more of the list in time. When it isn't, there's nothing to see where the list would go on, and the scrolling doesn't stop.
use super::*;
use crate::theme::Color;

/// Something that scrolls as a picture of its own, for the host to move by itself. The frame it comes with is of what's behind it.
#[derive(Clone)]
pub struct Apart {
    /// Which element it is. For another one, everything starts over.
    pub id: u32,
    /// What it's seen through, on screen. It's cut off there.
    pub view: Rect,
    /// How far it has scrolled, as far as the app knows. Any number of these can stand for the start.
    pub travel: (f64, f64),
    /// What `travel` is at the very start, and at the very end.
    pub ends: [(f64, f64); 2],
    /// Where the picture's corner would be on screen if `travel` were nothing. It's further back by however much that is.
    pub corner: (f64, f64),
    /// What's in it, past the view too. See-through where there's nothing.
    pub inside: Box<Drawn>,
    /// Which part of that is up to date, and may be shown. What changed in view was drawn first, and the rest comes once there's time.
    pub ready: Rect,
    /// What's in front of it, as large as the screen, and mostly see-through. Nothing if nothing goes over it: then the frame this comes with has
    /// all there is but the list.
    pub front: Option<Box<Drawn>>,
    pub taken: Taken,
    /// What says how far it has scrolled. That's right over it, and under what's in front.
    pub bars: Vec<ScrollBar>,
}
/// A scroll bar, with round ends.
#[derive(Clone, Debug)]
pub struct ScrollBar {
    pub axis: Axis,
    pub color: Color,
    /// Where it is on screen when what it's for is at the very start.
    pub rect: Rect,
    /// How much further along it is at the very end.
    pub run: f32,
}
impl ScrollBar {
    /// Where it is once that has scrolled this far.
    pub fn along(&self, ends: [(f64, f64); 2], travel: (f64, f64)) -> f32 {
        let [start, end, at] = [ends[0], ends[1], travel].map(|v| if self.axis == Axis::X { v.0 } else { v.1 });
        if end > start {
            self.run * ((at - start) / (end - start)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
    pub fn at(&self, along: f32) -> Rect {
        match self.axis {
            Axis::X => self.rect.at(along, 0.0),
            Axis::Y => self.rect.at(0.0, along),
        }
    }
}

/// Places that want what a finger or a wheel does there for themselves.
#[derive(Clone, Default)]
pub struct Taken {
    /// Where they are on screen. Those with a `true` scroll along.
    pub places: Rc<Vec<(Rect, bool)>>,
    /// How far it had scrolled when those were there.
    pub from: (f64, f64),
}

/// What was handed over last.
pub(super) struct Last {
    el: Rc<El>,
    view: Rect,
    size: (f32, f32),
    frames: [Rc<paint::Frame>; 2],
    front: Option<Rc<paint::Frame>>,
    /** For which of the frames that were laid out this was found. */
    of: Rc<paint::Laid>,
    taken: Taken,
    looks: paint::Looks,
    late: Late,
}
/// What's out of date past the view: above it, below, to the left and to the right. Most changes are seen at once, and somebody waits for those.
#[derive(Clone, Copy, Default)]
struct Late {
    sides: [Rect; 4],
    /** From when to when something in view kept changing. */
    busy: (f64, f64),
}
impl Late {
    fn is_none(&self) -> bool {
        self.sides.iter().all(|s| s.area() <= 0.0)
    }
    /// Something in view has changed. Whether the rest can wait: if it goes on for long, that would be out of date most of the time.
    fn can_wait(&mut self, now: f64) -> bool {
        let (since, last) = self.busy;
        let starts = self.is_none() && now - last > RESTED;
        self.busy = (if starts { now } else { since }, now);
        now - self.busy.0 < LATEST
    }
    /// Puts off what isn't `seen` of `all` there is, and gives back the rest.
    fn put_off(&mut self, damage: &[Rect], seen: Rect, all: Rect) -> Vec<Rect> {
        let around = [
            Rect::new(0.0, 0.0, all.w, seen.y),
            Rect::new(0.0, seen.bottom(), all.w, all.h - seen.bottom()),
            Rect::new(0.0, seen.y, seen.x, seen.h),
            Rect::new(seen.right(), seen.y, all.w - seen.right(), seen.h),
        ];
        let part = |of: Rect| move |d: &Rect| Some(d.intersect(of)).filter(|p| p.area() > 0.0);
        for (side, of) in self.sides.iter_mut().zip(around) {
            let old = Some(*side).filter(|s| s.area() > 0.0);
            let both = old.into_iter().chain(damage.iter().filter_map(part(of)));
            *side = both.reduce(Rect::union).unwrap_or_default()
        }
        damage.iter().filter_map(part(seen)).collect()
    }
    /// What's left of all there is.
    fn ready(&self, all: Rect) -> Rect {
        // Whatever draws may have gone by a little more than what's damaged.
        let [above, below, left, right] = self.sides.map(|s| (s.area() > 0.0).then_some(s.grow(1.0)));
        let (x, y) = (left.map_or(all.x, Rect::right), above.map_or(all.y, Rect::bottom));
        let (to_x, to_y) = (right.map_or(all.right(), |r| r.x), below.map_or(all.bottom(), |b| b.y));
        Rect::new(x, y, to_x - x, to_y - y)
    }
}
/// For how long that's put off while something in view keeps changing, in ms. Most transitions are over by then.
const LATEST: f64 = 300.0;
/// After how long without a change it's another that begins, if nothing had the time to draw the rest before that. Slow machines can take long
/// for each frame.
const RESTED: f64 = 500.0;
const AXES: [Axis; 2] = [Axis::X, Axis::Y];
/// The most real pixels a picture can be long, on any graphics card.
const MOST: f64 = 8192.0;

/// Whether something around it wants to know of a finger before it scrolls, or nothing in there takes any input.
fn is_kept(el: &Rc<El>) -> bool {
    let pulls = |e: &Rc<El>| e.style.on_pull().is_some() && el.scrolls(val(e.style.axis(), Axis::Y));
    core::iter::successors(Some(el.clone()), |e| e.parent.upgrade()).any(|e| pulls(&e) || val(e.style.inert(), false))
}

impl Stage {
    /// For a host that can put up more than one picture, and scroll one of them by itself. Whether it does is up to `Window::async_scroll`.
    pub fn takes_apart(&mut self) {
        self.can_take_apart = true
    }
    /// The largest list there is, if it can be drawn apart from the rest without looking any different for it.
    pub(super) fn find_apart(&self) -> Option<paint::Loose> {
        let w = self.window.peek();
        if !self.can_take_apart || !w.async_scroll || w.show_changes {
            return None;
        }
        let last = self.apart.as_ref().map(|a| &a.el);
        // What isn't ours lies over everything, and would stay where it is when the list it's in goes on by itself.
        let foreign: Vec<Rc<El>> = {
            let laid = self.shown.laid.clone();
            let of = |h: paint::Hit| h.el.style.foreign().is_some().then(|| h.el.clone());
            laid.hits().iter().filter_map(of).collect()
        };
        untrack(|| {
            self.shown.loose(last, |el, view| {
                let is_in = |e: &Rc<El>| {
                    core::iter::successors(Some(e.clone()), |e| e.parent.upgrade()).any(|e| Rc::ptr_eq(&e, el))
                };
                // What comes to rest at a row does so by itself. And there has to be room for the view and a stretch at the least.
                el.style.snap().is_none()
                    && AXES.iter().any(|a| scroll::max(el, *a) > 0.0)
                    && !is_kept(el)
                    && !foreign.iter().any(is_in)
                    && view.w.max(view.h) as f64 * 1.25 < self.longest()
            })
        })
    }
    /// How long a picture can be, in units.
    fn longest(&self) -> f64 {
        MOST / self.real_pixels_because("graphics cards take no more of them") as f64
    }
    /// What there's to be in the end past the view along `a`.
    fn wants(&self, el: &Rc<El>, a: Axis) -> f64 {
        let view = el.view(a) as f64;
        let both = el.scrolls(a.other());
        let ahead = self.window.peek().ahead.min(1.0) as f64 * if both { 0.5 } else { 1.0 };
        let room = (self.longest() - view * 1.25) / 2.0;
        (view * ahead).min(room).min(scroll::max(el, a)).max(0.0)
    }
    /// The next step to having that. It's taken a bit at a time, once there's nothing else to do, so that no frame has to wait for all of it.
    /// With another scale or a larger view there may be room for less than there was.
    fn next_margin(&self) -> Option<(Rc<El>, Axis, f64)> {
        let el = self.apart.as_ref().map(|a| &a.el).filter(|e| e.scope.is_live())?;
        untrack(|| {
            AXES.into_iter().filter(|a| el.scrolls(*a)).find_map(|a| {
                let (is, most) = (scroll::margin(el, a), self.wants(el, a));
                (is < most - 0.25 || is > most + 0.25).then(|| (el.clone(), a, most.min(is + el.view(a) as f64 / 4.0)))
            })
        })
    }
    pub(super) fn has_margin_to_make(&self) -> bool {
        self.late().is_some() || self.next_margin().is_some()
    }
    fn late(&self) -> Option<&Late> {
        self.apart.as_ref().map(|a| &a.late).filter(|l| !l.is_none())
    }
    pub(super) fn make_margin(&mut self) {
        if self.late().is_some() {
            // While something moves, it would be drawn for every step of that.
            self.fills = !self.is_due();
            return;
        }
        if let Some((el, a, to)) = self.next_margin() {
            scroll::set_margin(&el, a, to);
            self.changed = true
        }
    }
    /// Which element is drawn apart, if any.
    pub fn apart(&self) -> Option<u32> {
        self.apart.as_ref().map(|a| a.el.id)
    }
    /// The host has scrolled it by so much, which the next frame goes by, or whatever happens before that.
    pub(super) fn scrolled_apart(&mut self, [dx, dy]: [f64; 2], now: f64) {
        let Some(id) = self.apart() else { return };
        let (x, y) = self.owed.filter(|b| b.0 == id).map_or((0.0, 0.0), |b| (b.1[0], b.1[1]));
        self.owed = Some((id, [x + dx, y + dy], now))
    }
    /// Has it where the host does.
    pub(crate) fn catch_up_apart(&mut self, now: f64) {
        if let Some((id, [dx, dy], at)) = self.owed.take()
            && self.apart() == Some(id)
        {
            self.hear(Event::Scrolled { dx, dy }, at, now)
        }
    }
    pub(super) fn go_apart(&mut self, by: [f64; 2]) {
        if let Some(a) = self.apart.as_ref().filter(|a| a.el.scope.is_live()) {
            let el = a.el.clone();
            (self.fling, self.rolled) = (None, None);
            scroll::go_by(&el, by);
            // The latest frame may be a while ago if the app was busy, and its bar is to show from now on.
            clocks().scrolled.set((el.id, self.now))
        }
    }
    /// The host has hold of the bar that goes along this axis, or of none.
    pub(super) fn hold_apart(&self, axis: Option<Axis>) {
        match self.apart.as_ref().filter(|a| a.el.scope.is_live()).zip(axis) {
            Some((a, axis)) => scroll::grab_bar(&a.el, axis, true),
            None => scroll::let_go_bar(),
        }
    }
    /// It's drawn in one again.
    pub(super) fn put_together(&mut self) -> bool {
        let was = self.apart.take();
        self.fills = false;
        if let Some(l) = was.as_ref().filter(|l| l.el.scope.is_live()) {
            AXES.into_iter().for_each(|a| scroll::set_margin(&l.el, a, 0.0))
        }
        was.is_some()
    }
    /// What's different in each of the three pictures.
    pub(super) fn take_apart(&mut self, l: paint::Loose, anew: bool) -> Drawn {
        if self.apart.as_ref().is_some_and(|a| !Rc::ptr_eq(&a.el, &l.el)) {
            self.put_together();
        }
        let scale = self.real_pixels_because("each picture starts on a whole one, or it would look different") as f64;
        let whole = |v: f64| libm::round(v * scale) / scale;
        let el = &l.el;
        let both = |f: &dyn Fn(Axis) -> f64| untrack(|| (f(Axis::X), f(Axis::Y)));
        let offset = both(&|a| scroll::offset(el, a));
        let stretch = untrack(|| AXES.map(|a| scroll::stretch(el, a)));
        let max = both(&|a| scroll::max(el, a));
        // Of all that's ready past the view, as much as there's room for right now.
        let longest = self.longest();
        let past = |a: Axis, view: f32, s: (f64, f64)| {
            let room = (longest - (view as f64 + s.1 - s.0 + 1.0)) / 2.0;
            libm::floor(untrack(|| scroll::margin(el, a)).min(room).max(0.0) * scale) / scale
        };
        let margin = (past(Axis::X, l.view.w, stretch[0]), past(Axis::Y, l.view.h, stretch[1]));
        // It has all there is from where this stretch begins to where it ends.
        let at = (
            l.travel.0 - offset.0 + stretch[0].0,
            l.travel.1 - offset.1 + stretch[1].0,
        );
        let view = (whole(l.view.x as f64), whole(l.view.y as f64));
        let corner = (view.0 - margin.0, view.1 - margin.1);
        let long = |from: f64, to: f32, m: f64, s: (f64, f64)| (whole(to as f64 + s.1 - s.0) - from + 2.0 * m) as f32;
        let size = (
            long(view.0, l.view.right(), margin.0, stretch[0]),
            long(view.1, l.view.bottom(), margin.1, stretch[1]),
        );
        let cut = self.shown.cut(l.nth, corner, at, size);
        let ([behind, inside], front) = ([cut.behind, cut.inside].map(Rc::new), cut.front.map(Rc::new));
        let screen = self.screen();
        let last = self.apart.take();
        let old = last.as_ref().filter(|_| !anew);
        let same_size = old.is_some_and(|o| o.size == size);
        let go = |old: Option<&Rc<paint::Frame>>, new: &Rc<paint::Frame>, all: Rect| match old {
            Some(o) => o.clone().go_on(new, all),
            None => (None, alloc::vec![all]),
        };
        let area = Rect::new(0.0, 0.0, size.0, size.1);
        let b = go(old.map(|o| &o.frames[0]), &behind, screen);
        let mut i = go(old.filter(|_| same_size).map(|o| &o.frames[1]), &inside, area);
        let f = front.as_ref().map(|f| go(old.and_then(|o| o.front.as_ref()), f, screen));
        let fills = core::mem::take(&mut self.fills);
        let mut late = old.filter(|_| same_size).map(|o| o.late).unwrap_or_default();
        let (moved, damage) = &mut i;
        // A little more than what's seen, as the host may have begun to scroll. Once it does, all of it is drawn with what comes into view.
        let seen = l
            .view
            .at(-corner.0 as f32, -corner.1 as f32)
            .grow(paint::SLACK as f32)
            .intersect(area);
        let rests = same_size && moved.is_none() && old.is_some_and(|o| o.view == l.view);
        let changes = damage.iter().any(|d| d.meets(seen));
        if changes && rests && !fills && late.can_wait(self.now) && !inside.is_cut_by(seen) {
            *damage = late.put_off(damage, seen, area)
        } else if !late.is_none() {
            let (x, y) = moved.map_or((0.0, 0.0), |m| m.by(whole));
            let all = late.sides.iter().map(|s| s.at(x, y).intersect(area));
            *damage = inside.along_with(damage.iter().copied().chain(all), area);
            late.sides = Default::default();
            if !changes {
                // It has come to rest.
                late.busy = Default::default()
            }
        }
        let (laid, looks) = (self.shown.laid.clone(), self.styled.clone());
        let taken = match old {
            // With nothing moved by itself, they only move with it.
            Some(o) if Rc::ptr_eq(&o.of, &laid) && o.view == l.view && o.looks.is_as_far(&looks) => o.taken.clone(),
            _ => Taken {
                // Something that has all there is to itself for now comes first, even if it's nowhere near.
                places: Rc::new(match self.trap() {
                    Some(t) if !around(Some(el.clone())).iter().any(|e| Rc::ptr_eq(e, t)) => {
                        alloc::vec![(l.view, false)]
                    }
                    _ => laid.taken(el, l.view),
                }),
                from: l.travel,
            },
        };
        let see_through = |frame: &Rc<paint::Frame>, (moved, damage), size: Rect| {
            let mut d = self.drawn(frame.clone(), damage, moved);
            (d.window.w, d.window.h, d.see_through) = (size.w, size.h, true);
            Box::new(d)
        };
        let mut drawn = self.drawn(behind.clone(), b.1, b.0);
        let of = &cut.bars;
        let bars = untrack(|| {
            let bar = |(axis, rect, run, color): (Axis, Rect, f32, Color)| ScrollBar {
                axis,
                color: color.alpha(of.opacity),
                rect: rect.at(of.x, of.y),
                run,
            };
            scroll::runs(el).map(bar).collect()
        });
        let start = (l.travel.0 - offset.0, l.travel.1 - offset.1);
        drawn.apart = Some(Apart {
            id: el.id,
            view: l.view,
            travel: l.travel,
            ends: [start, (start.0 + max.0, start.1 + max.1)],
            corner: (corner.0 + whole(at.0), corner.1 + whole(at.1)),
            inside: see_through(&inside, i, area),
            ready: late.ready(area),
            front: front.as_ref().zip(f).map(|(front, f)| see_through(front, f, screen)),
            taken: taken.clone(),
            bars,
        });
        self.apart = Some(Last {
            el: l.el,
            view: l.view,
            size,
            frames: [behind, inside],
            front,
            of: laid,
            taken,
            looks,
            late,
        });
        drawn
    }
}
