//! Tree transitions: getting from how part of the interface looked to how it looks now.
//!
//! What's gone is really gone, along with its state and effects. What's left of it is the list of what it last drew, which costs
//! nothing to keep and is still sharp at any size. While drawing, elements that say something about this (`enter`, `leave`,
//! `shared`, or a `<transition>`) leave a `Mark`. Comparing those with the last frame's says what came, went and turned into
//! something else. That's then kept by the elements themselves until it's over, so any number go on at once, and nothing around them
//! has to wait.
use crate::{
    Str,
    animate::{Lerp, Motion, clocks, steady},
    element::*,
    layout::val,
    paint::*,
    reactive::*,
    theme::Motions,
    window::Live,
};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
    vec::Vec,
};
use core::{
    any::Any,
    cell::{Cell, RefCell},
    cmp::Reverse,
    ops::Range,
};

/// How something is shown, compared to how it is: `Pose::new().fade(t).scale(0.9 + 0.1 * t)`.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct Pose {
    pub opacity: f32,
    /// In units, and in parts of its own size.
    pub shift: (f32, f32),
    pub slide: (f32, f32),
    pub scale: (f32, f32),
    /// In turns, clockwise. `tilt` is away from the viewer, around the middle: its right side, and its top.
    pub turn: f32,
    pub tilt: (f32, f32),
    /// What it grows and turns around, in parts of its size.
    pub origin: (f32, f32),
    pub blur: f32,
    /// Whether what leaves goes over what comes.
    pub over: bool,
}
impl Default for Pose {
    fn default() -> Self {
        Pose {
            opacity: 1.0,
            shift: (0.0, 0.0),
            slide: (0.0, 0.0),
            scale: (1.0, 1.0),
            turn: 0.0,
            tilt: (0.0, 0.0),
            origin: (0.5, 0.5),
            blur: 0.0,
            over: false,
        }
    }
}
impl Pose {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn fade(self, opacity: impl Into<Num>) -> Self {
        Pose {
            opacity: opacity.into().0,
            ..self
        }
    }
    pub fn shift(self, x: impl Into<Num>, y: impl Into<Num>) -> Self {
        Pose {
            shift: (x.into().0, y.into().0),
            ..self
        }
    }
    /// By parts of its own size: `slide(1, 0)` is right next to where it was.
    pub fn slide(self, x: impl Into<Num>, y: impl Into<Num>) -> Self {
        Pose {
            slide: (x.into().0, y.into().0),
            ..self
        }
    }
    pub fn scale(self, by: impl Into<Num>) -> Self {
        let by = by.into().0;
        Pose {
            scale: (by, by),
            ..self
        }
    }
    pub fn stretch(self, x: impl Into<Num>, y: impl Into<Num>) -> Self {
        Pose {
            scale: (x.into().0, y.into().0),
            ..self
        }
    }
    pub fn turn(self, turns: impl Into<Num>) -> Self {
        Pose {
            turn: turns.into().0,
            ..self
        }
    }
    pub fn tilt(self, x: impl Into<Num>, y: impl Into<Num>) -> Self {
        Pose {
            tilt: (x.into().0, y.into().0),
            ..self
        }
    }
    pub fn origin(self, x: impl Into<Num>, y: impl Into<Num>) -> Self {
        Pose {
            origin: (x.into().0, y.into().0),
            ..self
        }
    }
    pub fn blur(self, by: impl Into<Num>) -> Self {
        Pose {
            blur: by.into().0,
            ..self
        }
    }
    pub fn over(self) -> Self {
        Pose { over: true, ..self }
    }
}
impl Lerp for Pose {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        let m2 = |a: (f32, f32), b: (f32, f32)| (m(a.0, b.0), m(a.1, b.1));
        Pose {
            opacity: m(self.opacity, to.opacity),
            shift: m2(self.shift, to.shift),
            slide: m2(self.slide, to.slide),
            scale: m2(self.scale, to.scale),
            turn: m(self.turn, to.turn),
            tilt: m2(self.tilt, to.tilt),
            origin: m2(self.origin, to.origin),
            blur: m(self.blur, to.blur),
            over: to.over,
        }
    }
}

/// Where a posed picture goes: `m` turns and scales, `to` moves, and `far` is how much further away it gets. All in units, from the
/// window's corner.
#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub struct Form {
    pub m: [f32; 4],
    pub to: [f32; 2],
    pub far: [f32; 2],
    /** Adds up with what's there, rather than covering it. */
    pub adds: bool,
}
impl Form {
    pub(crate) fn new(p: &Pose, r: Rect) -> Self {
        let o = (r.x + r.w * p.origin.0, r.y + r.h * p.origin.1);
        let by = (p.shift.0 + p.slide.0 * r.w, p.shift.1 + p.slide.1 * r.h);
        let turn = |t: f32| libm::sincosf(t * core::f32::consts::TAU);
        let ((s, c), (sa, ca), (sb, cb)) = (turn(p.turn), turn(p.tilt.0), turn(p.tilt.1));
        // Turned flat first, then around the upright axis, then the level one.
        let (x, y) = ([c * p.scale.0, -s * p.scale.1], [s * p.scale.0, c * p.scale.1]);
        let row = |a: f32, b: f32| [x[0] * a + y[0] * b, x[1] * a + y[1] * b];
        let (mx, my, mz) = (row(ca, 0.0), row(sa * sb, cb), row(-sa * cb, sb));
        // As if seen from a few times its size away.
        let d = r.w.max(r.h).max(0.25) * 2.5;
        let far = [-mz[0] / d, -mz[1] / d];
        // For points from the window's corner, rather than what it turns around.
        let w = 1.0 - (far[0] * o.0 + far[1] * o.1);
        let at = (o.0 + by.0, o.1 + by.1);
        let m = [
            mx[0] + at.0 * far[0],
            mx[1] + at.0 * far[1],
            my[0] + at.1 * far[0],
            my[1] + at.1 * far[1],
        ];
        let to = [
            at.0 * w - (mx[0] * o.0 + mx[1] * o.1),
            at.1 * w - (my[0] * o.0 + my[1] * o.1),
        ];
        Form {
            m: m.map(|v| v / w),
            to: to.map(|v| v / w),
            far: far.map(|v| v / w),
            adds: false,
        }
    }
    /// The same, for what's a bit further along to begin with and is to end up as much further.
    pub(crate) fn along(self, dx: f32, dy: f32) -> Self {
        let f = self;
        let from = [f.m[0] * dx + f.m[1] * dy, f.m[2] * dx + f.m[3] * dy];
        let k = 1.0 - (f.far[0] * dx + f.far[1] * dy);
        let m = [
            f.m[0] + dx * f.far[0],
            f.m[1] + dx * f.far[1],
            f.m[2] + dy * f.far[0],
            f.m[3] + dy * f.far[1],
        ];
        Form {
            m: m.map(|v| v / k),
            to: [f.to[0] - from[0] + dx * k, f.to[1] - from[1] + dy * k].map(|v| v / k),
            far: f.far.map(|v| v / k),
            ..f
        }
    }
    /// The same in pixels that are this much smaller. It moves by whole ones where that's all there is to it, or letters would blur.
    pub(crate) fn scaled(self, by: f32) -> Self {
        let still = self.m == STILL.m && self.far == [0.0; 2];
        Form {
            to: self.to.map(|v| if still { libm::roundf(v * by) } else { v * by }),
            far: self.far.map(|v| v / by),
            ..self
        }
    }
    /// What takes everything back to where it was, unless it's seen from its edge.
    pub(crate) fn undo(&self) -> Option<Self> {
        let ([a, b, d, e], [c, f], [g, h]) = (self.m, self.to, self.far);
        // Of three by three, whose last is 1.
        let last = a * e - b * d;
        if last.abs() < 1e-4 {
            return None;
        }
        let m = [e - f * h, c * h - b, f * g - d, a - c * g].map(|v| v / last);
        Some(Form {
            m,
            to: [(b * f - c * e) / last, (c * d - a * f) / last],
            far: [(d * h - e * g) / last, (b * g - a * h) / last],
            adds: false,
        })
    }
    /// This, and then another.
    pub(crate) fn then(&self, o: &Self) -> Self {
        let rows = |f: &Self| {
            [
                [f.m[0], f.m[1], f.to[0]],
                [f.m[2], f.m[3], f.to[1]],
                [f.far[0], f.far[1], 1.0],
            ]
        };
        let (l, r) = (rows(o), rows(self));
        let at = |i: usize, j: usize| l[i][0] * r[0][j] + l[i][1] * r[1][j] + l[i][2] * r[2][j];
        let k = at(2, 2);
        Form {
            m: [at(0, 0) / k, at(0, 1) / k, at(1, 0) / k, at(1, 1) / k],
            to: [at(0, 2) / k, at(1, 2) / k],
            far: [at(2, 0) / k, at(2, 1) / k],
            adds: false,
        }
    }
    pub fn bounds(&self, r: Rect) -> Rect {
        let at = |x: f32, y: f32| {
            let w = (1.0 + self.far[0] * x + self.far[1] * y).max(0.05);
            (
                (self.m[0] * x + self.m[1] * y + self.to[0]) / w,
                (self.m[2] * x + self.m[3] * y + self.to[1]) / w,
            )
        };
        let all = [
            at(r.x, r.y),
            at(r.right(), r.y),
            at(r.x, r.bottom()),
            at(r.right(), r.bottom()),
        ];
        let (x, y) = (
            all.iter().map(|p| p.0).fold(f32::MAX, f32::min),
            all.iter().map(|p| p.1).fold(f32::MAX, f32::min),
        );
        Rect::new(
            x,
            y,
            all.iter().map(|p| p.0).fold(f32::MIN, f32::max) - x,
            all.iter().map(|p| p.1).fold(f32::MIN, f32::max) - y,
        )
    }
}

