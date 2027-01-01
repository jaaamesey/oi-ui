//! Motion as derived state: an eased signal follows its target, and only asks for frames while moving.
use crate::{
    Color,
    element::{Child, El, Num},
    layout::Axis,
    reactive::{Scope, Signal, as_written_here, is_early, spoil_from_outside, untrack, writes},
    theme::Paint,
    window::Live,
};
use alloc::{rc::Rc, vec::Vec};
use core::cell::{Cell, RefCell};

/// Something for later, if what asked for it is still there.
pub(crate) struct Alarm {
    pub ms: f64,
    /** When that is, once it has begun. */
    pub at: Option<f64>,
    pub scope: Scope,
    /** It's told when it was due. */
    pub run: alloc::boxed::Box<dyn FnOnce(f64)>,
}
/// Something that goes on by itself once `kids` are in view, all that came with it.
pub(crate) struct Start {
    kids: Option<Vec<Child>>,
    scope: Scope,
    /** Since when. */
    at: Signal<Option<f64>>,
}
/// Signals a stage shares with everything on it.
pub(crate) struct Clocks {
    /** What happens later. */
    pub alarms: RefCell<Vec<Alarm>>,
    /** What waits until it's in view. */
    pub starts: RefCell<Vec<Start>>,
    pub now: Signal<f64>,
    /** Goes up when transitions begin, as what's going on with elements isn't a signal. */
    pub turns: Signal<u32>,
    /** Whether it's only time that goes on, a millisecond at a time. */
    pub ticking: Cell<bool>,
    /** Lists that have rows to make ready, for once a frame has been handed over. */
    pub ahead: RefCell<alloc::collections::VecDeque<alloc::rc::Weak<RefCell<crate::rows::Own>>>>,
    /** Whether a row wrote to something outside of it as it was built. In an app that does that, what's in one row hangs on which others
    were built before it. So from then on they're all only built as frames come to them. */
    pub meddles: Cell<bool>,
    /** What the last frame's looked like, and what goes over everything. */
    pub tags: crate::morph::Tags,
    pub blink: Signal<bool>,
    /** Whether a screen reader is told what's there: see `Stage::read_out`. */
    pub read: Signal<bool>,
    pub focused: Signal<Option<u32>>,
    /** Whether that takes text. */
    pub typing: Signal<bool>,
    /** And if the keyboard brought it there. */
    pub ringed: Signal<u32>,
    /** Which scroller moved last, and when. Its bar shows, then fades. */
    pub scrolled: Signal<(u32, f64)>,
    /** The scroll bar last taken hold of. */
    pub grabbed: Signal<Grabbed>,
    /** What has focus, is pressed or is pointed at. The rows those are in stay. */
    pub held: RefCell<Vec<Rc<El>>>,
    /** Counts fonts arriving. */
    pub fonts: Signal<u32>,
    /** And pictures. */
    pub images: Signal<u32>,
}
/// Whose scroll bar it was, when that was taken hold of or let go, and which. While it's held it stays where the pointer put it, however much turns out to be in the list.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Grabbed {
    pub id: u32,
    pub since: f64,
    pub on: bool,
    pub axis: Axis,
    pub at: f64,
}
local!(static CLOCKS: RefCell<Option<Rc<Clocks>>> = RefCell::new(None));
pub(crate) fn install(c: Clocks) {
    CLOCKS.with(|k| *k.borrow_mut() = Some(Rc::new(c)))
}
pub(crate) fn clocks() -> Rc<Clocks> {
    CLOCKS.with(|k| k.borrow().clone()).expect("oi-ui: no stage running")
}
/// Something that was on its way is here, for whoever has asked. It can be faster than the graphics card, and then nobody has yet.
pub(crate) fn arrived(of: impl FnOnce(&Clocks) -> Signal<u32>) {
    if let Some(version) = CLOCKS.with(|k| k.borrow().as_deref().map(of)) {
        let next = *version.peek() + 1;
        version.set(next)
    }
}

