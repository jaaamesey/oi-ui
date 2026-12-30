//! One lazy dependency graph. Signals, UI structure, layout properties and paint are all nodes in it.
//!
//! Values are pulled: writing only marks dependents stale, reading recomputes what's needed, once.
//! The graph has no loops: `layout.rs` explains why sizes can't make one.

use crate::{
    Str,
    blocks::Blocks,
    element::{Building, El, Num},
    fail::Boundary,
};
use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet, VecDeque},
    format,
    rc::{Rc, Weak},
    string::String,
    vec::Vec,
};
use core::{
    any::{Any, TypeId},
    cell::RefCell,
    marker::PhantomData,
};
use smallvec::SmallVec;

/// Half of what tells nodes apart, of which each node has about ten. Without an operating system memory is short, and 65,535
/// nodes are plenty.
#[cfg(not(bare))]
type Half = u32;
#[cfg(bare)]
type Half = u16;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Id {
    ix: Half,
    generation: Half,
}
impl Id {
    pub(crate) const NONE: Id = Id {
        ix: Half::MAX,
        generation: 0,
    };
}
/// `NONE`, until there is one.
impl Default for Id {
    fn default() -> Self {
        Id::NONE
    }
}

type Shared = Rc<dyn Any>;

/// Sizes are most of the graph, so they're stored in place.
#[derive(Clone)]
pub(crate) enum Value {
    Size(f32),
    Shared(Shared),
}
impl Value {
    fn shared(self) -> Shared {
        match self {
            Value::Shared(v) => v,
            Value::Size(v) => Rc::new(v),
        }
    }
}

/// How a node gets its value. It's handed the previous one, and returns `None` when nothing changed.
#[derive(Clone)]
enum Compute {
    /// Written from outside.
    Held,
    /// A property of an element: no closure to store.
    Of(Weak<El>, Solve),
    By(Rc<dyn Fn(Option<Shared>) -> Option<Shared>>),
}
pub(crate) type Solve = fn(&Rc<El>, Option<Value>) -> Option<Value>;

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
enum State {
    Clean,
    Check,
    Dirty,
    /** Taken apart, and its place free for another. */
    Gone,
}

