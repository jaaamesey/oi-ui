//! Scrolling, up and down, sideways, or both.
//!
//! A scroller holds on to a row and how far past its start the view is, rather than to a distance from the top.
//! So what's on screen stays put when rows above turn out taller than thought, change, come or go. With no
//! row to hold on to, or at the very start, it's a distance after all.
use crate::{
    animate::{Grabbed, clocks},
    element::*,
    layout::Axis::{self, *},
    paint::{Item, Items, Rect},
    reactive::{Signal, batch, historians, notice, untrack},
    rows::Rows,
    theme::Color,
    window::Live,
};
use alloc::{
    rc::{Rc, Weak},
    vec::Vec,
};
use core::cell::{Cell, OnceCell, RefCell};

const BOTH: [Axis; 2] = [X, Y];

/// Where a scroller is, each way.
pub struct Scroller {
    spots: [Signal<Spot>; 2],
    holds: [Signal<Hold>; 2],
    /** The loops in it that go the way it does. */
    lists: RefCell<Vec<Weak<Rows>>>,
    /** Which rows it ended with when `onNearEnd` last ran, or how far it went without any. */
    told: Cell<Option<Result<u64, u64>>>,
    /** The child it was at when that was last said, or asked for. */
    rest: Cell<Option<usize>>,
    /** How many are moving it: one that takes over from another is there before that's gone. */
    moved: Signal<u32>,
    /** What follows from how things are laid out, and not from each step. Made once something asks: see `held`, `max` and `stretch`. */
    held: [OnceCell<Signal<Option<f64>>>; 2],
    max: [OnceCell<Signal<f64>>; 2],
    stretches: [OnceCell<Signal<(f64, f64)>>; 2],
    /** How far past the view all is drawn too, for a host that scrolls by itself. */
    margins: [OnceCell<Signal<f64>>; 2],
}
impl Default for Scroller {
    fn default() -> Self {
        Scroller {
            spots: [Signal::new(Spot::default()), Signal::new(Spot::default())],
            holds: [Signal::new(Hold::default()), Signal::new(Hold::default())],
            lists: RefCell::default(),
            told: Cell::new(None),
            rest: Cell::new(None),
            moved: Signal::new(0),
            held: [const { OnceCell::new() }; 2],
            max: [const { OnceCell::new() }; 2],
            stretches: [const { OnceCell::new() }; 2],
            margins: [const { OnceCell::new() }; 2],
        }
    }
}
impl Scroller {
    /// The loops that go along `a`. Asking one can drop rows that hold others, so each is looked at when its turn comes.
    fn along(&self, el: &Rc<El>, a: Axis) -> impl Iterator<Item = Rc<Rows>> + use<> {
        let (all, el) = (self.lists.borrow().clone(), el.clone());
        all.into_iter()
            .filter_map(|l| l.upgrade())
            .filter(move |l| l.axis() == a && l.is_in(&el))
    }
}

/// How far it has been scrolled. That's all that's different after a step, so nothing else may be in here.
#[derive(Clone, Copy, Default, PartialEq)]
struct Spot {
    at: f64,
    /** How much of that is since it took hold. */
    by: f64,
    /** How much of that isn't from being scrolled, but from what has changed above since it was at the start. */
    grown: f64,
}
/// What it holds on to, for as long as it's in the same stretch. Which rows there are and what's gone through for a frame hang on this, so
/// steps within a stretch don't touch them.
///
/// Every loop that starts above the view has a pin: its last row that does. The lowest of those, which is the
/// last pin, says where the view is. The others say which of their rows are near.
#[derive(Default)]
struct Hold {
    at: f64,
    pins: Vec<Pin>,
    /** Something in that row, or the next, that starts in view, and how far into the row it was. If that moves, what grew was above it. */
    inner: Option<(Weak<El>, f64)>,
    /** How far it can go back and on until it's in another stretch. */
    room: Option<(f64, f64)>,
    /** How far it can go back and on until something else is what shouldn't move, as this has gone out of view. */
    firm: Option<(f64, f64)>,
}
impl PartialEq for Hold {
    fn eq(&self, o: &Self) -> bool {
        self.pins.is_empty() && o.pins.is_empty() && (self.at, self.room) == (o.at, o.room)
    }
}
impl Hold {
    /// Whether it's the same rows, wherever in those the view is.
    fn is_like(&self, o: &Hold) -> bool {
        let inner = |h: &Hold| h.inner.as_ref().map(|i| i.0.as_ptr());
        self.pins.len() == o.pins.len()
            && inner(self) == inner(o)
            && self
                .pins
                .iter()
                .zip(&o.pins)
                .all(|(a, b)| a.row == b.row && Weak::ptr_eq(&a.list, &b.list))
    }
    fn reaches(&self, by: f64) -> bool {
        self.room.is_some_and(|(back, on)| by >= -back && by < on)
    }
    fn is_firm(&self, by: f64) -> bool {
        self.firm.is_none_or(|(back, on)| by >= -back && by <= on)
    }
}
struct Pin {
    list: Weak<Rows>,
    row: Cell<usize>,
    past: Cell<f64>,
    /** Whether that row wasn't there yet, so how large it is was a guess. */
    guessed: Cell<bool>,
    /** How far into the list that was then. */
    was: f64,
}

/// The nearest scroller that goes along `a`, starting at an element itself.
pub(crate) fn around(el: &Weak<El>, a: Axis) -> Option<Rc<El>> {
    core::iter::successors(el.upgrade(), El::around).find(|e| e.scrolls(a))
}
pub(crate) fn enlist(el: &Rc<El>, list: &Rc<Rows>) {
    let mut all = el.scroll.as_ref().expect("only scrollers are asked").lists.borrow_mut();
    if all.iter().any(|l| core::ptr::eq(l.as_ptr(), Rc::as_ptr(list))) {
        return;
    }
    all.retain(|l| l.strong_count() > 0);
    all.push(Rc::downgrade(list))
}
/// The row a list should build around, and how far past its start the view was when it took hold.
pub(crate) fn pinned(el: &Rc<El>, a: Axis, list: &Rc<Rows>) -> Option<(usize, f64)> {
    let hold = el.scroll.as_ref()?.holds[a as usize].it();
    let pin = hold
        .pins
        .iter()
        .find(|p| core::ptr::eq(p.list.as_ptr(), Rc::as_ptr(list)));
    pin.map(|p| (p.row.get(), p.past.get()))
        .or_else(|| Some((begins(el, a)?.1, 0.0)))
}
/// How far past the start of the row a list is built around the view starts, now that the row is there and takes up `size`. If what's held
/// on to is in a list in that row, it moves along with what that list has found to be above it. `is_inside` says which are.
pub(crate) fn settle(el: &Rc<El>, list: &Rc<Rows>, size: f64, is_inside: impl Fn(&Rc<Rows>) -> bool) -> Option<f64> {
    let hold = el.scroll.as_ref()?.holds[list.axis() as usize].peek();
    let at = hold
        .pins
        .iter()
        .position(|p| core::ptr::eq(p.list.as_ptr(), Rc::as_ptr(list)))?;
    let pin = &hold.pins[at];
    // The view was somewhere in it when nobody knew how large it is.
    if pin.guessed.replace(false) {
        pin.past.set(pin.past.get().min(size))
    }
    let inside = hold.pins[at + 1..]
        .iter()
        .filter_map(|p| Some((p, p.list.upgrade().filter(&is_inside)?)));
    Some(
        pin.past.get()
            + inside
                .map(|(p, l)| l.above(p.row.get()) + p.past.get() - p.was)
                .sum::<f64>(),
    )
}
/// The child it's to begin at, until it has been anywhere.
fn begins(el: &Rc<El>, a: Axis) -> Option<(Align, usize)> {
    let s = el.scroll.as_ref().filter(|s| s.rest.get().is_none())?;
    let (along, to) = snaps(el).filter(|_| s.holds[a as usize].it().at == 0.0)?;
    (along == a).then_some((to, *el.style.snapped()?.peek()))
}
/// Where a scroller took hold, as far as it knows without asking what's in it.
pub(crate) fn about(el: &Rc<El>, a: Axis) -> f64 {
    el.scroll.as_ref().map_or(0.0, |s| s.holds[a as usize].it().at)
}
/// How far it can go back and on from there before rows are asked for again. There have to be enough for all of that.
pub(crate) fn slack(el: &Rc<El>, a: Axis) -> (f64, f64) {
    let hold = el.scroll.as_ref().map(|s| s.holds[a as usize].it());
    hold.and_then(|h| h.room)
        .unwrap_or_else(|| (0.0, wide(el, a, el.view(a))))
}
/// How far past the view, and past the stretch it's in, there's to be all there is, as a host may show that before the next frame.
pub(crate) fn margin(el: &Rc<El>, a: Axis) -> f64 {
    match &el.scroll {
        // Most apps never need any of this.
        Some(s) if Live::async_scroll() => *margin_of(el, s, a).it(),
        _ => 0.0,
    }
}
fn margin_of(el: &Rc<El>, s: &Scroller, a: Axis) -> Signal<f64> {
    *s.margins[a as usize].get_or_init(|| el.scope.run(|| Signal::new(0.0)))
}
pub(crate) fn set_margin(el: &Rc<El>, a: Axis, to: f64) {
    if let Some(s) = &el.scroll
        && (to != 0.0 || s.margins[a as usize].get().is_some())
    {
        let m = margin_of(el, s, a);
        if *m.peek() != to {
            m.set(to)
        }
    }
}
/// How long a stretch is. With shorter ones, less is gone through that doesn't show. With longer ones, that happens less often, but there
/// have to be rows for all of it: where few are built past the view, for want of memory, it's no reason to have more. With a margin there's
/// plenty, and each new stretch is a whole new picture for the host.
fn wide(el: &Rc<El>, a: Axis, view: f32) -> f64 {
    let least = view as f64 * (Live::ahead() as f64).min(1.0) / 8.0;
    libm::ceil(least.max(1.0).max(margin(el, a) / 3.0))
}
/// The rows of a list have moved. `to` says where one went, and how much further down what's there now started.
pub(crate) fn repin(el: &Rc<El>, list: &Rc<Rows>, to: impl Fn(usize) -> (usize, f64)) {
    for h in &el.scroll.as_ref().expect("only scrollers are asked").holds {
        for p in h
            .peek()
            .pins
            .iter()
            .filter(|p| core::ptr::eq(p.list.as_ptr(), Rc::as_ptr(list)))
        {
            let (row, lower) = to(p.row.get());
            p.row.set(row);
            p.past.set(p.past.get() - lower)
        }
    }
}
/// What an element is in, if that's in `of` itself and still has it. That's asked from the outside in: it settles which rows there are,
/// and nothing in one that has gone may be read.
fn still_in(el: &Rc<El>, of: impl FnOnce(&Rc<El>) -> bool) -> Option<Rc<El>> {
    let p = el.parent.upgrade()?;
    let there = |e: &Rc<El>| Rc::ptr_eq(e, el);
    (of(&p) && el.scope.is_live() && (el.covers || p.children().0.get(el.index.get()).is_some_and(there))).then_some(p)
}
pub(crate) fn is_in(el: &Rc<El>, of: &Rc<El>) -> bool {
    Rc::ptr_eq(el, of) || still_in(el, |p| crate::deep(|| is_in(p, of))).is_some()
}
/// Whether some of it is in view of whatever it scrolls in. Where it's moved to for now has no say in that, and with no size yet it's enough
/// that it's there, as either may be what's about to change.
pub(crate) fn is_seen(el: &Rc<El>) -> bool {
    if !el.is_here() {
        return false;
    }
    let mut part = BOTH.map(|a| (0.0, el.size(a) as f64));
    let mut at = el.clone();
    while let Some(p) = at.around() {
        for a in BOTH {
            let (from, to) = &mut part[a as usize];
            let by = if at.covers {
                0.0
            } else {
                a.of(p.positions().at[at.index.get()])
            } - offset(&p, a);
            (*from, *to) = (*from + by, *to + by);
            if p.scrolls(a) {
                let (is_flat, view) = (from == to, p.view(a) as f64);
                (*from, *to) = (from.max(0.0), to.min(view));
                // Sums can differ in their last bits.
                if if is_flat { *to < *from - 1e-3 } else { to <= from } {
                    return false;
                }
            }
        }
        at = p
    }
    true
}
/// Where an element starts in one around it, if it's still in there.
pub(crate) fn place_in(el: &Rc<El>, of: &Rc<El>, a: Axis) -> Option<f64> {
    let mut at = Some(0.0);
    if Rc::ptr_eq(el, of) {
        return at;
    }
    let p = still_in(el, |p| {
        at = crate::deep(|| place_in(p, of, a));
        at.is_some()
    })?;
    let by = if el.covers {
        0.0
    } else {
        a.of(p.positions().at[el.index.get()])
    };
    at.map(|at| at + by)
}