/// Runs something once, `ms` from now, unless what asked for it is gone by then. It takes a millisecond at least, so that whatever keeps
/// asking again doesn't stop time.
pub fn after(ms: impl Into<Num>, f: impl FnOnce() + 'static) {
    let scope = Scope::current().expect("oi-ui: `after` is called while something is built, or in an effect");
    ask(scope, ms.into().0 as f64, move |_| f())
}
/// The same as part of `scope`, which may be a different one than what's running. It's told when it was due.
fn ask(scope: Scope, ms: f64, f: impl FnOnce(f64) + 'static) {
    if spoil_from_outside() {
        return;
    }
    clocks().alarms.borrow_mut().push(Alarm {
        ms: ms.max(1.0),
        at: None,
        scope,
        run: alloc::boxed::Box::new(f),
    });
}
/// How many times `ms` have gone by since this was made: `seconds := every(1000)` is 0, then 1, and so on. That goes by time and not by
/// how often anyone looks, and while nobody does, nothing happens. In a list it's since the row is really there.
pub fn every(ms: impl Into<Num>) -> Signal<i32> {
    let ms = (ms.into().0 as f64).max(1.0);
    let scope = Scope::current().expect("oi-ui: `every` is called while something is built");
    // The first time that was due. When that began is only known by then. Neither is anything an app did, or no row that has one would
    // ever be let go of.
    let first = Signal::new(None::<f64>);
    ask(scope, ms, move |at| first.sync(Some(at)));
    let due = Signal::new(0_u32);
    Signal::named("every", move || {
        due.it();
        let Some(first) = first.get() else { return 0 };
        let now = *clocks().now.peek();
        // It may be a hair short of when it was due.
        let more = libm::floor((now - first) / ms + 1e-6).max(0.0);
        let left = first + (more + 1.0) * ms - now;
        ask(scope, left, move |_| due.sync(due.peek().wrapping_add(1)));
        // After the highest number there is, it's 0 again.
        ((1.0 + more) as i64 & i32::MAX as i64) as i32
    })
    .read_only()
}
/// What was asked for since the last time begins now, but for what's in rows that aren't there yet.
pub(crate) fn begin(now: f64) {
    for a in clocks().alarms.borrow_mut().iter_mut() {
        if a.at.is_none() && !a.scope.is_ahead() {
            a.at = Some(now + a.ms)
        }
    }
}
/// Since when something goes on by itself: when it was first in view. What it's part of is whatever's built around it by now.
pub(crate) fn start(kids: Option<Vec<Child>>) -> Signal<Option<f64>> {
    let (scope, at) = (
        Scope::current().expect("oi-ui: `ease_from` is called while something is built"),
        Signal::new(None),
    );
    clocks().starts.borrow_mut().push(Start { kids, scope, at });
    at
}
/// How many of those there are, before something is built.
pub(crate) fn unclaimed() -> usize {
    CLOCKS.with(|k| k.borrow().as_ref().map_or(0, |c| c.starts.borrow().len()))
}
/// What was built, for those that have come since.
pub(crate) fn claim(from: usize, kids: &[Child]) {
    if unclaimed() > from {
        for s in clocks().starts.borrow_mut()[from..]
            .iter_mut()
            .filter(|s| s.kids.is_none())
        {
            s.kids = Some(kids.to_vec())
        }
    }
}
/// Everything has its place, so what's in view now begins.
pub(crate) fn set_off(now: f64) {
    let is_due = |s: &mut Start| {
        if !s.scope.is_live() {
            return true;
        }
        if s.scope.is_ahead() {
            return false;
        }
        // Without anything to see it's for something else, which has no reason to wait.
        let Some(kids) = s.kids.as_ref().filter(|k| !k.is_empty()) else {
            return true;
        };
        let mut els = Vec::new();
        kids.iter().for_each(|c| c.flatten(&mut els, &mut Vec::new()));
        els.iter().any(crate::scroll::is_seen)
    };
    // Asking where something is can build more, which may have some of its own.
    let clocks = clocks();
    let mut all = clocks.starts.take();
    let due: Vec<_> = untrack(|| all.extract_if(.., is_due).collect());
    clocks.starts.borrow_mut().splice(..0, all);
    for s in due {
        if s.scope.is_live() {
            s.at.set(Some(now))
        }
    }
}
pub trait Lerp: Clone + PartialEq + 'static {
    fn lerp(&self, to: &Self, t: f32) -> Self;
}
impl Lerp for f32 {
    fn lerp(&self, to: &f32, t: f32) -> f32 {
        self + (to - self) * t
    }
}
impl Lerp for f64 {
    fn lerp(&self, to: &f64, t: f32) -> f64 {
        self + (to - self) * t as f64
    }
}
impl Lerp for Num {
    fn lerp(&self, to: &Num, t: f32) -> Num {
        Num(self.0.lerp(&to.0, t))
    }
}
impl Lerp for Color {
    fn lerp(&self, to: &Color, t: f32) -> Color {
        self.mix(*to, Num(t))
    }
}
impl Lerp for Paint {
    fn lerp(&self, to: &Paint, t: f32) -> Paint {
        self.mix(to, t)
    }
}