/// Who reads a node, in order. Most have a reader or two; a colour can have thousands.
#[derive(Default)]
struct Subs(SmallVec<[Id; 2]>);
impl Subs {
    /// Whether it wasn't one yet.
    fn insert(&mut self, id: Id) -> bool {
        self.0.binary_search(&id).map_err(|i| self.0.insert(i, id)).is_err()
    }
    fn remove(&mut self, id: Id) {
        if let Ok(i) = self.0.binary_search(&id) {
            self.0.remove(i);
        }
    }
    fn has(&self, id: Id) -> bool {
        self.0.binary_search(&id).is_ok()
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn mark(&self, state: State, out: &mut Vec<(Id, State)>) {
        out.extend(self.0.iter().map(|s| (*s, state)))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Any,
    Effect,
    /** Owns what's in one row of a `for`. */
    Row,
    /** Picks an arm of an `if` or `match`. What's in there begins when it does. */
    Branch,
    /** Sets off again when its target changes. */
    Ease,
    /** What the app has worked out from other signals. */
    Derived,
}

/// What a node either is or isn't. They're a bit each, as there's a node for nearly everything.
#[derive(Clone, Copy)]
enum Flag {
    /** Depends on what a unit is worth, which isn't tracked. */
    Scaled = 1,
    /** Being evaluated right now. */
    Running = 2,
    /** On a row, that the app has written to something in it since. On an effect, that it ever ran. */
    Touched = 4,
    /** Some `Kept` was made in it. */
    Keeps = 8,
    /** Never writes what it reads, so what it reads is noted down and only signed up for afterwards, where it
    differs from last time. Layout and the frame are, and it hardly ever does. */
    Steady = 16,
    /** Only while something goes through many of them: it has come by this one. */
    Marked = 32,
    /** A row of a `for` showed it once. Few signals are what one shows. */
    Shown = 64,
    /** Nobody may write to it. */
    ReadOnly = 128,
}

struct Node {
    generation: Half,
    what: What,
    flags: u8,
    state: State,
    /// Only for people to read, so it's left out where memory is short.
    #[cfg(not(bare))]
    name: &'static str,
    value: Option<Value>,
    compute: Compute,
    sources: SmallVec<[Id; 2]>,
    subs: Subs,
    /** `NONE` if nothing does. */
    owner: Id,
    /// What it owns is a chain through the nodes themselves: the newest of them, and on each the ones made after and before it.
    newest: Half,
    after: Half,
    before: Half,
    rare: Option<Box<Rare>>,
    /// Runs since `watch_repeats` was last called, and which call that was.
    #[cfg(feature = "headless")]
    runs: (u64, u32),
}

/// What few nodes have.
#[derive(Default)]
struct Rare {
    /// Lenses forward writes to the signal they focus on.
    write: Option<Rc<dyn Fn(Shared)>>,
    cleanups: Vec<Box<dyn FnOnce()>>,
    context: Vec<(TypeId, Shared)>,
    boundary: Option<Rc<Boundary>>,
    paths: Vec<(&'static str, Id)>,
    /// For an arm of an `if` or `match`, or a row: whether it'll still be there once layout has caught up.
    stays: Option<Rc<dyn Fn() -> bool>>,
    /// On a row, until all that's in it has been built.
    new: Option<Box<New>>,
}
/// What waits in a row that isn't all there yet.
#[derive(Default)]
struct New {
    /// Whether it was only made ready, and isn't in its list.
    ahead: bool,
    /// Whether it did something then that only one in its list may.
    spoilt: bool,
    /// They run once it's all there, in this order.
    effects: Vec<Id>,
    /// What's worked out again once it's in its list.
    waiting: Subs,
}
impl Node {
    fn has(&self, f: Flag) -> bool {
        self.flags & f as u8 != 0
    }
    /// Whether it had it before.
    fn set(&mut self, f: Flag, on: bool) -> bool {
        let had = self.has(f);
        if on {
            self.flags |= f as u8
        } else {
            self.flags &= !(f as u8)
        }
        had
    }
    fn name(&self) -> &'static str {
        #[cfg(not(bare))]
        return self.name;
        #[cfg(bare)]
        "a value"
    }
    /// Whether it's still what an id was given to.
    fn is(&self, id: Id) -> bool {
        self.is_live() && self.generation == id.generation
    }
    fn is_live(&self) -> bool {
        self.state != State::Gone
    }
    fn is_effect(&self) -> bool {
        self.what == What::Effect
    }
    /// Whether it'll never be anything else, so there's no need to go by it: nobody may write to it, and it goes by nothing.
    fn is_constant(&self) -> bool {
        self.has(Flag::ReadOnly) && !self.has(Flag::Scaled) && self.sources.is_empty() && self.state == State::Clean
    }
    fn owner(&self) -> Option<Id> {
        Some(self.owner).filter(|o| *o != Id::NONE)
    }
    /// Whether running it again takes anything apart. Mostly it doesn't.
    fn owns(&self) -> bool {
        self.newest != Half::MAX || self.has(Flag::Keeps) || self.rare.as_ref().is_some_and(|r| !r.cleanups.is_empty())
    }
    fn rare(&mut self) -> &mut Rare {
        self.rare.get_or_insert_default()
    }
    fn paths(&self) -> &[(&'static str, Id)] {
        self.rare.as_ref().map_or(&[], |r| &r.paths)
    }
}

/// Something that's being worked out.
#[derive(Clone, Copy)]
struct Turn {
    id: Id,
    /// Where what it reads begins in `reads`.
    from: usize,
    /// What `at` was in what asked for it.
    outer: Option<At>,
}
/// Where something was written, and where what it reads begins in `reads`.
#[derive(Clone, Copy)]
struct At {
    home: Scope,
    from: usize,
}

/// Puts back what was there before.
type Borrowed = Box<dyn FnOnce()>;
#[derive(Default)]
struct Runtime {
    nodes: Blocks<Node>,
    free: Vec<Half>,
    observer: Option<Id>,
    owner: Option<Id>,
    /// What the steady ones have read so far, those running inside others after them, and where the observer's begin if it's one.
    steady: Option<usize>,
    reads: Vec<Id>,
    /// Room for `stale`, which runs for every value that changes.
    todo: Vec<(Id, State)>,
    /// Nodes being evaluated right now, outermost first.
    stack: Vec<Turn>,
    /// What's being asked for right now, if it's something an app wrote.
    at: Option<At>,
    /// Those of them that had already looked at something that has changed since. Hardly ever any.
    late: Vec<Id>,
    /// In the order they were made, so it's always the same, and what an effect made comes after it.
    effects: VecDeque<(u32, Id)>,
    /// How many effects had been made before each. Few nodes are one, so it isn't kept in those.
    ages: BTreeMap<Id, u32>,
    made: u32,
    /// Every `Kept`, by what it was made in and how many there had been.
    kept: BTreeMap<(Id, u32), Shared>,
    nth: u32,
    /// Effects in something that may be about to go, until layout has seen to that.
    held: Vec<Id>,
    /// Rows that have just come into their list, to be told once all that's in them has been built.
    fresh: Vec<Id>,
    /// Whether rows are being made ready.
    readying: bool,
    /// What such a row wrote to that isn't its own, with what was there. It sees what it wrote for as long as it's being made.
    borrowed: Vec<Borrowed>,
    /// That row, from the first time it does so until it's all put back.
    borrower: Option<Id>,
    /// The row that's being made ready, and how many times over what it does is to go unnoticed.
    making: Option<Id>,
    unnoticed: u32,
    /// Whether that's what's in its elements by now, which a frame only builds as it comes to it.
    is_inside: bool,
    /// Whether such a row wrote to something that isn't part of it: see `meddled`.
    meddled: bool,
    /// What goes by when it was that something changed, and hasn't noticed yet.
    late_to_know: Vec<Id>,
    /// Room for `historians`, which is asked in every frame.
    follow: Vec<Id>,
    flushing: bool,
    batch: u32,
    warnings: Vec<String>,
    /// Removed list items, kept until the interface has let go of them.
    garbage: Vec<Id>,
    /// What some that are gone last were, for as long as something that outlived them asks.
    recalled: Known,
    /// While it's noted what something goes by, for `recalled`, constants count too: they go along with everything else.
    noting: bool,
    /// What's being changed right now and hasn't been put back yet.
    changing: Vec<(Id, u32)>,
    /// How many of those there were when what's running now was called, which would be wrong about them.
    calling: usize,
    /// Whether a callback is running, and whether something is being given up on, which may be in the middle of anything.
    called: bool,
    is_ailing: bool,
    /// The last node that was made.
    newest: Id,
    computed: u64,
    writes: u64,
    /// See `news`.
    news: u64,
    /// Above zero while an effect runs for the first time. What it writes then, it would write again.
    starting: u32,
    #[cfg(feature = "headless")]
    repeats: (u64, u32, &'static str),
}

local!(static RT: RefCell<Runtime> = RefCell::new(Runtime::default()));

fn rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    RT.with(|r| f(&mut r.borrow_mut()))
}

impl Runtime {
    fn try_node(&mut self, id: Id) -> Option<&mut Node> {
        self.nodes.get_mut(id.ix as usize).filter(|n| n.is(id))
    }
    #[track_caller]
    fn node(&mut self, id: Id) -> &mut Node {
        self.try_node(id)
            .expect("oi-ui: used a signal after the component that owns it was removed")
    }
    #[cfg_attr(bare, expect(unused_variables, reason = "names are left out there"))]
    fn create(&mut self, name: &'static str, value: Option<Value>, compute: Compute) -> Id {
        let state = if matches!(compute, Compute::Held) {
            State::Clean
        } else {
            State::Dirty
        };
        let owner = self.owner.filter(|o| self.try_node(*o).is_some());
        let ix = self.free.pop().unwrap_or(self.nodes.len() as Half);
        let before = owner.map_or(Half::MAX, |o| core::mem::replace(&mut self.node(o).newest, ix));
        if let Some(b) = self.nodes.get_mut(before as usize) {
            b.after = ix
        }
        let old = self.nodes.get_mut(ix as usize);
        let generation = old.as_ref().map_or(0, |n| n.generation + 1);
        let node = Node {
            generation,
            what: What::Any,
            flags: if matches!(compute, Compute::Of(..)) {
                Flag::Scaled as u8 | Flag::Steady as u8
            } else {
                0
            },
            state,
            #[cfg(not(bare))]
            name,
            value,
            compute,
            sources: SmallVec::new(),
            subs: Subs::default(),
            owner: owner.unwrap_or(Id::NONE),
            newest: Half::MAX,
            after: Half::MAX,
            before,
            rare: None,
            #[cfg(feature = "headless")]
            runs: (0, 0),
        };
        match old {
            Some(n) => *n = node,
            None => self.nodes.push(node),
        }
        self.newest = Id { ix, generation };
        self.newest
    }
    /// Takes a node out of the chain it's in.
    fn disown(&mut self, id: Id) {
        let n = self.node(id);
        let (owner, after, before) = (core::mem::replace(&mut n.owner, Id::NONE), n.after, n.before);
        if let Some(b) = self.nodes.get_mut(before as usize) {
            b.after = after
        }
        if let Some(a) = self.nodes.get_mut(after as usize) {
            a.before = before
        } else if let Some(o) = self.try_node(owner) {
            o.newest = before
        }
    }
    fn was_late(&mut self, id: Id) -> bool {
        self.late
            .iter()
            .position(|l| *l == id)
            .map(|i| self.late.swap_remove(i))
            .is_some()
    }
    fn queue(&mut self, id: Id) {
        if self.try_node(id).is_none() {
            return;
        }
        if let Some(row) = self.new_around(id, |_| true) {
            self.fresh(row).effects.push(id);
            return;
        }
        let made = &mut self.made;
        let age = *self.ages.entry(id).or_insert_with(|| {
            *made = made.wrapping_add(1);
            *made
        });
        // Nearly always the last.
        let at = if self.effects.back().is_none_or(|e| e.0 <= age) {
            self.effects.len()
        } else {
            self.effects.partition_point(|e| e.0 <= age)
        };
        self.effects.insert(at, (age, id))
    }
    fn stale(&mut self, mut todo: Vec<(Id, State)>) {
        self.spread(&mut todo);
        self.todo = todo;
    }
    fn spread(&mut self, todo: &mut Vec<(Id, State)>) {
        while let Some((id, state)) = todo.pop() {
            let Some(n) = self.try_node(id) else { continue };
            if n.has(Flag::Running) && n.state != State::Clean && !self.late.contains(&id) {
                self.late.push(id);
                let n = self.node(id);
                if state == State::Check || n.state == State::Dirty {
                    n.subs.mark(State::Check, todo)
                }
            }
            let n = self.node(id);
            if n.state >= state {
                continue;
            }
            let was_clean = n.state == State::Clean;
            // Only a row that's made ready sees this, and what it asks for. All else stays as it is, as that's how it'll be again.
            if self.is_lent(id) {
                match self.node(id).what {
                    What::Effect => continue,
                    What::Derived if was_clean => self.borrowed.push(Box::new(move || {
                        rt(|r| r.try_node(id).map(|n| n.state = State::Clean));
                    })),
                    _ if was_clean => continue,
                    _ => (),
                }
            }
            let n = self.node(id);
            n.state = state;
            if was_clean {
                n.subs.mark(State::Check, todo);
                if n.is_effect() {
                    self.queue(id)
                } else if matches!(n.what, What::Branch | What::Ease) {
                    match self.ahead_in(id) {
                        // What's in the arm that was there never began, so there'd be nothing to take down, or to keep. The row is made
                        // again. Nor may the other arm be made now, as nothing would take back what that does. What eases would set off from what
                        // nobody has seen.
                        Some(row) => self.node(row).state = State::Dirty,
                        None => self.late_to_know.push(id),
                    }
                }
            }
        }
    }
    /// The nearest row around this that isn't all there yet, of those `f` goes for.
    fn new_around(&mut self, id: Id, f: fn(&New) -> bool) -> Option<Id> {
        let mut at = Some(id);
        while let Some(id) = at {
            let n = self.try_node(id)?;
            if n.rare.as_ref().and_then(|r| r.new.as_deref()).is_some_and(f) {
                break;
            }
            at = n.owner()
        }
        at
    }
    fn fresh(&mut self, row: Id) -> &mut New {
        self.node(row).rare().new.get_or_insert_default()
    }
    /// The row this is in, if that was only made ready.
    fn ahead_in(&mut self, id: Id) -> Option<Id> {
        self.new_around(id, |n| n.ahead)
    }
    /// The row that what's going on is for, if that's only made ready.
    fn row_made_ready(&mut self) -> Option<Id> {
        let o = self.owner.filter(|_| self.readying)?;
        // Something outside may be worked out only because the row asks for it.
        self.ahead_in(o)
            .or_else(|| self.making.filter(|_| self.is_worked_out(o)))
    }
    /// Whether `id` is part of something that's worked out, and not of what's shown.
    fn is_worked_out(&mut self, id: Id) -> bool {
        let mut at = Some(id);
        while let Some(n) = at.and_then(|id| self.try_node(id)) {
            if matches!(n.what, What::Derived | What::Ease) {
                return true;
            }
            at = n.owner()
        }
        false
    }
    /// The row is no good after this, so nothing that it does or asks for from here on stays. That goes for what's being worked out for it
    /// right now as well: it's done again once someone needs it.
    fn spoil(&mut self, row: Id) {
        self.fresh(row).spoilt = true;
        if self.unnoticed == 0 || self.borrower.replace(row).is_some() {
            return;
        }
        for Turn { id, .. } in self.stack.clone() {
            if self.is_within(id, row) || self.node(id).is_effect() {
                continue;
            }
            let (value, is_derived) = (self.node(id).value.clone(), self.node(id).what == What::Derived);
            self.borrowed.push(Box::new(move || {
                if is_derived && rt(|r| r.try_node(id).is_some()) {
                    Scope(row).run(|| clear(id))
                }
                let _was = rt(|r| {
                    let n = r.try_node(id)?;
                    n.state = State::Dirty;
                    core::mem::replace(&mut n.value, value)
                });
            }))
        }
    }
    /// Whether what's going on is for a row that's only made ready, and `id` isn't part of that. Then whatever is done to it is taken back,
    /// as every frame has to be as it'd be without that row. Once it's needed it's made again, and does so then.
    fn is_off_limits(&mut self, id: Id) -> bool {
        let Some(row) = self.row_made_ready() else {
            return false;
        };
        let is = !self.is_within(id, row);
        if is {
            self.meddled = true;
            self.spoil(row)
        }
        is
    }
    /// The nearest that takes what fails in there, and what that's for.
    fn boundary(&mut self, id: Id) -> Option<(Rc<Boundary>, Id)> {
        let mut at = Some(id);
        while let Some(id) = at
            && let Some(n) = self.try_node(id)
        {
            if let Some(b) = n.rare.as_ref().and_then(|r| r.boundary.clone()) {
                return Some((b, id));
            }
            at = n.owner()
        }
        None
    }
    /// All of those, from the nearest on.
    fn boundaries(&mut self, id: Id) -> Vec<Rc<Boundary>> {
        let (mut all, mut at) = (Vec::new(), Some(id));
        while let Some((b, of)) = at.and_then(|id| self.boundary(id)) {
            all.push(b);
            at = self.try_node(of).and_then(|n| n.owner())
        }
        all
    }
    fn is_within(&mut self, id: Id, row: Id) -> bool {
        let mut at = Some(id);
        while let Some(id) = at.filter(|id| *id != row) {
            at = self.try_node(id).and_then(|n| n.owner())
        }
        at.is_some()
    }
    /// Whether something was written to that's to be put back, and `id` isn't part of the row that did.
    fn is_lent(&mut self, id: Id) -> bool {
        self.borrower.is_some_and(|row| !self.is_within(id, row))
    }
    fn changed(&mut self, id: Id) {
        let mut todo = core::mem::take(&mut self.todo);
        self.node(id).subs.mark(State::Dirty, &mut todo);
        self.stale(todo)
    }
    /// Remembers that the rows around a node have state worth keeping.
    fn touch(&mut self, id: Id) {
        let mut at = Some(id);
        while let Some(n) = at.and_then(|id| self.try_node(id)) {
            if n.what == What::Row {
                n.set(Flag::Touched, true);
            }
            at = Some(n.owner)
        }
    }
    /// What keeps the parts of a signal that are asked for: the row that shows it if that's where, so that they go along with it
    /// however long the list is. Or else the signal.
    fn keeper(&mut self, id: Id) -> Id {
        let mut at = self.owner.filter(|_| self.node(id).has(Flag::Shown));
        while let Some(o) = at
            && let Some(n) = self.try_node(o)
        {
            if n.what == What::Row && matches!(&n.value, Some(Value::Shared(v)) if v.downcast_ref() == Some(&id)) {
                return o;
            }
            at = n.owner()
        }
        id
    }
    /// Gives back what it read, emptied: it mostly reads as much again.
    fn unsubscribe(&mut self, id: Id) -> SmallVec<[Id; 2]> {
        let mut sources = core::mem::take(&mut self.node(id).sources);
        for s in sources.drain(..) {
            if let Some(n) = self.try_node(s) {
                n.subs.remove(id);
            }
        }
        sources
    }
    fn track(&mut self, id: Id) {
        let Some(o) = self.observer else {
            // What a row began with, as in `mut x := y`, is only read once. It may be something else by the time that shows. But not
            // what's for something that's worked out again by then.
            if self.readying
                && !self.node(id).is_constant()
                && let Some(o) = self.owner
                && let Some(row) = self.ahead_in(o)
            {
                self.begins_with(id, o, row)
            }
            return;
        };
        if self.node(id).is_constant() && !self.noting {
            return;
        }
        if let Some(from) = self.steady {
            // The same thing is often asked for a few times in a row.
            if !self.reads[from..].iter().rev().take(4).any(|r| *r == id) {
                self.reads.push(id)
            }
            return;
        }
        if o != id && self.node(id).subs.insert(o) {
            self.node(o).sources.push(id)
        }
    }
    /// `o` looked at `id` once, and is in a row that's only made ready. What's built with the row was built with what there was then. The
    /// rest would only be built, or worked out, as the frame comes to it, and something before it may have written to `id` by then. What's
    /// worked out is worked out again. What's in an element can only be built once, so a row in which that looks is no use.
    fn begins_with(&mut self, id: Id, o: Id, row: Id) {
        let is_known = self.fresh(row).waiting.has(o);
        let mut part = Some(o).filter(|p| *p != row);
        while let Some(p) = part
            && let Some(n) = self.try_node(p)
            && n.what != What::Derived
        {
            part = n.owner().filter(|p| *p != row)
        }
        if let Some(p) = part {
            self.fresh(row).waiting.insert(p);
            // So it's not a constant, though nothing it goes by ever changes.
            self.node(p).set(Flag::ReadOnly, false);
        } else if self.is_inside && !is_known && (!self.is_within(id, row) || self.node(id).what == What::Derived) {
            self.spoil(row)
        }
        if !is_known || self.node(o).what == What::Derived {
            self.goes_by(row, id)
        }
    }
    fn goes_by(&mut self, id: Id, source: Id) {
        if self.node(source).subs.insert(id) {
            self.node(id).sources.push(source)
        }
    }
    /// Subscribes a steady node to what it read since `from`, and to nothing else.
    fn subscribe(&mut self, id: Id, from: usize) {
        let Some(old) = self.try_node(id).map(|n| core::mem::take(&mut n.sources)) else {
            return self.reads.truncate(from);
        };
        if old[..] == self.reads[from..] {
            self.node(id).sources = old;
            return self.reads.truncate(from);
        }
        // Only as much room as it takes, which `collect` would double.
        let new = SmallVec::<[Id; 2]>::from_slice(&self.reads[from..]);
        self.reads.truncate(from);
        // Mostly something came or went in one place.
        let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let end = old[start..]
            .iter()
            .rev()
            .zip(new[start..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        for s in &new[start..new.len() - end] {
            if let Some(n) = self.try_node(*s) {
                n.subs.insert(id);
            }
        }
        let gone = &old[start..old.len() - end];
        if !gone.is_empty() {
            for s in &new {
                if let Some(n) = self.try_node(*s) {
                    n.set(Flag::Marked, true);
                }
            }
            for s in gone {
                if let Some(n) = self.try_node(*s).filter(|n| !n.has(Flag::Marked)) {
                    n.subs.remove(id)
                }
            }
            for s in &new {
                if let Some(n) = self.try_node(*s) {
                    n.set(Flag::Marked, false);
                }
            }
        }
        self.node(id).sources = new;
    }
}

/// Subscribes the running computation to `id` and brings it up to date.
#[track_caller]
fn read(id: Id) -> Value {
    if cfg!(debug_assertions) {
        early(id, 0)
    }
    let ready = rt(|r| {
        if !r.recalled.is_empty()
            && r.try_node(id).is_none()
            && let Some((_, v)) = r.recalled.iter().find(|k| k.0 == id)
        {
            return Some(v.clone());
        }
        let n = r
            .try_node(id)
            .filter(|n| n.state == State::Clean && !n.has(Flag::Running))?;
        let v = n.value.clone();
        r.track(id);
        v
    });
    if let Some(v) = ready {
        return v;
    }
    has_to_be(id);
    refresh(id);
    let v = rt(|r| {
        r.track(id);
        r.node(id).value.clone()
    });
    v.expect("oi-ui: signal depends on itself")
}
/// What an app can get wrong is found out while nothing is locked: see `fail.rs`.
#[track_caller]
fn has_to_be(id: Id) {
    let is = rt(|r| r.try_node(id).is_some());
    assert!(is, "oi-ui: used a signal after the component that owns it was removed")
}

fn refresh(id: Id) {
    let (state, running) = rt(|r| {
        let n = r.node(id);
        let was = (n.state, n.has(Flag::Running));
        // It may be found to be up to date by something that's to be put back.
        if was.0 != State::Clean && !was.1 && r.is_lent(id) {
            r.borrowed.push(Box::new(move || {
                rt(|r| r.try_node(id).filter(|n| n.state < was.0).map(|n| n.state = was.0));
            }))
        }
        let n = r.node(id);
        if was == (State::Check, false) {
            n.set(Flag::Running, true);
            r.start(id)
        }
        was
    });
    if running {
        let on = rt(|r| r.goes_round(id));
        panic!("oi-ui: a value depends on itself: {on}")
    }
    if state == State::Clean {
        return;
    }
    if state == State::Check {
        let mut at = 0;
        // Nearly all of them are up to date, so those are passed over in one go. Once one has changed the others don't matter.
        while let Some((i, s, live)) = rt(|r| {
            let of = r
                .nodes
                .get(id.ix as usize)
                .filter(|n| n.is(id) && n.state != State::Dirty)?;
            of.sources.iter().enumerate().skip(at).find_map(|(i, s)| {
                match r.nodes.get(s.ix as usize).filter(|n| n.is(*s)) {
                    Some(n) if n.state == State::Clean => None,
                    n => Some((i, *s, n.is_some())),
                }
            })
        }) {
            at = i + 1;
            if live {
                refresh(s)
            } else {
                rt(|r| r.node(id).state = State::Dirty)
            }
        }
        let dirty = rt(|r| {
            r.stop();
            let late = r.was_late(id);
            let Some(n) = r.try_node(id) else { return false };
            n.set(Flag::Running, false);
            if n.state == State::Check && !late {
                n.state = State::Clean
            } else if n.state == State::Check && n.is_effect() {
                r.queue(id);
                return false;
            }
            n.state == State::Dirty
        });
        if !dirty {
            return;
        }
    }
    run(id);
}

/// What was running before a node, and whether that's an effect's first time.
struct Before {
    observer: Option<Id>,
    owner: Option<Id>,
    steady: Option<usize>,
    first: bool,
}
/// One node's value often takes many others that are made in here, each within the last. So all that's left waiting on the stack is what
/// it takes to go on.
fn run(id: Id) {
    let (compute, prev, before) = begin(id);
    let new = crate::deep(|| match compute {
        Compute::Held => None,
        Compute::Of(el, f) => el.upgrade().and_then(|e| f(&e, prev)),
        Compute::By(f) => f(prev.map(Value::shared)).map(Value::Shared),
    });
    end(id, new, before)
}
/// It's about to be worked out from what's to be put back. What it was and all that's in it are set aside for as long, so that nobody can
/// tell afterwards. Other than for what the app has worked out itself, it's enough that it's done again.
fn lend(id: Id) {
    let Some(is_derived) = rt(|r| r.is_lent(id).then(|| r.node(id).what == What::Derived)) else {
        return;
    };
    if !is_derived {
        return put_back(move || {
            rt(|r| r.try_node(id).map(|n| n.state = State::Dirty));
        });
    }
    rt(|r| {
        let row = r
            .borrower
            .map(Scope)
            .expect("only a row being made ahead is lent anything");
        let sources = r.node(id).sources.clone();
        r.unsubscribe(id);
        let n = r.node(id);
        let (value, newest) = (n.value.clone(), core::mem::replace(&mut n.newest, Half::MAX));
        let cleanups = n
            .rare
            .as_mut()
            .map(|r| core::mem::take(&mut r.cleanups))
            .unwrap_or_default();
        let mut kept = Vec::new();
        if n.set(Flag::Keeps, false) {
            let all: Vec<_> = r.kept.range((id, 0)..=(id, u32::MAX)).map(|k| *k.0).collect();
            kept.extend(all.into_iter().filter_map(|k| Some((k, r.kept.remove(&k)?))))
        }
        r.borrowed.push(Box::new(move || {
            if rt(|r| r.try_node(id).is_none()) {
                return;
            }
            // What was made for it cleans up as part of the row, so that's put back too.
            row.run(|| clear(id));
            let _was = rt(|r| {
                r.unsubscribe(id);
                for s in &sources {
                    if let Some(n) = r.try_node(*s) {
                        n.subs.insert(id);
                    }
                }
                let n = r.node(id);
                n.set(Flag::Keeps, !kept.is_empty());
                (n.sources, n.newest, n.state) = (sources, newest, State::Clean);
                if !cleanups.is_empty() {
                    n.rare().cleanups = cleanups
                }
                let was = core::mem::replace(&mut n.value, value);
                r.kept.extend(kept);
                was
            });
        }))
    })
}
#[inline(never)]
fn begin(id: Id) -> (Compute, Option<Value>, Before) {
    lend(id);
    let (steady, owns) = rt(|r| {
        let room = (!r.node(id).has(Flag::Steady)).then(|| r.unsubscribe(id));
        let n = r.node(id);
        let steady = room.is_none();
        if let Some(room) = room {
            n.sources = room
        }
        (steady, n.owns())
    });
    if owns {
        clear(id)
    }
    rt(|r| {
        let mut before = Before {
            observer: r.observer.replace(id),
            owner: r.owner.replace(id),
            steady: core::mem::replace(&mut r.steady, steady.then_some(r.reads.len())),
            first: false,
        };
        r.start(id);
        r.computed += 1;
        #[cfg(feature = "headless")]
        {
            let (epoch, most, _) = r.repeats;
            let n = r.node(id);
            n.runs = if n.runs.0 == epoch {
                (epoch, n.runs.1 + 1)
            } else {
                (epoch, 1)
            };
            if n.runs.1 > most {
                r.repeats = (epoch, r.node(id).runs.1, r.node(id).name())
            }
        }
        let n = r.node(id);
        before.first = n.is_effect() && !n.set(Flag::Touched, true);
        n.set(Flag::Running, true);
        // Up to date from here on, so an effect that writes what it read goes stale and runs again.
        // A steady one doesn't, and is still subscribed to what's only now being brought up to date.
        n.state = if steady { State::Dirty } else { State::Clean };
        let of = (n.compute.clone(), n.value.clone());
        r.starting += before.first as u32;
        (of.0, of.1, before)
    })
}
#[inline(never)]
fn end(id: Id, new: Option<Value>, before: Before) {
    // Letting go of what a closure holds may run anything, so that's for afterwards.
    let _done = rt(|r| {
        let from = core::mem::replace(&mut r.steady, before.steady);
        (r.observer, r.owner) = (before.observer, before.owner);
        if let Some(from) = from {
            // Whatever is out of date by now has to be looked into again. It may have been read for the first time, and then it had nobody
            // to tell.
            let is_due = (from..r.reads.len()).any(|i| {
                let s = r.reads[i];
                r.try_node(s).is_none_or(|n| n.state != State::Clean)
            });
            r.subscribe(id, from);
            if let Some(n) = r.try_node(id) {
                n.state = if is_due { State::Check } else { State::Clean }
            }
        }
        r.starting -= before.first as u32;
        r.stop();
        r.was_late(id);
        let is_lent = r.is_lent(id);
        let n = r.try_node(id)?;
        n.set(Flag::Running, false);
        if let Some(v) = new {
            n.value = Some(v);
            r.changed(id)
        }
        let n = r.node(id);
        (n.is_constant() && !n.owns() && !is_lent).then(|| core::mem::replace(&mut n.compute, Compute::Held))
    });
}

/// Runs something an app wrote in `home`, for whatever needs it.
#[inline]
pub(crate) fn written_in<R>(home: Option<Scope>, f: impl FnOnce() -> R) -> R {
    let was = rt(|r| {
        let from = r.reads.len();
        core::mem::replace(&mut r.at, home.map(|home| At { home, from }))
    });
    let v = f();
    rt(|r| r.at = was);
    v
}

/// For a function that an app gives for something else to run later on: runs those as written here.
pub(crate) fn as_written_here<R>() -> impl Fn(&dyn Fn() -> R) -> R {
    let home = rt(|r| r.at.map(|a| a.home).or(r.owner.map(Scope)));
    move |f| written_in(home, f)
}

impl Runtime {
    fn start(&mut self, id: Id) {
        let (from, outer) = (self.reads.len(), self.at.take());
        self.stack.push(Turn { id, from, outer })
    }
    fn stop(&mut self) {
        if let Some(t) = self.stack.pop() {
            self.at = t.outer
        }
    }
    #[cold]
    #[inline(never)]
    fn goes_round(&mut self, id: Id) -> String {
        let from = self.stack.iter().position(|s| s.id == id).unwrap_or(0);
        let on: Vec<_> = self.stack[from..].iter().map(|s| s.id).collect();
        self.describe(&on)
    }
    /// The node at `ix`, if there's one.
    fn at(&mut self, ix: Half) -> Option<Id> {
        self.nodes.get_mut(ix as usize).map(|n| Id {
            ix,
            generation: n.generation,
        })
    }
}
/// Has everything in there clean up, the innermost and newest first, while all of it's still there to be read.
fn farewell(id: Id) {
    let mut at = rt(|r| {
        let ix = r.try_node(id)?.newest;
        r.at(ix)
    });
    while let Some(o) = at {
        farewell(o);
        // A cleanup may have taken some of it away itself, and then it starts over. Those that are done have nothing left to do.
        at = rt(|r| {
            let ix = match r.try_node(o) {
                Some(n) => n.before,
                None => r.try_node(id)?.newest,
            };
            r.at(ix)
        })
    }
    // The last to be asked for goes first, as it may need what was there before it.
    while let Some(f) = rt(|r| r.try_node(id)?.rare.as_mut()?.cleanups.pop()) {
        f()
    }
}
/// Takes apart everything a node created on its last run, newest first.
fn clear(id: Id) {
    if !rt(|r| r.node(id).owns()) {
        return;
    }
    rt(|r| r.batch += 1);
    untrack(|| farewell(id));
    rt(|r| r.batch -= 1);
    empty(id)
}
fn empty(id: Id) {
    while let Some(last) = rt(|r| {
        let ix = r.try_node(id)?.newest;
        r.at(ix)
    }) {
        remove(last)
    }
    if rt(|r| r.try_node(id).is_some_and(|n| n.set(Flag::Keeps, false))) {
        // Letting go of one runs whatever code it needs for that, which may ask for something here.
        while let Some(k) = rt(|r| {
            let last = *r.kept.range((id, 0)..=(id, u32::MAX)).next_back()?.0;
            r.kept.remove(&last)
        }) {
            drop(k)
        }
    }
}

pub(crate) fn dispose(id: Id) {
    if rt(|r| r.try_node(id).is_none()) {
        return;
    }
    clear(id);
    remove(id)
}
/// Takes a node apart, with what it owns.
fn remove(id: Id) {
    if rt(|r| r.try_node(id).is_none()) {
        return;
    }
    rt(|r| {
        r.unsubscribe(id);
        r.disown(id);
        if r.node(id).is_effect() {
            r.ages.remove(&id);
        }
    });
    empty(id);
    if let Some(mut rare) = rt(|r| r.node(id).rare.take()) {
        for (_, p) in core::mem::take(&mut rare.paths) {
            remove(p)
        }
    }
    let dead = rt(|r| {
        let n = r.node(id);
        n.state = State::Gone;
        let dead = (n.value.take(), core::mem::replace(&mut n.compute, Compute::Held));
        n.subs = Subs::default();
        // Used up once it would start over, as something could still hold the first id it had.
        if id.generation < Half::MAX {
            r.free.push(id.ix)
        }
        dead
    });
    drop(dead);
}

impl Runtime {
    fn describe(&mut self, ids: &[Id]) -> String {
        let names: Vec<_> = ids
            .iter()
            .map(|i| {
                let n = self.node(*i);
                match &n.compute {
                    Compute::Of(el, _) => el
                        .upgrade()
                        .map_or(String::new(), |e| format!("#{}.{}", e.id, n.name())),
                    _ => n.name().into(),
                }
            })
            .collect();
        names.join(" → ")
    }
}

pub(crate) fn log_once(message: &str) {
    warn(message.into())
}
pub(crate) fn warn(message: String) {
    if rt(|r| r.warnings.contains(&message)) {
        return;
    }
    crate::log(&message);
    rt(|r| r.warnings.push(message));
}

/// Every distinct warning so far. Tests and agents read this.
pub fn warnings() -> Vec<String> {
    rt(|r| r.warnings.clone())
}

/// How many computations have ever run. Tests use it to prove work isn't repeated.
pub fn computed() -> u64 {
    rt(|r| r.computed)
}

/// The nodes behind a value, as an indented tree.
pub(crate) fn explain(id: Id, depth: usize) -> String {
    fn go(r: &mut Runtime, id: Id, left: usize, indent: usize, out: &mut String) {
        let Some(n) = r.try_node(id) else { return };
        let value = n.value.as_ref().map_or("…".into(), |v| {
            let v = match v {
                Value::Size(f) => return format!("{f}"),
                Value::Shared(v) => v,
            };
            if let Some(f) = v.downcast_ref::<f32>() {
                format!("{f}")
            } else if let Some(b) = v.downcast_ref::<bool>() {
                format!("{b}")
            } else if let Some(s) = v.downcast_ref::<crate::Str>() {
                format!("{s:?}")
            } else {
                "(…)".into()
            }
        });
        out.push_str(&format!("{:indent$}{} = {value}\n", "", n.name()));
        if left > 0 {
            let mut said = BTreeSet::new();
            for s in n.sources.clone().into_iter().filter(|s| said.insert(*s)) {
                go(r, s, left - 1, indent + 2, out)
            }
        }
    }
    let mut out = String::new();
    rt(|r| go(r, id, depth, 0, &mut out));
    out
}

pub(crate) fn dispose_later(id: Id) {
    rt(|r| r.garbage.push(id))
}
pub(crate) fn collect_garbage() {
    for id in rt(|r| core::mem::take(&mut r.garbage)) {
        dispose(id)
    }
}

/// The node that ran most since the last call, and how often. One means nothing was ever solved twice.
#[cfg(feature = "headless")]
pub fn watch_repeats() -> (u32, &'static str) {
    rt(|r| {
        let (epoch, most, name) = r.repeats;
        r.repeats = (epoch + 1, 0, "");
        (most, name)
    })
}

/// How many live nodes there are of each kind, most first.
#[cfg(feature = "headless")]
pub fn census() -> Vec<(&'static str, usize)> {
    let mut count = alloc::collections::BTreeMap::new();
    rt(|r| {
        for n in r.nodes.iter().filter(|n| n.is_live()) {
            *count.entry(n.name()).or_insert(0) += 1
        }
    });
    let mut out: Vec<_> = count.into_iter().collect();
    out.sort_by_key(|c| core::cmp::Reverse(c.1));
    out
}

/// Leaves `f`'s writes out of `writes`.
pub(crate) fn quietly(f: impl FnOnce()) {
    let n = rt(|r| r.writes);
    f();
    rt(|r| r.writes = n)
}

/// How many writes there have been. Unchanged means nothing on screen can have moved.
pub(crate) fn writes() -> u64 {
    rt(|r| r.writes)
}

/// A property of an element, as a node. `slot` remembers it.
pub(crate) fn property(slot: &core::cell::Cell<Id>, name: &'static str, el: &Rc<El>, f: Solve) -> Value {
    #[inline(never)]
    fn first(name: &'static str, el: &Rc<El>, f: Solve) -> Id {
        el.scope
            .run(|| rt(|r| r.create(name, None, Compute::Of(Rc::downgrade(el), f))))
    }
    if slot.get() == Id::NONE {
        slot.set(first(name, el, f))
    }
    read(slot.get())
}
/// Solves every element property and container query again, for when what a unit means has changed.
pub(crate) fn invalidate_layout() {
    rt(|r| {
        let all = r
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_live() && n.has(Flag::Scaled));
        let all = all
            .map(|(ix, n)| {
                (
                    Id {
                        ix: ix as Half,
                        generation: n.generation,
                    },
                    State::Dirty,
                )
            })
            .collect();
        r.stale(all)
    })
}

pub(crate) fn live_nodes() -> usize {
    rt(|r| r.nodes.len() - r.free.len())
}

/// What goes by when something changed as much as by what it is now, among all that follows from a signal: effects, which arm of an `if`
/// is there, and what eases towards something that moves. Whatever asks for layout isn't looked into.
pub(crate) fn historians(of: Id) -> Vec<Id> {
    rt(|r| {
        // Each is in `all` once, with what's still to be gone through at the end.
        let (mut found, mut all) = (Vec::new(), core::mem::take(&mut r.follow));
        all.push(of);
        let mut at = 0;
        while let Some(id) = all.get(at).copied() {
            at += 1;
            let mut nth = 0;
            while let Some(s) = r.try_node(id).and_then(|n| n.subs.0.get(nth).copied()) {
                nth += 1;
                let Some(n) = r
                    .try_node(s)
                    .filter(|n| n.state == State::Clean && !n.has(Flag::Steady))
                else {
                    continue;
                };
                // Every ease follows the clock itself. One that also follows something else that moves is come across again for that.
                let is = matches!(n.what, What::Effect | What::Branch) || n.what == What::Ease && id != of;
                if !n.set(Flag::Marked, true) {
                    all.push(s)
                }
                if is && r.ahead_in(s).is_none() {
                    found.push(s)
                }
            }
        }
        for id in all.drain(..) {
            if let Some(n) = r.try_node(id) {
                n.set(Flag::Marked, false);
            }
        }
        r.follow = all;
        // Each only once, the first time.
        found.retain(|id| !r.node(*id).set(Flag::Marked, true));
        for id in &found {
            r.node(*id).set(Flag::Marked, false);
        }
        found
    })
}
/// Has those notice what changed. Whether any did something about it, other than to ease differently, and whether that was to have something
/// else in an `if`.
pub(crate) fn notice(all: &[Id], change: impl FnOnce()) -> (bool, bool) {
    let before: SmallVec<[_; 8]> = all.iter().map(|id| arm(*id)).collect();
    // Effects run right after, in their own order.
    let wrote = batch(|| {
        change();
        writes()
    });
    for id in all {
        if rt(|r| r.try_node(*id).is_some_and(|n| !n.is_effect())) {
            refresh(*id)
        }
    }
    let picked = all.iter().zip(before).any(|(id, was)| arm(*id) != was);
    (picked || writes() != wrote, picked)
}

/// Has everything that goes by when something changed know of it now: effects, which arm of an `if` is there, and what eases. None of that
/// is laid out. Whether something else is there in an `if` now.
pub(crate) fn tell_all() -> bool {
    let mut picked = false;
    for _ in 0..16 {
        batch(|| ());
        let mut all = rt(|r| core::mem::take(&mut r.late_to_know));
        if all.is_empty() {
            rt(|r| r.late_to_know = all);
            break;
        }
        for id in all.drain(..) {
            // Whether it may can be what takes it away.
            if rt(|r| {
                r.try_node(id)
                    .is_some_and(|n| n.state != State::Clean && !n.has(Flag::Running))
            }) && may_run(id)
                && rt(|r| r.try_node(id).is_some())
            {
                let was = arm(id);
                refresh(id);
                picked |= arm(id) != was
            }
        }
        rt(|r| {
            // Room for the next, unless there are some already.
            if r.late_to_know.is_empty() {
                r.late_to_know = all
            }
        })
    }
    picked
}
/// Which arm of an `if` or `match` is there, if that's what it is.
fn arm(id: Id) -> Option<*const ()> {
    rt(|r| match r.try_node(id)? {
        Node {
            what: What::Branch,
            value: Some(Value::Shared(v)),
            ..
        } => Some(Rc::as_ptr(v).cast::<()>()),
        _ => None,
    })
}
/// Whether effects are queued, for when it's safe to run them.
pub(crate) fn effects_waiting() -> bool {
    rt(|r| !r.effects.is_empty())
}

/// Whether effect `e` may run. What it's in comes first, from the outside in: an effect around it may take it away
/// when it runs again, and what the condition of an `if` rules out must never be seen inside.
fn may_run(e: Id) -> bool {
    let around = rt(|r| {
        let (mut around, mut at) = (SmallVec::<[_; 4]>::new(), r.try_node(e).and_then(|n| n.owner()));
        while let Some(id) = at
            && let Some(n) = r.try_node(id)
        {
            let stays = n.rare.as_ref().and_then(|r| r.stays.clone());
            if stays.is_some() || n.is_effect() && n.state != State::Clean {
                around.push((id, stays))
            }
            at = n.owner();
        }
        around
    });
    around.into_iter().rev().all(|(id, stays)| match stays {
        Some(stays) => written_in(Some(Scope(id)), || untrack(|| stays())),
        None => {
            if rt(|r| r.try_node(id).is_some()) {
                refresh(id)
            }
            true
        }
    })
}
/// Layout has caught up with an `if`, a `match` or a `for`, so what was held in there has gone or may run.
pub(crate) fn release() {
    rt(|r| {
        for id in core::mem::take(&mut r.held) {
            r.queue(id)
        }
    })
}

/// Whether what's being worked out is in a row that was only made ready. It is again once that's used.
pub(crate) fn is_early() -> bool {
    rt(|r| {
        let Some(Turn { id, .. }) = r.stack.last().copied() else {
            return false;
        };
        let Some(row) = r.ahead_in(id) else { return false };
        r.fresh(row).waiting.insert(id);
        true
    })
}

/// Whether there are rows whose effects wait for that.
pub(crate) fn has_unsettled() -> bool {
    rt(|r| !r.fresh.is_empty())
}
/// All that's in new rows has been built, so their effects run. That's when they do whether a row was made ready before or not.
pub(crate) fn settle() {
    rt(|r| {
        for row in core::mem::take(&mut r.fresh) {
            let new = r.try_node(row).and_then(|n| n.rare().new.take());
            for id in new.map(|n| n.effects).unwrap_or_default() {
                r.queue(id)
            }
        }
    })
}

fn flush() {
    if rt(|r| r.batch > 0 || !r.stack.is_empty() || core::mem::replace(&mut r.flushing, true)) {
        return;
    }
    let (mut ran, mut runs) = (0, alloc::collections::BTreeMap::new());
    while let Some((_, e)) = rt(|r| r.effects.pop_front()) {
        ran += 1;
        // Counting each one costs, so it only starts once something looks off.
        if ran > 1000 {
            let n: &mut u32 = runs.entry(e).or_default();
            *n += 1;
            if *n > 100 {
                rt(|r| {
                    if let Some(n) = r.try_node(e) {
                        n.state = State::Clean
                    }
                });
                warn("infinite effect loop stopped: an effect writes to a signal that it, or another effect in the loop, reads. Signals keep their latest values.".into());
                continue;
            }
        }
        if rt(|r| r.try_node(e).is_none_or(|n| n.state == State::Clean)) {
            continue;
        }
        crate::fail::run(|| {
            if !may_run(e) {
                rt(|r| r.held.push(e))
            } else if rt(|r| r.try_node(e).is_some()) {
                refresh(e)
            }
        })
    }
    rt(|r| r.flushing = false);
}

/// How things were before something that may fail. See `fail.rs`.
pub(crate) struct Mark {
    observer: Option<Id>,
    owner: Option<Id>,
    steady: Option<usize>,
    reads: usize,
    stack: usize,
    at: Option<At>,
    changing: usize,
    borrowed: usize,
    batch: u32,
    unnoticed: u32,
    starting: u32,
    calling: usize,
    borrower: Option<Id>,
    making: Option<Id>,
    is_inside: bool,
    readying: bool,
    flushing: bool,
    noting: bool,
    called: bool,
    recalled: Known,
    building: Building,
}
#[cfg_attr(bare, expect(dead_code, reason = "nothing can be caught there"))]
pub(crate) fn mark() -> Mark {
    rt(|r| Mark {
        observer: r.observer,
        owner: r.owner,
        steady: r.steady,
        reads: r.reads.len(),
        stack: r.stack.len(),
        at: r.at,
        changing: r.changing.len(),
        borrowed: r.borrowed.len(),
        batch: r.batch,
        unnoticed: r.unnoticed,
        starting: r.starting,
        calling: r.calling,
        borrower: r.borrower,
        making: r.making,
        is_inside: r.is_inside,
        readying: r.readying,
        flushing: r.flushing,
        noting: r.noting,
        called: r.called,
        recalled: r.recalled.clone(),
        building: crate::element::building(),
    })
}
/// Has everything as it was, but for what has been written. Says what was running, and what that went by.
#[cfg_attr(bare, expect(dead_code, reason = "nothing can be caught there"))]
pub(crate) fn reset(m: Mark) -> (Option<Scope>, Vec<Id>) {
    crate::element::go_back(m.building);
    let said = rt(|r| {
        let mut from = Vec::new();
        let innermost = r.at.map(|a| a.home).or(r.owner.map(Scope));
        // Something an app keeps outside of its UI isn't in anything that could show it, so it's about whatever asked.
        let around = r.stack[m.stack..].iter().rev();
        let around: Vec<_> = around
            .flat_map(|t| [Some(Scope(t.id)), t.outer.map(|a| a.home)])
            .collect();
        let mut around = core::iter::once(innermost).chain(around).flatten();
        let home = around.find(|s| r.boundary(s.0).is_some()).or(innermost);
        // What it went by: that of the innermost, and of those that asked for it, up to and with the first that isn't just a value. Layout
        // and paint go by a lot more, so of those it's only what was read for that one thing.
        let (ran, mut at) = (r.stack.split_off(m.stack), core::mem::replace(&mut r.at, m.at));
        let (mut is_own, mut end) = (true, r.reads.len());
        for Turn { id, from: start, outer } in ran.iter().copied().rev() {
            r.was_late(id);
            let read = at.and_then(|a| r.reads.get(a.from.max(start)..end)).unwrap_or_default();
            let read = if is_own { read.to_vec() } else { Vec::new() };
            (at, end) = (outer, start);
            let Some(n) = r.try_node(id) else { continue };
            if is_own && !n.has(Flag::Steady) {
                from.extend(&n.sources)
            }
            from.extend(read);
            is_own &= n.what == What::Derived;
            n.set(Flag::Running, false);
            if n.state == State::Clean {
                n.state = State::Dirty
            }
            if n.is_effect() {
                if r.boundary(id).is_some() {
                    r.queue(id)
                } else {
                    // Nothing takes it away, so it would never stop. It runs again once something it goes by changes.
                    r.node(id).state = State::Clean
                }
            }
        }
        // Where things are and how large isn't what broke it, and that changes as soon as something else shows instead.
        from.retain(|id| !ran.iter().any(|n| n.id == *id));
        from.retain(|id| r.try_node(*id).is_some_and(|n| !matches!(n.compute, Compute::Of(..))));
        r.reads.truncate(m.reads);
        r.changing.truncate(m.changing);
        (r.observer, r.owner, r.steady) = (m.observer, m.owner, m.steady);
        (r.batch, r.unnoticed, r.starting, r.calling) = (m.batch, m.unnoticed, m.starting, m.calling);
        (r.making, r.is_inside, r.readying, r.flushing) = (m.making, m.is_inside, m.readying, m.flushing);
        (r.noting, r.called, r.recalled) = (m.noting, m.called, m.recalled);
        (home, from)
    });
    while let Some(back) = rt(|r| (r.borrowed.len() > m.borrowed).then(|| r.borrowed.pop()).flatten()) {
        back()
    }
    rt(|r| r.borrower = m.borrower);
    said
}
/// How often anything has come from elsewhere, like input, a reply, or time going by for something that moves. As long as this stays the
/// same, whatever happens only comes of what has happened already.
pub(crate) fn news() -> u64 {
    rt(|r| r.news)
}
pub(crate) fn is_news() {
    rt(|r| r.news += 1)
}
/// Whether this is part of a callback.
pub(crate) fn is_called() -> bool {
    rt(|r| r.called)
}
pub(crate) fn calling(f: impl FnOnce()) {
    rt(|r| r.called = true);
    f();
    rt(|r| r.called = false)
}
/// Says that something is broken, whatever is going on. A row that was only made ready is made again when it's needed, and found out then.
pub(crate) fn ailing(home: Scope, f: impl FnOnce()) {
    let was = rt(|r| {
        if let Some(row) = r.ahead_in(home.0) {
            r.fresh(row).spoilt = true
        }
        core::mem::replace(&mut r.is_ailing, true)
    });
    f();
    rt(|r| r.is_ailing = was)
}
/// Goes by all of these that are still there, other than what time it is.
pub(crate) fn watch(all: &[Id]) {
    let now = crate::animate::clocks().now.id;
    for id in all {
        if *id != now && rt(|r| r.try_node(*id).is_some()) {
            // One that fails by now is something else to go by as well.
            let _ = crate::fail::guard(|| read(*id));
        }
    }
}

/// Groups writes, so effects run once, after all of them.
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    rt(|r| r.batch += 1);
    let out = f();
    rt(|r| r.batch -= 1);
    flush();
    out
}

/// Reads inside `f` don't subscribe the caller.
pub fn untrack<R>(f: impl FnOnce() -> R) -> R {
    let saved = rt(|r| r.observer.take());
    let out = f();
    rt(|r| r.observer = saved);
    out
}

/// Makes rows ready. Until each is used, whatever is read for it counts, also what's only looked at once.
pub(crate) fn readying<R>(f: impl FnOnce() -> R) -> R {
    rt(|r| r.readying = true);
    let out = batch(|| untrack(f));
    rt(|r| r.readying = false);
    out
}
/// Does something for a row that's only made ready, and then takes back whatever that did to anything outside of it.
pub(crate) fn unnoticed<R>(f: impl FnOnce() -> R) -> R {
    let (from, making) = rt(|r| {
        r.unnoticed += 1;
        (r.borrowed.len(), r.making)
    });
    let out = f();
    // The last first, as something may have been written to twice.
    while let Some(back) = rt(|r| (r.borrowed.len() > from).then(|| r.borrowed.pop()).flatten()) {
        back()
    }
    rt(|r| {
        r.unnoticed -= 1;
        r.making = making;
        if r.unnoticed == 0 {
            r.borrower = None
        }
    });
    out
}
/// Something was written to that's to be put back: see `unnoticed`.
pub(crate) fn put_back(f: impl FnOnce() + 'static) {
    rt(|r| r.borrowed.push(Box::new(f)))
}

/// Says so if something is read that hadn't been put back yet when this was called. For what's remembered, `nth` is which.
fn early(id: Id, nth: u32) {
    let is = rt(|r| {
        // Whether `a` is one part of `b`.
        let part = |r: &Runtime, a: Id, b: Id| {
            let n = r.nodes.get(a.ix as usize).filter(|n| n.is(a));
            n.is_some_and(|n| n.sources.contains(&b) && n.rare.as_ref().is_some_and(|r| r.write.is_some()))
        };
        r.changing.iter().take(r.calling).any(|c| {
            let signals = nth == 0 && c.1 == 0;
            *c == (id, nth) || signals && (part(r, c.0, id) || part(r, id, c.0))
        })
    });
    if is {
        warn(EARLY.into())
    }
}
/// One part of something that's borrowed can be read and written to while another is, though that goes through all of it.
fn part<R>(f: impl FnOnce() -> R) -> R {
    let before = rt(|r| core::mem::take(&mut r.calling));
    let out = f();
    rt(|r| r.calling = before);
    out
}
/// Runs a callback while something may not have been put back yet, and says so if it reads that.
#[doc(hidden)]
pub fn called<R>(f: impl FnOnce() -> R) -> R {
    let before = rt(|r| {
        let now = r.changing.len();
        core::mem::replace(&mut r.calling, now)
    });
    let out = f();
    rt(|r| r.calling = before);
    out
}

/// What some signals were.
pub(crate) type Known = Vec<(Id, Value)>;
/// Everything `f` reads, and what that is now.
pub(crate) fn known(f: impl Fn() + 'static) -> Known {
    let scope = Scope::new();
    let s = scope.run(|| {
        let s = Signal::memo("known", move |_| {
            let before = rt(|r| core::mem::replace(&mut r.noting, true));
            f();
            rt(|r| r.noting = before);
            Some(())
        });
        s.peek();
        s.id
    });
    let known = rt(|r| {
        let ids = r.node(s).sources.clone();
        ids.iter()
            .filter_map(|i| Some((*i, r.try_node(*i)?.value.clone()?)))
            .collect()
    });
    scope.dispose();
    known
}
/// Runs `f`, for which what has gone since is still what it was.
pub(crate) fn recalling<R>(known: &Known, f: impl FnOnce() -> R) -> R {
    let before = rt(|r| core::mem::replace(&mut r.recalled, known.clone()));
    let out = f();
    rt(|r| r.recalled = before);
    out
}

/// Runs now, and again whenever something it read changes.
///
/// Running doesn't mean that anyone has seen it: rows of a `for` are in the interface a little before they can be seen.
pub fn effect(f: impl Fn() + 'static) {
    let id = make_effect(f);
    rt(|r| r.queue(id));
    flush()
}
/// The same, but ahead of all others that wait to run.
pub(crate) fn effect_now(f: impl Fn() + 'static) {
    refresh(make_effect(f))
}
fn make_effect(f: impl Fn() + 'static) -> Id {
    rt(|r| {
        let id = r.create(
            "effect",
            None,
            Compute::By(Rc::new(move |_| {
                f();
                None
            })),
        );
        r.node(id).what = What::Effect;
        id
    })
}

/// Runs when the surrounding component, branch or effect goes away. As with effects, that's only in what has been in the interface: a row
/// that was made ready and never got there has nothing to clean up.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    rt(|r| {
        let Some(o) = r.owner else { return };
        let f = move || crate::fail::clean_up(f);
        let f: Box<dyn FnOnce()> = if r.ahead_in(o).is_none() {
            Box::new(f)
        } else {
            Box::new(move || {
                let is_unseen = rt(|r| {
                    let row = r.ahead_in(o);
                    // If it's only part of the row that goes, it did count on this.
                    row.map(|row| r.fresh(row).spoilt = true).is_some()
                });
                if !is_unseen {
                    f()
                }
            })
        };
        r.node(o).rare().cleanups.push(f)
    })
}
/// The same for what the library itself has to let go of, whether it has been there or not.
pub(crate) fn on_end(f: impl FnOnce() + 'static) {
    rt(|r| {
        let Some(o) = r.owner else { return };
        let f: Box<dyn FnOnce()> = if r.ahead_in(o).is_none() {
            Box::new(f)
        } else {
            // It may go without ever having been in its list. Then it's as with all else it does: nothing outside of it notices.
            Box::new(move || {
                let was = rt(|r| {
                    let is = r.ahead_in(o).is_some();
                    is.then(|| (r.owner.replace(o), core::mem::replace(&mut r.readying, true)))
                });
                unnoticed(f);
                if let Some(was) = was {
                    rt(|r| (r.owner, r.readying) = was)
                }
            })
        };
        r.node(o).rare().cleanups.push(f)
    })
}
/// Whether what's going on is for a row that's only made ready, which it's no good for after this: it looks at something that nobody tells
/// it about, or can't wait.
pub(crate) fn spoil() -> bool {
    rt(|r| {
        let row = r.row_made_ready();
        row.map(|row| r.spoil(row)).is_some()
    })
}
/// Whether a row that was made ready has written to something that isn't part of it since this was last asked.
pub(crate) fn meddled() -> bool {
    rt(|r| core::mem::take(&mut r.meddled))
}
/// The same, but only for what's worked out for such a row and isn't part of it.
pub(crate) fn spoil_from_outside() -> bool {
    rt(|r| r.owner.is_some_and(|o| r.ahead_in(o).is_none())) && spoil()
}