/// The text of a field goes sideways under a finger as content does.
fn field(el: &El, a: Axis) -> Option<&crate::input::Edit> {
    el.edit.as_deref().filter(|_| a == X)
}
/// Something that only follows from how things are laid out, which it keeps.
fn kept<T: PartialEq + 'static>(
    slot: &OnceCell<Signal<T>>,
    el: &Rc<El>,
    name: &'static str,
    f: impl Fn(&Rc<El>) -> T + 'static,
) -> Rc<T> {
    let make = || {
        let of = Rc::downgrade(el);
        let memo = move |last: Option<&T>| {
            let new = f(&of.upgrade()?);
            (last != Some(&new)).then_some(new)
        };
        el.scope.run(|| Signal::memo(name, memo).steady())
    };
    slot.get_or_init(make).it()
}
/// Where what it holds on to puts it, before it went on from there.
fn held(el: &Rc<El>, s: &Scroller, a: Axis) -> Option<f64> {
    *kept(&s.held[a as usize], el, "held", move |el| {
        let hold = el.scroll.as_ref()?.holds[a as usize].it();
        if let Some((to, i)) = begins(el, a) {
            return Some(rest_of(el, a, to, i));
        }
        // Not the last if the row it was in has gone.
        let (i, pin, top) = hold.pins.iter().enumerate().rev().find_map(|(i, p)| {
            let list = p.list.upgrade().filter(|l| l.is_in(el))?;
            // Which row that is can change with what's in the list.
            list.built();
            Some((i, p, list.top(p.row.get(), el)?))
        })?;
        let inner = hold.inner.as_ref().filter(|_| i + 1 == hold.pins.len());
        let moved = inner.and_then(|(e, was)| Some(place_in(&e.upgrade()?, el, a)? - top - was));
        Some(top + pin.past.get() + moved.unwrap_or(0.0))
    })
}
/// How far the content has moved, wherever that is.
fn raw(el: &Rc<El>, a: Axis) -> f64 {
    if let Some(e) = field(el, a) {
        return e.shift.get() as f64;
    }
    let Some(s) = &el.scroll else { return 0.0 };
    let spot = s.spots[a as usize].it();
    held(el, s, a).map_or(spot.at, |at| at + spot.by)
}
/// Whether a finger or a bounce is moving it.
fn is_moved(el: &El) -> bool {
    el.scroll.as_ref().is_some_and(|s| *s.moved.it() > 0)
}
/// How far the content has moved, kept in range unless a finger or bounce is moving it.
pub(crate) fn offset(el: &Rc<El>, a: Axis) -> f64 {
    if field(el, a).is_some() {
        return el.shift() as f64;
    }
    if !el.scrolls(a) {
        return 0.0;
    }
    let at = raw(el, a);
    if at == 0.0 || is_moved(el) {
        at
    } else {
        at.clamp(0.0, max(el, a))
    }
}
/// How far the content has moved, and what that's made of.
#[derive(Default)]
pub(crate) struct Place {
    pub offset: f64,
    /** How much of that is from what has changed above. Nothing on screen goes anywhere for that, and while nothing does change it's the
    very same number however far it scrolls, or all that's drawn would have to be made again for a rounding error. */
    pub grown: f64,
    /** And how much is from being scrolled. */
    pub travel: f64,
}
pub(crate) fn place(el: &Rc<El>, a: Axis) -> Place {
    let Some(s) = el.scroll.as_ref().filter(|_| el.scrolls(a)) else {
        return Place::default();
    };
    let (spot, offset) = (s.spots[a as usize].it(), offset(el, a));
    let more = offset - spot.at;
    Place {
        offset,
        // Sums can differ in their last bits.
        grown: if more.abs() < 1e-6 {
            spot.grown
        } else {
            spot.grown + more
        },
        travel: spot.at - spot.grown,
    }
}
/// Between which two places the content is until it takes hold again. Whatever only has to know what could be in view asks for this, and
/// has nothing to do while it scrolls from one to the other.
pub(crate) fn stretch(el: &Rc<El>, a: Axis) -> (f64, f64) {
    let Some(s) = el.scroll.as_ref().filter(|_| el.scrolls(a)) else {
        return (0.0, 0.0);
    };
    *kept(&s.stretches[a as usize], el, "stretch", move |el| {
        let s = el.scroll.as_ref().expect("only scrollers are asked");
        let hold = s.holds[a as usize].it();
        let (back, on) = hold.room.unwrap_or_else(|| (0.0, wide(el, a, el.size(a))));
        let at = held(el, s, a).unwrap_or(hold.at);
        // With less in it than there was, it shows the end until it takes hold there.
        let end = at.clamp(0.0, max(el, a));
        // Sums can differ in their last bits.
        (
            libm::floor(at.min(end) - back + 1e-6),
            libm::ceil(at.max(end) + on - 1e-6),
        )
    })
}
pub(crate) fn max(el: &Rc<El>, a: Axis) -> f64 {
    // On one line it shows its start until it has focus.
    if field(el, a).is_some() {
        return if el.multiline() || crate::input::focused().get() == Some(el.id) {
            el.shift_max() as f64
        } else {
            0.0
        };
    }
    let Some(s) = el.scroll.as_ref().filter(|_| el.scrolls(a)) else {
        return 0.0;
    };
    *kept(&s.max[a as usize], el, "max", move |el| {
        // Less than an eighth of a unit is rounding, not something to scroll to.
        Some(el.reach(a) - el.size(a) as f64)
            .filter(|m| *m >= 0.125)
            .unwrap_or(0.0)
    })
}