/// What `between` can go between: numbers as they're written, colours, and anything else with an in-between.
pub trait End {
    type As: Lerp;
    fn end(self) -> Self::As;
}
macro_rules! ends { ($($t:ty => $to:ty),*) => { $(impl End for $t { type As = $to; fn end(self) -> $to { self.into() } })* }; }
ends!(i32 => Num, f32 => Num, f64 => Num, Num => Num, Color => Color, Paint => Paint);

/// Part of the way from one value to another: with `t := ease(on, 300)`, `dx={t.between(0, 60)}` slides and
/// `bg={t.between(pal.surface, pal.primary)}` changes colour. Springs that go past the end do so here too.
pub trait Between {
    fn between<A: End>(self, from: A, to: impl End<As = A::As>) -> A::As;
}
impl Between for f32 {
    fn between<A: End>(self, from: A, to: impl End<As = A::As>) -> A::As {
        from.end().lerp(&to.end(), self)
    }
}
impl Between for Num {
    fn between<A: End>(self, from: A, to: impl End<As = A::As>) -> A::As {
        self.0.between(from, to)
    }
}

/// What can be followed: anything with an in-between, whole numbers, and `bool`, which goes from 0 to 1.
pub trait Ease: PartialEq + 'static {
    type To: Lerp;
    fn aim(&self) -> Self::To;
}
impl<T: Lerp> Ease for T {
    type To = T;
    fn aim(&self) -> T {
        self.clone()
    }
}
impl Ease for i32 {
    type To = Num;
    fn aim(&self) -> Num {
        (*self).into()
    }
}
impl Ease for bool {
    type To = f32;
    fn aim(&self) -> f32 {
        *self as u8 as f32
    }
}

/// How something gets from one value to another: a function of the milliseconds since it set off that says how much
/// of the way it has come, or `None` once it's there. It may go past 1 on the way, as springs do.
///
/// A plain number of milliseconds is one too, and slows down as it arrives. `over` and `spring` make others, and
/// `Motion::new` takes any function, as long as it goes by the milliseconds alone. It's a value like any other, so it can be a prop or come from context.
///
/// Those are as exact after a year as in the first second. What has no end goes by `turning`, which starts over each time: a number that only
/// ever grows gets too large to change smoothly.
#[derive(Clone)]
pub struct Motion(
    Rc<dyn Fn(f64) -> Option<f32>>,
    /** What made it, to tell whether two are the same. */ Option<(u8, f32, f32)>,
);
impl Motion {
    pub fn new<T: Into<Num>>(f: impl Fn(f64) -> Option<T> + 'static) -> Self {
        let here = as_written_here();
        Motion(Rc::new(move |ms| here(&|| f(ms).map(|t| t.into().0))), None)
    }
    /// How much of the way it has come after `ms`.
    pub fn at(&self, ms: f64) -> Option<f32> {
        steady("Motion::new", || (self.0)(ms))
    }
}
/// What an app's function of time says. How often it's asked depends on how many frames there are, so it may go by nothing else, and
/// change nothing. Debug builds ask twice, and warn if that makes a difference.
pub(crate) fn steady<T: PartialEq>(what: &str, f: impl Fn() -> T) -> T {
    if !cfg!(debug_assertions) {
        return f();
    }
    let from = writes();
    let (first, second) = (f(), f());
    // What isn't a number isn't equal to itself either.
    #[expect(clippy::eq_op, reason = "that's how to find out")]
    if first != second && first == first || writes() != from {
        crate::reactive::warn(alloc::format!(
            "what's given to `{what}` says something else each time it's asked, or changes something. How often that is depends on how many frames there are, so the motion would too. Have it go by what it's given alone."
        ))
    }
    second
}
impl PartialEq for Motion {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0) || self.1.is_some() && self.1 == o.1
    }
}
impl core::fmt::Debug for Motion {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.debug_tuple("Motion").field(&self.1).finish()
    }
}
impl From<Num> for Motion {
    fn from(ms: Num) -> Self {
        Motion(
            over(ms, |t| 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)).0,
            Some((0, ms.0, 0.0)),
        )
    }
}
impl From<i32> for Motion {
    fn from(ms: i32) -> Self {
        Num::from(ms).into()
    }
}
impl From<f32> for Motion {
    fn from(ms: f32) -> Self {
        Num(ms).into()
    }
}
impl From<f64> for Motion {
    fn from(ms: f64) -> Self {
        Num::from(ms).into()
    }
}
macro_rules! signals { ($($t:ty),*) => { $(impl From<$t> for Signal<Motion> { fn from(ms: $t) -> Self { Signal::new(ms.into()) } }
    impl From<Signal<$t>> for Signal<Motion> { fn from(ms: Signal<$t>) -> Self { Signal::derive(move || ms.get().into()) } })* }; }