/// Owns signals; dropping what's inside is explicit via `dispose`.
#[derive(Clone, Copy, PartialEq)]
pub struct Scope(Id);

impl Scope {
    pub fn new() -> Self {
        Scope(rt(|r| r.create("scope", None, Compute::Held)))
    }
    pub fn run<R>(self, f: impl FnOnce() -> R) -> R {
        let saved = rt(|r| (r.owner.replace(self.0), r.observer.take()));
        let out = f();
        rt(|r| (r.owner, r.observer) = saved);
        out
    }
    pub fn dispose(self) {
        dispose(self.0);
        flush()
    }
    /// Whether `s` was made right in here.
    pub(crate) fn made<T>(self, s: Signal<T>) -> bool {
        rt(|r| r.try_node(s.id).is_some_and(|n| n.owner == self.0))
    }
    /// One for a row of a `for`, which notices whether the app writes to anything in it. With `ahead` it's only made ready, and isn't in the
    /// list until it's `used`.
    pub(crate) fn row(ahead: bool) -> Self {
        let s = Self::new();
        rt(|r| {
            r.node(s.0).what = What::Row;
            r.fresh(s.0).ahead = ahead;
            if ahead {
                (r.making, r.is_inside) = (Some(s.0), false)
            }
        });
        s
    }
    /// There's more to make ready of this.
    pub(crate) fn goes_on(self) {
        rt(|r| (r.making, r.is_inside) = (Some(self.0), true))
    }
    /// It isn't in its list any more, and only ready for when it's used.
    pub(crate) fn set_aside(self) {
        rt(|r| r.fresh(self.0).ahead = true)
    }
    /// Effects inside only run while `f` says it's going to stay.
    pub(crate) fn stays(self, f: Rc<dyn Fn() -> bool>) {
        rt(|r| r.node(self.0).rare().stays = Some(f))
    }
    /// Whether a row that was made ready is still what would be made now.
    pub(crate) fn is_good(self) -> bool {
        rt(|r| r.node(self.0).state == State::Clean) && !self.is_spoilt()
    }
    /// Whether it did something that only one in its list may, so there was no use in making it ready.
    pub(crate) fn is_spoilt(self) -> bool {
        rt(|r| {
            let rare = r.node(self.0).rare.as_ref();
            rare.and_then(|r| r.new.as_ref()).is_some_and(|n| n.spoilt)
        })
    }
    /// It isn't any use after what it did.
    pub(crate) fn spoil(self) {
        rt(|r| r.fresh(self.0).spoilt = true)
    }
    /// It's in its list from here on.
    pub(crate) fn used(self) {
        rt(|r| {
            r.fresh.push(self.0);
            let new = r.fresh(self.0);
            if core::mem::take(&mut new.ahead) {
                let waiting = core::mem::take(&mut new.waiting);
                r.unsubscribe(self.0);
                r.node(self.0).state = State::Clean;
                let mut todo = Vec::new();
                waiting.mark(State::Dirty, &mut todo);
                r.stale(todo)
            }
        })
    }
    /// Whether it's in a row that was only made ready.
    pub(crate) fn is_ahead(self) -> bool {
        rt(|r| r.ahead_in(self.0).is_some())
    }
    /// Which item of a list the row is for.
    pub(crate) fn shows<T>(self, item: Signal<T>) {
        rt(|r| {
            r.node(self.0).value = Some(Value::Shared(Rc::new(item.id)));
            r.node(item.id).set(Flag::Shown, true);
        })
    }
    pub(crate) fn touched(self) -> bool {
        rt(|r| r.try_node(self.0).is_some_and(|n| n.has(Flag::Touched)))
    }
    pub(crate) fn is_live(self) -> bool {
        rt(|r| r.try_node(self.0).is_some())
    }
    /// The one around everything, where nothing's ever held up. What's made there has to be disposed.
    pub(crate) fn outermost() -> Option<Self> {
        rt(|r| {
            let mut at = r.owner?;
            while let Some(o) = r.node(at).owner() {
                at = o
            }
            Some(Scope(at))
        })
    }
    pub(crate) fn current() -> Option<Self> {
        rt(|r| r.owner).map(Scope)
    }
    pub(crate) fn id(self) -> Id {
        self.0
    }
    /// What's made in here goes to `b` when it fails.
    pub(crate) fn goes_to(self, b: Rc<Boundary>) {
        rt(|r| r.node(self.0).rare().boundary = Some(b))
    }
    /// All that this is in, from the nearest on.
    pub(crate) fn boundaries(self) -> Vec<Rc<Boundary>> {
        rt(|r| r.boundaries(self.0))
    }
    /// The nearest that takes what fails in here, if that's further in than `end`.
    pub(crate) fn boundary(self, end: Option<Self>) -> Option<Rc<Boundary>> {
        let (b, of) = rt(|r| r.boundary(self.0))?;
        // The same if it's `end` that has it, or something around that.
        let is_in = |end: Self| of != end.0 && rt(|r| r.is_within(of, end.0));
        end.is_none_or(is_in).then_some(b)
    }
}

