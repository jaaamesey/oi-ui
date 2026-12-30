//! Layout that takes more than one frame: `<v deferred>`.
//!
//! What's inside is built and measured a few elements at a time, for a few milliseconds of each frame, and only
//! shows once all of it has its size. It stays on this thread, and nothing half done is ever drawn. That takes no
//! layout of its own: the graph remembers every size that has been solved, so solving them one by one ahead of the
//! frame leaves it with little to do. What changes later only has what depends on it solved again, in the same way.
//!
//! What changes all the time mustn't keep it from ever being done, which four things see to:
//!
//! - It's measured for the room there was at the start, however that changes meanwhile, and then goes again for what room there
//!   is now. With `keepOld` it shows in between, so a window that's being resized, or a width that's animated, never has it
//!   start over. Without, it only shows once it's as wide as there's room for.
//! - The one that has waited longest goes first, and gets a slice of the frame whatever else that was spent on.
//! - Anything else it reads can still undo what was done. Once it has waited for its `deadline`, and half of all that time or
//!   more was spent in vain, the rest is done in one go. If less than half always is in vain it gets there by itself.
//!   Either way it takes no more than twice the time it needs, or its `deadline`, before that.
//! - More rows can come in than fit in a slice, which is all new work. So past the `deadline` its slices grow.
//!
//! Scrolling something in it isn't a change: the rows that takes are there in the same frame, as they are anywhere else.
//!
//! The `fallback` shows in the meantime, as what was there may be wrong by now. With `keepOld` that stays instead, once there is any.
//! Until then the container is as large as it last was, or as its `fallback`.
use crate::{
    element::{Child, Content, Cover, El, Val},
    layout::{
        Axis::{self, *},
        Slot,
    },
    morph::Picture,
    reactive::{Signal, spoil, untrack},
    scroll,
};
use alloc::{
    rc::{Rc, Weak},
    vec::Vec,
};
use core::cell::{Cell, RefCell};

/// Milliseconds of a frame this may take.
const SLICE: f64 = 8.0;
/// How many making rows ready may take at a time, between two frames.
const ROWS: f64 = 4.0;
/// Milliseconds after which something that keeps changing is done in one go, unless `deadline` says otherwise.
const PATIENCE: f64 = 500.0;
/// The same while the last picture shows, with `keepOld`. Being late with the next is better than holding up everything else for it: someone
/// dragging a slider changes this in every frame, and stops soon enough.
const LATE: f64 = 5000.0;
/// How much longer its slices get for every millisecond past that, if it changed at all: more may come in than fits in one.
const MORE: f64 = 1.0 / 32.0;
/// How many elements it remembers before looking whether they're all still there.
const MANY: usize = 1024;
/// Milliseconds before `busy` says that what still shows is out of date. A spinner for less than that only flickers.
const QUIET: f64 = 200.0;

/// How far along it is: nothing is known for sure, how wide everything wants to be is, or all of it.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub(crate) enum Phase {
    Unknown,
    Widths,
    Done,
}

pub(crate) struct Slow {
    pub phase: Signal<Phase>,
    /// How large its content was when that was last known.
    pub known: Cell<Option<(f32, f32)>>,
    /// What it last looked like.
    pub old: RefCell<Option<Picture>>,
    /// The width inside and the one it offers, as they were when this began.
    pub room: Signal<Option<(f32, f32)>>,
    /// Whether that's settled for this time.
    fixed: Cell<bool>,
    /// The frame it was done in, which is no time to look for changes: finishing is one.
    done: Cell<u32>,
    /// Which wait this is, or 0 while there's nothing to do, and when it began.
    turn: Cell<u32>,
    since: Cell<f64>,
    /// What it has spent, and how much of that was for nothing. What each element took, to know that when it's gone.
    spent: Cell<f64>,
    vain: Cell<f64>,
    took: RefCell<Vec<(Weak<El>, f64)>>,
    most: Cell<usize>,
    warned: Cell<bool>,
}
impl Slow {
    pub fn new() -> Self {
        Slow {
            phase: Signal::new(Phase::Unknown),
            known: Cell::new(None),
            old: RefCell::default(),
            room: Signal::new(None),
            fixed: Cell::new(false),
            done: Cell::new(0),
            turn: Cell::new(0),
            since: Cell::new(0.0),
            spent: Cell::new(0.0),
            vain: Cell::new(0.0),
            took: RefCell::default(),
            most: Cell::new(MANY),
            warned: Cell::new(false),
        }
    }
    /// Whether it has been at this for too long, mostly for nothing.
    fn is_stuck(&self, waited: f64) -> bool {
        let mut took = self.took.borrow_mut();
        if waited >= 0.0 || took.len() > self.most.get() {
            took.retain(|(e, ms)| {
                let there = e.upgrade().is_some_and(|e| e.scope.is_live());
                if !there {
                    self.vain.set(self.vain.get() + ms)
                }
                there
            });
            self.most.set(took.len() * 2 + MANY);
        }
        waited >= 0.0 && self.vain.get() * 2.0 >= self.spent.get() && self.vain.get() > 0.0
    }
}

