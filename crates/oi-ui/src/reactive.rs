//! One lazy dependency graph. Signals, UI structure, layout properties and paint are all nodes in it.
//!
//! Values are pulled: writing only marks dependents stale, reading recomputes what's needed, once.
//! A *query* (container space) that ends up depending on its own answer is a contradiction. Every
//! query on the loop then takes its fallback, so the result never depends on where evaluation began.

use crate::{Str, element::Num};
use alloc::{boxed::Box, collections::{BTreeSet, VecDeque}, format, rc::Rc, string::String, vec::Vec};
use core::{any::{Any, TypeId}, cell::RefCell, marker::PhantomData};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Id { ix: u32, generation: u32 }

type Value = Rc<dyn Any>;
/// Takes the previous value; returns the new one, or `None` when nothing changed.
type Compute = Rc<dyn Fn(Option<Value>) -> Option<Value>>;

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
enum State { Clean, Check, Dirty }

struct Node {
    generation: u32,
    live: bool,
    name: &'static str,
    value: Option<Value>,
    compute: Option<Compute>,
    /// Lenses forward writes to the signal they focus on.
    write: Option<Rc<dyn Fn(Value)>>,
    /// Fallback used when this node is a query caught in a contradiction.
    fallback: Option<Value>,
    broken: Option<Vec<Id>>,
    effect: bool,
    state: State,
    sources: Vec<Id>,
    subs: BTreeSet<Id>,
    owner: Option<Id>,
    owned: Vec<Id>,
    cleanups: Vec<Box<dyn FnOnce()>>,
    context: Vec<(TypeId, Value)>,
    paths: Vec<(&'static str, Id)>,
    /// Runs since `watch_repeats` was last called, and which call that was.
    #[cfg(feature = "headless")]
    runs: (u64, u32),
}

#[derive(Default)]
struct Runtime {
    nodes: Vec<Node>,
    free: Vec<u32>,
    observer: Option<Id>,
    owner: Option<Id>,
    /// Nodes being evaluated right now, outermost first.
    stack: Vec<Id>,
    effects: VecDeque<Id>,
    flushing: bool,
    batch: u32,
    warnings: Vec<String>,
    /// Removed list items, kept until the interface has let go of them.
    garbage: Vec<Id>,
    computed: u64,
    #[cfg(feature = "headless")]
    repeats: (u64, u32, &'static str),
}

local!(static RT: RefCell<Runtime> = RefCell::new(Runtime::default()));

fn rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R { RT.with(|r| f(&mut r.borrow_mut())) }

impl Runtime {
    fn try_node(&mut self, id: Id) -> Option<&mut Node> {
        self.nodes.get_mut(id.ix as usize).filter(|n| n.live && n.generation == id.generation)
    }
    #[track_caller]
    fn node(&mut self, id: Id) -> &mut Node {
        self.try_node(id).expect("oi-ui: used a signal after the component that owns it was removed")
    }
    fn create(&mut self, name: &'static str, value: Option<Value>, compute: Option<Compute>) -> Id {
        let state = if compute.is_some() { State::Dirty } else { State::Clean };
        let owner = self.owner;
        let ix = self.free.pop().unwrap_or(self.nodes.len() as u32);
        let generation = self.nodes.get(ix as usize).map_or(0, |n| n.generation + 1);
        let node = Node {
            generation, live: true, name, value, compute, write: None, fallback: None, broken: None, effect: false, state,
            sources: Vec::new(), subs: BTreeSet::new(), owner, owned: Vec::new(), cleanups: Vec::new(),
            context: Vec::new(), paths: Vec::new(),
            #[cfg(feature = "headless")]
            runs: (0, 0),
        };
        if ix as usize == self.nodes.len() { self.nodes.push(node) } else { self.nodes[ix as usize] = node }
        let id = Id { ix, generation };
        if let Some(o) = owner.and_then(|o| self.try_node(o)) { o.owned.push(id) }
        id
    }
    fn stale(&mut self, id: Id, state: State) {
        let mut todo = alloc::vec![(id, state)];
        while let Some((id, state)) = todo.pop() {
            let Some(n) = self.try_node(id) else { continue };
            if n.state >= state { continue }
            let was_clean = n.state == State::Clean;
            n.state = state;
            if was_clean {
                todo.extend(n.subs.iter().map(|s| (*s, State::Check)));
                if n.effect { self.effects.push_back(id) }
            }
        }
    }
    fn changed(&mut self, id: Id) {
        for s in self.node(id).subs.clone() { self.stale(s, State::Dirty) }
    }
    fn unsubscribe(&mut self, id: Id) {
        for s in core::mem::take(&mut self.node(id).sources) {
            if let Some(n) = self.try_node(s) { n.subs.remove(&id); }
        }
    }
    fn track(&mut self, id: Id) {
        let Some(o) = self.observer else { return };
        if o != id && self.node(id).subs.insert(o) { self.node(o).sources.push(id) }
    }
}

/// Subscribes the running computation to `id` and brings it up to date.
#[track_caller]
fn read(id: Id) -> Value {
    refresh(id);
    rt(|r| { r.track(id); r.node(id).value.clone().expect("oi-ui: signal depends on itself") })
}

fn refresh(id: Id) {
    let (state, on_stack, broken) = rt(|r| {
        let on = r.stack.contains(&id);
        let n = r.node(id);
        (n.state, on, n.broken.is_some())
    });
    if on_stack {
        if broken { return }
        return reenter(id);
    }
    if state == State::Clean { return }
    if broken {
        // Re-solve the whole loop from scratch, so the answer never depends on history.
        rt(|r| for m in r.node(id).broken.take().unwrap() {
            if m != id && r.try_node(m).is_some_and(|n| n.compute.is_some()) { r.stale(m, State::Dirty); r.node(m).state = State::Dirty }
        });
    } else if state == State::Check {
        rt(|r| r.stack.push(id));
        let sources = rt(|r| r.node(id).sources.clone());
        for s in sources {
            if rt(|r| r.try_node(s).is_some()) { refresh(s) } else { rt(|r| r.node(id).state = State::Dirty) }
            if rt(|r| r.try_node(id).is_none_or(|n| n.state == State::Dirty)) { break }
        }
        rt(|r| { r.stack.pop(); if let Some(n) = r.try_node(id) && n.state == State::Check { n.state = State::Clean } });
        if rt(|r| r.try_node(id).is_none_or(|n| n.state == State::Clean)) { return }
    }
    run(id, false);
}

/// Evaluation came back to a node that is still being solved.
fn reenter(id: Id) {
    let message = rt(|r| {
        let from = r.stack.iter().position(|s| *s == id).unwrap();
        let members = r.stack[from..].to_vec();
        let queries: Vec<Id> = members.iter().copied().filter(|m| r.node(*m).fallback.is_some()).collect();
        assert!(!queries.is_empty(), "oi-ui: a signal depends on itself: {}", r.describe(&members));
        let mut fresh = false;
        for q in queries {
            let n = r.node(q);
            if n.broken.is_none() {
                fresh = true;
                n.value = n.fallback.clone();
                n.broken = Some(members.clone());
                r.changed(q);
            }
        }
        fresh.then(|| format!("layout contradiction: a container query depends on its own answer, so it was treated as unbounded. Loop: {}", r.describe(&members)))
    });
    if let Some(m) = message { warn(m) }
    // With the loop cut, this node has a well-defined value: solve it.
    run(id, true);
}

fn run(id: Id, nested: bool) {
    if !nested { reset(id) }
    let (compute, prev, saved) = rt(|r| {
        let saved = (r.observer.replace(id), r.owner.replace(id));
        r.stack.push(id);
        r.computed += 1;
        #[cfg(feature = "headless")]
        {
            let (epoch, most, _) = r.repeats;
            let n = r.node(id);
            n.runs = if n.runs.0 == epoch { (epoch, n.runs.1 + 1) } else { (epoch, 1) };
            if n.runs.1 > most { r.repeats = (epoch, r.node(id).runs.1, r.node(id).name) }
        }
        let n = r.node(id);
        (n.compute.clone().unwrap(), n.value.clone(), saved)
    });
    let new = compute(prev);
    rt(|r| {
        (r.observer, r.owner) = saved;
        r.stack.pop();
        let Some(n) = r.try_node(id) else { return };
        let new = if n.broken.is_some() { None } else { new };
        n.state = State::Clean;
        if let Some(v) = new { n.value = Some(v); r.changed(id) }
    });
}

/// Drops everything a node created and subscribed to on its last run.
fn reset(id: Id) {
    let (owned, cleanups) = rt(|r| {
        r.unsubscribe(id);
        let n = r.node(id);
        (core::mem::take(&mut n.owned), core::mem::take(&mut n.cleanups))
    });
    owned.into_iter().for_each(dispose);
    cleanups.into_iter().for_each(|f| f());
}

pub(crate) fn dispose(id: Id) {
    if rt(|r| r.try_node(id).is_none()) { return }
    reset(id);
    for (_, p) in rt(|r| core::mem::take(&mut r.node(id).paths)) { dispose(p) }
    let dead = rt(|r| {
        let n = r.node(id);
        n.live = false;
        let dead = (n.value.take(), n.compute.take(), n.write.take(), core::mem::take(&mut n.context));
        n.subs.clear();
        if let Some(o) = n.owner && let Some(o) = r.try_node(o) { o.owned.retain(|x| *x != id) }
        r.free.push(id.ix);
        dead
    });
    drop(dead);
}

impl Runtime {
    fn describe(&mut self, ids: &[Id]) -> String {
        let names: Vec<_> = ids.iter().map(|i| self.node(*i).name).collect();
        names.join(" → ")
    }
}

pub(crate) fn warn(message: String) {
    if rt(|r| r.warnings.contains(&message)) { return }
    crate::log(&message);
    rt(|r| r.warnings.push(message));
}

/// Every distinct warning so far. Tests and agents read this.
pub fn warnings() -> Vec<String> { rt(|r| r.warnings.clone()) }

/// How many computations have ever run. Tests use it to prove work isn't repeated.
pub fn computed() -> u64 { rt(|r| r.computed) }

/// The nodes behind a value, as an indented tree.
pub(crate) fn explain(id: Id, depth: usize) -> String {
    fn go(r: &mut Runtime, id: Id, left: usize, indent: usize, out: &mut String) {
        let Some(n) = r.try_node(id) else { return };
        let value = n.value.as_ref().map_or("…".into(), |v| {
            if let Some(f) = v.downcast_ref::<f32>() { format!("{f}") }
            else if let Some(b) = v.downcast_ref::<bool>() { format!("{b}") }
            else if let Some(s) = v.downcast_ref::<crate::Str>() { format!("{s:?}") }
            else { "(…)".into() }
        });
        out.push_str(&format!("{:indent$}{} = {value}{}\n", "", n.name, if n.broken.is_some() { "  (contradiction: fallback)" } else { "" }));
        if left > 0 { for s in n.sources.clone() { go(r, s, left - 1, indent + 2, out) } }
    }
    let mut out = String::new();
    rt(|r| go(r, id, depth, 0, &mut out));
    out
}

pub(crate) fn dispose_later(id: Id) { rt(|r| r.garbage.push(id)) }
pub(crate) fn collect_garbage() { for id in rt(|r| core::mem::take(&mut r.garbage)) { dispose(id) } }

/// The node that ran most since the last call, and how often. One means nothing was ever solved twice.
#[cfg(feature = "headless")]
pub fn watch_repeats() -> (u32, &'static str) {
    rt(|r| { let (epoch, most, name) = r.repeats; r.repeats = (epoch + 1, 0, ""); (most, name) })
}

pub(crate) fn live_nodes() -> usize { rt(|r| r.nodes.len() - r.free.len()) }

fn flush() {
    if rt(|r| r.batch > 0 || !r.stack.is_empty() || core::mem::replace(&mut r.flushing, true)) { return }
    let mut budget = 100_000;
    while let Some(e) = rt(|r| r.effects.pop_front()) {
        if rt(|r| r.try_node(e).is_some()) { refresh(e) }
        budget -= 1;
        assert!(budget > 0, "oi-ui: effects keep triggering each other");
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

/// Runs now, and again whenever something it read changes.
pub fn effect(f: impl Fn() + 'static) {
    let id = rt(|r| {
        let id = r.create("effect", None, Some(Rc::new(move |_| { f(); None })));
        r.node(id).effect = true;
        r.effects.push_back(id);
        id
    });
    let _ = id;
    flush();
}

/// Runs when the surrounding component, branch or effect goes away.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    rt(|r| if let Some(o) = r.owner { r.node(o).cleanups.push(Box::new(f)) })
}

/// Owns signals; dropping what's inside is explicit via `dispose`.
#[derive(Clone, Copy, PartialEq)]
pub struct Scope(Id);

impl Scope {
    pub fn new() -> Self { Scope(rt(|r| r.create("scope", None, None))) }
    pub fn run<R>(self, f: impl FnOnce() -> R) -> R {
        let saved = rt(|r| (r.owner.replace(self.0), r.observer.take()));
        let out = f();
        rt(|r| (r.owner, r.observer) = saved);
        out
    }
    pub fn dispose(self) { dispose(self.0) }
    pub(crate) fn is_live(self) -> bool { rt(|r| r.try_node(self.0).is_some()) }
    pub(crate) fn current() -> Option<Self> { rt(|r| r.owner).map(Scope) }
}

/// Runs `f` with an owner, for using signals outside a component (tests, non-UI code).
pub fn root<R>(f: impl FnOnce() -> R) -> R { Scope::new().run(f) }

pub fn provide<T: 'static>(value: Signal<T>) {
    rt(|r| if let Some(o) = r.owner { r.node(o).context.push((TypeId::of::<T>(), Rc::new(value))) })
}

/// The nearest provided `T`, or its default.
pub fn use_ctx<T: Default + 'static>() -> Signal<T> {
    let found = rt(|r| {
        let mut at = r.owner;
        while let Some(id) = at {
            let n = r.node(id);
            if let Some((_, v)) = n.context.iter().rev().find(|(t, _)| *t == TypeId::of::<T>()) { return Some(v.clone()) }
            at = n.owner;
        }
        None
    });
    match found {
        Some(v) => *v.downcast::<Signal<T>>().unwrap(),
        None => Signal::new(T::default()),
    }
}

/// A tracked value. Copy, so closures just capture it. Derived signals are the same type.
pub struct Signal<T: 'static> { pub(crate) id: Id, t: PhantomData<fn() -> T> }

impl<T> Clone for Signal<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for Signal<T> {}
impl<T> PartialEq for Signal<T> { fn eq(&self, o: &Self) -> bool { self.id == o.id } }

impl<T> From<T> for Signal<T> { fn from(v: T) -> Self { Signal::new(v) } }
impl From<i32> for Signal<Num> { fn from(v: i32) -> Self { Signal::new(v.into()) } }
impl From<f64> for Signal<Num> { fn from(v: f64) -> Self { Signal::new(v.into()) } }
impl From<&str> for Signal<Str> { fn from(v: &str) -> Self { Signal::new(v.into()) } }

impl<T: 'static> Signal<T> {
    fn from_id(id: Id) -> Self { Signal { id, t: PhantomData } }