signals!(Num, i32, f32, f64);
/// How to move: the same always, or up to a signal. Fixed ones take no place in the graph.
#[derive(Clone)]
pub enum How {
    Always(Motion),
    By(Signal<Motion>),
}
impl How {
    fn now(&self) -> Motion {
        match self {
            How::Always(m) => m.clone(),
            How::By(s) => (*s.peek()).clone(),
        }
    }
}
impl From<Motion> for How {
    fn from(m: Motion) -> Self {
        How::Always(m)
    }
}
impl<T> From<Signal<T>> for How
where
    Signal<T>: Into<Signal<Motion>>,
{
    fn from(m: Signal<T>) -> Self {
        How::By(m.into())
    }
}
macro_rules! hows { ($($t:ty),*) => { $(impl From<$t> for How { fn from(ms: $t) -> Self { How::Always(ms.into()) } })* }; }
hows!(Num, i32, f32, f64);

/// Takes `ms`, along a curve of your own: `over(300, |t| t * t)`. The curve is given how much of the time has gone and
/// says how much of the way that is, both from 0 to 1.
pub fn over(ms: impl Into<Num>, curve: impl Fn(f32) -> f32 + 'static) -> Motion {
    let ms = ms.into().0;
    Motion::new(move |now| {
        let now = now as f32;
        (now < ms).then(|| curve(now / ms))
    })
}

/// Is there straight away, as for what's under a finger: `ease(x, if held { at_once() } else { spring(300, 0) })`.
pub fn at_once() -> Motion {
    Motion(Rc::new(|_| None), Some((2, 0.0, 0.0)))
}

/// Goes the whole way every `ms`, and then starts over, for as long as it's on screen: `ease_from(0.0, 1.0, turning(900))` is how far round
/// it is. For two speeds use two of these.
pub fn turning(ms: impl Into<Num>) -> Motion {
    let ms = ms.into().0.max(1.0);
    let round = move |now: f64| {
        let turns = now / ms as f64;
        Some((turns - libm::floor(turns)) as f32)
    };
    Motion(Rc::new(round), Some((3, ms, 0.0)))
}

/// A spring that takes about `ms` to arrive. `bounce` is how much it overshoots: 0 for not at all, up to 1.
pub fn spring(ms: impl Into<Num>, bounce: impl Into<Num>) -> Motion {
    let (ms, bounce) = (ms.into().0, bounce.into().0.clamp(0.0, 0.95));
    let (rate, damping) = (core::f32::consts::TAU / ms.max(1.0), 1.0 - bounce);
    let swing = libm::sqrtf(1.0 - damping * damping);
    Motion(
        Rc::new(move |now| {
            let t = now as f32 * rate;
            let fade = libm::expf(-damping * t);
            // The most it can still be off by. Less than a two-thousandth of the way isn't seen.
            let (left, most) = if swing < 1e-3 {
                let v = (1.0 + t) * fade;
                (v, v)
            } else {
                (
                    fade * (libm::cosf(swing * t) + damping / swing * libm::sinf(swing * t)),
                    fade / swing,
                )
            };
            (ms > 0.0 && most > 5e-4).then_some(1.0 - left)
        }),
        Some((1, ms, bounce)),
    )
}