#[derive(Default)]
struct All {
    list: Vec<Weak<El>>,
    /** Whether one was made since they were last gone through. */
    fresh: bool,
    /** When this frame is, which one, and when there's no more time in it, from when it first gets here. */
    now: f64,
    frame: u32,
    until: Option<f64>,
    /** What was scrolled since the last one. */
    scrolled: Vec<Weak<El>>,
    /** How many rows were made ready this time, when there's no more time for that, and in tests how many there's time for. */
    built: usize,
    rows: Option<f64>,
    only: Option<usize>,
    /** How many pieces of rows were done, and in tests how many there's time for. */
    pieces: usize,
    most: Option<usize>,
    /** Whether this is for something that happened between frames. */
    between: bool,
    /** How many waits there have been. */
    turns: u32,
    /** Without a clock, every element takes as long. */
    steps: Option<f64>,
}
impl All {
    fn has_time(&self, now: f64) -> bool {
        if self.steps.is_some() {
            self.most.is_none_or(|n| self.pieces < n)
        } else {
            self.rows.is_none_or(|until| now < until)
        }
    }
}
crate::local!(static ALL: RefCell<All> = RefCell::new(All::default()));
fn all<R>(f: impl FnOnce(&mut All) -> R) -> R {
    ALL.with(|a| f(&mut a.borrow_mut()))
}

fn clock() -> f64 {
    if let Some(at) = all(|a| a.steps) {
        return at;
    }
    #[cfg(target_family = "wasm")]
    return crate::web::now();
    #[cfg(bare)]
    return crate::bare::clock();
    #[cfg(native)]
    return crate::native::clock();
}
/// Counts elements rather than time, so that tests go the same way on any machine.
#[cfg(feature = "headless")]
pub(crate) fn count() {
    all(|a| a.steps = Some(0.0))
}
/// Goes by the clock again.
#[cfg(feature = "headless")]
pub(crate) fn on_the_clock() {
    all(|a| a.steps = None)
}
/// Starts over, for a new stage.
pub(crate) fn forget() {
    drop(all(|a| {
        (a.only, a.most, a.now) = (None, None, f64::NAN);
        core::mem::take(&mut a.list)
    }))
}