/// How something comes or goes: how it's posed when it's `t` of the way here. 1 is as it is, and 0 is away.
#[derive(Clone)]
pub struct Way(Rc<dyn Fn(Num) -> Pose>);
impl Way {
    fn at(&self, t: f32) -> Pose {
        steady("enter` or `leave", || (self.0)(Num(t)))
    }
}
/// Says what the closure is given.
#[doc(hidden)]
pub fn way(f: impl Fn(Num) -> Pose + 'static) -> Way {
    let here = as_written_here();
    Way(Rc::new(move |t| here(&|| f(t))))
}
impl<F: Fn(Num) -> Pose + 'static> From<F> for Way {
    fn from(f: F) -> Self {
        way(f)
    }
}

/// A box in the window, in units.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Lerp for Area {
    fn lerp(&self, o: &Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Area {
            x: m(self.x, o.x),
            y: m(self.y, o.y),
            w: m(self.w, o.w).max(0.0),
            h: m(self.h, o.h).max(0.0),
        }
    }
}
impl Area {
    /// This much of the way to another. It may go past it.
    pub fn to(self, to: Area, t: impl Into<Num>) -> Self {
        self.lerp(&to, t.into().0)
    }
    pub fn shift(self, x: impl Into<Num>, y: impl Into<Num>) -> Self {
        Area {
            x: self.x + x.into().0,
            y: self.y + y.into().0,
            ..self
        }
    }
    /// Bigger or smaller around its middle.
    pub fn scale(self, by: impl Into<Num>) -> Self {
        let by = by.into().0;
        Area {
            x: self.x + self.w * (1.0 - by) / 2.0,
            y: self.y + self.h * (1.0 - by) / 2.0,
            w: self.w * by,
            h: self.h * by,
        }
    }
    fn of(r: Rect) -> Self {
        Area {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        }
    }
    fn rect(self) -> Rect {
        Rect::new(self.x, self.y, self.w, self.h)
    }
}
type Path = Rc<dyn Fn(Area, Area, Num) -> Area>;
/// The way something `shared` takes from one place to the other.
#[derive(Clone)]
pub struct Flight(Path);
#[doc(hidden)]
pub fn flight(f: impl Fn(Area, Area, Num) -> Area + 'static) -> Flight {
    let here = as_written_here();
    Flight(Rc::new(move |from, to, t| here(&|| f(from, to, t))))
}
impl<F: Fn(Area, Area, Num) -> Area + 'static> From<F> for Flight {
    fn from(f: F) -> Self {
        flight(f)
    }
}
/// In a curve, as things that are thrown do. `flight={arc}`
pub fn arc(from: Area, to: Area, t: Num) -> Area {
    let t = t.0;
    let straight = from.lerp(&to, t);
    let (dx, dy) = (
        to.x + to.w / 2.0 - from.x - from.w / 2.0,
        to.y + to.h / 2.0 - from.y - from.h / 2.0,
    );
    let t = t.clamp(0.0, 1.0);
    straight.shift(
        dy * 0.25 * 4.0 * t * (1.0 - t) * dx.signum() * dy.signum(),
        -dx.abs() * 0.2 * 4.0 * t * (1.0 - t),
    )
}

/// What a transition goes by, which begins whenever it's another.
#[derive(Clone)]
pub struct Is(Rc<dyn Same>);
trait Same {
    fn is(&self, o: &dyn Same) -> bool;
    fn any(&self) -> &dyn Any;
}
impl<T: PartialEq + 'static> Same for T {
    fn is(&self, o: &dyn Same) -> bool {
        o.any().downcast_ref::<T>().is_some_and(|o| self == o)
    }
    fn any(&self) -> &dyn Any {
        self
    }
}
impl<T: PartialEq + 'static> From<T> for Is {
    fn from(v: T) -> Self {
        Is(Rc::new(v))
    }
}
impl Is {
    fn same(&self, o: &Is) -> bool {
        self.0.is(&*o.0)
    }
}