/// Lasts as long as what it's made in and can be copied around, like a signal. But it never changes, so nothing has to wait for
/// it, and it isn't part of the graph.
pub(crate) struct Kept<T: 'static> {
    home: Scope,
    nth: u32,
    t: PhantomData<fn() -> T>,
}
impl<T> Clone for Kept<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Kept<T> {}
impl<T> Kept<T> {
    pub fn new(v: T) -> Self {
        let home = Scope::current().filter(|s| s.is_live()).unwrap_or_else(Scope::new);
        let v: Shared = Rc::new(v);
        let nth = rt(|r| {
            r.nth = r.nth.wrapping_add(1);
            r.node(home.0).set(Flag::Keeps, true);
            r.kept.insert((home.0, r.nth), v);
            r.nth
        });
        Kept {
            home,
            nth,
            t: PhantomData,
        }
    }
    #[track_caller]
    pub fn get(self) -> Rc<T> {
        let v = rt(|r| r.kept.get(&(self.home.0, self.nth)).cloned());
        let v = v.expect("oi-ui: used a callback after the component that owns it was removed");
        v.downcast()
            .expect("a callback is called with the type it was made for")
    }
    pub fn home(self) -> Scope {
        self.home
    }
    /// Runs `f` as part of whatever this was made in. When a row that's only made ready asks for it, that's as part of the row, so that what
    /// it does is held to the same and what it makes goes along with it. The row is no good after that.
    pub fn at_home<R>(self, f: impl FnOnce() -> R) -> R {
        let row = rt(|r| r.is_off_limits(self.home.0).then(|| r.row_made_ready()).flatten());
        row.map_or(self.home, Scope).run(f)
    }
}