/// A new frame has time for more.
pub(crate) fn begin(now: f64) {
    all(|a| {
        // What only finishes a frame isn't another.
        if a.now == now && !a.between {
            return;
        }
        (a.now, a.frame, a.until, a.between) = (now, a.frame + 1, None, false)
    })
}
/// A frame has been handed over, and there's some time until the next.
pub(crate) fn after() {
    let until = clock() + ROWS;
    all(|a| (a.built, a.pieces, a.rows) = (0, 0, Some(until)))
}
/// Something happened between frames, and what it changes a little has to be there for the next: a press lands on what's
/// under it. What isn't done waits for the frame, or each of a hundred moves of a mouse would take a slice.
pub(crate) fn between(now: f64) {
    begin(now);
    all(|a| a.between = true)
}
/// Whether there's memory for rows that only make later frames quicker.
pub(crate) fn has_memory() -> bool {
    #[cfg(bare)]
    return crate::bare::has_room();
    #[cfg(not(bare))]
    true
}
/// Another row is ready. Whether there's time for one more. Where elements are counted instead, as in tests, there's no end to it.
pub(crate) fn has_room() -> bool {
    let now = clock();
    all(|a| {
        a.built += 1;
        a.only.is_none_or(|n| a.built < n) && a.has_time(now)
    })
}
/// Goes on with getting a row of a list ready that isn't in there yet, for as long as the time for rows lasts. Whether it is. The graph
/// remembers what's done, so this only asks for one thing after the other, from the inside out: how large it is, as the list will, and what
/// it draws. Nothing may be asked that goes by what else is in the list, as that hangs on this. `went` says whether some of the time was
/// spent already.
pub(crate) fn ready(els: &[Rc<El>], a: Axis, mut went: bool) -> bool {
    untrack(|| {
        els.iter().filter(|e| e.in_flow()).all(|e| match a {
            X => each(e, Slot::max_w, &mut went, &|e| {
                e.max_w();
            }),
            Y => {
                each(e, Slot::nat_h, &mut went, &|e| {
                    e.nat_h();
                }) && (e.shares_height()
                    || each(e, Slot::paint, &mut went, &|e| {
                        if e.draws() {
                            e.painted();
                        }
                    }) && (!e.is_row()
                        || one(e, Slot::shaped, &mut went, &|e| {
                            e.parts();
                        }) && one(e, Slot::faces, &mut went, &|e| {
                            e.faces();
                        })))
            }
        })
    })
}
/// Asks one thing of everything in an element and then of itself. At least one of those that aren't known gets done each time.
fn each(el: &Rc<El>, slot: Slot, went: &mut bool, ask: &dyn Fn(&Rc<El>)) -> bool {
    if !stale(el, slot) {
        return true;
    }
    // Building what's in it is as much as asking for most things.
    if !el.is_built() {
        if *went && !has_time() {
            return false;
        }
        el.children();
        *went = true;
        all(|a| a.pieces += 1)
    }
    let kids = el.children().0;
    let mut kids = kids.iter().filter(|k| k.slow.is_none());
    kids.all(|k| each(k, slot, went, ask)) && one(el, slot, went, ask)
}
/// The same for just that.
fn one(el: &Rc<El>, slot: Slot, went: &mut bool, ask: &dyn Fn(&Rc<El>)) -> bool {
    if !stale(el, slot) {
        return true;
    }
    if *went && !has_time() {
        return false;
    }
    ask(el);
    // Some know without working it out.
    if el.slots.get(slot).is_some() {
        *went = true;
        all(|a| a.pieces += 1)
    }
    true
}
/// Whether there's time left for rows.
pub(crate) fn has_time() -> bool {
    let now = clock();
    all(|a| a.has_time(now))
}
#[cfg(feature = "headless")]
pub(crate) fn only(rows: usize) {
    all(|a| a.only = Some(rows))
}
#[cfg(feature = "headless")]
pub(crate) fn only_pieces(n: usize) {
    all(|a| a.most = Some(n))
}
fn spent() -> bool {
    let now = clock();
    all(|a| a.until.is_some_and(|u| now >= u))
}

/// Something `deferred` was made, which is seen to from now on. That goes by time, so one in a row that's made ready would show sooner.
pub(crate) fn enlist(el: &Rc<El>) {
    if spoil() {
        return;
    }
    let el = Rc::downgrade(el);
    all(|a| {
        a.list.push(el);
        a.fresh = true
    })
}
impl El {
    /// Whether this is in something `deferred`, which has slices of its own.
    pub(crate) fn is_deferred(self: &Rc<Self>) -> bool {
        core::iter::successors(Some(self.clone()), |e| e.parent.upgrade()).any(|e| e.slow.is_some())
    }
    /// Whether its last picture shows, while it's being measured again.
    pub(crate) fn keeps(self: &Rc<Self>) -> bool {
        !self.is_ready()
            && self
                .slow
                .as_ref()
                .is_some_and(|s| self.keeps_old() && s.old.borrow().is_some())
    }
    /// Whether it may show what's out of date, for which whoever wrote it has to ask.
    pub(crate) fn keeps_old(&self) -> bool {
        self.style.keep_old().is_some_and(Val::get)
    }
    /// Whether everything in here has its size, or gets that as usual. One that doesn't is seen to from the next frame on.
    pub(crate) fn is_ready(self: &Rc<Self>) -> bool {
        let Some(s) = &self.slow else { return true };
        *s.phase.it() == Phase::Done
    }
}