/// Moves the content, and picks what to hold on to there.
fn go(el: &Rc<El>, a: Axis, to: f64, step: bool) {
    let mut both = [None; 2];
    both[a as usize] = Some(to);
    go_both(el, both, step)
}
/// Both ways in one go, so no rows are built for a place that's only passed through. One of many steps goes on with what it has hold of
/// for as long as that will do.
fn go_both(el: &Rc<El>, to: [Option<f64>; 2], step: bool) {
    if let Some(e) = field(el, X) {
        if let Some(to) = to[0] {
            e.shift.set(to as f32)
        }
        return;
    }
    let Some(s) = &el.scroll else { return };
    let new = BOTH.map(|a| to[a as usize].map(|to| untrack(|| spot(el, s, a, to, step))));
    let builds = new.iter().flatten().any(|n| n.1.is_some());
    batch(|| {
        for (i, new) in new.into_iter().enumerate() {
            let Some((spot, hold)) = new else { continue };
            // None of what's there is of any use where it goes. What's in view comes first, and what's around that once there's time.
            let far = (spot.at - s.spots[i].peek().at).abs();
            if far > el.view(BOTH[i]) as f64 + s.margins[i].get().map_or(0.0, |m| *m.peek()) {
                set_margin(el, BOTH[i], 0.0)
            }
            s.spots[i].set(spot);
            if let Some(hold) = hold {
                s.holds[i].set(hold)
            }
        }
    });
    if builds {
        crate::slow::scrolls(el)
    }
}
/// Where that puts it, and what to hold on to from then on if that's something else.
fn spot(el: &Rc<El>, s: &Scroller, a: Axis, to: f64, step: bool) -> (Spot, Option<Hold>) {
    // At the very start it's right there, whatever has changed since.
    let grown = if to == 0.0 { 0.0 } else { place(el, a).grown };
    let now = s.holds[a as usize].peek();
    let by = to - held(el, s, a).unwrap_or(now.at);
    let on = Spot { at: to, by, grown };
    let stays = to != 0.0 && now.reaches(by);
    if step && stays && now.is_firm(by) {
        return (on, None);
    }
    let hold = hold(el, s, a, to);
    if stays && hold.is_like(&now) {
        return (on, None);
    }
    (Spot { by: 0.0, ..on }, Some(hold))
}
fn hold(el: &Rc<El>, s: &Scroller, a: Axis, to: f64) -> Hold {
    let wide = wide(el, a, el.size(a));
    let from = libm::floor(to / wide) * wide;
    let mut hold = Hold {
        at: to,
        room: Some((to - from, from + wide - to)),
        ..Hold::default()
    };
    if to <= 0.0 {
        return hold;
    }
    let mut pins: Vec<(f64, Pin)> = Vec::new();
    let mut rest = Vec::new();
    let pin = |l: &Rc<Rows>, row: usize, top: f64| Pin {
        list: Rc::downgrade(l),
        row: Cell::new(row),
        past: Cell::new(to - top),
        guessed: Cell::new(l.elements(row).is_empty()),
        was: l.above(row) + to - top,
    };
    for l in s.along(el, a) {
        let Some((row, top)) = l.at(to, el) else {
            rest.push(l);
            continue;
        };
        let (row, top) = l.sure(row, el, to + el.view(a) as f64).unwrap_or((row, top));
        pins.insert(pins.partition_point(|p| p.0 <= top), (top, pin(&l, row, top)))
    }
    if let Some((top, last)) = pins.last_mut()
        && let Some(l) = last.list.upgrade()
    {
        let row = last.row.get();
        let is_in = |i: usize, top: f64| within(l.elements(i), el, a, top, to);
        hold.inner = is_in(row, *top);
        if hold.inner.is_none()
            && row + 1 < l.len()
            && let Some(next) = l.top(row + 1, el)
            && let Some(inner) = is_in(row + 1, next)
        {
            (*top, *last) = (next, pin(&l, row + 1, next));
            hold.inner = Some(inner)
        }
        let on = hold.inner.as_ref().map_or(0.0, |i| *top + i.1 - to);
        hold.firm = Some(((to - *top).max(0.0), on.max(0.0)))
    }
    // It can be in a list that only starts in view, whose rows before it aren't there yet.
    for l in rest {
        if let Some((e, at)) = &mut hold.inner
            && let Some(row) = e.upgrade().and_then(|e| l.row_of(&e))
            && let (Some(top), Some(last)) = (l.top(row, el), pins.last())
        {
            *at += last.0 - top;
            pins.push((top, pin(&l, row, top)))
        }
    }
    hold.pins = pins.into_iter().map(|p| p.1).collect();
    hold
}
/// The first thing in a row that starts in view, going down through whatever reaches into it from above. None if all that
/// shows is the space at the row's end: then it's the next one that shouldn't move.
fn within(row: Vec<Rc<El>>, el: &Rc<El>, a: Axis, top: f64, to: f64) -> Option<(Weak<El>, f64)> {
    let (mut found, mut is_empty) = (None, row.is_empty());
    let own = row.into_iter().filter(|e| e.in_flow());
    let mut at: Vec<_> = own.filter_map(|e| Some((place_in(&e, el, a)?, e))).collect();
    for _ in 0..16 {
        if let Some((y, e)) = at.iter().find(|e| e.0 >= to) {
            return Some((Rc::downgrade(e), y - top));
        }
        let Some((y, e)) = at
            .into_iter()
            .filter(|(y, e)| y + e.size(a) as f64 > to)
            .max_by(|x, y| (x.0 + x.1.size(a) as f64).total_cmp(&(y.0 + y.1.size(a) as f64)))
        else {
            if !is_empty {
                found = None
            }
            break;
        };
        found = Some((Rc::downgrade(&e), y - top));
        let kids = e.shown().0;
        is_empty = kids.is_empty();
        let placed = kids.iter().any(|k| !k.covers).then(|| e.positions());
        let by = |i: usize| placed.as_ref().map_or(0.0, |p| a.of(p.at[i]));
        let new = kids.iter().enumerate().filter(|(_, k)| k.in_flow());
        at = new.map(|(i, k)| (y + by(i), k.clone())).collect()
    }
    found
}
/// Moves the content as far as `to`, or to the edge. Getting near the end can show that it's somewhere else.
fn move_to(el: &Rc<El>, a: Axis, to: f64) {
    let mut both = [None; 2];
    both[a as usize] = Some(to);
    move_both(el, both)
}
fn move_both(el: &Rc<El>, to: [Option<f64>; 2]) {
    let mut left = to;
    for _ in 0..8 {
        let end = BOTH.map(|a| max(el, a));
        go_both(
            el,
            core::array::from_fn(|i| left[i].map(|to| to.clamp(0.0, end[i]))),
            false,
        );
        for (i, a) in BOTH.into_iter().enumerate() {
            if left[i].is_some_and(|to| to < end[i] || (max(el, a) - end[i]).abs() < 0.0025) {
                left[i] = None
            }
        }
        if left == [None; 2] {
            break;
        }
    }
    shown(el)
}
/// Whether what a scroller holds on to no longer does now that it's laid out: because it's past the edge, or because a list built rows
/// around one that's nowhere near. What's on screen is right all the same, so `catch_up` can wait for the next frame.
pub(crate) fn is_behind(el: &Rc<El>) -> bool {
    let Some(s) = &el.scroll else { return false };
    !is_moved(el)
        && (s.lists.borrow().iter().filter_map(Weak::upgrade).any(|l| l.is_odd())
            || BOTH.into_iter().any(|a| astray(el, s, a).is_some()))
}
/// Holds on to what it should by then.
pub(crate) fn catch_up(el: &Rc<El>) {
    let Some(s) = &el.scroll else { return };
    // Giving in builds rows, which can hold loops of their own that want to be in here.
    let odd: Vec<_> = s
        .lists
        .borrow()
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|l| l.is_odd())
        .collect();
    odd.iter().for_each(|l| l.give_in());
    // What it's in may have let go of it by now.
    let is_live = || el.scope.is_live();
    if is_live() && !is_moved(el) {
        for a in BOTH {
            if is_live()
                && let Some(to) = astray(el, s, a)
            {
                go(el, a, to, false)
            }
        }
    }
}
/// Where it is, if it should take hold there again.
fn astray(el: &Rc<El>, s: &Scroller, a: Axis) -> Option<f64> {
    let at = raw(el, a);
    if at == 0.0 {
        return None;
    }
    let to = at.clamp(0.0, max(el, a));
    let lost = |l: Rc<Rows>| {
        l.built();
        let Some((row, past)) = pinned(el, a, &l) else {
            return l.at(to, el).is_some();
        };
        let past = past + s.spots[a as usize].peek().by;
        let Some(top) = l.top(row, el) else { return true };
        // Still the first that shows, though rows may have changed size, and near enough to where the list thinks it is.
        let before = || {
            let (i, top) = (row.checked_sub(1)?, l.top(row - 1, el)?);
            within(l.elements(i), el, a, top, to + 0.0025)
        };
        top > to + 0.0025 && before().is_some()
            || (top + past - to).abs() > el.view(a) as f64 / 2.0
            || l.passed(row, to - 0.0025, el)
    };
    (at != to || s.along(el, a).any(lost)).then_some(to)
}
/// How much there was when the view came within a screen of the end, if it's there and that wasn't said before.
fn news(el: &Rc<El>, s: &Scroller) -> Option<Result<u64, u64>> {
    let a = if el.scrolls(Y) { Y } else { X };
    if max(el, a) - offset(el, a) >= el.size(a) as f64 {
        s.told.set(None);
        return None;
    }
    // It's the loop whose last row is lowest that says whether there's more. Others can come and go with the rows they're in.
    let last = s
        .along(el, a)
        .filter_map(|l| Some((l.top(l.len().checked_sub(1)?, el)?, l)))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let much = last.map_or_else(|| Err(el.reach(a).to_bits()), |(_, l)| Ok(l.fresh.get()));
    (s.told.get() != Some(much)).then_some(much)
}
/// Whether the view has come within a screen of the end since there was last more in it.
pub(crate) fn is_near_end(el: &Rc<El>) -> bool {
    el.scroll.as_ref().is_some_and(|s| news(el, s).is_some())
}
/// The same, but only once.
pub(crate) fn near_end(el: &Rc<El>) -> bool {
    let Some(s) = &el.scroll else { return false };
    let much = news(el, s);
    if much.is_some() {
        s.told.set(much)
    }
    much.is_some()
}

