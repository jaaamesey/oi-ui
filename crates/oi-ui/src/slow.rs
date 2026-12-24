//! Layout that takes more than one frame: `<v gradual>`.
//!
//! What's inside is built and measured a few elements at a time, for a few milliseconds of each frame, and only
//! shows once all of it has its size. It stays on this thread, and nothing half done is ever drawn. That takes no
//! layout of its own: the graph remembers every size that has been solved, so solving them one by one ahead of the
//! frame leaves it with little to do. What changes later only has what depends on it solved again, in the same way.
//!
//! Something that changes in every frame, like a width that's animated, could undo all of that before it's ever done. So
//! when most of what a frame did had been done before, the next one has twice as long. It gets there in the end, if need
//! be all in one go as without this, and stays that way until nothing changes for a frame.
//!
//! Until then the container is as large as it last was, or as its `fallback`.
use crate::{element::{Child, Content, El}, layout::Slot, morph::Picture, reactive::Signal, scroll};
use alloc::{rc::{Rc, Weak}, vec::Vec};
use core::cell::{Cell, RefCell};

/// Milliseconds of a frame this may take.
const SLICE: f64 = 8.0;

/// How far along it is: nothing is known for sure, how wide everything wants to be is, or all of it.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub(crate) enum Phase { Unknown, Widths, Done }

pub(crate) struct Slow {
    pub phase: Signal<Phase>,
    /// How large its content was when that was last known.
    pub known: Cell<Option<(f32, f32)>>,
    /// What it last looked like.
    pub old: RefCell<Option<Picture>>,
    listed: Cell<bool>,
    /// The frame it was done in, which is no time to look for changes: finishing is one.
    done: Cell<f64>,
    /// How long it has in a frame, and the one it was last seen to in. What that did, and how much of it over again.
    slice: Cell<f64>, frame: Cell<f64>, did: Cell<(u32, u32)>,
    /// Which wait this is, or 0 while there's nothing to do.
    turn: Cell<u32>,
}
impl Slow { pub fn new() -> Self { Slow { phase: Signal::new(Phase::Unknown), known: Cell::new(None), old: RefCell::default(), listed: Cell::new(false), done: Cell::new(0.0), slice: Cell::new(SLICE), frame: Cell::new(0.0), did: Cell::new((0, 0)), turn: Cell::new(0) } } }

#[derive(Default)]
struct All { list: Vec<Weak<El>>, /** Whether one was added since they were last gone through. */ fresh: bool, /** When this frame started, and when there's no more time in it. */ began: f64, until: f64, /** How many waits there have been. */ turns: u32, /** Without a clock, every element takes as long. */ steps: Option<f64> }
crate::local!(static ALL: RefCell<All> = RefCell::new(All::default()));
fn all<R>(f: impl FnOnce(&mut All) -> R) -> R { ALL.with(|a| f(&mut a.borrow_mut())) }

fn clock() -> f64 {
    if let Some(at) = all(|a| a.steps) { return at }
    #[cfg(target_family = "wasm")]
    return crate::web::now();
    #[cfg(not(target_family = "wasm"))]
    return crate::native::clock();
}
/// Counts elements rather than time, so that tests go the same way on any machine.
#[cfg(feature = "headless")]
pub(crate) fn count() { all(|a| a.steps = Some(0.0)) }
/// Starts over, for a new stage.
pub(crate) fn forget() { drop(all(|a| core::mem::take(&mut a.list))) }

/// A new frame has time for more.
pub(crate) fn begin() { let now = clock(); all(|a| (a.began, a.until) = (now, now + SLICE)) }
fn spent() -> bool { let now = clock(); all(|a| now >= a.until) }
/// One more is done. Whether there's time for another.
fn step() -> bool { all(|a| if let Some(s) = &mut a.steps { *s += SLICE / 160.0 }); !spent() }

impl El {
    /// Whether everything in here has its size, or gets that as usual. One that doesn't is seen to from the next frame on.
    pub(crate) fn is_ready(self: &Rc<Self>) -> bool {
        let Some(s) = &self.slow else { return true };
        if !s.listed.replace(true) { let el = Rc::downgrade(self); all(|a| { a.list.push(el); a.fresh = true }) }
        *s.phase.it() == Phase::Done
    }
}