/// What a prop that isn't `mut` is given. Nobody else has what's only made for it here, and so nobody writes to it.
#[doc(hidden)]
pub fn given<T>(v: impl Into<Signal<T>>) -> Signal<T> {
    let before = rt(|r| r.newest);
    let s = v.into();
    let ours =
        rt(|r| r.newest == s.id && before != s.id && r.node(s.id).rare.as_ref().is_none_or(|n| n.write.is_none()));
    if ours { s.read_only() } else { s }
}

/// A hook in plain Rust may write to whatever it's given, so something nobody may write to goes there as a copy that follows it.
#[doc(hidden)]
pub trait Apart: Sized {
    fn apart(self) -> Self {
        self
    }
}
impl<T> Apart for Signal<T> {}
impl<T: Clone + PartialEq> Signal<T> {
    // Rust prefers this to the trait's.
    #[doc(hidden)]
    pub fn apart(self) -> Self {
        let (fixed, constant) = rt(|r| {
            let n = r.node(self.id);
            (n.has(Flag::ReadOnly), n.is_constant())
        });
        match (fixed, constant) {
            (false, _) => self,
            (_, true) => Signal::new(self.get()),
            _ => Signal::derive(move || self.get()),
        }
    }
}

/// Behind `constant!`.
#[doc(hidden)]
pub struct Constant<T: 'static>(core::cell::OnceCell<Signal<T>>);
impl<T> Constant<T> {
    #[expect(clippy::new_without_default, reason = "it's for a static")]
    pub const fn new() -> Self {
        Constant(core::cell::OnceCell::new())
    }
    /// Not for any closure, so that there's one of these for a type and not for each prop.
    pub fn get(&self, make: fn() -> Signal<T>) -> Signal<T> {
        *self.0.get_or_init(|| {
            let around = rt(|r| r.owner.take());
            let made = make();
            rt(|r| r.owner = around);
            made
        })
    }
}

