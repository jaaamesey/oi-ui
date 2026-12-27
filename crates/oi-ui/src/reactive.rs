//! One lazy dependency graph. Signals, UI structure, layout properties and paint are all nodes in it.
//!
//! Values are pulled: writing only marks dependents stale, reading recomputes what's needed, once.
//! The graph has no loops: `layout.rs` explains why sizes can't make one.
//!
//! What's in a row of an `atomic` list isn't in the graph, only the row is: see `atomic.rs`.

use crate::text::Shaped;
use crate::{
    Str,
    blocks::Blocks,
    element::{El, Num},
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

mod atomic;
use atomic::{Atom, Cell};
pub(crate) use atomic::{Before, Ids};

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
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Has them go stale because of `of`, which whatever they are is told if it needs to know.
    fn mark(&self, of: Id, state: State, out: &mut Vec<(Id, State)>) {
        for s in &self.0 {
            if s.is_atom() {
                out.push((of, state))
            }
            out.push((*s, state))
        }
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
    /** Is made in an atomic row, but what it owns stands on its own in the graph. */
    Apart,
}

/// A value and how it's worked out, wherever that's kept.
struct Work {
    generation: Half,
    /// `Half::MAX` if nothing does.
    owner: Half,
    what: What,
    state: State,
    /// Being evaluated right now.
    running: bool,
    /// Whether any `Kept` was made in it.
    keeps: bool,
    /// Only while something goes through many of them: whether it has come by this one.
    marked: bool,
    value: Option<Value>,
    compute: Compute,
}
impl Work {
    fn is_live(&self) -> bool {
        self.state != State::Gone
    }
    /// Whether it's still what an id was given to.
    #[inline]
    fn is(&self, id: Id) -> bool {
        self.is_live() && self.generation == id.generation
    }
    fn is_effect(&self) -> bool {
        self.what == What::Effect
    }
}

struct Node {
    work: Work,
    /// Depends on what a unit is worth, which isn't tracked.
    scaled: bool,
    /// On a row, whether the app has written to anything in it since. On an effect, whether it ever ran.
    touched: bool,
    /// Never writes what it reads, so what it reads is noted down and only signed up for afterwards, where it
    /// differs from last time. Layout and the frame are, and it hardly ever does.
    steady: bool,
    /// Whether a row of a `for` ever showed it. Few signals are what one shows.
    shown: bool,
    /// Which atomic row it's in, or is. `Half::MAX` for none.
    row: Half,
    /// Only for people to read, so it's left out where memory is short.
    #[cfg(not(bare))]
    name: &'static str,
    sources: SmallVec<[Id; 2]>,
    subs: Subs,
    /// What it owns is a chain through the nodes themselves: the newest of them, and on each the ones made after and before it.
    /// An atomic row has its own list.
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
    paths: Vec<(&'static str, Id)>,
    /// For an arm of an `if` or `match`, or a row: whether it'll still be there once layout has caught up.
    stays: Option<Rc<dyn Fn() -> bool>>,
}
impl Node {
    fn name(&self) -> &'static str {
        #[cfg(not(bare))]
        return self.name;
        #[cfg(bare)]
        "a value"
    }
    /// Whether running it again takes anything apart. Mostly it doesn't.
    fn owns(&self) -> bool {
        self.newest != Half::MAX || self.keeps || self.rare.as_ref().is_some_and(|r| !r.cleanups.is_empty())
    }
    fn rare(&mut self) -> &mut Rare {
        self.rare.get_or_insert_default()
    }
    fn paths(&self) -> &[(&'static str, Id)] {
        self.rare.as_ref().map_or(&[], |r| &r.paths)
    }
}
impl core::ops::Deref for Node {
    type Target = Work;
    fn deref(&self) -> &Work {
        &self.work
    }
}
impl core::ops::DerefMut for Node {
    fn deref_mut(&mut self) -> &mut Work {
        &mut self.work
    }
}

#[derive(Default)]
struct Runtime {
    nodes: Blocks<Node>,
    free: Vec<Half>,
    /** Where generations begin, so that none comes again after `trim`. */
    first: Half,
    /// What's in atomic rows, and those rows.
    cells: Blocks<Cell>,
    free_cells: Vec<Half>,
    atoms: Vec<Atom>,
    free_atoms: Vec<Half>,
    observer: Option<Id>,
    owner: Option<Id>,
    /// What the steady ones have read so far, those running inside others after them, and where the observer's begin if it's one.
    steady: Option<usize>,
    reads: Vec<Id>,
    /// Room for `stale`, which runs for every value that changes.
    todo: Vec<(Id, State)>,
    /// Nodes being evaluated right now, outermost first.
    stack: Vec<Id>,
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
    /// What goes by when it was that something changed, and hasn't noticed yet.
    late_to_know: Vec<Id>,
    /// Room for `historians`, which is asked in every frame.
    follow: (Vec<Id>, Vec<Id>),
    flushing: bool,
    batch: u32,
    warnings: Vec<String>,
    /// Removed list items, kept until the interface has let go of them.
    garbage: Vec<Id>,
    /// What some that are gone last were, for as long as something that outlived them asks.
    recalled: Known,
    computed: u64,
    writes: u64,
    /// Above zero while an effect runs for the first time. What it writes then, it would write again.
    starting: u32,
    #[cfg(feature = "headless")]
    repeats: (u64, u32, &'static str),
}

const GONE: &str = "oi-ui: used a signal after the component that owns it was removed";

local!(static RT: RefCell<Runtime> = RefCell::new(Runtime::default()));

fn rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    RT.with(|r| f(&mut r.borrow_mut()))
}

impl Runtime {
    #[inline]
    fn try_node(&mut self, id: Id) -> Option<&mut Node> {
        self.nodes.get_mut(id.ix as usize).filter(|n| n.is(id))
    }
    #[track_caller]
    #[inline]
    fn node(&mut self, id: Id) -> &mut Node {
        self.try_node(id).expect(GONE)
    }
    /// The value behind an id, be it in the graph or in an atomic row.
    #[inline]
    fn try_work(&mut self, id: Id) -> Option<&mut Work> {
        match id.cell() {
            Some(ix) => self.cells.get_mut(ix).map(|c| &mut c.work),
            None => self.nodes.get_mut(id.ix as usize).map(|n| &mut n.work),
        }
        .filter(|w| w.is(id))
    }
    #[track_caller]
    #[inline]
    fn work(&mut self, id: Id) -> &mut Work {
        self.try_work(id).expect(GONE)
    }
    /// The same without anything to change, for looking at several.
    #[inline]
    fn look(&self, id: Id) -> Option<&Work> {
        match id.cell() {
            Some(ix) => self.cells.get(ix).map(|c| &c.work),
            None => self.nodes.get(id.ix as usize).map(|n| &n.work),
        }
        .filter(|w| w.is(id))
    }
    /// What owns it, if anything does.
    #[inline]
    fn owner(&mut self, id: Id) -> Option<Id> {
        let ix = self.try_work(id)?.owner;
        self.at(ix)
    }
    fn create(&mut self, name: &'static str, value: Option<Value>, compute: Compute) -> Id {
        let owner = self.owner.filter(|o| self.try_work(*o).is_some());
        match owner.and_then(|o| self.row(o.ix)) {
            Some(row) => self.create_cell(row, owner.unwrap(), value, compute),
            None => self.create_node(name, value, compute),
        }
    }
    /// One that's in the graph wherever it's made.
    #[cfg_attr(bare, expect(unused_variables, reason = "names are left out there"))]
    fn create_node(&mut self, name: &'static str, value: Option<Value>, compute: Compute) -> Id {
        let state = if matches!(compute, Compute::Held) {
            State::Clean
        } else {
            State::Dirty
        };
        let owner = self.owner.filter(|o| self.try_work(*o).is_some());
        let (row, of_layout) = (owner.and_then(|o| self.row(o.ix)), matches!(compute, Compute::Of(..)));
        let ix = self.free.pop().unwrap_or(self.nodes.next() as Half);
        let before = if let Some(row) = row {
            self.atoms[row as usize].all.push(ix);
            Half::MAX
        } else {
            owner.map_or(Half::MAX, |o| core::mem::replace(&mut self.node(o).newest, ix))
        };
        if let Some(b) = self.nodes.get_mut(before as usize) {
            b.after = ix
        }
        let old = self.nodes.get_mut(ix as usize);
        let generation = old.as_ref().map_or(self.first, |n| n.generation + 1);
        let node = Node {
            work: Work {
                generation,
                owner: owner.map_or(Half::MAX, |o| o.ix),
                what: What::Any,
                state,
                running: false,
                keeps: false,
                marked: false,
                value,
                compute,
            },
            scaled: of_layout,
            touched: false,
            steady: of_layout,
            shown: false,
            row: row.unwrap_or(Half::MAX),
            #[cfg(not(bare))]
            name,
            sources: SmallVec::new(),
            subs: Subs::default(),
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
        Id { ix, generation }
    }
    /// Takes a node out of the chain it's in.
    fn disown(&mut self, id: Id) {
        let owner = core::mem::replace(&mut self.work(id).owner, Half::MAX);
        if let Some(row) = self.row(owner) {
            return self.atoms[row as usize].forget(id.ix);
        }
        let n = self.node(id);
        let (after, before) = (n.after, n.before);
        if let Some(b) = self.nodes.get_mut(before as usize) {
            b.after = after
        }
        if let Some(a) = self.nodes.get_mut(after as usize) {
            a.before = before
        } else if let Some(o) = self.nodes.get_mut(owner as usize) {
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
        let Some(age) = self.ages.get(&id).copied() else { return };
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
            if id.is_atom() {
                // What it reads that changed is right behind it.
                let (root, _) = todo.pop().unwrap();
                self.reach(id, root, state, todo);
                continue;
            }
            if id.cell().is_some() {
                self.mark(id, state, todo);
                continue;
            }
            let Some(n) = self.try_node(id) else { continue };
            if n.running && n.state != State::Clean && !self.late.contains(&id) {
                self.late.push(id);
                let n = self.node(id);
                if state == State::Check || n.state == State::Dirty {
                    n.subs.mark(id, State::Check, todo)
                }
            }
            let n = self.node(id);
            if n.state >= state {
                continue;
            }
            let was_clean = n.state == State::Clean;
            n.state = state;
            if was_clean {
                n.subs.mark(id, State::Check, todo);
                if n.is_effect() {
                    self.queue(id)
                } else if matches!(n.what, What::Branch | What::Ease) {
                    self.late_to_know.push(id)
                }
            }
        }
    }
    fn changed(&mut self, id: Id) {
        let mut todo = core::mem::take(&mut self.todo);
        self.tell(id, State::Dirty, &mut todo);
        self.stale(todo)
    }
    /// Has whatever reads something go stale.
    fn tell(&mut self, id: Id, state: State, todo: &mut Vec<(Id, State)>) {
        match id.cell() {
            Some(_) => self.tell_row(id, state, todo),
            None => self.node(id).subs.mark(id, state, todo),
        }
    }
    /// Remembers that the rows around a node have state worth keeping.
    fn touch(&mut self, id: Id) {
        let mut at = Some(id);
        while let Some(id) = at {
            if let Some(n) = self.try_node(id) {
                n.touched |= n.what == What::Row
            }
            at = self.owner(id)
        }
    }
    /// What keeps the parts of a signal that are asked for: the row that shows it if that's where, so that they go along with it
    /// however long the list is. Or else the signal.
    fn keeper(&mut self, id: Id) -> Id {
        let mut at = self.owner.filter(|_| self.try_node(id).is_some_and(|n| n.shown));
        while let Some(o) = at
            && let Some(n) = self.try_work(o)
        {
            if n.what == What::Row && matches!(&n.value, Some(Value::Shared(v)) if v.downcast_ref() == Some(&id)) {
                return o;
            }
            at = self.owner(o)
        }
        id
    }
    /// Gives back what it read, emptied: it mostly reads as much again.
    fn unsubscribe(&mut self, id: Id) -> SmallVec<[Id; 2]> {
        let mut sources = core::mem::take(&mut self.node(id).sources);
        for s in sources.drain(..) {
            self.leave(s, id)
        }
        sources
    }
    fn track(&mut self, id: Id) {
        let Some(o) = self.observer else { return };
        if o.cell().is_some() {
            return self.note(o, id);
        }
        if let Some(from) = self.steady {
            // The same thing is often asked for a few times in a row.
            if !self.reads[from..].iter().rev().take(4).any(|r| *r == id) {
                self.reads.push(id)
            }
            return;
        }
        if o != id && self.join(id, o) {
            self.node(o).sources.push(id)
        }
    }
    /// Subscribes `reader` to something. Whether it wasn't yet.
    fn join(&mut self, id: Id, reader: Id) -> bool {
        match id.cell() {
            Some(ix) => self.show(ix, reader),
            None => self.node(id).subs.insert(reader),
        }
    }
    /// Takes that back, if it's still there.
    fn leave(&mut self, id: Id, reader: Id) {
        match id.cell() {
            Some(ix) => self.hide(ix, id, reader),
            None => {
                if let Some(n) = self.try_node(id) {
                    n.subs.remove(reader)
                }
            }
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
            if self.look(*s).is_some() {
                self.join(*s, id);
            }
        }
        let gone = &old[start..old.len() - end];
        if !gone.is_empty() {
            for s in &new {
                if let Some(n) = self.try_work(*s) {
                    n.marked = true
                }
            }
            for s in gone {
                if self.look(*s).is_some_and(|n| !n.marked) {
                    self.leave(*s, id)
                }
            }
            for s in &new {
                if let Some(n) = self.try_work(*s) {
                    n.marked = false
                }
            }
        }
        self.node(id).sources = new;
    }
}

/// Subscribes the running computation to `id` and brings it up to date.
#[track_caller]
fn read(id: Id) -> Value {
    let ready = rt(|r| {
        if !r.recalled.is_empty()
            && r.look(id).is_none()
            && let Some((_, v)) = r.recalled.iter().find(|k| k.0 == id)
        {
            return Some(v.clone());
        }
        let n = r.work(id);
        if n.state != State::Clean || n.running {
            return None;
        }
        let v = n.value.clone();
        r.track(id);
        v
    });
    if let Some(v) = ready {
        return v;
    }
    refresh(id);
    rt(|r| {
        r.track(id);
        r.work(id).value.clone().expect("oi-ui: signal depends on itself")
    })
}

fn refresh(id: Id) {
    let (state, running) = rt(|r| {
        let n = r.work(id);
        let was = (n.state, n.running);
        if was == (State::Check, false) {
            n.running = true;
            r.stack.push(id)
        }
        was
    });
    if running {
        rt(|r| {
            let from = r.stack.iter().position(|s| *s == id).unwrap_or(0);
            let on = r.stack[from..].to_vec();
            panic!("oi-ui: a value depends on itself: {}", r.describe(&on))
        })
    }
    if state == State::Clean {
        return;
    }
    if state == State::Check {
        let mut at = 0;
        while let Some(s) = rt(|r| r.next_stale(id, &mut at)) {
            refresh(s)
        }
        let dirty = rt(|r| {
            r.stack.pop();
            let late = r.was_late(id);
            let Some(n) = r.try_work(id) else { return false };
            n.running = false;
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

fn run(id: Id) {
    let (steady, owns) = rt(|r| {
        if let Some(ix) = id.cell() {
            return (false, r.cells.get_mut(ix).unwrap().restart());
        }
        let room = (!r.node(id).steady).then(|| r.unsubscribe(id));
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
    let (compute, prev, saved) = rt(|r| {
        let saved = (
            r.observer.replace(id),
            r.owner.replace(id),
            core::mem::replace(&mut r.steady, steady.then_some(r.reads.len())),
        );
        r.stack.push(id);
        r.computed += 1;
        #[cfg(feature = "headless")]
        {
            let (epoch, most, _) = r.repeats;
            let runs = r.runs(id);
            *runs = if runs.0 == epoch {
                (epoch, runs.1 + 1)
            } else {
                (epoch, 1)
            };
            let runs = runs.1;
            if runs > most {
                r.repeats = (epoch, runs, r.name(id))
            }
        }
        let first = r
            .try_node(id)
            .is_some_and(|n| n.is_effect() && !core::mem::replace(&mut n.touched, true));
        let n = r.work(id);
        n.running = true;
        // Up to date from here on, so an effect that writes what it read goes stale and runs again.
        // A steady one doesn't, and is still subscribed to what's only now being brought up to date.
        n.state = if steady { State::Dirty } else { State::Clean };
        let of = (n.compute.clone(), n.value.clone(), (saved, first));
        r.starting += first as u32;
        of
    });
    let new = crate::deep(|| match compute {
        Compute::Held => None,
        Compute::Of(el, f) => el.upgrade().and_then(|e| f(&e, prev)),
        Compute::By(f) => f(prev.map(Value::shared)).map(Value::Shared),
    });
    rt(|r| {
        let ((observer, owner, outer), first) = saved;
        let from = core::mem::replace(&mut r.steady, outer);
        (r.observer, r.owner) = (observer, owner);
        if let Some(from) = from {
            // Read for the first time, and out of date since: it wasn't there to be told.
            let late = (from..r.reads.len()).any(|i| {
                let s = r.reads[i];
                r.look(s).is_some_and(|n| n.state != State::Clean)
            });
            if late && !r.late.contains(&id) {
                r.late.push(id)
            }
            r.subscribe(id, from)
        }
        r.starting -= first as u32;
        r.stack.pop();
        let late = r.was_late(id);
        let Some(n) = r.try_work(id) else { return };
        n.running = false;
        if steady {
            n.state = if late { State::Check } else { State::Clean }
        } else if late && id.cell().is_some() && n.state == State::Clean {
            n.state = State::Check
        }
        if let Some(v) = new {
            n.value = Some(v);
            r.changed(id)
        }
    });
}

impl Runtime {
    /// The node at `ix`, if there's one.
    fn at(&self, ix: Half) -> Option<Id> {
        let generation = match atomic::cell_at(ix) {
            Some(ix) => self.cells.get(ix)?.work.generation,
            None => self.nodes.get(ix as usize)?.generation,
        };
        Some(Id { ix, generation })
    }
    /// Goes through what the node or cell `id` read, from the one at `at`, for one that isn't up to date.
    fn next_stale(&mut self, id: Id, at: &mut usize) -> Option<Id> {
        if id.cell().is_some() {
            return self.next_doubt(id);
        }
        // Nearly all of them are up to date, so those are passed over in one go. Once one has changed the others don't matter.
        let of = self
            .nodes
            .get(id.ix as usize)
            .filter(|n| n.is(id) && n.state != State::Dirty)?;
        let (i, s) = of.sources.iter().enumerate().skip(*at).find_map(|(i, s)| {
            let there = self.look(*s);
            there
                .is_none_or(|n| n.state != State::Clean)
                .then(|| (i, there.map(|_| *s)))
        })?;
        *at = i + 1;
        if s.is_none() {
            self.node(id).state = State::Dirty
        }
        s
    }
    /// Whether it's of the layout or paint of something, which nothing that goes by *when* things change reads.
    fn is_laid_out(&self, id: Id) -> bool {
        match id.cell() {
            Some(ix) => self
                .cells
                .get(ix)
                .is_some_and(|c| matches!(c.work.compute, Compute::Of(..))),
            None => self.nodes.get(id.ix as usize).is_some_and(|n| n.steady),
        }
    }
    /// The one made last of what something owns.
    fn newest(&mut self, id: Id) -> Option<Id> {
        self.try_work(id)?;
        let ix = match self.row(id.ix) {
            Some(row) => self.last_of(row, id.ix)?,
            None => self.node(id).newest,
        };
        self.at(ix)
    }
    /// The next cleanup of something, the last to be asked for first, as it may need what was there before it.
    fn next_cleanup(&mut self, id: Id) -> Option<Box<dyn FnOnce()>> {
        match id.cell() {
            Some(ix) => self.cell_cleanup(ix, id),
            None => self.try_node(id)?.rare.as_mut()?.cleanups.pop(),
        }
    }
    /// The parts of a signal, or a row's item, that were asked for.
    fn paths(&self, id: Id) -> impl Iterator<Item = (&'static str, Id)> {
        let of_node = id.cell().is_none().then(|| self.nodes.get(id.ix as usize)).flatten();
        let all = of_node.map_or(&[][..], |n| n.paths());
        all.iter().copied().chain(self.cell_paths(id))
    }
    fn path(&self, id: Id, path: &str) -> Option<Id> {
        let is = |p: &(&str, Id)| p.0 == path;
        let there = match id.cell() {
            Some(_) => self.cell_paths(id).find(is),
            None => self
                .nodes
                .get(id.ix as usize)?
                .rare
                .as_ref()?
                .paths
                .iter()
                .copied()
                .find(is),
        };
        there.map(|p| p.1)
    }
    fn add_path(&mut self, id: Id, path: &'static str, to: Id) {
        match id.cell() {
            Some(ix) => self.add(ix, atomic::More::Path(path, to)),
            None => self.node(id).rare().paths.push((path, to)),
        }
    }
    /// What's written to it goes there instead.
    fn write(&self, id: Id) -> Option<Rc<dyn Fn(Shared)>> {
        match id.cell() {
            Some(_) => self.cell_write(id),
            None => self.nodes.get(id.ix as usize)?.rare.as_ref()?.write.clone(),
        }
    }
    fn set_write(&mut self, id: Id, to: Rc<dyn Fn(Shared)>) {
        match id.cell() {
            Some(ix) => self.add(ix, atomic::More::Write(to)),
            None => self.node(id).rare().write = Some(to),
        }
    }
    /// Whether it's the list of what's in an element.
    fn reads_children(&self, id: Id, el: &El) -> bool {
        el.property_id("children") == Some(id)
    }
    fn name(&mut self, id: Id) -> &'static str {
        match id.cell() {
            Some(ix) => self.cells.get(ix).map_or("", Cell::name),
            None => self.node(id).name(),
        }
    }
    #[cfg(feature = "headless")]
    fn runs(&mut self, id: Id) -> &mut (u64, u32) {
        match id.cell() {
            Some(ix) => &mut self.cells.get_mut(ix).unwrap().runs,
            None => &mut self.node(id).runs,
        }
    }
    /// What it read, as far as that's known. For a cell that's what of it comes down to.
    fn sources(&self, id: Id) -> SmallVec<[Id; 8]> {
        match id.cell() {
            Some(_) => self.roots(id),
            None => self.nodes.get(id.ix as usize).map_or(&[][..], |n| &n.sources).into(),
        }
    }
}
/// Has everything in there clean up, the innermost and newest first, while all of it's still there to be read.
fn farewell(id: Id) {
    if let Some(all) = rt(|r| r.to_say_farewell(id)) {
        all.into_iter().for_each(farewell)
    }
    let mut at = rt(|r| if r.row(id.ix).is_some() { None } else { r.newest(id) });
    while let Some(o) = at {
        farewell(o);
        // A cleanup may have taken some of it away itself, and then it starts over. Those that are done have nothing left to do.
        at = rt(|r| match r.try_node(o) {
            Some(n) => {
                let ix = n.before;
                r.at(ix)
            }
            None => r.newest(id),
        })
    }
    while let Some(f) = rt(|r| r.next_cleanup(id)) {
        f()
    }
}
/// Takes apart everything a node created on its last run, newest first.
fn clear(id: Id) {
    if !rt(|r| r.owns(id)) {
        return;
    }
    rt(|r| r.batch += 1);
    untrack(|| farewell(id));
    rt(|r| r.batch -= 1);
    empty(id)
}
fn empty(id: Id) {
    while let Some(last) = rt(|r| r.newest(id)) {
        remove(last)
    }
    if rt(|r| r.try_work(id).is_some_and(|n| core::mem::take(&mut n.keeps))) {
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
    if rt(|r| r.look(id).is_none()) {
        return;
    }
    clear(id);
    remove(id)
}
/// Takes a node apart, with what it owns.
fn remove(id: Id) {
    if rt(|r| r.look(id).is_none()) {
        return;
    }
    rt(|r| match id.cell() {
        Some(ix) => r.unread(ix, id),
        None => {
            r.unsubscribe(id);
            if r.node(id).is_effect() {
                r.ages.remove(&id);
            }
            if r.node(id).what == What::Row {
                r.close(id)
            }
        }
    });
    if rt(|r| r.owns(id)) {
        empty(id)
    }
    rt(|r| r.disown(id));
    for (_, p) in rt(|r| r.paths(id).collect::<SmallVec<[_; 4]>>()) {
        remove(p)
    }
    let dead = rt(|r| {
        let more = r.no_more(id);
        let n = r.work(id);
        n.state = State::Gone;
        let dead = (n.value.take(), core::mem::replace(&mut n.compute, Compute::Held), more);
        // Used up once it would start over, as something could still hold the first id it had.
        let again = id.generation < Half::MAX;
        match id.cell() {
            Some(_) if again => r.free_cells.push(id.ix),
            None => {
                let n = r.nodes.get_mut(id.ix as usize).unwrap();
                (n.subs, n.rare) = (Subs::default(), None);
                if n.what == What::Row {
                    r.end(id)
                }
                if again {
                    r.free.push(id.ix)
                }
            }
            _ => {}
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
                let name = self.name(*i);
                match &self.work(*i).compute {
                    Compute::Of(el, _) => el.upgrade().map_or(String::new(), |e| format!("#{}.{name}", e.id)),
                    _ => name.into(),
                }
            })
            .collect();
        names.join(" → ")
    }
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
        let Some(n) = r.look(id) else { return };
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
        out.push_str(&format!("{:indent$}{} = {value}\n", "", r.name(id)));
        if left > 0 {
            let mut said = BTreeSet::new();
            for s in r.sources(id).into_iter().filter(|s| said.insert(*s)) {
                go(r, s, left - 1, indent + 2, out)
            }
        }
    }
    let mut out = String::new();
    rt(|r| go(r, id, depth, 0, &mut out));
    out
}

/// Works something out, and says what it read.
pub(crate) fn reads_of<T: 'static>(f: impl FnOnce() -> T + 'static) -> (T, Vec<Id>) {
    let scope = Scope::apart();
    let (out, f) = (Rc::new(RefCell::new(None)), RefCell::new(Some(f)));
    let to = out.clone();
    let id = scope.run(|| {
        let s = Signal::memo("reads", move |_: Option<&()>| {
            let f = f.take()?;
            *to.borrow_mut() = Some(f());
            Some(())
        });
        s.get();
        s.id
    });
    let read = rt(|r| r.sources(id)).to_vec();
    scope.dispose();
    let out = out.take().unwrap();
    (out, read)
}
/// Whether any of these goes by what's worked out for `el`, however far back.
pub(crate) fn go_by(all: &[Id], el: &Rc<El>) -> bool {
    rt(|r| {
        let (mut todo, mut seen) = (all.to_vec(), BTreeSet::new());
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            match r.look(id).map(|n| &n.compute) {
                Some(Compute::Of(of, _)) if core::ptr::eq(of.as_ptr(), Rc::as_ptr(el)) && r.reads_children(id, el) => {
                    return true;
                }
                Some(Compute::Held) | None => {}
                Some(_) => todo.extend(r.sources(id)),
            }
        }
        false
    })
}
/// Counts how often any of these changed.
pub(crate) fn changes_of(all: Vec<Id>) -> Signal<u32> {
    Signal::memo("resting", move |was: Option<&u32>| {
        for id in &all {
            if rt(|r| r.look(*id).is_some()) {
                read(*id);
            }
        }
        Some(was.map_or(0, |w| w + 1))
    })
}

/// Runs what a component does. Each has a scope of its own, but for those in an atomic row, which share that of the row.
pub(crate) fn inside(f: impl FnOnce()) {
    let Some(owner) = rt(|r| r.owner.filter(|o| r.row(o.ix).is_some())) else {
        return Scope::new().run(f);
    };
    // Something that's provided gets one after all, up to here.
    Scope(owner).run(f)
}
/// Runs what makes something that goes by many things, or that many go by, such as a list. In an atomic row that doesn't belong to the row.
pub(crate) fn apart<R>(f: impl FnOnce() -> R) -> R {
    if rt(|r| r.owner.is_some_and(|o| r.row(o.ix).is_some())) {
        Scope::apart().run(f)
    } else {
        f()
    }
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
        let cells = r.cells.iter().filter(|c| c.work.is_live()).count();
        if cells > 0 {
            count.insert("in atomic rows", cells);
        }
    });
    let mut out: Vec<_> = count.into_iter().collect();
    out.sort_by_key(|c| core::cmp::Reverse(c.1));
    out
}

/// Gives back the room that many more values than there are now left behind.
pub(crate) fn trim() {
    rt(|r| {
        // One that was used up stays, or its number could come again.
        let mut first = r.first;
        let mut go = |generation: Half| first = first.max(generation.saturating_add(1));
        r.nodes
            .trim(|n| n.is_live() || n.generation == Half::MAX, |n| go(n.generation));
        r.cells.trim(
            |c| c.work.is_live() || c.work.generation == Half::MAX,
            |c| go(c.work.generation),
        );
        r.first = first;
        r.free.retain(|ix| r.nodes.get(*ix as usize).is_some());
        r.free_cells
            .retain(|ix| atomic::cell_at(*ix).is_some_and(|ix| r.cells.get(ix).is_some()));
        for free in [&mut r.free, &mut r.free_cells] {
            // The first ones go first, so that whole blocks can stay empty.
            free.sort_unstable_by(|a, b| b.cmp(a));
            free.shrink_to_fit()
        }
    })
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
    if slot.get() == Id::NONE {
        let id = el
            .scope
            .run(|| rt(|r| r.create(name, None, Compute::Of(Rc::downgrade(el), f))));
        slot.set(id);
    }
    read(slot.get())
}
/// Solves every element property and container query again, for when what a unit means has changed.
pub(crate) fn invalidate_layout() {
    rt(|r| {
        let all = r.nodes.iter().enumerate().filter(|(_, n)| n.is_live() && n.scaled);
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
            .chain(r.worked_out())
            .collect();
        r.stale(all)
    })
}

/// How many nodes there are in the graph. Those in atomic rows aren't.
pub(crate) fn live_nodes() -> usize {
    rt(|r| r.nodes.len() - r.free.len())
}

/// What goes by when something changed as much as by what it is now, among all that follows from a signal: effects, which arm of an `if`
/// is there, and what eases towards something that moves. Whatever asks for layout isn't looked into.
pub(crate) fn historians(of: Id) -> Vec<Id> {
    rt(|r| {
        // Each is in here once, with what's still to be gone through at the end.
        let (mut found, (mut all, mut asked)) = (Vec::new(), core::mem::take(&mut r.follow));
        all.push(of);
        let mut at = 0;
        while let Some(id) = all.get(at).copied() {
            at += 1;
            r.has_reader(id, &mut |s| {
                asked.push(s);
                false
            });
            for s in asked.drain(..) {
                if r.is_laid_out(s) {
                    continue;
                }
                let ends = s.cell().is_none() && r.try_node(s).is_none_or(|n| n.subs.is_empty());
                let Some(n) = r.try_work(s).filter(|n| n.state == State::Clean) else {
                    continue;
                };
                // Every ease follows the clock itself.
                let is = matches!(n.what, What::Effect | What::Branch) || n.what == What::Ease && id != of;
                let ends = ends || core::mem::replace(&mut n.marked, true);
                if is && !found.contains(&s) {
                    found.push(s)
                }
                if !ends {
                    all.push(s)
                }
            }
        }
        for id in all.drain(..) {
            if let Some(n) = r.try_work(id) {
                n.marked = false
            }
        }
        r.follow = (all, asked);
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
        if rt(|r| r.look(*id).is_some_and(|n| !n.is_effect())) {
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
            if rt(|r| r.look(id).is_some_and(|n| n.state != State::Clean && !n.running))
                && may_run(id)
                && rt(|r| r.look(id).is_some())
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
    rt(|r| match r.look(id)? {
        Work {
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
        let (mut around, mut at) = (SmallVec::<[_; 4]>::new(), r.owner(e));
        while let Some(id) = at {
            // What's in an atomic row can own something, but it's never either of these.
            if let Some(n) = r.try_node(id) {
                let stays = n.rare.as_ref().and_then(|r| r.stays.clone());
                if stays.is_some() || n.is_effect() && n.state != State::Clean {
                    around.push((id, stays))
                }
            }
            at = r.owner(id);
        }
        around
    });
    around.into_iter().rev().all(|(id, stays)| match stays {
        Some(stays) => untrack(|| stays()),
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
        if !may_run(e) {
            rt(|r| r.held.push(e));
            continue;
        }
        if rt(|r| r.try_node(e).is_some()) {
            refresh(e)
        }
    }
    rt(|r| r.flushing = false);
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

/// What some signals were.
pub(crate) type Known = Vec<(Id, Value)>;
/// Everything `f` reads, and what that is now.
pub(crate) fn known(f: impl Fn() + 'static) -> Known {
    let scope = Scope::apart();
    let s = scope.run(|| {
        let s = Signal::memo("known", move |_| {
            f();
            Some(())
        });
        s.peek();
        s.id
    });
    let known = rt(|r| {
        let ids = r.node(s).sources.clone();
        ids.iter()
            .filter_map(|i| Some((*i, r.look(*i)?.value.clone()?)))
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
pub fn effect(f: impl Fn() + 'static) {
    rt(|r| {
        let id = r.create_node(
            "effect",
            None,
            Compute::By(Rc::new(move |_| {
                f();
                None
            })),
        );
        r.node(id).what = What::Effect;
        r.ages.insert(id, r.made);
        r.made = r.made.wrapping_add(1);
        r.queue(id)
    });
    flush();
}

/// Runs when the surrounding component, branch or effect goes away.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    rt(|r| match r.owner {
        Some(o) if let Some(ix) = o.cell() => r.add(ix, atomic::More::Cleanup(Box::new(f))),
        Some(o) => r.node(o).rare().cleanups.push(Box::new(f)),
        None => {}
    })
}

/// Owns signals; dropping what's inside is explicit via `dispose`.
#[derive(Clone, Copy, PartialEq)]
pub struct Scope(Id);

impl Scope {
    pub fn new() -> Self {
        Scope(rt(|r| r.create_node("scope", None, Compute::Held)))
    }
    /// One for what goes by many things, or many go by, such as a list and its rows. If this is in an atomic row, that's not where those belong.
    pub(crate) fn apart() -> Self {
        let s = Self::new();
        rt(|r| {
            let n = r.node(s.0);
            if n.row != Half::MAX {
                (n.what, n.row) = (What::Apart, Half::MAX)
            }
        });
        s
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
        rt(|r| r.look(s.id).is_some_and(|n| n.owner == self.0.ix) && r.look(self.0).is_some())
    }
    /// One for a row of a `for`, which notices whether the app writes to anything in it. In an atomic row all of them are too.
    /// What the next element in an atomic row was called when it was there before, if it was.
    pub(crate) fn id_again(self) -> Option<u32> {
        rt(|r| r.again(self.0)?.ids.next())
    }
    /// A text that was in it then.
    pub(crate) fn text_again(self, is: impl Fn(&Shaped) -> bool) -> Option<Rc<Shaped>> {
        rt(|r| {
            let texts = &mut r.again(self.0)?.texts;
            let at = texts.iter().position(|t| is(t))?;
            Some(texts.swap_remove(at))
        })
    }
    /// Says what was in an atomic row before.
    pub(crate) fn was(self, before: Before) {
        rt(|r| {
            if let Some(a) = r.again(self.0) {
                *a = before
            }
        })
    }
    /// Whether it's in the atomic row that `row` owns.
    pub(crate) fn is_in_row(self, row: Scope) -> bool {
        rt(|r| r.row(self.0.ix).is_some_and(|a| Some(a) == r.row(row.0.ix)))
    }
    pub(crate) fn row(atomic: bool) -> Self {
        let s = Self::new();
        rt(|r| {
            let n = r.node(s.0);
            n.what = What::Row;
            if atomic || n.row != Half::MAX {
                r.begin(s.0)
            }
        });
        s
    }
    /// Effects inside only run while `f` says it's going to stay.
    pub(crate) fn stays(self, f: Rc<dyn Fn() -> bool>) {
        rt(|r| r.node(self.0).rare().stays = Some(f))
    }
    /// Which item of a list the row is for.
    pub(crate) fn shows<T>(self, item: Signal<T>) {
        rt(|r| {
            r.node(self.0).value = Some(Value::Shared(Rc::new(item.id)));
            r.node(item.id).shown = true
        })
    }
    /// What the picture of an atomic row goes by. `None` if there's more going on in it than that, or it isn't what it would be if it were
    /// built again.
    pub(crate) fn sources(&self, now: Signal<f64>, also: Vec<Id>) -> Option<Vec<Id>> {
        rt(|r| {
            if !r.strayed(self.0).is_empty() {
                return None;
            }
            let mut all = r.sources_of(self.0, now.id)?;
            all.extend(also.into_iter().filter(|id| !r.is_of(*id, self.0)));
            all.sort_unstable();
            all.dedup();
            all.shrink_to_fit();
            (!all.contains(&now.id)).then_some(all)
        })
    }
    pub(crate) fn touched(self) -> bool {
        rt(|r| r.try_node(self.0).is_some_and(|n| n.touched))
    }
    pub(crate) fn is_live(self) -> bool {
        rt(|r| r.look(self.0).is_some())
    }
    /// The one around everything, where nothing's ever held up. What's made there has to be disposed.
    pub(crate) fn outermost() -> Option<Self> {
        rt(|r| {
            let mut at = r.owner?;
            while let Some(o) = r.owner(at) {
                at = o
            }
            Some(Scope(at))
        })
    }
    pub(crate) fn current() -> Option<Self> {
        rt(|r| r.owner).map(Scope)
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
            r.work(home.0).keeps = true;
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
        v.downcast().unwrap()
    }
    /// Runs `f` as part of whatever this was made in.
    pub fn at_home<R>(self, f: impl FnOnce() -> R) -> R {
        self.home.run(f)
    }
}

/// Runs `f` with an owner, for using signals outside a component (tests, non-UI code).
pub fn root<R>(f: impl FnOnce() -> R) -> R {
    Scope::new().run(f)
}

pub fn provide<T: 'static>(value: Signal<T>) {
    // The components in an atomic row share its scope, but not what only one of them provides.
    if rt(|r| r.owner.is_some_and(|o| r.row(o.ix).is_some())) {
        let s = Scope::new();
        rt(|r| r.owner = Some(s.0))
    }
    rt(|r| {
        if let Some(o) = r.owner {
            r.node(o).rare().context.push((TypeId::of::<T>(), Rc::new(value)))
        }
    })
}

/// The nearest provided `T`. With none, its default, which is then the same one for everything that asks.
pub fn ctx<T: Default + 'static>() -> Signal<T> {
    let mut last = None;
    let found = rt(|r| {
        let mut at = r.owner;
        while let Some(id) = at {
            last = at;
            let context = r.try_node(id).and_then(|n| n.rare.as_ref()).map(|r| &r.context);
            if let Some((_, v)) = context.and_then(|c| c.iter().rev().find(|(t, _)| *t == TypeId::of::<T>())) {
                return Some(v.clone());
            }
            at = r.owner(id);
        }
        None
    });
    match found {
        Some(v) => *v.downcast::<Signal<T>>().unwrap(),
        // Held by the outermost there is, so that it lasts as long as any of them.
        None => last.map_or_else(
            || Signal::new(T::default()),
            |id| {
                Scope(id).run(|| {
                    let v = Signal::new(T::default());
                    provide(v);
                    v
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
        Signal::fixed(v)
    }
}
impl From<i32> for Signal<f32> {
    fn from(v: i32) -> Self {
        Signal::fixed(v as f32)
    }
}
impl From<i32> for Signal<Num> {
    fn from(v: i32) -> Self {
        Signal::fixed(v.into())
    }
}
impl From<f64> for Signal<Num> {
    fn from(v: f64) -> Self {
        Signal::fixed(v.into())
    }
}
impl From<&str> for Signal<Str> {
    fn from(v: &str) -> Self {
        Signal::fixed(v.into())
    }
}
impl<T, const N: usize> From<[T; N]> for Signal<Vec<T>> {
    fn from(v: [T; N]) -> Self {
        Signal::fixed(v.into())
    }
}
impl From<Signal<&'static str>> for Signal<Str> {
    fn from(v: Signal<&'static str>) -> Self {
        Signal::named("text", move || (*v.it()).into())
    }
}

/// What `ui!` calls a method on when it's written on a signal. Options and results are mostly used up by their
/// methods, as in `name.unwrap_or_default()`, so those come as a copy; anything else is only looked at.
#[doc(hidden)]
pub trait Look<T: 'static>: Sized {
    fn look(self) -> Seen<T>;
}
impl<T: 'static> Look<T> for Signal<T> {
    #[track_caller]
    fn look(self) -> Seen<T> {
        Seen(self.it())
    }
}
// Rust prefers these to the trait's.
impl<T: Clone + 'static> Signal<Option<T>> {
    #[doc(hidden)]
    #[track_caller]
    pub fn look(self) -> Option<T> {
        self.get()
    }
}
impl<T: Clone + 'static, E: Clone + 'static> Signal<Result<T, E>> {
    #[doc(hidden)]
    #[track_caller]
    pub fn look(self) -> Result<T, E> {
        self.get()
    }
}
/// Has no methods of its own that could stand in front of the value's, as `Rc` does with `min` or `cmp`.
#[doc(hidden)]
pub struct Seen<T>(Rc<T>);
impl<T> core::ops::Deref for Seen<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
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

    /// One that isn't expected to change, as what a component is simply given. It can, but then all of an atomic row is worked out again.
    fn fixed(value: T) -> Self {
        let s = Self::new(value);
        rt(|r| r.fix(s.id));
        s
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
        rt(|r| {
            r.try_node(self.id)
                .is_some_and(|n| core::mem::replace(&mut n.steady, true))
        });
        self
    }
    /// Solved again whenever how large text or a pixel is changes.
    pub(crate) fn rescaled(self) -> Self {
        rt(|r| {
            r.try_node(self.id)
                .is_some_and(|n| core::mem::replace(&mut n.scaled, true))
        });
        self
    }

    /// Notes that this goes by when what it reads changed.
    pub(crate) fn picks(self) -> Self {
        rt(|r| r.work(self.id).what = What::Branch);
        self
    }
    pub(crate) fn eases(self) -> Self {
        rt(|r| r.work(self.id).what = What::Ease);
        self
    }

    /// The value by shared pointer: no copy, and nothing stays locked.
    #[track_caller]
    pub fn it(self) -> Rc<T> {
        read(self.id).shared().downcast().unwrap()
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

    /// Replaces the value. On a derived signal this overrides it until a dependency changes.
    /// Writing what's already there does nothing.
    pub fn set(self, value: T)
    where
        T: PartialEq,
    {
        let was = self.peek();
        if *was != value {
            let is_default = |d: &Shared| d.downcast_ref() == Some(&value);
            rt(|r| r.stray(self.id, was, is_default));
            self.put(Rc::new(value), true)
        }
    }
    pub(crate) fn is_live(self) -> bool {
        rt(|r| r.look(self.id).is_some())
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
        if let Some(w) = rt(|r| {
            r.work(self.id);
            r.write(self.id)
        }) {
            return w(value);
        }
        if rt(|r| r.work(self.id).state != State::Clean) {
            refresh(self.id)
        }
        rt(|r| {
            r.writes += 1;
            debug_assert!(
                !r.reads.contains(&self.id),
                "written to by layout or paint that read it: {}",
                r.name(self.id)
            );
            if ours && r.starting == 0 {
                r.touch(self.id)
            }
            r.work(self.id).value = Some(Value::Shared(value));
            r.changed(self.id);
            // Everything focused inside this value may differ now.
            let lenses = r.paths(self.id).map(|p| (p.1, State::Dirty)).collect();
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
        let Some(Value::Shared(value)) = rt(|r| r.work(self.id).value.take()) else {
            return;
        };
        let mut value: Rc<T> = value.downcast().unwrap();
        // It can't be compared, so in an atomic row it counts as changed from here on.
        if self.id.cell().is_some() {
            rt(|r| r.stray(self.id, value.clone(), |_| false))
        }
        f(Rc::make_mut(&mut value));
        self.put(value, true)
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
        let (keeper, there) = rt(|r| {
            let keeper = r.keeper(self.id);
            r.work(self.id);
            let there = r.path(keeper, path);
            (keeper, there.filter(|id| r.look(*id).is_some()))
        });
        if let Some(id) = there {
            return Signal::from_id(id);
        }
        // Lives as long as what keeps it, whoever asked first.
        let saved = rt(|r| {
            let owner = if keeper == self.id {
                r.owner(self.id)
            } else {
                Some(keeper)
            };
            core::mem::replace(&mut r.owner, owner)
        });
        let s = Signal::named(path, move || get(&self.it()).clone());
        rt(|r| {
            r.owner = saved;
            let write = move |v: Shared| {
                let v = v.downcast_ref::<U>().unwrap().clone();
                self.update(|t| *get_mut(t) = v)
            };
            r.set_write(s.id, Rc::new(write));
            r.add_path(keeper, path, s.id);
        });
        s
    }

    /// Has what's written to this go to `f` instead.
    pub(crate) fn written(self, f: impl Fn(&T) + 'static) -> Self {
        rt(|r| r.set_write(self.id, Rc::new(move |v: Shared| f(v.downcast_ref().unwrap()))));
        self
    }
    pub(crate) fn is_stale(self) -> bool {
        rt(|r| r.work(self.id).state != State::Clean)
    }
    /// Whether anything reads this and has kept up with it. What's out of sight stays subscribed, but isn't worked out again.
    pub(crate) fn is_followed(self) -> bool {
        rt(|r| {
            let there = |id: &Id| r.look(*id).is_some_and(|n| n.state == State::Clean);
            r.has_reader(self.id, &mut |id| there(&id))
        })
    }
    pub(crate) fn has_subscribers(self) -> bool {
        rt(|r| match self.id.cell() {
            Some(_) => r.has_reader(self.id, &mut |_| true),
            None => !r.node(self.id).subs.is_empty(),
        })
    }
}