/// Goes on with all that aren't done, and with those where something has changed.
pub(crate) fn run(root: &Rc<El>) {
    let list = all(|a| { a.fresh = false; a.list.retain(|e| e.upgrade().is_some_and(|e| e.scope.is_live())); a.list.clone() });
    for el in list.iter().filter_map(Weak::upgrade) {
        // Asked from the outside in, as whatever it's in may be what has changed.
        if !el.is_kept_up() || !scroll::is_in(&el, root) { continue }
        let s = el.slow.as_ref().unwrap();
        let (was, frame) = (*s.phase.peek(), all(|a| a.began));
        if was == Phase::Done {
            if s.done.get() == frame { continue }
            if !stale(&el, Slot::solved) && !stale(&el, Slot::measured) { s.slice.set(SLICE); s.turn.set(0); continue }
        }
        if s.turn.get() == 0 { s.turn.set(all(|a| { a.turns += 1; a.turns })); s.did.set((0, 0)) }
        if s.frame.replace(frame) != frame { let (all, over) = s.did.replace((0, 0)); if over * 2 > all { s.slice.set(s.slice.get() * 2.0) } }
        all(|a| a.until = frame + s.slice.get());
        if solve(&el, Slot::measured, s) {
            if was == Phase::Unknown { s.phase.sync(Phase::Widths) }
            if solve(&el, Slot::solved, s) { s.phase.sync(Phase::Done); s.done.set(frame); continue }
        }
        if was == Phase::Done { s.phase.sync(Phase::Unknown) }
    }
}
fn stale(el: &El, slot: Slot) -> bool { el.slots.get(slot).is_none_or(|id| Signal::<f32>::from_id(id).is_stale()) }
/// Solves one thing about everything in an element and then about itself, for as long as there's time. Whether that's all of it.
fn solve(el: &Rc<El>, slot: Slot, s: &Slow) -> bool {
    if !stale(el, slot) { return true }
    if spent() { return false }
    // One of its own sees to itself.
    for k in el.children().0.iter().filter(|k| k.slow.is_none()) { if !solve(k, slot, s) { return false } }
    let last = matches!(slot, Slot::solved);
    if last { el.solved() } else { el.measured() };
    let (turn, (all, over)) = (s.turn.get() * 2 + last as u32, s.did.get());
    s.did.set((all + 1, over + (el.turn.get() >= turn) as u32));
    el.turn.set(turn);
    step()
}
/// Whether some of them aren't done, and so another frame is needed.
pub(crate) fn waits() -> bool { let list = all(|a| a.list.clone()); list.iter().filter_map(Weak::upgrade).any(|e| e.is_kept_up() && *e.slow.as_ref().unwrap().phase.peek() != Phase::Done) }
/// Whether there's one that hasn't had a go in this frame, and time for it.
pub(crate) fn again() -> bool { all(|a| a.fresh) && !spent() }

// What `busy` is told, once it's safe to write.
crate::local!(static TOLD: RefCell<Vec<Weak<El>>> = RefCell::default());
/// Why a container waits: it shows something else instead, or what it shows is out of date.
#[derive(Clone, Copy)]
pub(crate) enum Why { Hidden = 1, Old = 2 }
impl El {
    pub(crate) fn waits_for(self: &Rc<Self>, why: Why, on: bool) {
        if self.style.busy().is_none() { return }
        let (was, bit) = (self.why.get(), why as u8);
        let now = if on { was | bit } else { was & !bit };
        if now != was { self.why.set(now); TOLD.with(|t| t.borrow_mut().push(Rc::downgrade(self))) }
    }
}
pub(crate) fn tell() {
    for e in TOLD.with(|t| t.take()).iter().filter_map(Weak::upgrade) { if e.scope.is_live() && let Some(b) = e.style.busy() { b.sync(e.why.get() != 0) } }
}

// What isn't there yet, for `suspended` in `layout.rs`.

/// A failed `await` and how to try that again.
pub(crate) type Failure = (Signal<Option<crate::Str>>, crate::element::On);
/// Everything that failed in here and that nothing in between deals with.
pub(crate) fn failures<'a>(kids: impl Iterator<Item = &'a Child>, out: &mut Vec<Failure>) {
    for c in kids {
        match c {
            Child::Fails(why, retry) => if why.it().is_some() { out.push((*why, *retry)) },
            Child::El(e) => if e.style.failed().is_none() { e.failures(out) },
            Child::Slot(s) => failures(s.it().iter(), out),
            Child::Rows(r) => failures(r.built().iter(), out),
            Child::Late => {}
        }
    }
}
impl El {
    pub(crate) fn failures(self: &Rc<Self>, out: &mut Vec<Failure>) {
        if !self.is_ready() { return }
        match self.content() { Content::Fixed(k) => for e in k.0.iter() { if e.style.failed().is_none() { e.failures(out) } }, Content::Live(c) => failures(c.iter(), out) }
    }
    pub(crate) fn has_failed(self: &Rc<Self>) -> bool { self.style.failed().is_some() && { let mut all = Vec::new(); self.failures(&mut all); !all.is_empty() } }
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
        if !self.is_ready() { return !own }
        self.has_late() && !own && !self.has_failed()
    }
    pub(crate) fn has_late(self: &Rc<Self>) -> bool {
        match self.content() { Content::Fixed(k) => k.0.iter().fold(false, |any, e| e.is_late() | any), Content::Live(c) => late(c) }
    }
}
