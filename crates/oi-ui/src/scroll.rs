//! Scrolling, up and down, sideways, or both.
//!
//! A scroller holds on to a row and how far past its start the view is, rather than to a distance from the top.
//! So what's on screen stays put when rows above turn out taller than thought, change, come or go. With no
//! row to hold on to, or at the very start, it's a distance after all.
use crate::{
    animate::{Grabbed, clocks},
    element::*,
    layout::Axis::{self, *},
    paint::{Item, Rect},
    reactive::{Signal, untrack},
    rows::Rows,
    theme::Color,
    window::Live,
};
use alloc::{
    rc::{Rc, Weak},
    vec::Vec,
};
use core::cell::{Cell, RefCell};

const BOTH: [Axis; 2] = [X, Y];

/// Where a scroller is, each way.
pub struct Scroller {
    spots: [Signal<Spot>; 2],
    /** The loops in it that go the way it does. */
    lists: RefCell<Vec<Weak<Rows>>>,
    /** Which rows it ended with when `onNearEnd` last ran, or how far it went without any. */
    told: Cell<Option<Result<u64, u64>>>,
    /** The child it was at when that was last said, or asked for. */
    rest: Cell<Option<usize>>,
    /** How many are moving it: one that takes over from another is there before that's gone. */
    moved: Cell<u32>,
    /** Whether it was last moved by hand, rather than to show something. Then rows may come later than their place. */
    by_hand: Cell<bool>,
}
impl Default for Scroller {
    fn default() -> Self {
        Scroller {
            spots: [Signal::new(Spot::default()), Signal::new(Spot::default())],
            lists: RefCell::default(),
            told: Cell::new(None),
            rest: Cell::new(None),
            moved: Cell::new(0),
            by_hand: Cell::new(false),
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

/// Every loop that starts above the view has a pin: its last row that does. The lowest of those, which is the
/// last pin, says where the view is. The others say which of their rows are near.
#[derive(Clone, Default)]
struct Spot {
    at: f64,
    pins: Rc<Vec<Pin>>,
    /** Something in that row, or the next, that starts in view, and how far into the row it was. If that moves, what grew was above it. */
    inner: Option<(Weak<El>, f64)>,
}
impl PartialEq for Spot {
    fn eq(&self, o: &Self) -> bool {
        self.at == o.at && Rc::ptr_eq(&self.pins, &o.pins)
    }
}
struct Pin {
    list: Weak<Rows>,
    row: Cell<usize>,
    past: Cell<f64>,
}

/// The nearest scroller that goes along `a`, starting at an element itself.
pub(crate) fn around(el: &Weak<El>, a: Axis) -> Option<Rc<El>> {
    core::iter::successors(el.upgrade(), El::around).find(|e| e.scrolls(a))
}
pub(crate) fn enlist(el: &Rc<El>, list: &Rc<Rows>) {
    let mut all = el.scroll.as_ref().unwrap().lists.borrow_mut();
    if all.iter().any(|l| core::ptr::eq(l.as_ptr(), Rc::as_ptr(list))) {
        return;
    }
    all.retain(|l| l.strong_count() > 0);
    all.push(Rc::downgrade(list))
}
/// The row a list should build around, and how far past its start the view is.
pub(crate) fn pinned(el: &Rc<El>, a: Axis, list: &Rc<Rows>) -> Option<(usize, f64)> {
    let spot = el.scroll.as_ref()?.spots[a as usize].it();
    spot.pins
        .iter()
        .find(|p| core::ptr::eq(p.list.as_ptr(), Rc::as_ptr(list)))
        .map(|p| (p.row.get(), p.past.get()))
}
fn by_hand(el: &El, on: bool) {
    if let Some(s) = &el.scroll {
        s.by_hand.set(on)
    }
}
/// Whether rows can be late here. Not where it comes to rest at one of them, which has to know where they are.
pub(crate) fn can_be_late(el: &El) -> bool {
    !crate::layout::val(el.style.whole(), false) && el.style.snap().is_none() && el.scroll.as_ref().is_some_and(|s| s.by_hand.get())
}
/// The rows of a list have moved. `to` says where one went, and how much further down what's there now started.
pub(crate) fn repin(el: &Rc<El>, list: &Rc<Rows>, to: impl Fn(usize) -> (usize, f64)) {
    for s in &el.scroll.as_ref().unwrap().spots {
        for p in s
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
/// From an element up to one around it, if it's still in there. That's asked from the outside in: it settles which rows
/// there are, and nothing in one that has gone may be read.
fn path(el: &Rc<El>, of: &Rc<El>) -> Option<Vec<Rc<El>>> {
    let mut path = alloc::vec![el.clone()];
    while !Rc::ptr_eq(path.last().unwrap(), of) {
        let up = path.last().unwrap().parent.upgrade()?;
        path.push(up)
    }
    path.windows(2)
        .rev()
        .all(|p| {
            p[0].scope.is_live()
                && (p[0].covers
                    || p[1]
                        .children()
                        .0
                        .get(p[0].index.get())
                        .is_some_and(|e| Rc::ptr_eq(e, &p[0])))
        })
        .then_some(path)
}
pub(crate) fn is_in(el: &Rc<El>, of: &Rc<El>) -> bool {
    path(el, of).is_some()
}
/// Where an element starts in one around it, if it's still in there.
pub(crate) fn place_in(el: &Rc<El>, of: &Rc<El>, a: Axis) -> Option<f64> {
    Some(path(el, of)?.split_last()?.1.iter().map(|e| a.of(e.offset())).sum())
}

/// The text of a field goes sideways under a finger as content does.
fn field(el: &El, a: Axis) -> Option<&crate::input::Edit> {
    el.edit.as_deref().filter(|_| a == X)
}
/// How far the content has moved, wherever that is.
fn raw(el: &Rc<El>, a: Axis) -> f64 {
    if let Some(e) = field(el, a) {
        return e.shift.get() as f64;
    }
    let Some(s) = &el.scroll else { return 0.0 };
    let spot = s.spots[a as usize].it();
    let from_row = || {
        // Not the last if the row it was in has gone.
        let (i, pin, top) = spot.pins.iter().enumerate().rev().find_map(|(i, p)| {
            let list = p.list.upgrade().filter(|l| l.is_in(el))?;
            // Which row that is can change with what's in the list.
            list.built();
            Some((i, p, list.top(p.row.get(), el)?))
        })?;
        if i + 1 < spot.pins.len() {
            return Some(top + pin.past.get());
        }
        let moved = spot
            .inner
            .as_ref()
            .and_then(|(e, was)| Some(place_in(&e.upgrade()?, el, a)? - top - was));
        Some(top + pin.past.get() + moved.unwrap_or(0.0))
    };
    from_row().unwrap_or(spot.at)
}
/// Whether a finger or a bounce is moving it.
fn is_moved(el: &El) -> bool {
    el.scroll.as_ref().is_some_and(|s| s.moved.get() > 0)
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
pub(crate) fn max(el: &Rc<El>, a: Axis) -> f64 {
    // On one line it shows its start until it has focus.
    if field(el, a).is_some() {
        return if el.multiline() || crate::input::focused().get() == Some(el.id) {
            el.shift_max() as f64
        } else {
            0.0
        };
    }
    // Less than an eighth of a unit is rounding, not something to scroll to.
    if el.scrolls(a) {
        Some(el.reach(a) - el.size(a) as f64)
            .filter(|m| *m >= 0.125)
            .unwrap_or(0.0)
    } else {
        0.0
    }
}

/// Moves the content, and picks what to hold on to there.
fn go(el: &Rc<El>, a: Axis, to: f64) {
    let mut both = [None; 2];
    both[a as usize] = Some(to);
    go_both(el, both)
}
/// Both ways in one go, so no rows are built for a place that's only passed through.
fn go_both(el: &Rc<El>, to: [Option<f64>; 2]) {
    if let Some(e) = field(el, X) {
        if let Some(to) = to[0] {
            e.shift.set(to as f32)
        }
        return;
    }
    let Some(s) = &el.scroll else { return };
    let spots = BOTH.map(|a| to[a as usize].map(|to| spot(el, s, a, to)));
    for (s, spot) in s.spots.iter().zip(spots) {
        if let Some(spot) = spot {
            s.set(spot)
        }
    }
}
fn spot(el: &Rc<El>, s: &Scroller, a: Axis, to: f64) -> Spot {
    let mut spot = Spot {
        at: to,
        ..Default::default()
    };
    if to > 0.0 {
        let mut pins: Vec<(f64, Pin)> = Vec::new();
        for l in s.along(el, a) {
            let Some((row, top)) = l.at(to, el) else { continue };
            pins.insert(
                pins.partition_point(|p| p.0 <= top),
                (
                    top,
                    Pin {
                        list: Rc::downgrade(&l),
                        row: Cell::new(row),
                        past: Cell::new(to - top),
                    },
                ),
            );
        }
        if let Some((top, pin)) = pins.last() {
            let row = pin.row.get();
            spot.inner = pin.list.upgrade().and_then(|l| {
                l.nearest(row).find_map(|i| within(l.elements(i), el, a, *top, to))
            })
        }
        spot.pins = Rc::new(pins.into_iter().map(|p| p.1).collect());
    }
    spot
}
/// The first thing in a row that starts in view, going down through whatever reaches into it from above. None if all that
/// shows is the space at the row's end: then it's the next one that shouldn't move.
fn within(mut els: Vec<Rc<El>>, el: &Rc<El>, a: Axis, top: f64, to: f64) -> Option<(Weak<El>, f64)> {
    let mut found = None;
    for _ in 0..16 {
        let at: Vec<_> = els
            .iter()
            .filter(|e| e.in_flow())
            .filter_map(|e| Some((place_in(e, el, a)?, e)))
            .collect();
        if let Some((y, e)) = at.iter().find(|e| e.0 >= to) {
            return Some((Rc::downgrade(e), y - top));
        }
        let Some((y, e)) = at
            .into_iter()
            .filter(|(y, e)| y + e.size(a) as f64 > to)
            .max_by(|x, y| (x.0 + x.1.size(a) as f64).total_cmp(&(y.0 + y.1.size(a) as f64)))
        else {
            if !els.is_empty() {
                found = None
            }
            break;
        };
        found = Some((Rc::downgrade(e), y - top));
        els = e.shown().0.to_vec();
    }
    found
}
/// Moves the content as far as `to`, or to the edge. Getting near the end can show that it's somewhere else.
fn move_to(el: &Rc<El>, a: Axis, to: f64) {
    let mut both = [None; 2];
    both[a as usize] = Some(to);
    by_hand(el, false);
    move_both(el, both)
}
fn move_both(el: &Rc<El>, to: [Option<f64>; 2]) {
    let mut left = to;
    for _ in 0..8 {
        let end = BOTH.map(|a| max(el, a));
        go_both(el, core::array::from_fn(|i| left[i].map(|to| to.clamp(0.0, end[i]))));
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
/// Holds on to other rows where what a scroller has no longer does: because it's past the edge now, or because a list
/// built rows around one that's nowhere near. True if anything changed.
pub(crate) fn tidy(el: &Rc<El>) -> bool {
    let Some(s) = &el.scroll else { return false };
    if is_moved(el) {
        return false;
    }
    let mut changed = false;
    // Giving in builds rows, which can hold loops of their own that want to be in here.
    let odd: Vec<_> = s
        .lists
        .borrow()
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|l| l.is_odd())
        .collect();
    for l in odd {
        l.give_in();
        changed = true
    }
    for a in BOTH {
        let at = raw(el, a);
        if at == 0.0 {
            continue;
        }
        let to = at.clamp(0.0, max(el, a));
        let lost = || {
            s.along(el, a).any(|l| {
                l.built();
                // The first rows to be ready in view are what it holds on to from then on.
                if l.late.get() && s.spots[a as usize].peek().inner.as_ref().is_none_or(|i| i.0.strong_count() == 0) && !l.is_empty() {
                    return true;
                }
                let Some((row, past)) = pinned(el, a, &l) else {
                    return l.at(to, el).is_some();
                };
                let Some(top) = l.top(row, el) else { return true };
                // Still the one at the top of the view, though rows may have changed size, and near enough to where the list thinks it is.
                top > to + 0.0025 || (top + past - to).abs() > el.view(a) as f64 / 2.0 || l.passed(row, to - 0.0025, el)
            })
        };
        if at != to || lost() {
            go(el, a, to);
            changed = true
        }
    }
    changed
}
/// Whether the view has come within a screen of the end since there was last more in it.
pub(crate) fn near_end(el: &Rc<El>) -> bool {
    let Some(s) = &el.scroll else { return false };
    let a = if el.scrolls(Y) { Y } else { X };
    if max(el, a) - offset(el, a) >= el.size(a) as f64 {
        s.told.set(None);
        return false;
    }
    // It's the loop whose last row is lowest that says whether there's more. Others can come and go with the rows they're in.
    let last = s
        .along(el, a)
        .filter_map(|l| Some((l.top(l.len().checked_sub(1)?, el)?, l)))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let much = last.map_or_else(|| Err(el.reach(a).to_bits()), |(_, l)| Ok(l.fresh.get()));
    s.told.replace(Some(much)) != Some(much)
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
            while skips.peek().is_some_and(|s| s.before <= i) {
                n += skips.next().unwrap().rows.len()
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
/// Says which child it's at, or goes to the one that was asked for. That can take a while, which is up to what it returns.
pub(crate) fn rest(el: &Rc<El>, moving: Option<&Fling>) -> Option<Fling> {
    let (s, says) = (el.scroll.as_ref()?, el.style.snapped()?);
    untrack(|| {
        let (a, to) = snaps(el)?;
        let (asked, last) = (*says.peek(), s.rest.get());
        if last != Some(asked) {
            s.rest.set(Some(asked));
            if last.is_some() && !Live::reduced_motion() {
                return Some(Fling::to(el.clone(), a, asked));
            }
            move_to(el, a, rest_of(el, a, to, asked));
        } else if moving.is_none_or(|f| !f.sent)
            && let Some((i, _)) = rest_near(el, a, to, offset(el, a))
            && i != asked
        {
            s.rest.set(Some(i));
            says.set(i)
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
pub(crate) fn bars(el: &Rc<El>, at: (f64, f64)) -> Vec<Item> {
    // Where it's bound to which child it's at, something else says so.
    if el.scroll.is_none() || el.style.snapped().is_some() {
        return Vec::new();
    }
    BOTH.into_iter()
        .filter(|a| el.scrolls(*a))
        .filter_map(|a| bar(el, a, a.of(at)))
        .collect()
}
fn bar(el: &Rc<El>, a: Axis, at: f64) -> Option<Item> {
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
    let from = if held {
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
    Some(Item::Box {
        rect,
        r: w / 2.0,
        color,
        stroke: 0.0,
        blur: 0.0,
        smooth: 0.0,
    })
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

/// Finger scrolling, on glass or a trackpad, with iOS physics: exponential decay, rubber-banded edges, a critically damped return.
pub(crate) struct Fling {
    pub el: Rc<El>,
    /** What goes each way: the same, or a field in it whose text goes sideways. */
    on: [Rc<El>; 2],
    pub held: bool,
    /** Whether its scroller counts this one. */
    moving: bool,
    /// Which ways it can go. For each: where the finger has it, where that put it, and how fast it's going.
    goes: [bool; 2],
    raw: [f64; 2],
    shown: [f64; 2],
    velocity: [f64; 2],
    last: f64,
    /// How far the content goes for each unit the finger does, which is more than one by the scroll bar.
    ratio: f64,
    /// Where the finger has been lately: when, and how far it had pulled.
    trail: Vec<(f64, [f64; 2])>,
    /// The child it's on its way to, whether that was asked for, and where it was when it was grabbed.
    aim: Option<usize>,
    pub sent: bool,
    from: Option<usize>,
}

/// Speed comes from this much of the finger's path, so one uneven event can't throw the list.
const TRAIL_MS: f64 = 80.0;
/// Nobody flicks faster than this, in units a millisecond. Events that were held up and come all at once can seem to. Flutter has the same.
const FASTEST: f64 = 2.0;
/// A finger turns round only once it has gone this far back. Less is it rolling off the glass.
const TURN: f64 = 1.0;
/// How stiff the spring is that pulls content back to its edge.
const STIFF: f64 = 0.012;
/// How far past the end content goes for each unit it would by hand, when it's the scroll bar that's pulled past its own.
/// And how fast it can be thrown there.
const BAR_GIVE: f64 = 0.3;
const BAR_FASTEST: f64 = 0.375;
/// How far past an edge the content shows when pulled `over` beyond it, and back.
fn band(over: f64, view: f64) -> f64 {
    (1.0 - 1.0 / (over * 0.55 / view + 1.0)) * view
}
fn unband(shown: f64, view: f64) -> f64 {
    (1.0 / (1.0 - (shown / view).min(0.99)) - 1.0) * view / 0.55
}

impl Fling {
    pub fn grab(el: Rc<El>) -> Self {
        Fling::over([el.clone(), el])
    }
    /// Both ways at once, for a finger that landed on `from`, whose nearest scroller is `el`, and moves it by `by` first.
    pub fn grab_at(el: Rc<El>, from: &Rc<El>, by: [f64; 2]) -> Self {
        Fling::over(untrack(|| pair(&el, from, by)))
    }
    /// Whether it moves this.
    pub fn is_on(&self, e: &Rc<El>) -> bool {
        self.on.iter().any(|o| Rc::ptr_eq(o, e))
    }
    pub fn all(&self) -> &[Rc<El>; 2] {
        &self.on
    }
    fn over(on: [Rc<El>; 2]) -> Self {
        let goes = BOTH.map(|a| untrack(|| max(&on[a as usize], a)) > 0.0);
        let mut f = Fling {
            el: on[1].clone(),
            on,
            moving: false,
            held: true,
            goes,
            raw: [0.0; 2],
            shown: [0.0; 2],
            velocity: [0.0; 2],
            last: 0.0,
            ratio: 1.0,
            trail: Vec::new(),
            aim: None,
            sent: false,
            from: None,
        };
        f.catch();
        f
    }
    /// Goes to one of its children.
    fn to(el: Rc<El>, a: Axis, i: usize) -> Self {
        let mut f = Fling::grab(el);
        (f.held, f.last, f.aim, f.sent) = (false, *clocks().now.peek(), Some(i), true);
        f.goes[a.other() as usize] = false;
        f
    }
    /// Lets it come to rest where it should, after being moved some other way.
    pub fn rest(el: Rc<El>, now: f64) -> Option<Self> {
        untrack(|| snaps(&el))?;
        let mut f = Fling::grab(el);
        f.release(now);
        f.last = now;
        Some(f)
    }
    /// Forgets how fast the finger was, as that went into something else.
    pub fn halt(&mut self) {
        self.trail.clear()
    }
    fn moves(&mut self, on: bool) {
        if core::mem::replace(&mut self.moving, on) == on {
            return;
        }
        for el in &self.on {
            if let Some(m) = el
                .edit
                .as_ref()
                .map(|e| &e.moved)
                .or(el.scroll.as_ref().map(|s| &s.moved))
            {
                m.set(if on { m.get() + 1 } else { m.get() - 1 })
            }
        }
    }
    fn ways(&self) -> impl Iterator<Item = (usize, Axis)> + use<> {
        let goes = self.goes;
        BOTH.into_iter().enumerate().filter(move |(i, _)| goes[*i])
    }
    /// Stops dead, exactly where the content is on screen, past an edge or not.
    pub fn catch(&mut self) {
        untrack(|| {
            // Whatever isn't being moved yet may be out of range without showing it.
            let at = BOTH.map(|a| offset(&self.on[a as usize], a));
            self.moves(true);
            (self.held, self.velocity, self.ratio) = (true, [0.0; 2], 1.0);
            self.trail.clear();
            (self.aim, self.sent) = (None, false);
            if let Some((a, to)) = snaps(&self.el) {
                self.from = rest_near(&self.el, a, to, at[a as usize]).map(|r| r.0)
            }
            for (i, a) in self.ways() {
                let (at, max, view) = (at[i], max(&self.on[i], a), self.on[i].size(a) as f64);
                if raw(&self.on[i], a) != at {
                    go(&self.on[i], a, at)
                }
                self.raw[i] = if at < 0.0 {
                    -unband(-at, view)
                } else if at > max {
                    max + unband(at - max, view)
                } else {
                    at
                };
                self.shown[i] = at;
            }
        })
    }
    /// Rows above can have turned out bigger or smaller since. That moved the numbers, but nothing on screen.
    fn keep_up(&mut self) {
        for (i, a) in self.ways() {
            let by = raw(&self.on[i], a) - self.shown[i];
            self.raw[i] += by;
            self.shown[i] += by
        }
    }
    pub fn drag(&mut self, by: [f64; 2], now: f64) {
        untrack(|| {
            self.keep_up();
            self.pull(by, now)
        })
    }
    fn note(&mut self, by: [f64; 2], now: f64) {
        let pulled = self.trail.last().map_or([0.0; 2], |t| t.1);
        self.trail.retain(|t| now - t.0 <= TRAIL_MS);
        self.trail.push((now, [pulled[0] + by[0], pulled[1] + by[1]]));
    }
    /// How fast the finger was going one way as it lifted. What it did before it last turned round doesn't count.
    fn speed(&self, i: usize, now: f64) -> f64 {
        let Some(last) = self.trail.last() else { return 0.0 };
        let (mut from, turn) = (last, TURN * self.ratio);
        for t in self.trail.iter().rev() {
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
        if last.0 - from.0 >= 8.0 {
            (last.1[i] - from.1[i]) / (now - from.0)
        } else {
            0.0
        }
    }
    fn pull(&mut self, by: [f64; 2], now: f64) {
        self.note(by, now);
        let mut to = [None; 2];
        for (i, a) in self.ways() {
            self.raw[i] += by[i];
            let (raw, max, view) = (self.raw[i], max(&self.on[i], a), self.on[i].size(a) as f64);
            to[i] = Some(if raw < 0.0 {
                -band(-raw, view)
            } else if raw > max {
                max + band(raw - max, view)
            } else {
                raw
            });
        }
        self.show(to);
    }
    /// The same by the scroll bar: further for each unit. The bar stays with the pointer, and the list goes to where that
    /// is in it. Past an edge it gives a little to a finger, and not at all to a mouse.
    pub fn drag_bar(&mut self, axis: Axis, by: f32, touch: bool, now: f64) {
        untrack(|| {
            self.keep_up();
            let Some((_, size, ratio)) = thumb(&self.el, axis, 0.0) else {
                return;
            };
            let (i, room) = (axis as usize, (self.el.size(axis) - size) as f64);
            let grabbed = *clocks().grabbed.peek();
            let pulled = grabbed.at + by as f64;
            let at = pulled.clamp(0.0, room);
            clocks().grabbed.set(Grabbed {
                at: if touch { pulled } else { at },
                ..grabbed
            });
            self.ratio = ratio;
            let mut moved = [0.0; 2];
            moved[i] = by as f64 * ratio;
            self.note(moved, now);
            // The end is wherever the list turns out to end.
            let mut to = [None; 2];
            to[i] = Some(if at == room { f64::INFINITY } else { at * ratio });
            by_hand(&self.el, true);
            move_both(&self.el, to);
            let edge = raw(&self.el, axis);
            (self.raw[i], self.shown[i]) = (edge, edge);
            if touch && pulled != at {
                let mut to = [None; 2];
                to[i] = Some(
                    edge + (pulled - at).signum() * band((pulled - at).abs(), self.el.size(axis) as f64) * BAR_GIVE,
                );
                self.show(to);
            }
        })
    }
    pub fn release(&mut self, now: f64) {
        // The finger went on moving until it lifted, unseen. Starting the glide only now would show as a stumble.
        let from = self.trail.last().map_or(now, |t| t.0.clamp(now - 16.0, now));
        self.trail.retain(|t| now - t.0 <= TRAIL_MS);
        untrack(|| {
            for (i, a) in self.ways() {
                self.raw[i] = raw(&self.on[i], a);
                // Letting go of the bar glides at the finger's own speed, as in iOS. At the list's it would fly to the end.
                let v = (self.speed(i, now) / self.ratio).clamp(-FASTEST, FASTEST);
                let out = if v < 0.0 {
                    self.raw[i] <= 0.0
                } else {
                    self.raw[i] >= max(&self.on[i], a)
                };
                self.velocity[i] = if out && self.ratio != 1.0 {
                    v.clamp(-BAR_FASTEST, BAR_FASTEST)
                } else {
                    v
                };
                self.shown[i] = self.raw[i];
            }
        });
        // Wherever it would have glided to, the nearest place to rest is where it goes. One at a time, if they're large.
        self.aim = untrack(|| {
            let (a, to) = snaps(&self.el)?;
            const GLIDE: f64 = 1.0 / 0.002002002670673079;
            let all = rests(&self.el, a, to);
            let end = self.raw[a as usize] + self.velocity[a as usize] * GLIDE;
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
        });
        self.held = false;
        self.last = from;
    }
    /// Moves one frame on. False once it has settled.
    pub fn step(&mut self, now: f64) -> bool {
        if self.held {
            return true;
        }
        let dt = (now - self.last).clamp(0.0, 64.0);
        self.last = now;
        let mut moving = false;
        untrack(|| {
            self.keep_up();
            let mut to = [None; 2];
            for (i, a) in self.ways() {
                moving |= self.step_along(i, a, dt);
                to[i] = Some(self.raw[i])
            }
            self.show(to)
        });
        if !moving {
            self.moves(false)
        }
        moving
    }
    fn step_along(&mut self, i: usize, a: Axis, dt: f64) -> bool {
        let aim = self.aim.and_then(|n| {
            let (along, to) = snaps(&self.el)?;
            (along == a).then(|| rest_of(&self.el, a, to, n))
        });
        let (max, raw, velocity) = (max(&self.on[i], a), &mut self.raw[i], &mut self.velocity[i]);
        if let Some(to) = aim {
            // A spring that never swings past, stiffer if it has to be for that.
            let x = *raw - to;
            let stiff = if *velocity * x < 0.0 {
                (velocity.abs() / x.abs()).clamp(0.009, 0.1)
            } else {
                0.009
            };
            let (c, decay) = (*velocity + stiff * x, libm::exp(-stiff * dt));
            *velocity = (*velocity - stiff * c * dt) * decay;
            let next = (x + c * dt) * decay;
            *raw = if next.abs() < 0.075 && velocity.abs() < 0.0125 {
                to
            } else {
                to + next
            };
            return *raw != to;
        }
        let edge = raw.clamp(0.0, max);
        // Thrown back in faster than the spring would bring it, it glides on past the edge.
        let thrown = *velocity * (*raw - edge) < 0.0 && velocity.abs() > STIFF * (*raw - edge).abs();
        if *raw != edge && !thrown {
            let (x, decay) = (*raw - edge, libm::exp(-STIFF * dt));
            let c = *velocity + STIFF * x;
            *velocity = (*velocity - STIFF * c * dt) * decay;
            let next = (x + c * dt) * decay;
            *raw = if next.abs() < 0.075 || next * x < 0.0 {
                edge
            } else {
                edge + next
            };
            *raw != edge
        } else {
            // The natural logarithm of 0.998, which is what's left of the speed after a millisecond.
            const SLOWING: f64 = -0.002002002670673079;
            let decay = libm::exp(SLOWING * dt);
            *raw += *velocity * (decay - 1.0) / SLOWING;
            *velocity *= decay;
            *raw != raw.clamp(0.0, max) || velocity.abs() > 0.005
        }
    }
    fn show(&mut self, to: [Option<f64>; 2]) {
        let to: [_; 2] = core::array::from_fn(|i| to[i].filter(|to| self.shown[i] != *to));
        if to != [None; 2] {
            self.on.iter().for_each(|e| by_hand(e, true));
            if Rc::ptr_eq(&self.on[0], &self.on[1]) {
                go_both(&self.el, to)
            } else {
                for (i, a) in self.ways() {
                    if let Some(to) = to[i] {
                        go(&self.on[i], a, to)
                    }
                }
            }
            shown(&self.el)
        }
        for (i, a) in self.ways() {
            self.shown[i] = raw(&self.on[i], a)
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
        on.iter().for_each(|e| by_hand(e, true));
        if Rc::ptr_eq(&on[0], &on[1]) {
            move_both(&e, to)
        } else {
            move_both(&on[0], [to[0], None]);
            move_both(&on[1], [None, to[1]])
        }
        Some(e)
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

/// Scrolls so `el` is in view, or if that's a text field, its caret.
pub(crate) fn reveal(el: &Rc<El>) {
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
                let old = offset(&p, a);
                let to = old.clamp(
                    (*from + *size - p.size(a) as f64).max(0.0).min(from.max(0.0)),
                    from.max(0.0),
                );
                if to != old {
                    move_to(&p, a, to)
                }
                // Rows built on the way there can have moved it.
                *from = a.of(at.offset()) + *from - a.of(by) - offset(&p, a);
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