    pub fn new(value: T) -> Self { Self::from_id(rt(|r| r.create("signal", Some(Rc::new(value)), None))) }

    /// Lazy and memoized: dependents only wake when the result differs.
    pub fn derive(f: impl Fn() -> T + 'static) -> Self where T: PartialEq { Self::named("derived", f) }

    pub(crate) fn named(name: &'static str, f: impl Fn() -> T + 'static) -> Self where T: PartialEq {
        Self::memo(name, move |prev| { let new = f(); (prev != Some(&new)).then_some(new) })
    }

    pub(crate) fn memo(name: &'static str, f: impl Fn(Option<&T>) -> Option<T> + 'static) -> Self {
        let compute: Compute = Rc::new(move |prev| f(prev.as_ref().and_then(|p| p.downcast_ref())).map(|v| Rc::new(v) as Value));
        Self::from_id(rt(|r| r.create(name, None, Some(compute))))
    }

    /// A derived signal that may take `fallback` if it turns out to depend on itself.
    pub(crate) fn query(name: &'static str, fallback: T, f: impl Fn() -> T + 'static) -> Self where T: PartialEq {
        let s = Self::named(name, f);
        rt(|r| r.node(s.id).fallback = Some(Rc::new(fallback)));
        s
    }

    /// The value by shared pointer: no copy, and nothing stays locked.
    #[track_caller]
    pub fn it(self) -> Rc<T> { read(self.id).downcast().unwrap() }
    #[track_caller]
    pub fn get(self) -> T where T: Clone { (*self.it()).clone() }
    pub fn peek(self) -> Rc<T> { untrack(|| self.it()) }

    /// Replaces the value. On a derived signal this overrides it until a dependency changes.
    pub fn set(self, value: T) { self.put(Rc::new(value)) }

    fn put(self, value: Value) {
        if let Some(w) = rt(|r| r.node(self.id).write.clone()) { return w(value) }
        if rt(|r| r.node(self.id).compute.is_some()) { refresh(self.id) }
        rt(|r| {
            r.node(self.id).value = Some(value);
            r.changed(self.id);
            // Everything focused inside this value may differ now.
            for (_, p) in r.node(self.id).paths.clone() { if let Some(n) = r.try_node(p) && n.compute.is_some() { r.stale(p, State::Dirty) } }
        });
        flush();
    }

    pub fn update(self, f: impl FnOnce(&mut T)) where T: Clone {
        let mut v = (*self.peek()).clone();
        f(&mut v);
        self.set(v)
    }

    /// A signal for one part of this one, reading and writing through it. Only wakes when that part changes.
    pub fn at<U: Clone + PartialEq + 'static>(self, path: &'static str, get: fn(&T) -> &U, get_mut: fn(&mut T) -> &mut U) -> Signal<U> where T: Clone {
        if let Some(id) = rt(|r| r.node(self.id).paths.iter().find(|p| p.0 == path).map(|p| p.1)) {
            if rt(|r| r.try_node(id).is_some()) { return Signal::from_id(id) }
        }
        // Lives as long as the signal it focuses on, whoever asked first.
        let saved = rt(|r| { let owner = r.node(self.id).owner; core::mem::replace(&mut r.owner, owner) });
        let s = Signal::named(path, move || get(&self.it()).clone());
        rt(|r| {
            r.owner = saved;
            r.node(s.id).write = Some(Rc::new(move |v: Value| {
                let v = v.downcast_ref::<U>().unwrap().clone();
                self.update(|t| *get_mut(t) = v)
            }));
            r.node(self.id).paths.push((path, s.id));
        });
        s
    }

    pub(crate) fn is_stale(self) -> bool { rt(|r| r.node(self.id).state != State::Clean) }
    pub(crate) fn has_subscribers(self) -> bool { rt(|r| !r.node(self.id).subs.is_empty()) }
    pub(crate) fn is_live(self) -> bool { rt(|r| r.try_node(self.id).is_some()) }
}