/// How far it can still go one way.
pub(crate) fn room(el: &Rc<El>, a: Axis, forward: bool) -> f64 {
    let at = offset(el, a);
    if forward { max(el, a) - at } else { at }
}

/// Which way it snaps, if it does.
fn snaps(el: &Rc<El>) -> Option<(Axis, Align)> {
    let s = el.style.snap()?.get();
    Some((if el.scrolls(X) && !el.scrolls(Y) { X } else { Y }, s))
}
/// Where each child that's built would be at rest, and which that is.
fn rests(el: &Rc<El>, a: Axis, to: Align) -> Vec<(usize, f64)> {
    let (kids, placed, pad, end) = (el.children(), el.positions(), el.pad(), max(el, a));
    let mut skips = kids.skips().iter().peekable();
    let mut n = 0;
    kids.0
        .iter()
        .enumerate()
        .filter_map(|(i, k)| {
            while let Some(s) = skips.next_if(|s| s.before <= i) {
                n += s.rows.len()
            }
            if !k.in_flow() {
                return None;
            }
            let (at, size, view) = (a.of(placed.at[i]), k.size(a) as f64, el.size(a) as f64);
            let at = match to {
                Align::Center => at + size / 2.0 - view / 2.0,
                Align::End => at + size - view + pad[a as usize + 2] as f64,
                _ => at - pad[a as usize] as f64,
            };
            n += 1;
            Some((n - 1, at.clamp(0.0, end)))
        })
        .collect()
}
fn rest_near(el: &Rc<El>, a: Axis, to: Align, at: f64) -> Option<(usize, f64)> {
    rests(el, a, to)
        .into_iter()
        .min_by(|x, y| (x.1 - at).abs().total_cmp(&(y.1 - at).abs()))
}
/// Where that is for one child. A row that isn't built is about where its list thinks.
fn rest_of(el: &Rc<El>, a: Axis, to: Align, i: usize) -> f64 {
    let all = rests(el, a, to);
    if let Some(r) = all.iter().find(|r| r.0 == i) {
        return r.1;
    }
    let far = || Some(el.scroll.as_ref()?.along(el, a).next()?.top(i, el)? - el.pad()[a as usize] as f64);
    far().or(all.last().map(|r| r.1)).unwrap_or(0.0).clamp(0.0, max(el, a))
}
crate::local!(static ASKED: RefCell<Vec<Weak<El>>> = RefCell::default());
/// Something may want this at another of its children.
pub(crate) fn ask(el: &Weak<El>) {
    ASKED.with(|a| a.borrow_mut().push(el.clone()))
}
/// Those that have been anywhere yet, as the others begin where they're asked to.
pub(crate) fn asked() -> Vec<Rc<El>> {
    let all = ASKED.with(|a| a.take());
    let there = |e: &Rc<El>| e.scope.is_live() && e.scroll.as_ref().is_some_and(|s| s.rest.get().is_some());
    all.iter().filter_map(Weak::upgrade).filter(there).collect()
}
/// What there is to say or do about which child it's at.
enum Rest {
    /** That it's at another by now. */
    At(usize),
    /** To go to the one that was asked for. */
    To(usize),
}
fn unrest(el: &Rc<El>, moving: Option<&Fling>) -> Option<Rest> {
    let (s, says) = (el.scroll.as_ref()?, el.style.snapped()?);
    let ((a, to), asked) = (snaps(el)?, *says.peek());
    if s.rest.get() != Some(asked) {
        return Some(Rest::To(asked));
    }
    let i = moving
        .is_none_or(|f| !matches!(f.to, Goal::Child(_, true)))
        .then(|| rest_near(el, a, to, offset(el, a)))??
        .0;
    (i != asked).then_some(Rest::At(i))
}
pub(crate) fn is_unrested(el: &Rc<El>, moving: Option<&Fling>) -> bool {
    untrack(|| unrest(el, moving).is_some())
}
/// Says which child it's at, or goes to the one that was asked for. That can take a while, which is up to what it returns.
/// `moving` is what moves it already.
pub(crate) fn rest(el: &Rc<El>, moving: Option<&Fling>) -> Option<Fling> {
    untrack(|| {
        let (what, s, (a, to)) = (unrest(el, moving)?, el.scroll.as_ref()?, snaps(el)?);
        match what {
            Rest::At(i) => {
                s.rest.set(Some(i));
                let says = el.style.snapped()?;
                // What eases towards that sets off now, and not once it's laid out.
                notice(&historians(says.id), || says.set(i));
            }
            Rest::To(i) => {
                let at_once = el.style.motion().is_some_and(|m| m.get().at(0.0).is_none());
                if s.rest.replace(Some(i)).is_some() && !at_once && !Live::reduced_motion() {
                    return Some(Fling::to(el.clone(), a, i, moving));
                }
                move_to(el, a, rest_of(el, a, to, i))
            }
        }
        None
    })
}

const BAR_MS: f64 = 900.0;
/// Start and length of a scroll bar's thumb, and how far the content moves for each unit it does.
fn thumb(el: &Rc<El>, a: Axis, at: f64) -> Option<(f32, f32, f64)> {
    let (view, max) = (el.size(a) as f64, max(el, a));
    let size = (view * view / (view + max)).max(7.0);
    (max > 0.0 && view > size).then(|| {
        (
            ((view - size) * (at / max).clamp(0.0, 1.0)) as f32,
            size as f32,
            max / (view - size),
        )
    })
}
pub(crate) fn bars(el: &Rc<El>, at: (f64, f64)) -> Items {
    // Where it's bound to which child it's at, something else says so.
    if el.scroll.is_none() || el.style.snapped().is_some() {
        return Items::new();
    }
    BOTH.into_iter()
        .filter(|a| el.scrolls(*a))
        .filter_map(|a| bar(el, a, a.of(at), true))
        .map(|(rect, color)| Item::Box {
            rect,
            r: rect.w.min(rect.h) / 2.0,
            color,
            stroke: 0.0,
            blur: 0.0,
            smooth: 0.0,
        })
        .collect()
}
/// Each bar as it is at the very start, and how much further along it is at the very end, whatever has hold of it.
pub(crate) fn runs(el: &Rc<El>) -> impl Iterator<Item = (Axis, Rect, f32, Color)> {
    let has = el.style.snapped().is_none();
    BOTH.into_iter().filter(move |a| has && el.scrolls(*a)).filter_map(|a| {
        let ((from, color), (to, _)) = (bar(el, a, 0.0, false)?, bar(el, a, max(el, a), false)?);
        Some((a, from, to.x - from.x + to.y - from.y, color))
    })
}
/// `stays` says whether one that's held is where the pointer has it, rather than where the list is.
fn bar(el: &Rc<El>, a: Axis, at: f64, stays: bool) -> Option<(Rect, Color)> {
    let (id, since) = *clocks().scrolled.it();
    let grabbed = *clocks().grabbed.it();
    let now = || *clocks().now.peek();
    let ours = grabbed.id == el.id && grabbed.axis == a;
    // Thickens in hand.
    let t = if ours {
        ((now() - grabbed.since) as f32 / 120.0).min(1.0)
    } else {
        1.0
    };
    let (held, thick) = if ours {
        (grabbed.on, if grabbed.on { t } else { 1.0 - t })
    } else {
        (false, 0.0)
    };
    // With a mouse or trackpad it's always there. Fingers cover little and know they can scroll.
    let always = !Live::touch();
    if id != el.id && !held && !always {
        return None;
    }
    let left = if held || always {
        BAR_MS
    } else {
        BAR_MS - (now() - since)
    };
    if left <= 0.0 {
        return None;
    }
    let (from, size, _) = thumb(el, a, at)?;
    let from = if held && stays {
        (grabbed.at as f32).clamp(0.0, el.size(a) - size)
    } else {
        from
    };
    if !(held || always) || t < 1.0 {
        clocks().now.it();
    }
    let w = 1.0 + thick;
    let color = Color::hex(0x80808aff).alpha((left / 250.0).min(1.0) as f32 * (0.7 + 0.2 * thick));
    let rect = if a == Y {
        Rect::new(el.w() - 0.75 - w, from + 0.75, w, size - 1.5)
    } else {
        Rect::new(from + 0.75, el.h() - 0.75 - w, size - 1.5, w)
    };
    Some((rect, color))
}
/// Which scroll bar a point in the element's own coordinates is on, if any. A finger only finds one while that's showing.
pub(crate) fn on_bar(el: &Rc<El>, x: f32, y: f32, touch: bool) -> Option<Axis> {
    let (id, since) = *clocks().scrolled.peek();
    if el.scroll.is_none()
        || el.style.snapped().is_some()
        || touch && (id != el.id || *clocks().now.peek() - since >= BAR_MS)
    {
        return None;
    }
    let (reach, slack) = if touch { (7.0, 3.0) } else { (3.0, 0.0) };
    [Y, X].into_iter().find(|a| {
        let (across, along) = if *a == Y { (x, y) } else { (y, x) };
        el.scrolls(*a)
            && across >= el.size(a.other()) - reach
            && thumb(el, *a, offset(el, *a))
                .is_some_and(|(from, size, _)| along >= from - slack && along <= from + size + slack)
    })
}
/// Takes hold of a scroll bar, or lets go.
pub(crate) fn grab_bar(el: &Rc<El>, axis: Axis, on: bool) {
    shown(el);
    let at = thumb(el, axis, offset(el, axis)).map_or(0.0, |t| t.0 as f64);
    clocks().grabbed.set(Grabbed {
        id: el.id,
        since: *clocks().now.peek(),
        on,
        axis,
        at,
    })
}