/// Settles without a bounce in about `ms`, but sets off as fast as something was thrown: `speed` is how much of the way it would
/// go in a second. Below 0 it's thrown the other way, and turns round first.
pub fn thrown(ms: impl Into<Num>, speed: impl Into<Num>) -> Motion {
    let (ms, speed) = (ms.into().0.max(1.0), speed.into().0);
    // Stiffer if it's so fast that it would swing past.
    let rate = (core::f32::consts::TAU / ms).max(speed / 1000.0);
    Motion(
        Rc::new(move |now| {
            let now = now as f32;
            let left = (1.0 + (rate - speed / 1000.0) * now) * libm::expf(-rate * now);
            (rate * now < 1.0 || left.abs() > 5e-4).then_some(1.0 - left)
        }),
        Some((4, ms, speed)),
    )
}

/// Follows `target`. `motion` says how: milliseconds, a `spring`, or anything else a `Motion` can be. A change midway
/// carries on from where it is, and as fast as it was going.
pub fn ease<T: Ease>(target: Signal<T>, motion: impl Into<How>) -> Signal<T::To> {
    follow(None, move || target.it().aim(), motion.into())
}

/// Like `ease`, but starts at `from`, for things that animate in as they appear: once what's built along with it is in view.
pub fn ease_from<T: Lerp>(from: impl Into<Signal<T>>, target: Signal<T>, motion: impl Into<How>) -> Signal<T> {
    let from = (*from.into().peek()).clone();
    follow(Some((from, start(None))), move || target.get(), motion.into())
}

/// How long an ease that follows something moving keeps to one way before it takes another, in ms. Each is adjusted until then.
const LEG: f64 = 16.0;
/// A way being gone: where to, since when, and how.
struct Leg<T> {
    to: T,
    since: f64,
    motion: Motion,
}

fn follow<T: Lerp>(from: Option<(T, Signal<Option<f64>>)>, target: impl Fn() -> T + 'static, motion: How) -> Signal<T> {
    // Where it set off from, and the ways it's going. After a change midway the old one goes on underneath as the new
    // one takes over, so there's no jolt.
    let state: RefCell<Option<(T, Vec<Leg<T>>)>> = RefCell::new(None);
    Signal::named("ease", move || {
        let (to, clock) = (target(), clocks());
        let mut state = state.borrow_mut();
        if Live::reduced_motion() {
            *state = Some((to.clone(), Vec::new()));
            return to;
        }
        let (from, legs) = match (&mut *state, &from) {
            (Some(s), _) => s,
            // In a row that's only made ready it has yet to come from anywhere. What time it is may not be asked before this, or the row
            // would be out of date as soon as that goes on.
            (None, None) if is_early() || spoil_from_outside() => return to,
            (s, None) => s.insert((to.clone(), Vec::new())),
            (s, Some((from, start))) => {
                let Some(since) = start.get() else { return from.clone() };
                let first = Leg {
                    to: to.clone(),
                    since,
                    motion: motion.now(),
                };
                s.insert((from.clone(), alloc::vec![first]))
            }
        };
        let now = *clock.now.peek();
        let go = |v: &T, l: &Leg<T>| l.motion.at(now - l.since).map(|t| v.lerp(&l.to, t));
        // What came before a way that has ended no longer matters.
        let forget = |from: &mut T, legs: &mut Vec<Leg<T>>| {
            if let Some(i) = legs.iter().rposition(|l| go(&l.to, l).is_none()) {
                *from = legs[i].to.clone();
                legs.drain(..=i);
            }
        };
        forget(from, legs);
        // One that never got going leaves nothing behind.
        if *legs.last().map_or(&*from, |l| &l.to) != to && legs.last().is_some_and(|l| l.since == now) {
            legs.pop();
        }
        if clock.ticking.get()
            && let Some(l) = legs.last_mut().filter(|l| now < l.since + LEG)
        {
            l.to = to.clone()
        }
        if *legs.last().map_or(&*from, |l| &l.to) != to {
            // Nor, by much, does the oldest of many. That's settled as another begins, not whenever someone looks.
            if legs.len() == 6
                && let Some(v) = go(from, &legs.remove(0))
            {
                *from = v
            }
            legs.push(Leg {
                to: to.clone(),
                since: now,
                motion: motion.now(),
            });
            forget(from, legs)
        }
        if !legs.is_empty() {
            clock.now.it();
        }
        legs.iter()
            .fold(from.clone(), |v, l| go(&v, l).unwrap_or_else(|| l.to.clone()))
    })
    .eases()
}