/// Runs `f` with an owner, for using signals outside a component (tests, non-UI code).
pub fn root<R>(f: impl FnOnce() -> R) -> R {
    Scope::new().run(f)
}

/// Gives everything inside a value for `ctx` to find. Only one that's given as `Mut` can be written to from there.
pub fn provide<T: 'static>(value: impl Given<T>) {
    let given = value.given();
    rt(|r| {
        if let Some(o) = r.owner {
            r.node(o).rare().context.push((TypeId::of::<T>(), Rc::new(given)))
        }
    })
}
/// What can be provided: a signal, and whether it may be written to.
#[doc(hidden)]
pub trait Given<T: 'static> {
    fn given(self) -> (Signal<T>, bool);
}
impl<T> Given<T> for Signal<T> {
    fn given(self) -> (Signal<T>, bool) {
        (self, false)
    }
}
impl<T> Given<T> for Mut<T> {
    fn given(self) -> (Signal<T>, bool) {
        (self.0, true)
    }
}

/// The nearest provided `T`. With none, its default, which is then the same one for everything that asks.
pub fn ctx<T: Default + 'static>() -> Signal<T> {
    find().0
}
/// The same for `mut x := ctx(T)`, which writes to it. If that wasn't meant to be, it's a value of its own from there on.
#[doc(hidden)]
pub fn ctx_mut<T: Default + Clone + PartialEq + 'static>() -> Signal<T> {
    let (found, written) = find::<T>();
    if written {
        return found;
    }
    warn(format!(
        "a `{0}` that's provided without a `mut` isn't written to by what's inside: write `<provide {{mut x}}>`, or leave out the `mut` in `mut x := ctx({0})`",
        core::any::type_name::<T>().rsplit("::").next().unwrap_or_default()
    ));
    Signal::named("ctx", move || found.get()).derived()
}
fn find<T: Default + 'static>() -> (Signal<T>, bool) {
    let mut last = None;
    let found = rt(|r| {
        let mut at = r.owner;
        while let Some(id) = at {
            last = at;
            let n = r.node(id);
            if let Some((_, v)) = n
                .rare
                .as_ref()
                .and_then(|r| r.context.iter().rev().find(|(t, _)| *t == TypeId::of::<T>()))
            {
                return Some(v.clone());
            }
            at = n.owner();
        }
        None
    });
    match found {
        Some(v) => *v
            .downcast::<(Signal<T>, bool)>()
            .expect("contexts are found by their type"),
        // Held by the outermost there is, so that it lasts as long as any of them.
        None => last.map_or_else(
            || (Signal::new(T::default()), true),
            |id| {
                Scope(id).run(|| {
                    let v = Signal::new(T::default());
                    provide(Mut(v));
                    (v, true)
                })
            },
        ),
    }
}

/// A tracked value. Copy, so closures just capture it. Derived signals are the same type.
pub struct Signal<T: 'static> {
    pub(crate) id: Id,
    t: PhantomData<fn() -> T>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Signal<T> {}
impl<T> PartialEq for Signal<T> {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

impl<T> From<T> for Signal<T> {
    fn from(v: T) -> Self {
        Signal::new(v)
    }
}
impl From<i32> for Signal<f32> {
    fn from(v: i32) -> Self {
        Signal::new(v as f32)
    }
}
impl From<i32> for Signal<Num> {
    fn from(v: i32) -> Self {
        Signal::new(v.into())
    }
}
impl From<f64> for Signal<Num> {
    fn from(v: f64) -> Self {
        Signal::new(v.into())
    }
}
impl From<&str> for Signal<Str> {
    fn from(v: &str) -> Self {
        Signal::new(v.into())
    }
}
impl<T, const N: usize> From<[T; N]> for Signal<Vec<T>> {
    fn from(v: [T; N]) -> Self {
        Signal::new(v.into())
    }
}
impl From<Signal<&'static str>> for Signal<Str> {
    fn from(v: Signal<&'static str>) -> Self {
        Signal::named("text", move || (*v.it()).into()).derived()
    }
}