/// What takes something the whole way: time, or a signal of the app's, which can take as long as it likes.
#[derive(Clone)]
enum Run {
    Since(f64, Motion),
    /** Since it was first in view. */
    Seen(Signal<Option<f64>>, Motion),
    By(Val<Num>, /** Until it's called off. */ Rc<Cell<bool>>),
}
/// Only asks for more frames while there's more to come.
fn since(at: f64, m: &Motion) -> Option<f32> {
    let t = m.at(*clocks().now.peek() - at);
    if t.is_some() {
        clocks().now.it();
    }
    t
}
impl Run {
    /// How far it is, or `None` once it's there.
    fn t(&self) -> Option<f32> {
        match self {
            Run::Since(..) | Run::Seen(..) if Live::reduced_motion() => None,
            Run::Since(at, m) => since(*at, m),
            Run::Seen(at, m) => at.get().map_or(Some(0.0), |at| since(at, m)),
            Run::By(t, on) => {
                let t = t.get().0;
                if t >= 1.0 {
                    on.set(false)
                }
                on.get().then_some(t)
            }
        }
    }
}

/// Where something was, or where it's still going, as it may never have got there.
#[derive(Clone)]
struct Whence {
    rect: Rect,
    moving: Option<Rc<Course>>,
}
struct Course {
    from: Whence,
    to: Rect,
    run: Run,
    path: Option<Path>,
}
impl Whence {
    fn at(&self) -> Rect {
        let Some(m) = &self.moving else { return self.rect };
        match m.run.t() {
            Some(t) => between(m.from.at(), m.to, t, &m.path),
            None => {
                if matches!(m.run, Run::By(..)) {
                    self.rect
                } else {
                    m.to
                }
            }
        }
    }
    fn depth(&self) -> usize {
        self.moving.as_ref().map_or(0, |m| 1 + m.from.depth())
    }
}
fn between(a: Rect, b: Rect, t: f32, path: &Option<Path>) -> Rect {
    if let Some(p) = path {
        return steady("flight", || p(Area::of(a), Area::of(b), Num(t))).rect();
    }
    let m = |a: f32, b: f32| a + (b - a) * t;
    Rect::new(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w).max(0.0), m(a.h, b.h).max(0.0))
}

/// What something last drew.
#[derive(Clone)]
pub(crate) struct Picture {
    cmds: Rc<[Rc<Cmd>]>,
    /** What it was all cut down to by what it was in. */
    clip: Clip,
    rect: Rect,
    r: f32,
    text: bool,
    clips: bool,
}
/// `apart` is whether it comes from something else, and so may go past the edges of what it's in on its way.
struct Fly {
    from: Picture,
    whence: Whence,
    run: Run,
    path: Option<Path>,
    apart: bool,
}
struct Swap {
    old: Picture,
    run: Run,
    was: Is,
}
struct Ghost {
    picture: Picture,
    leave: Way,
    known: Rc<Known>,
    run: Run,
    /** Where what it's in was when it first drew this. */
    at: Option<(f64, f64)>,
}
/// What's going on with an element.
#[derive(Default)]
pub struct Acts {
    enter: Option<Run>,
    fly: Option<Fly>,
    swap: Option<Swap>,
    ghosts: Vec<Ghost>,
}

/// What an element that takes part looked like in a frame, and which of what that drew is its.
pub(crate) struct Mark {
    el: Rc<El>,
    field: u32,
    name: Option<Str>,
    at: Range<usize>,
    clip: Clip,
    rect: Rect,
    /** What it scrolls along with, which `rect` leaves out. */
    ride: Option<Rc<Ride>>,
    r: f32,
    clips: bool,
    /// Only while it moves: where from and to. And whether `at` is still among what goes over the rest.
    moving: Option<Rc<Course>>,
    over: bool,
    /// What a transition that's up to a signal came from.
    from: Option<Is>,
    /// How it goes, with what that depends on and all that it's in. It may be asked once those are gone.
    leave: Option<(Way, Rc<Known>, Vec<Weak<El>>)>,
    motion: Option<Motion>,
    is: Option<Is>,
}
impl Mark {
    /// What it says of where things are, with what `nth` counts each command as.
    #[cfg(all(feature = "headless", debug_assertions))]
    pub(crate) fn told(&self, nth: impl Fn(usize) -> usize) -> (u32, u32, Range<usize>, Rect, Rect, bool) {
        (
            self.el.id,
            self.field,
            nth(self.at.start)..nth(self.at.end),
            self.clip.rect,
            self.rect,
            self.over,
        )
    }
    fn is_in(&self, o: &Mark) -> bool {
        o.at.start <= self.at.start && self.at.end <= o.at.end
    }
}

/// What goes on over everything else, as what it was in is gone too.
#[derive(Default)]
pub(crate) struct Tags {
    over: RefCell<Vec<Ghost>>,
    begun: Cell<bool>,
    /** Whether anything was going on as of the last walk, or has begun since. */
    busy: Cell<bool>,
    /** Whether the walk that's on has come across any of that. */
    acts: Cell<bool>,
    ids: Cell<u32>,
}
/// The transition this is in, or 0, and what that can draw on.
#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub id: u32,
    pub clip: Clip,
}

/// Set in the names of what's drawn by nothing that's still there.
const SPARE: u32 = 1 << 29;

impl El {
    pub(crate) fn takes_part(&self) -> bool {
        let s = &self.style;
        s.enter().is_some() || s.leave().is_some() || s.shared().is_some() || s.on().is_some()
    }
    /// Whether moving it changes nothing but where it's drawn itself: there's nothing in it, and nothing going on. What isn't drawn
    /// has nobody else to ask where it is, so that's part of the walk.
    pub(crate) fn is_loose(self: &Rc<Self>) -> bool {
        let s = &self.style;
        (s.dx().is_some() || s.dy().is_some())
            && self.draws()
            && s.pose().is_none()
            && s.blur().is_none()
            && !self.takes_part()
            && !self.has_acts()
            && self.scroll.is_none()
            && !self.is_covered()
            && self.children().0.is_empty()
    }
    pub(crate) fn has_acts(&self) -> bool {
        self.acts.borrow().is_some()
    }
    /// Whether it's still part of the interface, rather than gone or put away.
    pub(crate) fn is_here(self: &Rc<Self>) -> bool {
        self.is_kept_up()
            && core::iter::successors(Some(self.clone()), |e| e.parent.upgrade()).all(|e| {
                e.parent
                    .upgrade()
                    .is_none_or(|p| !p.is_hidden() || p.cover().is_some_and(|c| Rc::ptr_eq(&c, &e)))
            })
    }
    /// Has whatever it's in work out what's in there by now, from the outside in, so that it's gone if it should be.
    pub(crate) fn look_for(self: &Rc<Self>) {
        fn is_there(e: &Rc<El>) -> bool {
            let there = e.parent.upgrade().is_none_or(|p| is_there(&p)) && e.scope.is_live();
            if there {
                untrack(|| e.children());
            }
            there
        }
        if let Some(p) = self.parent.upgrade() {
            is_there(&p);
        }
    }
    /// Whether it exists and isn't put away, even if something shows instead of it.
    pub(crate) fn is_kept_up(self: &Rc<Self>) -> bool {
        self.scope.is_live()
            && !core::iter::successors(Some(self.clone()), |e| e.parent.upgrade()).any(|e| e.away.get())
    }
    fn act(&self, f: impl FnOnce(&mut Acts)) {
        f(self.acts.borrow_mut().get_or_insert_default())
    }
}