/// Lets go of whichever scroll bar is held.
pub(crate) fn let_go_bar() {
    let (was, since) = (*clocks().grabbed.peek(), *clocks().now.peek());
    if was.on {
        clocks().grabbed.set(Grabbed {
            since,
            on: false,
            ..was
        })
    }
}

/// How something goes on by itself: where it is at any time follows from how it set off, and from nothing in between. So it makes no
/// difference how often anyone looks, and what ends it or takes over from it does so when it would have, between two frames too.
#[derive(Clone, Copy)]
pub(crate) struct Course {
    since: f64,
    from: f64,
    speed: f64,
    /** Where a spring takes it, and how stiff that is. Without one it slows down until it stops. */
    spring: Option<(f64, f64)>,
    /** When it's as good as there. */
    pub until: f64,
}
impl Course {
    pub fn glide(since: f64, from: f64, speed: f64) -> Self {
        let until = since + (libm::log(speed.abs() / STOPS) / SLOWING).max(0.0);
        Course {
            since,
            from,
            speed,
            spring: None,
            until,
        }
    }
    /// A spring that never swings past, but for what it's thrown away with.
    fn spring(since: f64, from: f64, speed: f64, to: f64, stiff: f64) -> Self {
        // It's never further than this many units at first, and as many more each millisecond, but for how the spring has given way.
        let (off, more) = ((from - to).abs(), (speed + stiff * (from - to)).abs());
        let mut takes = 0.0;
        for _ in 0..4 {
            takes = (libm::log((off + more * takes) / NEAR) / stiff).max(1.0 / stiff)
        }
        let until = if off == 0.0 && speed == 0.0 {
            since
        } else {
            since + takes
        };
        Course {
            since,
            from,
            speed,
            spring: Some((to, stiff)),
            until,
        }
    }
    /// Back to 0, from past it.
    pub fn back(since: f64, from: f64, speed: f64) -> Self {
        Course::spring(since, from, speed, 0.0, STIFF)
    }
    /// Let go of between 0 and `max`, or past those, where it's pulled back unless it's thrown back in faster than that.
    fn free(since: f64, from: f64, speed: f64, max: f64) -> Self {
        let edge = from.clamp(0.0, max);
        let off = from - edge;
        if off == 0.0 || speed * off < 0.0 && speed.abs() > (STIFF * off.abs()).max(2.0 * STOPS) {
            Course::glide(since, from, speed)
        } else {
            Course::spring(since, from, speed, edge, STIFF)
        }
    }
    /// To somewhere it's to be, from `from`: stiffer if it's so fast that it would swing past, but no more than `most`.
    fn toward(since: f64, from: f64, speed: f64, to: f64, stiff: f64, most: f64) -> Self {
        let off = from - to;
        let needs = if speed * off < 0.0 { (speed / off).abs() } else { 0.0 };
        Course::spring(since, from, speed, to, needs.min(most).max(stiff))
    }
    /// Where it is, and how fast it's going.
    pub fn at(&self, now: f64) -> (f64, f64) {
        let t = (now - self.since).max(0.0);
        let Some((to, stiff)) = self.spring else {
            let left = libm::exp(-SLOWING * t);
            return (self.from + self.speed * (1.0 - left) / SLOWING, self.speed * left);
        };
        let (off, left) = (self.from - to, libm::exp(-stiff * t));
        let more = self.speed + stiff * off;
        (to + (off + more * t) * left, (self.speed - stiff * more * t) * left)
    }
    /// When a glide comes to `x`, if that's still ahead of where it set off and it gets that far.
    fn reaches(&self, x: f64) -> Option<f64> {
        let part = (x - self.from) * SLOWING / self.speed;
        (0.0..1.0)
            .contains(&part)
            .then(|| self.since - libm::log(1.0 - part) / SLOWING)
    }
    /// When it next comes past `x`, being just past it then.
    fn passes(&self, x: f64, now: f64) -> Option<f64> {
        let side = |t: f64| self.at(t).0 > x;
        // A spring turns round at most once.
        let turns = self.spring.map_or(self.until, |(to, stiff)| {
            self.since + 1.0 / stiff - (self.from - to) / (self.speed + stiff * (self.from - to))
        });
        let mut from = now;
        for to in [turns, self.until] {
            if to > from && side(from) != side(to) {
                let (mut before, mut after) = (from, to);
                for _ in 0..40 {
                    let mid = (before + after) / 2.0;
                    if side(mid) == side(from) {
                        before = mid
                    } else {
                        after = mid
                    }
                }
                return Some(after);
            }
            from = from.max(to)
        }
        None
    }
    /// The numbers have changed by this much, but nothing on screen.
    fn shift(&mut self, by: f64) {
        self.from += by;
        if let Some((to, _)) = &mut self.spring {
            *to += by
        }
    }
}

/// One scroller, one way.
struct Way {
    el: Rc<El>,
    a: Axis,
    /** Whether there's anywhere to go. */
    goes: bool,
    /** Where a finger has it, which past an edge is further than it shows. */
    pulled: f64,
    /** Where that puts it, and where it was last put. */
    at: f64,
    shown: f64,
    /** The furthest it could go once it was last laid out. */
    end: f64,
    /** How it goes on once it's let go, until it's there. */
    course: Option<Course>,
    /** Which side something that's to come into view comes from: far below 0, or far above. */
    side: Option<f64>,
}
impl Way {
    fn new(el: Rc<El>, a: Axis) -> Self {
        let end = max(&el, a);
        Way {
            goes: end > 0.0,
            el,
            a,
            pulled: 0.0,
            at: 0.0,
            shown: 0.0,
            end,
            course: None,
            side: None,
        }
    }
    /// Whether there's anywhere to go, and it's still there: what it's in may let go of it as something else moves.
    fn goes(&self) -> bool {
        self.goes && self.el.scope.is_live()
    }
    fn is(&self, el: &Rc<El>, a: Axis) -> bool {
        self.goes && self.a == a && Rc::ptr_eq(&self.el, el)
    }
    /// Rows above can have turned out bigger or smaller since. That moved the numbers, but nothing on screen.
    fn keep_up(&mut self) {
        let moved = raw(&self.el, self.a) - self.shown;
        self.shown += moved;
        // With less in it than there was, it's no further past the end than before.
        let end = max(&self.el, self.a);
        let past = (self.at - self.end).max(0.0);
        let by = if end < self.end {
            moved.min(end + past - self.at)
        } else {
            moved
        };
        self.end = end;
        (self.pulled, self.at) = (self.pulled + by, self.at + by);
        if let Some(c) = &mut self.course {
            c.shift(by)
        }
    }
    /// Goes on to where it is by `now`, one course after the other. `to` is where it's to be, if it's on its way somewhere.
    fn go_on(&mut self, now: f64, to: Option<f64>) {
        // Only asked where it matters: that has the rows be solved for where this was, and right after that for where it's going.
        let (el, a) = (self.el.clone(), self.a);
        let max = || max(&el, a);
        while let Some(c) = self.course {
            let (at, speed) = c.at(now);
            self.at = at;
            let next = match c.spring {
                // What it's on its way to has turned out to be somewhere else, or the edge has.
                Some((was, stiff)) => {
                    let aim = to.unwrap_or_else(|| if was <= 0.0 { 0.0 } else { max() });
                    if (aim - was).abs() > 1e-3 {
                        self.course = Some(match to {
                            Some(to) => Course::toward(now, at, speed, to, stiff, f64::INFINITY),
                            None => Course::free(now, at, speed, max()),
                        });
                        return;
                    }
                    if now < c.until {
                        return;
                    }
                    self.at = aim;
                    None
                }
                None => {
                    let max = max();
                    let edge = if c.speed > 0.0 { max } else { 0.0 };
                    if let Some(t) = c.reaches(edge).filter(|t| *t <= now.min(c.until)) {
                        Some(Course::spring(t, edge, c.at(t).1, edge, STIFF))
                    } else if at != at.clamp(0.0, max) && (at - edge) * c.speed > 0.0 {
                        // That edge wasn't there when it came past.
                        Some(Course::free(now, at, speed, max))
                    } else if now < c.until {
                        return;
                    } else {
                        self.at = c.at(c.until).0;
                        (self.at != self.at.clamp(0.0, max)).then(|| Course::free(c.until, self.at, 0.0, max))
                    }
                }
            };
            self.course = next
        }
    }
    /// When it goes on some other way.
    fn turns(&self) -> Option<f64> {
        let c = self.course?;
        let edge = |c: &Course| c.reaches(if c.speed > 0.0 { max(&self.el, self.a) } else { 0.0 });
        let edge = c.spring.is_none().then(|| edge(&c)).flatten();
        Some(edge.map_or(c.until, |t| t.min(c.until)))
    }
}