/// Those that matter to what's in `root`, the one that has waited longest first.
fn seen_to(root: &Rc<El>) -> Vec<Rc<El>> {
    // Asked from the outside in, as whatever it's in may be what has changed.
    let mut list: Vec<_> = all(|a| a.list.clone())
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|e| e.is_kept_up() && scroll::is_in(e, root))
        .collect();
    list.sort_by(|a, b| {
        let since = |e: &Rc<El>| {
            let s = e.slow.as_ref().expect("only what loads slowly is listed");
            if s.turn.get() == 0 {
                f64::INFINITY
            } else {
                s.since.get()
            }
        };
        since(a).total_cmp(&since(b))
    });
    list
}
/// Whether it's laid out for other room than there is.
fn is_behind(el: &Rc<El>, s: &Slow) -> bool {
    untrack(|| *s.room.peek() != Some(el.free_room()))
}

/// What's in `el` has been scrolled. That puts nothing out of date, so the rows that takes are there in the same frame, as anywhere else.
pub(crate) fn scrolls(el: &Rc<El>) {
    if el.is_deferred() {
        all(|a| a.scrolled.push(Rc::downgrade(el)))
    }
}
/// How long something takes that's done however long that is: it's not what the others have their slice for.
fn whole<T>(f: impl FnOnce() -> T) -> T {
    let (from, until) = (clock(), all(|a| a.until.replace(f64::INFINITY)));
    let done = f();
    let took = clock() - from;
    all(|a| a.until = until.map(|u| u + took));
    done
}