/// What's different from the last frame, and has been `since`. If anything has to move for that, it's drawn again.
pub(crate) fn compare(last: &Frame, next: &Laid, since: Option<f64>) -> bool {
    let (shown, last) = (last, &last.laid);
    let clocks = clocks();
    let tags = &clocks.tags;
    let marks = &next.marks;
    if !tags.begun.replace(true) {
        for m in marks {
            m.el.met.set(true)
        }
        return false;
    }
    if last.marks.is_empty() && marks.is_empty() {
        return false;
    }
    let now = since.unwrap_or(*clocks.now.peek());
    let at: BTreeMap<u32, &Rc<Mark>> = marks.iter().map(|m| (m.el.id, m)).collect();
    let before: BTreeMap<u32, &Rc<Mark>> = last.marks.iter().map(|m| (m.el.id, m)).collect();
    let usual = |el: &El| Scope::run(el.scope, ctx::<Motions>).peek().smooth.clone();
    // Its own way to move, or that of the transition it's in, or the usual one.
    let time = |m: &Mark| {
        let around = at.get(&m.field);
        let own = m.motion.clone().or_else(|| around?.motion.clone());
        Run::Since(
            now,
            own.unwrap_or_else(|| {
                if m.el.scope.is_live() {
                    usual(&m.el)
                } else {
                    m.leave
                        .iter()
                        .flat_map(|l| &l.2)
                        .filter_map(Weak::upgrade)
                        .find(|e| e.scope.is_live())
                        .map_or_else(|| Motions::default().smooth, |e| usual(&e))
                }
            }),
        )
    };
    // On screen, as scrolling isn't what any of this is about, and it may have since.
    let was_at = |m: &Mark| {
        let by = m.ride.as_ref().map_or((0.0, 0.0), |r| shown.by(r));
        m.rect.at(by.0 as f32, by.1 as f32)
    };
    let is_at = |m: &Mark| {
        let by = m.ride.as_ref().map_or((0.0, 0.0), |r| r.by());
        m.rect.at(by.0 as f32, by.1 as f32)
    };
    let mut moves = false;
    // Those that changed as a whole, and what takes them there: nothing, if it was called off.
    let mut turned: BTreeMap<u32, Option<Run>> = BTreeMap::new();
    for m in marks {
        let (Some(is), Some(was)) = (&m.is, before.get(&m.el.id).and_then(|b| b.is.as_ref())) else {
            continue;
        };
        if is.same(was) {
            continue;
        }
        if let Some(Swap {
            run: Run::By(_, on), ..
        }) = m.el.acts.borrow().as_ref().and_then(|a| a.swap.as_ref())
        {
            on.set(false)
        }
        let back = before[&m.el.id].from.as_ref().is_some_and(|f| f.same(is));
        let run = match m.el.style.t() {
            Some(v) if v.get().0 < 1.0 => Run::By(v.clone(), Rc::new(Cell::new(true))),
            _ => time(m),
        };
        turned.insert(m.el.id, (!back).then_some(run));
        moves = true;
    }
    let gone = |m: &Mark| !m.el.is_here();
    // What could turn into something else: whatever has gone, or is in something that's another now.
    let names: BTreeMap<(u32, &Str), &Rc<Mark>> = last
        .marks
        .iter()
        .filter(|m| gone(m) || turned.contains_key(&m.field))
        .filter_map(|m| Some(((m.field, m.name.as_ref()?), m)))
        .collect();
    // What's drawn on its own from here on, so not as part of what it was in.
    let mut apart: BTreeSet<u32> = BTreeSet::new();
    let mut flown: BTreeSet<u32> = BTreeSet::new();
    let picture = |m: &Mark, but: &BTreeSet<u32>| {
        let but: Vec<&Range<usize>> = last
            .marks
            .iter()
            .filter(|i| i.el.id != m.el.id && but.contains(&i.el.id) && i.is_in(m))
            .map(|i| &i.at)
            .collect();
        let cmds = shown
            .part(m.at.clone())
            .enumerate()
            .filter(|(i, _)| !but.iter().any(|r| r.contains(&(i + m.at.start))))
            .map(|(_, c)| {
                let id = tags.ids.get();
                tags.ids.set((id + 1) % (1 << 22));
                Rc::new(Cmd {
                    id: SPARE | id,
                    ..c.into_owned()
                })
            })
            .collect();
        Picture {
            cmds,
            clip: m.ride.as_ref().map_or(m.clip, |r| r.clip(&m.clip, |r| shown.own(r))),
            rect: was_at(m),
            r: m.r,
            text: matches!(m.el.kind, Kind::Text | Kind::Icon),
            clips: m.clips,
        }
    };
    let mut flights = Vec::new();
    for m in marks {
        let new = !m.el.met.replace(true);
        let run = match turned.get(&m.field) {
            Some(None) => continue,
            Some(Some(r)) => Some(r),
            None => None,
        };
        if let Some(was) = m
            .name
            .as_ref()
            .and_then(|n| names.get(&(m.field, n)))
            .filter(|_| new || run.is_some())
        {
            apart.insert(was.el.id);
            flown.insert(was.el.id);
            let mut whence = Whence {
                rect: was_at(was),
                moving: was.moving.clone(),
            };
            if whence.depth() > 3 {
                whence.moving = None
            }
            let same = was.el.id == m.el.id;
            if same && whence.moving.is_none() && whence.rect == is_at(m) && run.is_none() {
                continue;
            }
            flights.push((m, *was, whence, run.cloned().unwrap_or_else(|| time(m)), !same));
            moves = true;
        } else if new && m.is.is_none() && m.el.style.enter().is_some() {
            let run = run.cloned().unwrap_or_else(|| match time(m) {
                Run::Since(_, how) => {
                    let kids = alloc::vec![Child::El(m.el.clone())];
                    Run::Seen(m.el.scope.run(|| crate::animate::start(Some(kids))), how)
                }
                r => r,
            });
            m.el.act(|a| a.enter = Some(run));
            moves = true;
        }
    }
    for m in &last.marks {
        if m.leave.is_some() && m.is.is_none() && gone(m) && !matches!(turned.get(&m.field), Some(None)) {
            apart.insert(m.el.id);
        }
    }
    for (m, was, whence, run, other) in flights {
        let path = at.get(&m.field).and_then(|f| Some(f.el.style.flight()?.get().0));
        let fly = Fly {
            from: picture(was, &apart),
            whence,
            run,
            path,
            apart: other,
        };
        m.el.act(|a| {
            a.enter = None;
            a.fly = Some(fly)
        });
    }
    // Whatever is on something goes after it.
    let mut going: Vec<_> = last.marks.iter().filter(|m| m.leave.is_some()).collect();
    going.sort_by_key(|m| (m.at.start, Reverse(m.at.end)));
    for m in going {
        let Some((leave, known, around)) = m
            .leave
            .as_ref()
            .filter(|_| apart.contains(&m.el.id) && !flown.contains(&m.el.id))
        else {
            continue;
        };
        let run = turned.get(&m.field).cloned().flatten().unwrap_or_else(|| time(m));
        // It stays where it was in whatever is still there. What was on a layer stays above everything.
        let mut host = None;
        if !m.el.layer {
            for a in around {
                match a.upgrade() {
                    Some(a) if a.is_here() => {
                        host = Some(a);
                        break;
                    }
                    Some(a) if a.layer => break,
                    _ => {}
                }
            }
        }
        let ghost = Ghost {
            picture: picture(m, &apart),
            leave: leave.clone(),
            known: known.clone(),
            run,
            at: None,
        };
        match host {
            Some(h) => h.act(|a| a.ghosts.push(ghost)),
            None => tags.over.borrow_mut().push(ghost),
        }
        moves = true;
    }
    for (id, run) in &turned {
        let (m, was) = (at[id], before[id]);
        let swap = run.clone().map(|run| Swap {
            old: picture(was, &apart),
            run,
            was: was.is.clone().expect("only what was somewhere turns into something"),
        });
        m.el.act(|a| a.swap = swap);
    }
    if moves {
        tags.busy.set(true)
    }
    moves
}