/// A signal that's lent to a component to write to: `<Check value={mut done} />`, or `Check::props().value(Mut(done))`.
/// A prop that's declared `mut` takes nothing less.
///
/// ```
/// # use oi_ui::prelude::*;
/// ui! {
///     Flip(mut on: bool) = <v onClick={|| on = !on} />
///     Lights() =
///         mut lit := false
///         <Flip on={mut lit} />
///     Same(mut on: bool) = <Flip mut on />
/// }
/// ```
/// It has to be said at both ends:
/// ```compile_fail,E0277
/// # use oi_ui::prelude::*;
/// # ui! { Flip(mut on: bool) = <v onClick={|| on = !on} /> }
/// ui! {
///     Lights() =
///         mut lit := false
///         <Flip on={lit} />
/// }
/// ```
/// ```compile_fail,E0596
/// # use oi_ui::prelude::*;
/// # ui! { Flip(mut on: bool) = <v onClick={|| on = !on} /> }
/// ui! {
///     Lights() =
///         lit := false
///         <Flip on={mut lit} />
/// }
/// ```
/// A component that writes to what it's given can't be handed something to only read. It can have a copy, which follows that and is
/// written to until it changes again:
/// ```
/// # use oi_ui::prelude::*;
/// # ui! { Flip(mut on: bool) = <v onClick={|| on = !on} /> }
/// ui! {
///     Many(n: i32) =
///         mut many := n > 3
///         <Flip on={mut many} />
/// }
/// ```
/// What's written to has to be `mut` where it's declared, whether that's done by hand or by the library:
/// ```compile_fail,E0596
/// # use oi_ui::prelude::*;
/// ui! {
///     Counts() =
///         mut n := 0
///         twice := n * 2
///         <v onClick={|| twice = n} />
/// }
/// ```
/// ```compile_fail,E0277
/// # use oi_ui::prelude::*;
/// ui! {
///     Field() =
///         mut draft := ""
///         <input value={draft} />
/// }
/// ```
/// What's borrowed from something can't be used any more once that's written to:
/// ```compile_fail,E0499
/// # use oi_ui::prelude::*;
/// ui! {
///     Counts() =
///         mut xs := vec![1]
///         <v onClick={|| { let r = &mut xs; xs.push(2); r.push(3) }} />
/// }
/// ```
/// ```compile_fail,E0499
/// # use oi_ui::prelude::*;
/// ui! {
///     Counts() =
///         mut xs := vec![1]
///         <v onClick={|| if let Some(x) = xs.last_mut() { xs.push(2); *x = 3 }} />
/// }
/// ```
/// It works as it does in Rust, which is what checks it: a `mut` covers everything in it, however deep, and one that isn't needed gets a
/// warning.
/// ```
/// # use oi_ui::prelude::*;
/// # #[derive(Clone, PartialEq)] struct Card { tags: Vec<Str>, done: bool }
/// # #[derive(Clone, PartialEq)] struct Column { cards: List<Card> }
/// # #[derive(Clone, PartialEq)] struct Board { columns: List<Column>, size: (i32, Vec<Vec<bool>>) }
/// # ui! { Flip(mut on: bool) = <v onClick={|| on = !on} /> }
/// ui! {
///     All(mut board: Board) =
///         for mut column in board.columns {
///             for mut card in column.cards.filter(|c| !c.done) { <Flip on={mut card.done} /> }
///             <v onClick={|| column.cards.push(Card { tags: Vec::new(), done: false })} />
///             for mut card in column.cards { <v onClick={|| card.tags.push("new".into())} /> }
///         }
///         <Flip on={mut board.size.1[0][2]} />
///         <v onClick={|| board.size.1[0][2] = true} />
/// }
/// ```
/// ```compile_fail,E0596
/// # use oi_ui::prelude::*;
/// # #[derive(Clone, PartialEq)] struct Todo { done: bool }
/// ui! {
///     All(todos: List<Todo>) =
///         open := todos.filter(|t| !t.done)
///         for mut t in open { <v onClick={|| t.done = true} /> }
/// }
/// ```
/// ```compile_fail,E0596
/// # use oi_ui::prelude::*;
/// ui! { More(names: List<Str>) = <v onClick={|| names.push("one".into())} /> }
/// ```
/// ```compile_fail,E0596
/// # use oi_ui::prelude::*;
/// ui! { More(names: Vec<Str>) = <v onClick={|| names[0] = "one".into()} /> }
/// ```
/// ```compile_fail
/// #![deny(unused_mut)]
/// # use oi_ui::prelude::*;
/// ui! { Names(mut names: List<Str>) = <text>{names.len()}</> }
/// ```
/// Nothing can be lent to a prop that isn't `mut`:
/// ```compile_fail,E0277
/// # use oi_ui::prelude::*;
/// ui! {
///     Lamp(on: bool) = <v opacity={if on { 1 } else { 0 }} />
///     Lights() =
///         mut lit := false
///         <Lamp on={mut lit} />
/// }
/// ```
pub struct Mut<T: 'static>(pub Signal<T>);

/// What a `mut` prop takes: a signal it may write to, or a value to start with, which is then its own.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "this is written to, so it takes a signal of `{T}` that's lent with `mut`",
    label = "`{Self}` isn't",
    note = "write `{{mut x}}`, where `x` is declared as `mut x := ..`",
    note = "for something to only read, `mut x := ..` can also be a copy that follows it: `mut x := n > 3`"
)]
pub trait IntoMut<T: 'static> {
    fn signal(self) -> Signal<T>;
}
impl<T> IntoMut<T> for Mut<T> {
    fn signal(self) -> Signal<T> {
        self.0
    }
}
#[diagnostic::do_not_recommend]
impl<T: 'static> IntoMut<T> for T {
    fn signal(self) -> Signal<T> {
        self.into()
    }
}
#[diagnostic::do_not_recommend]
impl<T: 'static, const N: usize> IntoMut<Vec<T>> for [T; N] {
    fn signal(self) -> Signal<Vec<T>> {
        self.into()
    }
}
/// The same values that other props turn into what they need.
macro_rules! starts {
    ($($from:ty => $to:ty),*) => { $(#[diagnostic::do_not_recommend] impl IntoMut<$to> for $from {
        fn signal(self) -> Signal<$to> {
            self.into()
        }
    })* };
}
starts!(i32 => f32, i32 => Num, f64 => Num, &str => Str);

/// What `ui!` calls a method on when it's written on a signal: only to look at, or for one that's `mut`, to change as well.
/// Options and results are mostly used up by their methods, as in `name.unwrap_or_default()`, so those come as a copy.
#[doc(hidden)]
pub trait Look<T: 'static>: Sized {
    fn look(self) -> NotMut<T>;
    fn look_mut(self) -> Held<T>;
}
impl<T: 'static> Look<T> for Signal<T> {
    #[track_caller]
    fn look(self) -> NotMut<T> {
        self.seen()
    }
    #[track_caller]
    fn look_mut(self) -> Held<T> {
        self.held()
    }
}
impl<T: 'static> Look<T> for Untracked<T> {
    fn look(self) -> NotMut<T> {
        NotMut(self.peek())
    }
    fn look_mut(self) -> Held<T> {
        self.held()
    }
}
macro_rules! copied {
    ($($of:ident <$($t:ident),*> $to:ty),*) => { $(
        // Rust prefers these to the trait's.
        impl<$($t: Clone + 'static),*> $of<$to> {
            #[doc(hidden)]
            #[track_caller]
            pub fn look(self) -> $to {
                self.get()
            }
            #[doc(hidden)]
            #[track_caller]
            pub fn look_mut(self) -> $to {
                self.get()
            }
        }
    )* };
}
copied!(Signal<T> Option<T>, Signal<T, E> Result<T, E>, Untracked<T> Option<T>, Untracked<T, E> Result<T, E>);

/// The value of a signal that isn't `mut`, which is why nothing can be changed in it. That's what the compiler then says, so this is
/// named after it. It has no methods of its own that could stand in front of the value's, as `Rc` does with `min` or `cmp`.
#[doc(hidden)]
pub struct NotMut<T>(Rc<T>);
impl<T> core::ops::Deref for NotMut<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
/// The value of one that is. Changing it changes the signal, once this is dropped. Only looking at it counts as reading, so that an effect
/// that adds something to a list doesn't go by that list.
#[doc(hidden)]
pub struct Held<T: 'static> {
    was: Rc<T>,
    now: Option<(T, PutBack<T>)>,
    of: Home<T>,
}
/// Given what it was, what it is now and where that goes. Only something that's compared and cloned has one, so it's made along with the copy.
type PutBack<T> = fn(&Rc<T>, T, Home<T>);
const LOST: &str = "something was written to while a method that changes it wasn't done with it, as in `if let Some(x) = it.next() { it = .. }`, and that write is lost. Give what the method returns a name first: `let x = it.next();`";
const EARLY: &str = "something was read while a method that changes it wasn't done with it, as in `if let Some(x) = it.next() { show(it, x) }`, so what's read is from before that. Give what the method returns a name first: `let x = it.next();`";
enum Home<T: 'static> {
    Signal(Signal<T>),
    Untracked(Untracked<T>),
}
impl<T> Clone for Home<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Home<T> {}
impl<T> core::ops::Deref for Held<T> {
    type Target = T;
    #[track_caller]
    fn deref(&self) -> &T {
        match (&self.now, self.of) {
            (Some((now, _)), _) => now,
            (None, Home::Signal(s)) => {
                read(s.id);
                &self.was
            }
            (None, Home::Untracked(_)) => &self.was,
        }
    }
}
impl<T> Home<T> {
    fn id(self) -> (Id, u32) {
        match self {
            Home::Signal(s) => (s.id, 0),
            Home::Untracked(u) => (u.0.home.0, u.0.nth),
        }
    }
}
impl<T: Clone + PartialEq> core::ops::DerefMut for Held<T> {
    fn deref_mut(&mut self) -> &mut T {
        let (was, of) = (&self.was, self.of);
        &mut self
            .now
            .get_or_insert_with(|| {
                rt(|r| r.changing.push(of.id()));
                (T::clone(was), |was, now, of| {
                    if **was == now {
                        return;
                    }
                    let there = match of {
                        Home::Signal(s) => s.peek(),
                        Home::Untracked(u) => u.peek(),
                    };
                    if cfg!(debug_assertions) && !Rc::ptr_eq(&there, was) {
                        warn(LOST.into())
                    }
                    match of {
                        Home::Signal(s) => s.set(now),
                        Home::Untracked(u) => u.set(now),
                    }
                })
            })
            .0
    }
}
impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        if let Some((now, put)) = self.now.take() {
            rt(|r| {
                let at = r.changing.iter().rposition(|i| *i == self.of.id());
                at.map(|i| r.changing.remove(i))
            });
            put(&self.was, now, self.of)
        }
    }
}

/// Keeps one of those for as long as something borrowed from it is used, as in `if let Some(x) = xs.first_mut() { .. }`. It's put back once
/// that's over, and ahead of anything else that's done to it. If what was borrowed is used after that, it doesn't compile, as in Rust.
#[doc(hidden)]
pub struct Hold<H>(Option<H>);
/// What a method is called on: that, or for an option, which its methods use up, the copy itself.
#[doc(hidden)]
pub trait Lends: Sized {
    type To<'a>
    where
        Self: 'a;
    fn lend(of: &mut Option<Self>) -> Self::To<'_>;
}
impl<T> Lends for Held<T> {
    type To<'a> = &'a mut Self;
    fn lend(of: &mut Option<Self>) -> &mut Self {
        of.as_mut().expect("it is there until it is used up")
    }
}
macro_rules! used_up {
    ($($of:ident <$($t:ident),*>),*) => { $(
        impl<$($t: 'static),*> Lends for $of<$($t),*> {
            type To<'a> = Self;
            fn lend(of: &mut Option<Self>) -> Self {
                of.take().expect("it is used up only once")
            }
        }
    )* };
}
used_up!(Option<T>, Result<T, E>);
impl<H: Lends> Hold<H> {
    #[expect(clippy::new_without_default, reason = "only macros make one")]
    pub fn new() -> Self {
        Hold(None)
    }
    pub fn start<S>(&mut self, of: S, make: impl FnOnce(S) -> H) -> H::To<'_> {
        self.finish();
        self.0 = Some(make(of));
        H::lend(&mut self.0)
    }
    pub fn finish(&mut self) {
        self.0 = None
    }
}

/// `untracked mut x := ..`: something to remember that nothing on screen goes by, like what a value was the last time. Writing to it
/// wakes nothing, and it isn't part of the graph.
///
/// ```
/// # use oi_ui::prelude::*;
/// ui! {
///     Page(at: i32) =
///         mut forward := true
///         untracked mut last := at
///         effect(|| {
///             if at != last {
///                 forward = at > last;
///                 last = at
///             }
///         })
///         <text>{if forward { "on to" } else { "back to" }} " {at}"</>
/// }
/// ```
/// Anything that's shown or worked out from one would be out of date the next moment, so that doesn't compile:
/// ```compile_fail
/// # use oi_ui::prelude::*;
/// ui! {
///     Page(at: i32) =
///         untracked mut last := at
///         effect(|| last = at)
///         <text>{last}</>
/// }
/// ```
pub struct Untracked<T: 'static>(Kept<RefCell<Rc<T>>>);
impl<T> Clone for Untracked<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Untracked<T> {}
impl<T: 'static> Untracked<T> {
    pub fn new(value: T) -> Self {
        Untracked(Kept::new(RefCell::new(Rc::new(value))))
    }
    pub fn peek(self) -> Rc<T> {
        if cfg!(debug_assertions) {
            early(self.0.home.0, self.0.nth)
        }
        // Nothing tells when it changes.
        rt(|r| r.is_off_limits(self.0.home.0));
        self.0.get().borrow().clone()
    }
    #[doc(hidden)]
    pub fn check(self) {
        if cfg!(debug_assertions) && rt(|r| r.changing.contains(&(self.0.home.0, self.0.nth))) {
            warn(EARLY.into())
        }
    }
    pub fn get(self) -> T
    where
        T: Clone,
    {
        (*self.peek()).clone()
    }
    pub fn set(self, value: T) {
        let is_lent = rt(|r| {
            let is = r.is_off_limits(self.0.home.0);
            if !is && r.starting == 0 {
                r.touch(self.0.home.0)
            }
            is
        });
        let (it, value) = (self.0.get(), Rc::new(value));
        // What was there may do anything as it goes, such as write to this.
        let was = it.replace(value);
        if is_lent {
            put_back(move || drop(it.replace(was)))
        }
    }
    pub fn update(self, f: impl FnOnce(&mut T))
    where
        T: Clone,
    {
        let mut v = self.get();
        f(&mut v);
        self.set(v)
    }
    #[doc(hidden)]
    pub fn held(self) -> Held<T> {
        Held {
            was: self.peek(),
            now: None,
            of: Home::Untracked(self),
        }
    }
}