/// Goes on with all that aren't done, and with those where something has changed.
pub(crate) fn run(root: &Rc<El>) {
    all(|a| {
        a.fresh = false;
        a.list.retain(|e| e.upgrade().is_some_and(|e| e.scope.is_live()))
    });
    for el in seen_to(root) {
        let s = el.slow.as_ref().expect("only what loads slowly is listed");
        let (was, (now, frame, between)) = (*s.phase.peek(), all(|a| (a.now, a.frame, a.between)));
        if between && was != Phase::Done {
            continue;
        }
        if was == Phase::Done
            && (s.done.get() == frame || !is_behind(&el, s) && !stale(&el, Slot::solved) && !stale(&el, Slot::measured))
        {
            continue;
        }
        if s.turn.get() == 0 {
            s.turn.set(all(|a| {
                a.turns += 1;
                a.turns
            }));
            s.since.set(now);
            s.fixed.set(false);
        }
        let waited = now
            - s.since.get()
            - el.style
                .deadline()
                .map_or(if untrack(|| el.keeps()) { LATE } else { PATIENCE }, |d| {
                    untrack(|| d.get()).0 as f64
                });
        let slice = clock()
            + SLICE
            + if s.vain.get() > 0.0 {
                waited.max(0.0) * MORE
            } else {
                0.0
            };
        all(|a| {
            a.until.get_or_insert(slice);
        });
        let stuck = s.is_stuck(waited);
        // The others get what's left of it.
        let until = stuck.then(|| all(|a| a.until.replace(f64::INFINITY)));
        if stuck && !s.warned.replace(true) {
            crate::reactive::warn(alloc::format!(
                "`deferred` element #{} kept changing while it was measured, so the rest was done in one frame. Keep what changes all the time, like a clock, out of it.",
                el.id
            ))
        }
        let done = solve(&el, Slot::measured, s) && {
            if was == Phase::Unknown {
                s.phase.sync(Phase::Widths)
            }
            if !s.fixed.replace(true) {
                s.room.sync(untrack(|| Some(el.free_room())))
            }
            solve(&el, Slot::solved, s)
        };
        if let Some(u) = until {
            all(|a| a.until = u)
        }
        if done {
            s.turn.set(0);
            s.spent.set(0.0);
            s.vain.set(0.0);
            s.took.take();
            // For other room than there is by now, it'd show for no longer than it takes to begin again.
            if !is_behind(&el, s) || untrack(|| el.keeps_old()) {
                s.phase.sync(Phase::Done);
                s.done.set(frame);
            }
        } else if was == Phase::Done {
            s.phase.sync(Phase::Unknown)
        }
    }
    all(|a| a.scrolled.clear())
}
fn stale(el: &El, slot: Slot) -> bool {
    el.slots
        .get(slot)
        .is_none_or(|id| Signal::<f32>::from_id(id).is_stale())
}
/// Solves one thing about everything in an element and then about itself, for as long as there's time. Whether that's all of it.
fn solve(el: &Rc<El>, slot: Slot, s: &Slow) -> bool {
    if !stale(el, slot) {
        return true;
    }
    if spent() {
        return false;
    }
    if el.scroll.is_some()
        && all(|a| a.until != Some(f64::INFINITY) && a.scrolled.iter().any(|e| e.as_ptr() == Rc::as_ptr(el)))
    {
        return whole(|| solve(el, slot, s));
    }
    let from = clock();
    let kids = el.children();
    // Building them is part of it, but what they take themselves isn't.
    let mut took = clock() - from;
    // One of its own sees to itself.
    for k in kids.0.iter().filter(|k| k.slow.is_none()) {
        if !solve(k, slot, s) {
            s.spent.set(s.spent.get() + took);
            return false;
        }
    }
    let from = clock();
    let last = matches!(slot, Slot::solved);
    if last {
        el.solved()
    } else {
        el.measured()
    };
    all(|a| {
        if let Some(n) = &mut a.steps {
            *n += SLICE / 160.0
        }
    });
    took += clock() - from;
    s.spent.set(s.spent.get() + took);
    // Whether it was done before, this time round.
    let (turn, bit) = (s.turn.get() << 2, 1 + last as u32);
    let was = el.turn.get();
    if was & !3 == turn && was & bit != 0 {
        s.vain.set(s.vain.get() + took)
    } else {
        s.took.borrow_mut().push((Rc::downgrade(el), took))
    }
    el.turn.set(if was & !3 == turn { was | bit } else { turn | bit });
    !spent() || !stale(el, slot)
}
/// Whether some of them aren't done, and so another frame is needed.
pub(crate) fn waits(root: &Rc<El>) -> bool {
    seen_to(root).iter().any(|e| {
        let s = e.slow.as_ref().expect("only what loads slowly is listed");
        *s.phase.peek() != Phase::Done || is_behind(e, s)
    })
}
/// Whether the last picture of any still shows. What a screen reader was told stays with it, or it'd lose its place.
#[cfg(target_family = "wasm")]
pub(crate) fn keeps(root: &Rc<El>) -> bool {
    untrack(|| seen_to(root).iter().any(|e| e.keeps()))
}
/// The same, but not for so long that the rest of what's there goes unsaid.
#[cfg(target_os = "linux")]
pub(crate) fn keeps_briefly(root: &Rc<El>) -> bool {
    let now = all(|a| a.now);
    untrack(|| {
        seen_to(root)
            .iter()
            .any(|e| e.keeps() && e.slow.as_ref().is_some_and(|s| now - s.since.get() < 1000.0))
    })
}
/// Whether there's one that hasn't had a go yet. It may well be done by the next frame, and then its fallback should never have shown.
pub(crate) fn is_new() -> bool {
    all(|a| a.fresh)
}