/// Draws something posed: apart from the rest if it has to be, which goes where the pose says.
fn posed(id: u32, mut w: Walk, rect: Rect, pose: &Pose, draw: impl FnOnce(Walk)) {
    let from = w.out.cmds.len();
    let (dx, dy) = (
        (pose.shift.0 + pose.slide.0 * rect.w) as f64,
        (pose.shift.1 + pose.slide.1 * rect.h) as f64,
    );
    let opacity = pose.opacity.clamp(0.0, 1.0);
    if *pose
        == (Pose {
            opacity: pose.opacity,
            shift: pose.shift,
            slide: pose.slide,
            over: pose.over,
            origin: pose.origin,
            ..Pose::default()
        })
    {
        let moved = |w: Walk| {
            draw(Walk {
                x: w.x + dx,
                y: w.y + dy,
                drift: (w.drift.0 + dx, w.drift.1 + dy),
                ..w
            })
        };
        if opacity == 1.0 {
            return moved(w);
        }
        // Fades as one, unless it's a single thing anyway, or shows what's behind it, which it couldn't apart from that.
        w.out.cmds.push(end(id | 5 << 28, &w, rect, rect, opacity, Layer::Open));
        moved(Walk {
            opacity: 1.0,
            late: false,
            ..w.also()
        });
        let whole = w.opacity;
        let own = &mut w.out.cmds[from + 1..];
        if own.len() == 1 && own[0].items.len() == 1 || own.iter().any(|c| c.items.iter().any(|i| i.behind().is_some()))
        {
            let mut deep = 0;
            for c in own {
                if matches!(
                    c.layer.as_deref(),
                    Some(Layer::Close(_) | Layer::Pose(..) | Layer::Mask(_))
                ) {
                    deep -= 1
                }
                if deep == 0 {
                    Rc::make_mut(c).opacity *= opacity * whole
                }
                if c.layer.as_deref() == Some(&Layer::Open) {
                    deep += 1
                }
            }
            w.out.cmds.remove(from);
            shift(w.out, from, -1);
            return;
        }
        return close(id, w, from, STILL, opacity, 0.0);
    }
    formed(id, w, Form::new(pose, rect), opacity, pose.blur.max(0.0), draw)
}
/// Something was put in or taken out ahead of what these have drawn.
fn shift(out: &mut Draft, from: usize, by: isize) {
    for m in out.marks.iter_mut().rev() {
        if m.over {
            continue;
        }
        if m.at.start <= from {
            if m.at.start < from {
                break;
            }
            continue;
        }
        let at = m.at.start.saturating_add_signed(by)..m.at.end.saturating_add_signed(by);
        // Nothing else has them yet.
        if let Some(m) = Rc::get_mut(m) {
            m.at = at
        }
    }
}
pub(crate) const STILL: Form = Form {
    m: [1.0, 0.0, 0.0, 1.0],
    to: [0.0; 2],
    far: [0.0; 2],
    adds: false,
};
fn end(id: u32, w: &Walk, all: Rect, whole: Rect, opacity: f32, layer: Layer) -> Rc<Cmd> {
    Rc::new(Cmd {
        id,
        items: nothing(),
        x: all.x,
        y: all.y,
        clip: *w.clip,
        opacity: opacity * w.opacity,
        bounds: all,
        layer: Some(alloc::boxed::Box::new(layer)),
        whole: Some(whole),
        spread: 0.0,
    })
}

fn formed(id: u32, mut w: Walk, form: Form, opacity: f32, blur: f32, draw: impl FnOnce(Walk)) {
    let (from, hits) = (w.out.cmds.len(), w.out.hits.len());
    let screen = Rect::new(0.0, 0.0, Live::w(), Live::h());
    w.out
        .cmds
        .push(end(id | 5 << 28, &w, screen, screen, opacity, Layer::Open));
    // All of it, as what's cut off here may still show where it goes.
    draw(Walk {
        clip: &Clip {
            rect: screen,
            shape: screen,
            r: 0.0,
            smooth: 0.0,
        },
        opacity: 1.0,
        spread: 0.0,
        late: false,
        ..w.also()
    });
    // Pressed where it's drawn, as well as boxes can say.
    for h in w.out.hits.iter_mut().skip(hits) {
        // There are no sets where what's drawn is apart from the rest.
        if let Press::One(h) = h {
            h.put(|r| form.bounds(r), w.clip.rect)
        }
    }
    // What shows what's behind it has to be there itself. It may be larger or smaller, but not turned.
    let k = form.m[0];
    if blur == 0.0
        && form.far == [0.0; 2]
        && form.m[1..3] == [0.0; 2]
        && k == form.m[3]
        && k > 0.0
        && let Some(c) = w.out.cmds.get(from + 1)
        && c.layer.is_none()
        && c.items.iter().any(|i| i.behind().is_some())
        && c.items.iter().all(Item::spans)
    {
        let items = c.items.iter().map(|i| i.scaled(k)).collect();
        let glass = boxed(
            c.id,
            items,
            Rect::new(c.x * k + form.to[0], c.y * k + form.to[1], 0.0, 0.0),
            &w,
            c.opacity * opacity,
        );
        let edge = core::mem::replace(&mut w.out.cmds[from], Rc::new(glass));
        w.out.cmds[from + 1] = edge;
        if from + 2 == w.out.cmds.len() {
            w.out.cmds.truncate(from + 1);
            return;
        }
        return close(id, w, from + 1, form, opacity, blur);
    }
    close(id, w, from, form, opacity, blur)
}
/// Ends what was opened as the command at `from`, now that it's clear how large that is.
fn close(id: u32, w: Walk, from: usize, form: Form, opacity: f32, blur: f32) {
    let Some(all) = w.out.cmds[from + 1..].iter().map(|c| c.reach()).reduce(Rect::union) else {
        w.out.cmds.truncate(from);
        return;
    };
    let all = all.grow(blur * REACH);
    let whole = all.union(form.bounds(all).intersect(w.clip.rect));
    w.out.cmds[from] = end(id | 5 << 28, &w, all, whole, opacity, Layer::Open);
    w.out
        .cmds
        .push(end(id | 13 << 28, &w, all, whole, opacity, Layer::Pose(form, blur)));
}