/// What can be worked out from signals: anything that's `PartialEq`. It's here so that the compiler can say what to do about the rest.
///
/// ```compile_fail,E0277
/// # use oi_ui::prelude::*;
/// ui! { Pick(x: bool, a: On, b: On) = <v onClick={if x { a } else { b }} /> }
/// ```
/// ```
/// # use oi_ui::prelude::*;
/// ui! { Pick(x: bool, a: On, b: On) = <v onClick={|| if x { a() } else { b() }} /> }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be worked out from signals, as there's no telling whether it changed",
    label = "this reads a signal",
    note = "to choose between callbacks, do it when they're called: `|| if x {{ a() }} else {{ b() }}`",
    note = "a type of your own needs `#[derive(PartialEq)]`"
)]
pub trait Compared {
    fn same(&self, other: &Self) -> bool;
}
#[diagnostic::do_not_recommend]
impl<T: PartialEq> Compared for T {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl<T: 'static> Signal<T> {
    pub(crate) fn from_id(id: Id) -> Self {
        Signal { id, t: PhantomData }
    }

    pub fn new(value: T) -> Self {
        Self::from_id(rt(|r| {
            r.create("signal", Some(Value::Shared(Rc::new(value))), Compute::Held)
        }))
    }

    /// Lazy and memoized: dependents only wake when the result differs.
    pub fn derive(f: impl Fn() -> T + 'static) -> Self
    where
        T: Compared,
    {
        Self::memo("derived", move |prev| {
            let new = f();
            prev.is_none_or(|p| !p.same(&new)).then_some(new)
        })
        .derived()
    }

    pub(crate) fn named(name: &'static str, f: impl Fn() -> T + 'static) -> Self
    where
        T: PartialEq,
    {
        Self::memo(name, move |prev| {
            let new = f();
            (prev != Some(&new)).then_some(new)
        })
    }

    pub(crate) fn memo(name: &'static str, f: impl Fn(Option<&T>) -> Option<T> + 'static) -> Self {
        let compute = Compute::By(Rc::new(move |prev| {
            f(prev.as_ref().and_then(|p| p.downcast_ref())).map(|v| Rc::new(v) as Shared)
        }));
        Self::from_id(rt(|r| r.create(name, None, compute)))
    }

    /// A derived signal that goes by how things are laid out.
    pub(crate) fn scaled(name: &'static str, f: impl Fn() -> T + 'static) -> Self
    where
        T: PartialEq,
    {
        Self::named(name, f).rescaled()
    }
    /// Signs up for what it read only once it's done. For what never writes to what it reads.
    pub(crate) fn steady(self) -> Self {
        rt(|r| r.node(self.id).set(Flag::Steady, true));
        self
    }
    /// Solved again whenever how large text or a pixel is changes.
    pub(crate) fn rescaled(self) -> Self {
        rt(|r| r.node(self.id).set(Flag::Scaled, true));
        self
    }

    /// Notes that it's the app that has it worked out: see `What::Derived`.
    pub(crate) fn derived(self) -> Self {
        rt(|r| r.node(self.id).what = What::Derived);
        self
    }
    /// Notes that this goes by when what it reads changed.
    pub(crate) fn picks(self) -> Self {
        rt(|r| r.node(self.id).what = What::Branch);
        self
    }
    /// Has nobody write to it from here on.
    #[doc(hidden)]
    pub fn read_only(self) -> Self {
        rt(|r| r.node(self.id).set(Flag::ReadOnly, true));
        self
    }
    pub(crate) fn eases(self) -> Self {
        rt(|r| r.node(self.id).what = What::Ease);
        self
    }

    /// The value by shared pointer: no copy, and nothing stays locked.
    #[track_caller]
    pub fn it(self) -> Rc<T> {
        read(self.id)
            .shared()
            .downcast()
            .expect("a signal keeps the type it was made with")
    }
    #[track_caller]
    pub fn get(self) -> T
    where
        T: Clone,
    {
        (*self.it()).clone()
    }
    pub fn peek(self) -> Rc<T> {
        untrack(|| self.it())
    }

    #[doc(hidden)]
    #[track_caller]
    pub fn seen(self) -> NotMut<T> {
        NotMut(self.it())
    }
    #[doc(hidden)]
    #[track_caller]
    pub fn held(self) -> Held<T> {
        Held {
            was: self.peek(),
            now: None,
            of: Home::Signal(self),
        }
    }

    /// Says so if this is being changed, as reading it then gives what it was before.
    #[doc(hidden)]
    pub fn check(self) {
        if cfg!(debug_assertions) && rt(|r| r.changing.contains(&(self.id, 0))) {
            warn(EARLY.into())
        }
    }

    /// Replaces the value. On a derived signal this overrides it until a dependency changes.
    /// Writing what's already there does nothing.
    pub fn set(self, value: T)
    where
        T: PartialEq,
    {
        if *self.peek() != value {
            self.put(Rc::new(value), true)
        }
    }
    pub(crate) fn is_live(self) -> bool {
        rt(|r| r.try_node(self.id).is_some())
    }
    /// Like `set`, for what isn't state of the app's own: it comes again by itself.
    pub(crate) fn sync(self, value: T)
    where
        T: PartialEq,
    {
        if *self.peek() != value {
            self.put(Rc::new(value), false)
        }
    }

    fn put(self, value: Shared, ours: bool) {
        if rt(|r| r.node(self.id).has(Flag::ReadOnly)) {
            return warn(
                "something that isn't `mut` was written to, which does nothing. Lend it with `&mut x`, where `x` is declared as `mut x := ..`"
                    .into(),
            );
        }
        // From outside of everything, as by what a platform calls back.
        if ours && rt(|r| r.owner.is_none()) {
            is_news()
        }
        if let Some(w) = rt(|r| r.node(self.id).rare.as_ref().and_then(|r| r.write.clone())) {
            return w(value);
        }
        self.put_here(value, ours)
    }
    /// Like `sync`, even if what's written to this goes elsewhere.
    pub(crate) fn follow(self, value: T)
    where
        T: PartialEq,
    {
        if *self.peek() != value {
            self.put_here(Rc::new(value), false)
        }
    }
    /// Whether it's to be left as it is, by what's going on: see `Runtime::is_off_limits`.
    pub(crate) fn is_off_limits(self) -> bool {
        rt(|r| r.is_off_limits(self.id))
    }
    /// Has it hold something else until that's taken back.
    fn lend(self, value: Shared) {
        rt(|r| {
            let n = r.node(self.id);
            let was = n.value.replace(Value::Shared(value));
            let mut todo: Vec<_> = n.paths().iter().map(|p| (p.1, State::Dirty)).collect();
            n.subs.mark(State::Dirty, &mut todo);
            r.borrowed.push(Box::new(move || {
                rt(|r| r.try_node(self.id).map(|n| core::mem::replace(&mut n.value, was)));
            }));
            r.stale(todo)
        })
    }
    fn put_here(self, value: Shared, ours: bool) {
        has_to_be(self.id);
        if rt(|r| r.node(self.id).state != State::Clean) {
            refresh(self.id)
        }
        if self.is_off_limits() {
            return self.lend(value);
        }
        rt(|r| {
            r.writes += 1;
            debug_assert!(
                r.is_ailing || !r.reads.contains(&self.id),
                "written to by layout or paint that read it: {}",
                r.node(self.id).name()
            );
            if ours && r.starting == 0 {
                r.touch(self.id)
            }
            r.node(self.id).value = Some(Value::Shared(value));
            r.changed(self.id);
            // Everything focused inside this value may differ now.
            let lenses = r.node(self.id).paths().iter().map(|p| (p.1, State::Dirty)).collect();
            r.stale(lenses);
        });
        #[cfg(target_family = "wasm")]
        crate::web::changed();
        flush();
    }

    /// Changes the value where it is, without copying it unless something else holds on to it. Always counts as a change.
    pub(crate) fn edit(self, f: impl FnOnce(&mut T))
    where
        T: Clone,
    {
        // What's to be put back stays where it is, and `f` gets a copy.
        has_to_be(self.id);
        let is_lent = self.is_off_limits();
        let Some(Value::Shared(value)) = rt(|r| {
            let value = &mut r.node(self.id).value;
            if is_lent { value.clone() } else { value.take() }
        }) else {
            return;
        };
        let mut value: Rc<T> = value.downcast().expect("a signal keeps the type it was made with");
        // It's back in any case, however far `f` got.
        let done = crate::fail::guard(|| f(Rc::make_mut(&mut value)));
        self.put(value, true);
        if let Err(e) = done {
            e.throw()
        }
    }
    pub fn update(self, f: impl FnOnce(&mut T))
    where
        T: Clone + PartialEq,
    {
        let mut v = (*self.peek()).clone();
        f(&mut v);
        self.set(v)
    }

    /// A signal for one part of this one, reading and writing through it. Only wakes when that part changes.
    pub fn at<U: Clone + PartialEq + 'static>(
        self,
        path: &'static str,
        get: fn(&T) -> &U,
        get_mut: fn(&mut T) -> &mut U,
    ) -> Signal<U>
    where
        T: Clone + PartialEq,
    {
        if cfg!(debug_assertions) && rt(|r| r.changing.iter().take(r.calling).any(|c| *c == (self.id, 0))) {
            warn(EARLY.into())
        }
        let (keeper, there) = rt(|r| {
            let keeper = r.keeper(self.id);
            let there = r.node(keeper).paths().iter().find(|p| p.0 == path).map(|p| p.1);
            (keeper, there.filter(|id| r.try_node(*id).is_some()))
        });
        if let Some(id) = there {
            return Signal::from_id(id);
        }
        // Lives as long as what keeps it, whoever asked first.
        let saved = rt(|r| {
            let owner = if keeper == self.id {
                r.node(self.id).owner()
            } else {
                Some(keeper)
            };
            core::mem::replace(&mut r.owner, owner)
        });
        let s = Signal::named(path, move || part(|| get(&self.it()).clone())).derived();
        rt(|r| {
            r.owner = saved;
            let fixed = r.node(self.id).has(Flag::ReadOnly);
            r.node(s.id).set(Flag::ReadOnly, fixed);
            r.node(s.id).rare().write = Some(Rc::new(move |v: Shared| {
                let v = v
                    .downcast_ref::<U>()
                    .expect("a signal keeps the type it was made with")
                    .clone();
                part(|| self.update(|t| *get_mut(t) = v))
            }));
            r.node(keeper).rare().paths.push((path, s.id));
        });
        s
    }

    /// One that's read with one function and written to with another. This is a last resort: whoever writes to it can't tell that anything
    /// else happens, and nothing makes the two agree. To do something whenever a value changes, use an `effect`. To have one that follows
    /// another but can be written to, `mut x := y` will do. What's left is another way to write the same thing, best kept in a hook:
    /// ```
    /// # use oi_ui::prelude::*;
    /// ui! {
    ///     use_fahrenheit(mut celsius: f32) -> Signal<f32> =
    ///         Signal::split(|| celsius * 1.8 + 32.0, |f| celsius = (f - 32.0) / 1.8)
    ///
    ///     Heat(mut celsius: f32) =
    ///         mut fahrenheit := use_fahrenheit(&mut celsius)
    ///         <v onClick={|| fahrenheit += 1.0} />
    /// }
    /// ```
    pub fn split(get: impl Fn() -> T + 'static, set: impl Fn(T) + 'static) -> Self
    where
        T: Clone + PartialEq,
    {
        Self::named("split", get).derived().written(move |v| set(v.clone()))
    }

    /// Has what's written to this go to `f` instead.
    pub(crate) fn written(self, f: impl Fn(&T) + 'static) -> Self {
        rt(|r| {
            r.node(self.id).rare().write = Some(Rc::new(move |v: Shared| {
                f(v.downcast_ref().expect("a signal keeps the type it was made with"))
            }))
        });
        self
    }
    pub(crate) fn is_stale(self) -> bool {
        rt(|r| r.node(self.id).state != State::Clean)
    }
    /// Whether anything reads this and has kept up with it. What's out of sight stays subscribed, but isn't worked out again.
    pub(crate) fn is_followed(self) -> bool {
        rt(|r| {
            let Some(node) = r.nodes.get(self.id.ix as usize) else {
                return false;
            };
            node.subs.0.iter().any(|s| {
                r.nodes
                    .get(s.ix as usize)
                    .is_some_and(|n| n.is(*s) && n.state == State::Clean)
            })
        })
    }
    pub(crate) fn has_subscribers(self) -> bool {
        rt(|r| !r.node(self.id).subs.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_goes_by_what_never_changes() {
        root(|| {
            let (fixed, on): (Signal<i32>, _) = (given(5), Signal::new(1));
            let twice = Signal::derive(move || fixed.get() * 2).read_only();
            let sum = Signal::derive(move || twice.get() + on.get());
            assert_eq!(sum.get(), 11);
            assert!(!fixed.has_subscribers() && !twice.has_subscribers() && on.has_subscribers());
            on.set(2);
            assert_eq!(sum.get(), 12);
        })
    }
}