/// Something that has `busy`, while there's a reason for that or it was told so. The signal outlives it.
struct Busy {
    of: Weak<El>,
    signal: Signal<bool>,
    /// Whether it has been in a frame. If it was only ever made ready, nobody hears of it.
    seen: bool,
}
crate::local!(static BUSY: RefCell<Vec<Busy>> = RefCell::default());
/// Why a container waits: it shows something else instead, what it shows is out of date, or it's being measured.
#[derive(Clone, Copy)]
pub(crate) enum Why {
    Hidden = 1,
    Old = 2,
    Slow = 4,
}
impl El {
    fn why(&self) -> u8 {
        self.cover.as_ref().map_or(0, |c| c.why.get())
    }
    pub(crate) fn waits_for(self: &Rc<Self>, why: Why, on: bool) {
        let (Some(signal), Some(cover)) = (self.style.busy(), &self.cover) else {
            return;
        };
        let (was, bit) = (cover.why.get(), why as u8);
        cover.why.set(if on { was | bit } else { was & !bit });
        if was == 0 && on {
            BUSY.with(|b| {
                b.borrow_mut().push(Busy {
                    of: Rc::downgrade(self),
                    signal,
                    seen: false,
                })
            })
        }
    }
    /// An `if` or `match` right inside starts or stops showing what's out of date. There may be several.
    pub(crate) fn holds(self: &Rc<Self>, on: bool) {
        let Some(Cover { held, .. }) = self.cover.as_deref() else {
            return;
        };
        held.set(if on { held.get() + 1 } else { held.get() - 1 });
        self.waits_for(Why::Old, held.get() > 0);
    }
}
/// Tells `busy`, now that it's safe to write.
pub(crate) fn tell() {
    let now = all(|a| a.now);
    let mut list = BUSY.with(|b| b.take());
    list.retain_mut(|b| {
        if !b.signal.is_live() {
            return false;
        }
        let of = b.of.upgrade().filter(|e| e.scope.is_live());
        b.seen |= of.as_ref().is_some_and(|e| !e.scope.is_ahead());
        if !b.seen {
            return of.is_some();
        }
        // What's gone or put away isn't busy. The latter may be again.
        let why = of.as_ref().filter(|e| e.is_kept_up()).map_or(0, |e| e.why());
        // There's another frame soon, as it isn't done.
        let early = why == Why::Slow as u8
            && of
                .as_ref()
                .and_then(|e| e.slow.as_ref())
                .is_some_and(|s| now - s.since.get() < QUIET);
        if !early {
            b.signal.sync(why != 0)
        }
        of.is_some_and(|e| e.why() != 0)
    });
    BUSY.with(|b| b.borrow_mut().extend(list));
}

// What isn't there yet, for `suspended` in `layout.rs`.

/// A failed `await` and how to try that again.
pub(crate) type Failure = (Signal<Option<crate::Str>>, crate::element::On);
/// Everything that failed in here and that nothing in between deals with.
pub(crate) fn failures<'a>(kids: impl Iterator<Item = &'a Child>, out: &mut Vec<Failure>) {
    for c in kids {
        match c {
            Child::Fails(why, retry) => {
                if why.it().is_some() {
                    out.push((*why, *retry))
                }
            }
            Child::El(e) => {
                if e.style.failed().is_none() {
                    e.failures(out)
                }
            }
            Child::Slot(s) => failures(s.it().iter(), out),
            Child::Rows(r) => failures(r.built().iter(), out),
            Child::Late => {}
        }
    }
}
impl El {
    pub(crate) fn failures(self: &Rc<Self>, out: &mut Vec<Failure>) {
        if !self.is_ready() {
            return;
        }
        match self.content() {
            Content::Fixed(k) => {
                for e in k.0.iter() {
                    if e.style.failed().is_none() {
                        e.failures(out)
                    }
                }
            }
            // Those that are further in say so where they are, so there's no need to go through all of an app.
            Content::Live(c) if self.parent.upgrade().is_none() => {
                failures(c.iter().filter(|c| matches!(c, Child::Fails(..))), out)
            }
            Content::Live(c) => failures(c.iter(), out),
        }
    }
    pub(crate) fn has_failed(self: &Rc<Self>) -> bool {
        self.style.failed().is_some() && {
            let mut all = Vec::new();
            self.failures(&mut all);
            !all.is_empty()
        }
    }
}
/// Whether an async value in here is still to come, now that there has been something to show. Fonts and pictures
/// only leave a gap by then, and so does a row that scrolls into view: hiding everything for those would be worse.
pub(crate) fn late(kids: &[Child]) -> bool {
    // Asks all of them, so that they load at the same time.
    kids.iter().fold(false, |any, c| match c {
        Child::Late => true, Child::El(e) => e.is_late(), Child::Slot(s) => late(&s.it()), Child::Rows(_) | Child::Fails(..) => false,
    } | any)
}
impl El {
    fn is_late(self: &Rc<Self>) -> bool {
        let own = self.style.fallback().is_some();
        if !self.is_ready() {
            return !own;
        }
        self.has_late() && !own && !self.has_failed()
    }
    pub(crate) fn has_late(self: &Rc<Self>) -> bool {
        match self.content() {
            Content::Fixed(k) => k.0.iter().fold(false, |any, e| e.is_late() | any),
            Content::Live(c) => late(&c),
        }
    }
}