/// What was drawn from `from` on, to do that again later with the corner at `rect`'s.
pub(crate) fn taken(w: &Walk, from: usize, clip: Clip, rect: Rect) -> Picture {
    Picture {
        cmds: w.out.cmds[from..].into(),
        clip,
        rect,
        r: 0.0,
        text: false,
        clips: false,
    }
}
pub(crate) fn redraw(p: &Picture, w: Walk, rect: Rect) {
    again(&p.cmds, p.clip, (rect.x - p.rect.x, rect.y - p.rect.y), w)
}
/// Whether anything is on its way somewhere. Then where things are on screen matters, not only where they are in what scrolls.
pub(crate) fn is_busy() -> bool {
    clocks().tags.busy.get()
}
/// A walk has been through everything.
pub(crate) fn walked(only_to_check: bool) {
    let tags = &clocks().tags;
    let busy = tags.acts.take() || !tags.over.borrow().is_empty();
    if !only_to_check {
        tags.busy.set(busy)
    }
}
/// Draws a picture again, moved.
fn again(p: &[Rc<Cmd>], was: Clip, (dx, dy): (f32, f32), w: Walk) {
    let mut deep = 0;
    for c in p {
        let mut c = Cmd::clone(c);
        if matches!(
            c.layer.as_deref(),
            Some(Layer::Close(_) | Layer::Pose(..) | Layer::Mask(_))
        ) {
            deep -= 1
        }
        (c.x, c.y) = (c.x + dx, c.y + dy);
        // Within something drawn apart, that's what fades and is cut off.
        if deep == 0 {
            c.opacity *= w.opacity
        }
        // Round corners of its own go along. Those of what it's in don't.
        if deep == 0 && (c.clip.r == 0.0 || (c.clip.shape, c.clip.r) == (was.shape, was.r)) {
            (c.clip.shape, c.clip.r, c.clip.smooth) = (w.clip.shape, w.clip.r, w.clip.smooth)
        } else {
            c.clip.shape = c.clip.shape.at(dx, dy)
        }
        // Nor does it stay cut off where that ended.
        let still = deep == 0 && c.clip.rect == was.rect;
        c.clip.rect = if still { w.clip.rect } else { c.clip.rect.at(dx, dy) };
        c.bounds = c.bounds.at(dx, dy).grow(w.spread);
        c.spread = w.spread;
        if deep == 0 {
            c.clip.rect = c.clip.rect.intersect(w.clip.rect)
        }
        // There may be more to see of it now than there was.
        if deep == 0 && c.layer.is_none() {
            c.bounds = crate::paint::extent(&c.items, c.x, c.y, w.spread, c.clip.rect)
                .map_or(Rect::new(c.x, c.y, 0.0, 0.0), |e| e.0)
        }
        c.whole = c.whole.map(|r| r.at(dx, dy));
        if let Some(Layer::Pose(f, _)) = c.layer.as_deref_mut() {
            *f = f.along(dx, dy)
        }
        if c.layer.as_deref() == Some(&Layer::Open) {
            deep += 1
        }
        // Everything between its two ends stays, or they'd no longer match.
        if deep > 0 || c.layer.is_some() || c.bounds.area() > 0.0 {
            w.out.cmds.push(Rc::new(c))
        }
    }
}

/// One fading into the other, without what's behind showing through halfway.
fn mix(id: u32, w: Walk, t: f32, old: impl FnOnce(Walk), new: impl FnOnce(Walk)) {
    let t = t.clamp(0.0, 1.0);
    formed(id, w, STILL, 1.0, 0.0, |mut w| {
        formed(id | 1 << 27, w.also(), STILL, 1.0 - t, 0.0, old);
        formed(id | 1 << 26, w, Form { adds: true, ..STILL }, t, 0.0, new)
    })
}
/// Whether two pictures are of the same things in the same places.
fn alike(a: &[Rc<Cmd>], b: &[Rc<Cmd>], (dx, dy): (f32, f32)) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            Rc::ptr_eq(&a.items, &b.items)
                && a.layer.is_none()
                && b.layer.is_none()
                && a.opacity == b.opacity
                && (a.x + dx - b.x).abs() < 0.0025
                && (a.y + dy - b.y).abs() < 0.0025
        })
}

/// Splits what an element drew into its own box, which can be any size, and the rest.
fn split(p: &Picture) -> (Option<&Cmd>, &[Rc<Cmd>]) {
    let own = p.cmds.first().filter(|c| {
        !p.text
            && c.layer.is_none()
            && (c.x - p.rect.x).abs() < 0.0025
            && (c.y - p.rect.y).abs() < 0.0025
            && c.items.iter().all(Item::spans)
    });
    (own.map(|c| &**c), &p.cmds[own.is_some() as usize..])
}

/// How wide a text comes out, whatever room it has.
fn wide(p: &Picture) -> Option<f32> {
    p.cmds.iter().flat_map(|c| c.items.iter()).find_map(|i| match i {
        Item::Text { text, .. } => Some(text.width()),
        _ => None,
    })
}