/// What it's on its way to, if it isn't wherever it comes to rest.
enum Goal {
    Anywhere,
    /** One of its children, and whether that was asked for. */
    Child(usize, bool),
    /** Something that has focus now, which is to be in view. */
    Focus(Rc<El>),
}

/// Scrolling that isn't over at once. By finger, on glass or a trackpad, it has iOS physics: exponential decay, rubber-banded edges,
/// a critically damped return. And it's what takes a scroller to something.
pub(crate) struct Fling {
    pub el: Rc<El>,
    /** What goes each way: the same, or a field in it whose text goes sideways. Or whatever has to for something to show. */
    ways: Vec<Way>,
    pub held: bool,
    /** Whether its scrollers count this one. */
    moving: bool,
    /// When something comes of it next: it goes on another way, is over, or gets somewhere that matters.
    pub next: f64,
    /// How far the content goes for each unit the finger does, which is more than one by the scroll bar.
    ratio: f64,
    trail: Trail,
    to: Goal,
    /// The child it was at when it was grabbed.
    from: Option<usize>,
}

/// Speed comes from this much of the finger's path, so one uneven event can't throw the list.
pub(crate) const TRAIL_MS: f64 = 80.0;
/// Nobody flicks faster than this, in units a millisecond. Events that were held up and come all at once can seem to. Flutter has the same.
const FASTEST: f64 = 2.0;
/// A finger turns round only once it has gone this far back. Less is it rolling off the glass.
const TURN: f64 = 1.0;
/// How stiff the spring is that pulls content back to its edge.
const STIFF: f64 = 0.012;
/// And the ones that take it to a child it stops at, and to what has focus, which is there in about 200 ms.
const SNAPS: f64 = 0.009;
const SHOWS: f64 = 0.03;
/// How much of its speed a glide loses each millisecond: what's left is 0.998 of it, of which this is the natural logarithm.
/// Slower than `STOPS` it has stopped, and nearer than `NEAR` a spring is there.
const SLOWING: f64 = 0.002002002670673079;
const STOPS: f64 = 0.005;
const NEAR: f64 = 0.02;
/// How far past the end content goes for each unit it would by hand, when it's the scroll bar that's pulled past its own.
/// And how fast it can be thrown there.
const BAR_GIVE: f64 = 0.3;
const BAR_FASTEST: f64 = 0.375;
/// How many times the finger's own speed a list keeps at most when its bar is thrown. In a long one the bar moves it thousands of times as fast,
/// and the slightest movement on letting go would send it off at `FASTEST`.
const BAR_THROW: f64 = 8.0;
/// How far past an edge the content shows when pulled `over` beyond it, and back.
pub(crate) fn band(over: f64, view: f64) -> f64 {
    (1.0 - 1.0 / (over * 0.55 / view + 1.0)) * view
}
pub(crate) fn unband(shown: f64, view: f64) -> f64 {
    (1.0 / (1.0 - (shown / view).min(0.99)) - 1.0) * view / 0.55
}

/// Where a finger has been lately: when, and how far it had pulled.
#[derive(Default)]
pub(crate) struct Trail(Vec<(f64, [f64; 2])>);
impl Trail {
    pub fn clear(&mut self) {
        self.0.clear()
    }
    pub fn note(&mut self, by: [f64; 2], now: f64) {
        let pulled = self.0.last().map_or([0.0; 2], |t| t.1);
        self.0.retain(|t| now - t.0 <= TRAIL_MS);
        self.0.push((now, [pulled[0] + by[0], pulled[1] + by[1]]));
    }
    /// It has lifted. When what it was doing goes on from: it went on moving until then, unseen, and starting only now would show as a stumble.
    pub fn end(&mut self, now: f64) -> f64 {
        // No longer ago than one of its moves took, or it had come to rest.
        let from = match &*self.0 {
            [.., a, b] => b.0.clamp(now - (b.0 - a.0), now),
            _ => now,
        };
        self.0.retain(|t| now - t.0 <= TRAIL_MS);
        from
    }
    /// How fast it was going one way as it lifted, if that's how far it goes for each `ratio` it pulls. What it did before it last turned round
    /// doesn't count.
    pub fn speed(&self, a: Axis, ratio: f64, now: f64) -> f64 {
        let Some(last) = self.0.last() else { return 0.0 };
        let (mut from, turn, i) = (last, TURN * ratio, a as usize);
        for t in self.0.iter().rev() {
            let (gone, more) = (last.1[i] - from.1[i], from.1[i] - t.1[i]);
            // Until it's clear which way it went, whatever is furthest off.
            if gone.abs() < turn {
                if (last.1[i] - t.1[i]).abs() >= gone.abs() {
                    from = t
                }
            } else if gone * more >= 0.0 {
                from = t
            } else if more.abs() > turn {
                break;
            }
        }
        if last.0 > from.0 {
            ((last.1[i] - from.1[i]) / (now - from.0) / ratio).clamp(-FASTEST, FASTEST)
        } else {
            0.0
        }
    }
    /// How fast it goes on once it's let go of. By the bar that's as fast as that took it, within reason.
    pub fn thrown(&self, a: Axis, ratio: f64, now: f64) -> f64 {
        (self.speed(a, ratio, now) * ratio.min(BAR_THROW)).clamp(-FASTEST, FASTEST)
    }
}