/// Something on its way from one place to another, at one box between them.
fn flown(id: u32, mut w: Walk, from: &Picture, to: &Picture, at: Rect, t: f32) {
    let far = t.clamp(0.0, 1.0);
    let ((a, a_rest), (b, b_rest)) = (split(from), split(to));
    let r = (from.r + (to.r - from.r) * far).min(at.w.min(at.h) / 2.0);
    let own = |p: &Picture, c: &Cmd| {
        c.items
            .iter()
            .map(|i| i.sized(at.w - p.rect.w, at.h - p.rect.h, r - p.r))
            .collect::<Items>()
    };
    // Boxes made of the same things turn into each other, so their corners and outlines are always right.
    let body = match (a, b) {
        (Some(a), Some(b)) => {
            Item::mixed(&own(from, a), &own(to, b), far).map(|i| (i, a.opacity + (b.opacity - a.opacity) * far))
        }
        _ => None,
    };
    // What's in a box that's another size on the way stays in it.
    let clips = from.clips || to.clips || a.is_some() || b.is_some();
    let clip = if clips {
        Clip {
            rect: w.clip.rect.intersect(at),
            shape: at,
            r,
            smooth: 0.0,
        }
    } else {
        *w.clip
    };
    let rest = |w: Walk, id: u32, p: &Picture, cmds: &[Rc<Cmd>]| {
        if cmds.is_empty() {
            return;
        }
        let mut k = if p.text {
            at.h / p.rect.h.max(0.25)
        } else {
            at.w / p.rect.w.max(0.25)
        };
        let mut across = k;
        // The same words in another style don't end up quite as wide, which would show as two of them.
        if p.text
            && let (Some(a), Some(b)) = (wide(from), wide(to))
        {
            let by = (a + (b - a) * t) / wide(p).unwrap_or(a).max(0.25);
            if (0.8..1.25).contains(&(by / k)) {
                across = by
            }
        }
        if (across - 1.0).abs() < 1e-4 && (k - 1.0).abs() < 0.02 {
            k = 1.0
        }
        let clip = if clips {
            Clip {
                rect: w.clip.rect.intersect(clip.rect),
                ..clip
            }
        } else {
            *w.clip
        };
        let w = Walk { clip: &clip, ..w };
        if (k - 1.0).abs() < 1e-4 && (across - 1.0).abs() < 1e-4 {
            again(cmds, p.clip, (at.x - p.rect.x, at.y - p.rect.y), w)
        } else if k > 0.0 {
            formed(
                id,
                w,
                Form {
                    m: [across, 0.0, 0.0, k],
                    to: [at.x - p.rect.x * across, at.y - p.rect.y * k],
                    ..STILL
                },
                1.0,
                0.0,
                |w| again(cmds, p.clip, (0.0, 0.0), w),
            )
        }
    };
    let whole = |w: Walk, id: u32, p: &Picture, c: Option<&Cmd>, cmds: &[Rc<Cmd>]| {
        if let Some(c) = c {
            let c = boxed(c.id, own(p, c), at, &w, c.opacity);
            w.out.cmds.push(Rc::new(c))
        }
        rest(w, id, p, cmds)
    };
    let same = alike(a_rest, b_rest, (to.rect.x - from.rect.x, to.rect.y - from.rect.y)) && from.rect.w == to.rect.w;
    if let Some((items, opacity)) = body {
        let c = boxed(id, items, at, &w, opacity);
        w.out.cmds.push(Rc::new(c))
    } else if a.is_some() || b.is_some() {
        return mix(
            id,
            w,
            t,
            |w| whole(w, id | 1 << 25, from, a, a_rest),
            |w| whole(w, id | 1 << 24, to, b, b_rest),
        );
    }
    if same {
        return rest(w, id | 1 << 24, to, b_rest);
    }
    mix(
        id,
        w.also(),
        t,
        |w| rest(w, id | 1 << 25, from, a_rest),
        |w| rest(w, id | 1 << 24, to, b_rest),
    )
}
fn boxed(id: u32, items: Items, at: Rect, w: &Walk, opacity: f32) -> Cmd {
    let bounds = items
        .iter()
        .map(Item::bounds)
        .reduce(Rect::union)
        .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
        .at(at.x, at.y)
        .grow(w.spread);
    let whole = items
        .iter()
        .find_map(Item::behind)
        .map(|(r, blur)| r.at(at.x, at.y).grow(blur.most() * REACH + 0.25));
    Cmd {
        id,
        items: Rc::new(items),
        x: at.x,
        y: at.y,
        clip: *w.clip,
        opacity: opacity * w.opacity,
        bounds: bounds.intersect(w.clip.rect),
        layer: None,
        whole,
        spread: w.spread,
    }
}

/// Draws an element with whatever is going on with it, and leaves a mark of how that looked.
pub(crate) fn play(el: &Rc<El>, mut w: Walk, size: (f32, f32)) {
    let s = &el.style;
    let rect = Rect::new(w.x as f32, w.y as f32, size.0, size.1);
    if w.quiet {
        el.met.set(true)
    }
    let clips = val(s.clip(), false) || el.scroll.is_some();
    let (pose, is) = (s.pose().map(Val::get), s.on().map(Val::get));
    let flies = el.acts.borrow_mut().as_mut().and_then(|a| {
        let t = a.fly.as_ref()?.run.t();
        if t.is_none() {
            a.fly = None
        }
        t
    });
    w.late &= flies.is_none() && !el.acts.borrow().as_ref().is_some_and(|a| a.swap.is_some());
    let enter = el
        .acts
        .borrow_mut()
        .as_mut()
        .and_then(|a| {
            let t = a.enter.as_ref()?.t();
            if t.is_none() {
                a.enter = None
            }
            t
        })
        .and_then(|t| Some(s.enter()?.get().at(t)));
    let all = |w: Walk| {
        // All that's posed is posed as one.
        let own = |w: Walk| match &pose {
            Some(p) => {
                let at = Rect::new(w.x as f32, w.y as f32, rect.w, rect.h);
                posed(el.id, w, at, p, |w| shown(el, w, size))
            }
            None => shown(el, w, size),
        };
        match &enter {
            Some(p) => posed(el.id | 1 << 27, w, rect, p, own),
            None => own(w),
        }
    };
    let (from, marked) = (w.out.cmds.len(), w.out.marks.len());
    let (clip, ride) = (*w.clip, w.ride.cloned());
    let mark = |out: &mut Draft, at: Range<usize>, rect: Rect, r: f32, field: u32, moving, over: bool| {
        if !el.takes_part() {
            return;
        }
        let leave = s.leave().filter(|_| is.is_none()).map(|l| {
            let way = l.get();
            let known = known({
                let way = way.clone();
                move || {
                    way.at(0.5);
                }
            });
            (
                way,
                Rc::new(known),
                core::iter::successors(el.parent.upgrade(), |e| e.parent.upgrade())
                    .map(|e| Rc::downgrade(&e))
                    .collect(),
            )
        });
        let mark = Mark {
            el: el.clone(),
            field,
            name: s.shared().map(Val::get),
            at,
            clip,
            rect,
            ride: ride.clone(),
            r,
            clips,
            moving,
            over,
            from: el
                .acts
                .borrow()
                .as_ref()
                .and_then(|a| a.swap.as_ref())
                .filter(|s| matches!(s.run, Run::By(..)))
                .map(|s| s.was.clone()),
            leave,
            motion: s.motion().map(Val::get),
            is: is.clone(),
        };
        out.marks.push(Rc::new(mark))
    };
    if let Some(t) = flies {
        // Drawn where it belongs, to see what that looks like, and then on its way there. What it's in may be moving too, but that doesn't count.
        let home = rect.at(-w.drift.0 as f32, -w.drift.1 as f32);
        let (before, over) = (core::mem::take(&mut w.out.cmds), w.out.over.len());
        let field = w.field;
        all(Walk {
            x: w.x - w.drift.0,
            y: w.y - w.drift.1,
            drift: (0.0, 0.0),
            clip: &field.clip,
            ..w.also()
        });
        let new = Picture {
            cmds: core::mem::replace(&mut w.out.cmds, before).into(),
            clip: field.clip,
            rect: home,
            r: el.radius(),
            text: matches!(el.kind, Kind::Text | Kind::Icon),
            clips,
        };
        clocks().tags.acts.set(true);
        let mut acts = el.acts.borrow_mut();
        let a = acts.as_mut().expect("it flies, so it acts");
        let fly = a.fly.take().expect("it flies");
        // That's on screen.
        let (sx, sy) = w.ride.map_or((0.0, 0.0), |r| r.by());
        let whence = fly.whence.at().at(-sx as f32, -sy as f32);
        let at = between(whence, home, t, &fly.path);
        let before = core::mem::take(&mut w.out.cmds);
        let clip = if fly.apart { &field.clip } else { w.clip };
        flown(
            el.id | 1 << 22,
            Walk {
                clip,
                opacity: 1.0,
                ..w.also()
            },
            &fly.from,
            &new,
            at,
            t,
        );
        let mut done = core::mem::replace(&mut w.out.cmds, before);
        let moving = Some(Rc::new(Course {
            from: fly.whence.clone(),
            to: home,
            run: fly.run.clone(),
            path: fly.path.clone(),
        }));
        // What's in it goes along for now, but for what has a way of its own, which goes over it.
        let (n, mut i) = (done.len(), marked);
        while i < w.out.marks.len() {
            if !w.out.marks[i].over {
                w.out.marks.remove(i);
                continue;
            }
            if let Some(m) = Rc::get_mut(&mut w.out.marks[i]) {
                m.at = m.at.start + n..m.at.end + n
            }
            i += 1
        }
        w.out.over.splice(over..over, done.drain(..));
        let at_ = over..over + n;
        let r = fly.from.r + (new.r - fly.from.r) * t.clamp(0.0, 1.0);
        a.fly = Some(fly);
        drop(acts);
        mark(w.out, at_, at, r, field.id, moving, true);
        return;
    }
    let swap = el.acts.borrow_mut().as_mut().and_then(|a| {
        let s = a.swap.take()?;
        let t = s.run.t()?;
        let old = s.old.clone();
        a.swap = Some(s);
        Some((old, t))
    });
    // What goes over it still stays in it, if it's one that nothing sticks out of.
    let own = Field {
        id: el.id,
        clip: if clips { w.clip.within(el, rect) } else { *w.clip },
    };
    let outer = is.as_ref().map(|_| core::mem::take(&mut w.out.over));
    let field = w.field.id;
    let mut w = Walk {
        field: if is.is_some() { &own } else { w.field },
        ..w
    };
    match swap {
        None => all(w.also()),
        Some((old, t)) => {
            let by = (rect.x - old.rect.x, rect.y - old.rect.y);
            if let (None, None) = (s.enter(), s.leave()) {
                // Often it's only the named things that are any different.
                let before = core::mem::take(&mut w.out.cmds);
                all(w.also());
                let new = core::mem::replace(&mut w.out.cmds, before);
                let same = alike(&old.cmds, &new, by);
                let put = |out: &mut Draft, mut new: Vec<Rc<Cmd>>| {
                    let n = out.cmds.len();
                    out.cmds.append(&mut new);
                    for m in &mut out.marks[marked..] {
                        if let Some(m) = Rc::get_mut(m).filter(|m| !m.over) {
                            m.at = m.at.start + n..m.at.end + n
                        }
                    }
                };
                if same {
                    put(w.out, new)
                } else {
                    mix(
                        el.id | 1 << 23,
                        w.also(),
                        t,
                        |w| again(&old.cmds, old.clip, by, w),
                        |w| put(w.out, new),
                    )
                }
            } else {
                let fade = || way(|t| Pose::new().fade(t));
                let (enter, leave) = (
                    s.enter().map_or_else(fade, Val::get).at(t),
                    s.leave().map_or_else(fade, Val::get).at(1.0 - t),
                );
                let (x, y) = (w.x, w.y);
                let gone = |w: Walk| {
                    posed(el.id | 1 << 23, w, rect, &leave, |w| {
                        let by = (by.0 + (w.x - x) as f32, by.1 + (w.y - y) as f32);
                        again(&old.cmds, old.clip, by, w)
                    })
                };
                if !leave.over {
                    gone(w.also())
                }
                posed(el.id | 1 << 22, w.also(), rect, &enter, all);
                if leave.over {
                    gone(w.also())
                }
            }
        }
    }
    if let Some(outer) = outer {
        let over = core::mem::replace(&mut w.out.over, outer);
        put_over(w.out, over, marked);
        // What has left it goes over both.
        let at = (w.x, w.y);
        if el.has_acts() {
            leaving(
                el,
                Walk {
                    clip: &own.clip,
                    ..w.also()
                },
                at,
            )
        }
    }
    let to = w.out.cmds.len();
    mark(w.out, from..to, rect, el.radius(), field, None, false);
    let mut acts = el.acts.borrow_mut();
    if acts
        .as_ref()
        .is_some_and(|a| a.enter.is_none() && a.fly.is_none() && a.swap.is_none() && a.ghosts.is_empty())
    {
        *acts = None
    }
    if acts.is_some() {
        clocks().tags.acts.set(true)
    }
}

/// Draws what goes over the rest of what it's in. `marked` is how many marks there were before that.
pub(crate) fn put_over(out: &mut Draft, mut own: Vec<Rc<Cmd>>, marked: usize) {
    if own.is_empty() {
        return;
    }
    let n = out.cmds.len();
    out.cmds.append(&mut own);
    for m in &mut out.marks[marked..] {
        if let Some(m) = Rc::get_mut(m).filter(|m| m.over) {
            (m.at, m.over) = (m.at.start + n..m.at.end + n, false)
        }
    }
}

/// What's on its way out of an element. `at` is where things in it start.
pub(crate) fn leaving(el: &Rc<El>, w: Walk, at: (f64, f64)) {
    let mut ghosts = match el.acts.borrow_mut().as_mut() {
        Some(a) if !a.ghosts.is_empty() => core::mem::take(&mut a.ghosts),
        _ => return,
    };
    depart(&mut ghosts, w, at);
    if !ghosts.is_empty() {
        clocks().tags.acts.set(true);
        el.act(|a| a.ghosts.extend(ghosts))
    }
}
pub(crate) fn over(w: Walk) {
    depart(&mut clocks().tags.over.borrow_mut(), w, (0.0, 0.0))
}
fn depart(ghosts: &mut Vec<Ghost>, mut w: Walk, at: (f64, f64)) {
    w.inert = true;
    ghosts.retain_mut(|g| {
        // There's nothing left to show what's wrong with it, so then it just goes.
        let mut pose = None;
        crate::fail::clean_up(|| pose = g.run.t().map(|t| recalling(&g.known, || g.leave.at(1.0 - t))));
        let (Some(pose), Some(id)) = (pose, g.picture.cmds.first().map(|c| c.id)) else {
            return false;
        };
        let first = *g.at.get_or_insert(at);
        let by = ((at.0 - first.0) as f32, (at.1 - first.1) as f32);
        let (x, y) = (w.x, w.y);
        posed(id, w.also(), g.picture.rect.at(by.0, by.1), &pose, |w| {
            let by = (by.0 + (w.x - x) as f32, by.1 + (w.y - y) as f32);
            again(&g.picture.cmds, g.picture.clip, by, w)
        });
        true
    })
}