impl Fling {
    pub fn grab(el: Rc<El>) -> Self {
        Fling::over(BOTH.map(|a| (el.clone(), a)).into(), el)
    }
    /// Both ways at once, for a finger that landed on `from`, whose nearest scroller is `el`, and moves it by `by` first.
    pub fn grab_at(el: Rc<El>, from: &Rc<El>, by: [f64; 2]) -> Self {
        let [x, y] = untrack(|| pair(&el, from, by));
        Fling::over([(x, X), (y.clone(), Y)].into(), y)
    }
    /// Whether it moves this.
    pub fn is_on(&self, e: &Rc<El>) -> bool {
        self.all().any(|o| Rc::ptr_eq(o, e))
    }
    /// Everything that has to be there for it to go on.
    pub fn all(&self) -> impl Iterator<Item = &Rc<El>> {
        let to = if let Goal::Focus(el) = &self.to { Some(el) } else { None };
        self.ways.iter().map(|w| &w.el).chain(to)
    }
    fn over(ways: Vec<(Rc<El>, Axis)>, el: Rc<El>) -> Self {
        let ways = untrack(|| ways.into_iter().map(|(el, a)| Way::new(el, a)).collect());
        let mut f = Fling {
            el,
            ways,
            moving: false,
            held: true,
            next: 0.0,
            ratio: 1.0,
            trail: Trail::default(),
            to: Goal::Anywhere,
            from: None,
        };
        f.catch();
        f
    }
    /// Goes to one of its children, on from however it's `moving` already.
    fn to(el: Rc<El>, a: Axis, i: usize, moving: Option<&Fling>) -> Self {
        let now = *clocks().now.peek();
        let speed = moving.map_or(0.0, |f| f.speed_of(&el, a, now));
        let mut f = Fling::over(alloc::vec![(el.clone(), a)], el);
        (f.held, f.to) = (false, Goal::Child(i, true));
        f.set_off(now, |_| speed);
        f
    }
    /// Lets it come to rest where it should, after being moved some other way.
    pub fn rest(el: Rc<El>, now: f64) -> Option<Self> {
        untrack(|| snaps(&el))?;
        let mut f = Fling::grab(el);
        f.release(now, now);
        Some(f)
    }
    /// Takes whatever scrolls around `el` to where that shows, on from however it's `moving` already. None if it's all there.
    pub fn show(el: &Rc<El>, now: f64, mut moving: Option<&mut Fling>) -> Option<Self> {
        // What's on its way somewhere still gets there, whether or not it's around this too.
        let mut ways = Vec::new();
        untrack(|| {
            if let Some(f) = &mut moving {
                f.ways().for_each(Way::keep_up);
                let going = f.ways().filter(|w| w.course.is_some_and(|c| c.spring.is_some()));
                ways.extend(going.map(|w| (w.el.clone(), w.a, None, w.course)))
            }
            // From where it's going, if it is, as what shows there need go nowhere else.
            show(el, |p, a, least, most| {
                let was = ways.iter().position(|w| w.1 == a && Rc::ptr_eq(&w.0, p));
                let bound = was.and_then(|i| ways[i].3?.spring);
                let from = bound.map_or_else(|| offset(p, a), |s| s.0);
                let to = from.clamp(least, most).clamp(0.0, max(p, a));
                let side = if to > from { f64::NEG_INFINITY } else { f64::INFINITY };
                match was {
                    _ if to == from => {}
                    Some(i) => ways[i].2 = Some(side),
                    None => ways.push((p.clone(), a, Some(side), None)),
                }
                to
            })
        });
        let first = ways.first()?.0.clone();
        let speeds: Vec<f64> = ways
            .iter()
            .map(|(p, a, ..)| moving.as_ref().map_or(0.0, |f| f.speed_of(p, *a, now)))
            .collect();
        let mut f = Fling::over(ways.iter().map(|(p, a, ..)| (p.clone(), *a)).collect(), first);
        for (w, (_, _, side, course)) in f.ways.iter_mut().zip(ways) {
            (w.side, w.course) = (side, course)
        }
        (f.held, f.to) = (false, Goal::Focus(el.clone()));
        f.set_off(now, |i| speeds[i]);
        Some(f)
    }
    /// Whether it's on its way to where this shows.
    pub fn shows(&self, el: &Rc<El>) -> bool {
        matches!(&self.to, Goal::Focus(e) if Rc::ptr_eq(e, el))
    }
    fn speed_of(&self, el: &Rc<El>, a: Axis, now: f64) -> f64 {
        let way = self.ways.iter().find(|w| w.is(el, a));
        way.and_then(|w| w.course).map_or(0.0, |c| c.at(now).1)
    }
    /// Forgets how fast the finger was, as that went into something else.
    pub fn halt(&mut self) {
        self.trail.clear()
    }
    fn moves(&mut self, on: bool) {
        if core::mem::replace(&mut self.moving, on) == on {
            return;
        }
        for Way { el, .. } in &self.ways {
            if let Some(m) = el
                .edit
                .as_ref()
                .map(|e| &e.moved)
                .or(el.scroll.as_ref().map(|s| &s.moved))
                .filter(|m| m.is_live())
            {
                let n = *m.peek();
                m.sync(if on { n + 1 } else { n - 1 })
            }
        }
    }
    fn ways(&mut self) -> impl Iterator<Item = &mut Way> {
        self.ways.iter_mut().filter(|w| w.goes())
    }
    /// Stops dead, exactly where the content is on screen, past an edge or not.
    pub fn catch(&mut self) {
        untrack(|| {
            // Whatever isn't being moved yet may be out of range without showing it.
            let at: Vec<f64> = self.ways.iter().map(|w| offset(&w.el, w.a)).collect();
            self.moves(true);
            (self.held, self.ratio, self.to) = (true, 1.0, Goal::Anywhere);
            self.trail.clear();
            if let Some((a, to)) = snaps(&self.el) {
                let at = self.ways.iter().zip(&at).find(|(w, _)| w.a == a).map(|w| *w.1);
                self.from = at.and_then(|at| rest_near(&self.el, a, to, at)).map(|r| r.0)
            }
            for (w, at) in self.ways.iter_mut().zip(at).filter(|(w, _)| w.goes()) {
                let (max, view) = (max(&w.el, w.a), w.el.size(w.a) as f64);
                if raw(&w.el, w.a) != at {
                    go(&w.el, w.a, at, false)
                }
                w.pulled = if at < 0.0 {
                    -unband(-at, view)
                } else if at > max {
                    max + unband(at - max, view)
                } else {
                    at
                };
                (w.at, w.shown, w.course) = (at, at, None);
            }
        })
    }
    pub fn drag(&mut self, by: [f64; 2], now: f64) {
        untrack(|| {
            self.ways().for_each(Way::keep_up);
            self.pull(by, now)
        })
    }
    fn pull(&mut self, by: [f64; 2], now: f64) {
        self.trail.note(by, now);
        for w in self.ways() {
            w.pulled += by[w.a as usize];
            let (max, view) = (max(&w.el, w.a), w.el.size(w.a) as f64);
            w.at = if w.pulled < 0.0 {
                -band(-w.pulled, view)
            } else if w.pulled > max {
                max + band(w.pulled - max, view)
            } else {
                w.pulled
            };
        }
        self.put();
    }
    /// The same by the scroll bar: further for each unit. The bar stays with the pointer, and the list goes to where that
    /// is in it. Past an edge it gives a little to a finger, and not at all to a mouse.
    pub fn drag_bar(&mut self, axis: Axis, by: f32, touch: bool, now: f64) {
        untrack(|| {
            self.ways().for_each(Way::keep_up);
            let Some((_, size, ratio)) = thumb(&self.el, axis, 0.0) else {
                return;
            };
            let room = (self.el.size(axis) - size) as f64;
            let grabbed = *clocks().grabbed.peek();
            let pulled = grabbed.at + by as f64;
            let at = pulled.clamp(0.0, room);
            clocks().grabbed.set(Grabbed { at: pulled, ..grabbed });
            self.ratio = ratio;
            let mut moved = [0.0; 2];
            moved[axis as usize] = by as f64 * ratio;
            self.trail.note(moved, now);
            // The end is wherever the list turns out to end.
            let mut to = [None; 2];
            to[axis as usize] = Some(if at == room { f64::INFINITY } else { at * ratio });
            move_both(&self.el, to);
            let edge = raw(&self.el, axis);
            let give = (pulled - at).signum() * band((pulled - at).abs(), self.el.size(axis) as f64) * BAR_GIVE;
            for w in self.ways().filter(|w| w.a == axis) {
                (w.pulled, w.shown) = (edge, edge);
                w.at = if touch && pulled != at { edge + give } else { edge }
            }
            self.put()
        })
    }
    /// It lifted `at` some time up to `now`.
    pub fn release(&mut self, at: f64, now: f64) {
        // The finger went on moving until it lifted, unseen. Starting the glide only now would show as a stumble.
        let from = now - (at - self.trail.end(at));
        untrack(|| {
            self.ways().for_each(Way::keep_up);
            let bar = self.ratio != 1.0;
            let speeds: Vec<f64> = self
                .ways
                .iter()
                .map(|w| {
                    let v = self.trail.speed(w.a, self.ratio, at);
                    let out = if v < 0.0 { w.at <= 0.0 } else { w.at >= max(&w.el, w.a) };
                    if out && bar {
                        v.clamp(-BAR_FASTEST, BAR_FASTEST)
                    } else {
                        self.trail.thrown(w.a, self.ratio, at)
                    }
                })
                .collect();
            self.held = false;
            self.to = self.lands(&speeds).map_or(Goal::Anywhere, |i| Goal::Child(i, false));
            self.set_off(from, |i| speeds[i])
        })
    }
    /// Wherever it would have glided to, the nearest place to rest is where it goes. One at a time, if they're large.
    fn lands(&self, speeds: &[f64]) -> Option<usize> {
        let (a, to) = snaps(&self.el)?;
        let (w, speed) = self.ways.iter().zip(speeds).find(|(w, _)| w.a == a)?;
        let (all, end) = (rests(&self.el, a, to), w.at + speed / SLOWING);
        let one = self.from.filter(|f| {
            self.el
                .children()
                .0
                .iter()
                .filter(|k| k.in_flow())
                .any(|k| k.size(a) >= self.el.size(a) / 2.0)
                && all.iter().any(|r| r.0 == *f)
        });
        all.into_iter()
            .filter(|r| one.is_none_or(|f| r.0.abs_diff(f) <= 1))
            .min_by(|x, y| (x.1 - end).abs().total_cmp(&(y.1 - end).abs()))
            .map(|r| r.0)
    }
    /// Has each way go on by itself from here, as fast as `speed` says.
    fn set_off(&mut self, since: f64, speed: impl Fn(usize) -> f64) {
        untrack(|| {
            let goals = self.goals();
            for (i, (w, to)) in self
                .ways
                .iter_mut()
                .zip(goals)
                .enumerate()
                .filter(|(_, (w, _))| w.goes())
            {
                let (at, speed) = (w.at, speed(i));
                w.course = Some(match (to, &self.to) {
                    (Some(to), Goal::Focus(_)) => Course::toward(since, at, speed, to, SHOWS, f64::INFINITY),
                    (Some(to), _) => Course::toward(since, at, speed, to, SNAPS, 0.1),
                    (None, _) => Course::free(since, at, speed, max(&w.el, w.a)),
                })
            }
            self.next = self.turns(since)
        })
    }
    /// Where each way is to end up, if that's known.
    fn goals(&self) -> Vec<Option<f64>> {
        let mut goals = alloc::vec![None; self.ways.len()];
        match &self.to {
            Goal::Anywhere => {}
            Goal::Child(n, _) => {
                if self.el.scope.is_live()
                    && let Some((a, to)) = snaps(&self.el)
                    && let Some(i) = self.ways.iter().position(|w| w.is(&self.el, a))
                {
                    goals[i] = Some(rest_of(&self.el, a, to, *n))
                }
            }
            Goal::Focus(el) => {
                for (w, to) in self.ways.iter().zip(&mut goals) {
                    *to = Some(w.course.and_then(|c| c.spring).map_or(w.at, |s| s.0))
                }
                if el.scope.is_live() {
                    show(el, |p, a, least, most| {
                        let Some(i) = self.ways.iter().position(|w| w.is(p, a)) else {
                            return offset(p, a);
                        };
                        let from = self.ways[i].side.or(goals[i]).unwrap_or(0.0);
                        let to = from.clamp(least, most);
                        // Only where there may not be that much is there anything to ask.
                        let to = if to > least.max(self.ways[i].at) {
                            to.min(max(p, a))
                        } else {
                            to
                        };
                        goals[i] = Some(to);
                        to
                    })
                }
            }
        }
        goals
    }
    /// Goes on to where it is by `now`. False once it has settled.
    pub fn go_on(&mut self, now: f64) -> bool {
        if self.held {
            untrack(|| {
                self.ways().for_each(Way::keep_up);
                self.put()
            });
            return true;
        }
        let moving = untrack(|| {
            self.ways().for_each(Way::keep_up);
            let goals = self.goals();
            for (w, to) in self.ways.iter_mut().zip(goals).filter(|(w, _)| w.goes()) {
                w.go_on(now, to)
            }
            self.put();
            self.ways().any(|w| w.course.is_some())
        });
        if !moving {
            self.moves(false);
            // From here on, whatever's in view is to stay where it is.
            untrack(|| self.ways().for_each(|w| go(&w.el, w.a, raw(&w.el, w.a), true)))
        }
        moving
    }
    /// Finds out when to look again. That needs the rows there are, so it's for once everything has moved.
    pub fn look_ahead(&mut self, now: f64) {
        untrack(|| self.ways().for_each(|w| w.end = max(&w.el, w.a)));
        if !self.held {
            self.next = untrack(|| self.turns(now))
        }
    }
    /// When to look again, whatever the frames do: when a way goes on differently, and when it comes past what someone wants to know of.
    fn turns(&self, now: f64) -> f64 {
        let mut next = f64::INFINITY;
        for w in self.ways.iter().filter(|w| w.goes()) {
            let (Some(c), Some(turns)) = (w.course, w.turns()) else {
                continue;
            };
            next = next.min(turns);
            let Some(s) = &w.el.scroll else { continue };
            let view = w.el.size(w.a) as f64;
            let mut past = |x: f64| {
                if let Some(t) = c.passes(x, now) {
                    next = next.min(t)
                }
            };
            if w.el.style.snapped().is_some()
                && let Some((a, to)) = snaps(&w.el)
                && a == w.a
            {
                for (x, y) in rests(&w.el, a, to).iter().zip(rests(&w.el, a, to).iter().skip(1)) {
                    past((x.1 + y.1) / 2.0)
                }
            }
            if w.el.style.on_near_end().is_some() {
                past(max(&w.el, w.a) - view)
            }
            // Rows are as large as they are once they're built, so none may be skipped, or it would come out somewhere else.
            if c.spring.is_none() && s.along(&w.el, w.a).next().is_some() {
                let (before, after) = crate::rows::built(&w.el, w.a);
                past(w.at - before);
                past(w.at + after)
            }
        }
        // Whatever rounding does, time goes on.
        next.max(now + 1e-3)
    }
    /// Moves everything to where it's supposed to be.
    fn put(&mut self) {
        let mut moved = false;
        for i in 0..self.ways.len() {
            let mut to = [None; 2];
            let el = self.ways[i].el.clone();
            for w in self.ways[i..].iter_mut().filter(|w| w.goes() && Rc::ptr_eq(&w.el, &el)) {
                if w.at != w.shown {
                    (to[w.a as usize], w.shown) = (Some(w.at), w.at)
                }
            }
            if to != [None; 2] {
                go_both(&el, to, true);
                moved = true
            }
        }
        if moved && self.el.scope.is_live() {
            shown(&self.el)
        }
    }
}
impl Drop for Fling {
    fn drop(&mut self) {
        self.moves(false)
    }
}

fn shown(el: &El) {
    clocks().scrolled.set((el.id, *clocks().now.peek()))
}

/// What goes sideways and what goes down for something that lands on `from`: `el`, but for the text of a field that's in it,
/// which goes sideways on its own for as long as there's more of it that way.
fn pair(el: &Rc<El>, from: &Rc<El>, by: [f64; 2]) -> [Rc<El>; 2] {
    let mut up = core::iter::successors(Some(from.clone()), El::around);
    let Some(f) = up
        .find(|e| e.edit.is_some() || Rc::ptr_eq(e, el))
        .filter(|e| e.edit.is_some() && max(e, X) > 0.0)
    else {
        return [el.clone(), el.clone()];
    };
    let down = if Rc::ptr_eq(&f, el) {
        up.find(|e| max(e, Y) > 0.0).unwrap_or_else(|| el.clone())
    } else {
        el.clone()
    };
    [
        if !can(&f, X, by[0]) && can(el, X, by[0]) {
            el.clone()
        } else {
            f
        },
        down,
    ]
}

/// The way most of a movement goes.
pub(crate) fn mostly(by: [f64; 2]) -> Axis {
    if by[0].abs() > by[1].abs() { X } else { Y }
}
fn can(e: &Rc<El>, a: Axis, by: f64) -> bool {
    let (at, max) = (offset(e, a), max(e, a));
    if by > 0.0 { at < max } else { by < 0.0 && at > 0.0 }
}

/// Scrolls the nearest scroller that can still go the way most of this does, starting at `el`. If it goes both ways, so does this.
pub(crate) fn scroll_by(el: &Rc<El>, by: [f64; 2]) -> Option<Rc<El>> {
    let main = mostly(by);
    untrack(|| {
        let e = core::iter::successors(Some(el.clone()), El::around).find(|e| can(e, main, by[main as usize]))?;
        let on = pair(&e, el, by);
        let to =
            BOTH.map(|a| can(&on[a as usize], a, by[a as usize]).then(|| offset(&on[a as usize], a) + by[a as usize]));
        if Rc::ptr_eq(&on[0], &on[1]) {
            move_both(&e, to)
        } else {
            move_both(&on[0], [to[0], None]);
            move_both(&on[1], [None, to[1]])
        }
        Some(e)
    })
}
/// Scrolls just this one by so much, as whoever did it has already.
pub(crate) fn go_by(el: &Rc<El>, by: [f64; 2]) {
    untrack(|| {
        move_both(
            el,
            BOTH.map(|a| (by[a as usize] != 0.0).then(|| offset(el, a) + by[a as usize])),
        )
    })
}
/// The scroller a trackpad moves: the nearest that can go that way, or else the nearest there is.
pub(crate) fn under(el: &Rc<El>, by: [f64; 2]) -> Option<Rc<El>> {
    let a = mostly(by);
    untrack(|| {
        let all = || core::iter::successors(Some(el.clone()), El::around).filter(|e| max(e, a) > 0.0);
        all().find(|e| can(e, a, by[a as usize])).or_else(|| all().next())
    })
}

/// Scrolls so `el` is in view, or if that's a text field, its caret. Whether it wasn't yet.
pub(crate) fn reveal(el: &Rc<El>) -> bool {
    let mut moved = false;
    show(el, |p, a, least, most| {
        let old = offset(p, a);
        let to = old.clamp(least, most);
        if to != old {
            moved = true;
            move_to(p, a, to)
        }
        offset(p, a)
    });
    moved
}
/// Goes through every scroller around `el`, from the inside out. `put` is told the least and the most each can have moved with `el` in
/// view, and says how far it has or will have.
fn show(el: &Rc<El>, mut put: impl FnMut(&Rc<El>, Axis, f64, f64) -> f64) {
    let mut part = [(0.0, el.w() as f64), (0.0, el.h() as f64)];
    if let Some(edit) = &el.edit {
        let (c, room, left) = (el.caret_rect(), el.room(), el.pad()[0]);
        let (x, shift) = (c.x - left + el.shift(), el.shift());
        // Just enough to keep the caret inside.
        let to = shift.max(x + 0.5 - room).min(x).max(0.0).min(el.shift_max());
        if *edit.shift.peek() != to {
            edit.shift.set(to)
        }
        // The line it's on, with one more either side.
        if el.multiline() {
            let top = (c.y - c.h).max(0.0);
            part[1] = (top as f64, ((c.y + c.h * 2.0).min(el.h()) - top) as f64)
        }
    }
    let mut at = el.clone();
    while let Some(p) = at.around() {
        let by = at.offset();
        for (i, a) in BOTH.into_iter().enumerate() {
            let (from, size) = &mut part[i];
            *from += a.of(by);
            if p.scrolls(a) {
                let most = from.max(0.0);
                let moved = put(&p, a, (*from + *size - p.size(a) as f64).max(0.0).min(most), most);
                // Rows built on the way there can have moved it.
                *from += a.of(at.offset()) - a.of(by) - moved;
            }
        }
        at = p;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretching_past_an_edge_can_be_undone() {
        for over in [1.0, 40.0, 300.0] {
            assert!((unband(band(over, 700.0), 700.0) - over).abs() < 1e-6)
        }
    }
}
