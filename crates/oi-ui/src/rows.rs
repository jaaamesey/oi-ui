//! The rows of a `for`. In a scroller only those near the view are built; the rest are remembered as a size.
//!
//! `Source` is the items, their keys and any size the loop sets. It knows nothing of elements, so loops that
//! say the same thing share one. `Rows` is what one loop has built of it, as a node: it starts at the row the
//! scroller holds on to and goes outwards, asking each row how big it is, until the view and as much again
//! either side are full. A row that was built stays until it's further away than that, and the app hasn't
//! written to anything in it.
//!
//! What makes no sense doesn't compile: a size for each row when a row is two things, a size both ways, forgetting
//! rows that are all kept, or asking for the end of something that doesn't scroll.
//! ```compile_fail
//! oi_ui::ui! { A() = <v>for i in 0..9 h=8 { <v /> <v /> }</> }
//! ```
//! ```compile_fail
//! oi_ui::ui! { A() = <v>for i in 0..9 h=8 w=8 { <v /> }</> }
//! ```
//! ```compile_fail
//! oi_ui::ui! { A() = <v>for i in 0..9 eager forget { <v /> }</> }
//! ```
//! ```compile_fail
//! oi_ui::ui! { A() = <v onNearEnd={|| ()} /> }
//! ```
//! ```
//! use oi_ui::prelude::*;
//! ui! { A() = <v scroll onNearEnd={|| ()}>for i in 0..9 key=i h=8 forget { <v label="{i}" /> }</> }
//! ```
use crate::{animate::clocks, element::*, layout::{Axis, Skip, px}, list::{Each, Row}, reactive::*, scroll};
use alloc::{boxed::Box, collections::{BTreeMap, BTreeSet}, rc::{Rc, Weak}, vec::Vec};
use core::{cell::{Cell, OnceCell, RefCell}, cmp::Ordering, ops::Range};

/// Which row this is when it has no `key`: a list's own item, wherever it moves, or a plain value by its place.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nth { Item(Id), At(usize) }

/// The items of a loop.
pub struct Source<T: 'static, K: 'static> { items: Signal<Items<T, K>>, set: Option<Set<T>> }
impl<T, K> Clone for Source<T, K> { fn clone(&self) -> Self { *self } }
impl<T, K> Copy for Source<T, K> {}
struct Items<T: 'static, K> { rows: Vec<Row<T>>, keys: Vec<K> }

/// A size the loop gives its rows, and where that puts them.
type Of<T> = Rc<dyn Fn(&T) -> Len>;
struct Set<T: 'static> { axis: Axis, of: Signal<Of<T>>, known: Signal<Known> }
impl<T> Clone for Set<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for Set<T> {}
/// All the same, or where each one starts and the last ends.
#[derive(PartialEq)]
enum Known { Same(f64), Each(Vec<f64>) }
impl Known { fn before(&self, i: usize, gap: f64) -> f64 { match self { Known::Same(s) => (s + gap) * i as f64, Known::Each(at) => at[i] + gap * i as f64 } } }

fn same<T: PartialEq>(a: &Row<T>, b: &Row<T>) -> bool { match (a, b) { (Row::Item(a), Row::Item(b)) => a == b, (Row::Value(a), Row::Value(b)) => a == b, _ => false } }
/// How much two lists share at the start, and then at the end.
fn shared<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> (usize, usize) {
    let head = a.iter().zip(b).take_while(|(a, b)| same(a, b)).count();
    (head, a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(a, b)| same(a, b)).count())
}

/// A list's own items keep the key they came with, so adding to a long list only asks the new ones.
pub fn source<S: Each, K: Clone + 'static>(list: impl Fn() -> S + 'static, key: impl Fn(&S::Item, Nth) -> K + 'static) -> Source<S::Item, K> where S::Item: Clone + PartialEq {
    let items = Signal::memo("each", move |old: Option<&Items<S::Item, K>>| {
        let rows = list().rows();
        let (head, tail) = old.map_or((0, 0), |o| shared(&o.rows, &rows, same));
        if old.is_some_and(|o| head == o.rows.len() && head == rows.len()) { return None }
        let of = |(i, r): (usize, &Row<S::Item>)| match r { Row::Item(s) => key(&s.peek(), Nth::Item(s.id)), Row::Value(v) => key(v, Nth::At(i)) };
        let keys = match old {
            Some(o) if matches!(rows.first(), Some(Row::Item(_))) => {
                let mut keys = Vec::with_capacity(rows.len());
                keys.extend_from_slice(&o.keys[..head]);
                keys.extend(rows.iter().enumerate().take(rows.len() - tail).skip(head).map(of));
                keys.extend_from_slice(&o.keys[o.keys.len() - tail..]);
                keys
            }
            _ => rows.iter().enumerate().map(of).collect(),
        };
        Some(Items { rows, keys })
    });
    Source { items, set: None }
}

impl<T: Clone + PartialEq + 'static, K: Ord + Clone + 'static> Source<T, K> {
    /// `h=` on the loop: every row is this tall. `each` if it depends on the item.
    pub fn h(self, each: bool, of: impl Fn(&T) -> Len + 'static) -> Self { self.set(Axis::Y, each, of) }
    /// `w=`, for rows side by side.
    pub fn w(self, each: bool, of: impl Fn(&T) -> Len + 'static) -> Self { self.set(Axis::X, each, of) }
    fn set(self, axis: Axis, each: bool, of: impl Fn(&T) -> Len + 'static) -> Self {
        let (items, of) = (self.items, Rc::new(of) as Of<T>);
        let size = of.clone();
        let known = Signal::named("set", move || {
            let (items, mut end) = (items.it(), 0.0);
            let ask = |r: &Row<T>| px(match r { Row::Item(s) => size(&s.it()), Row::Value(v) => size(v) }) as f64;
            if !each { return Known::Same(items.rows.first().map_or(0.0, ask)) }
            let ends = items.rows.iter().map(|r| { end += ask(r); end });
            Known::Each(core::iter::once(0.0).chain(ends).collect())
        }).rescaled();
        Source { items, set: Some(Set { axis, of: Signal::new(of), known }) }
    }

    /// The loop itself. `eager` builds every row, and `forget` lets rows go whatever was written in them.
    /// A key put in `reveal` is scrolled to, and taken out again.
    pub fn each(self, eager: impl Fn() -> bool + 'static, forget: impl Fn() -> bool + 'static, reveal: Option<Signal<Option<K>>>, build: impl Fn(Signal<T>) + 'static) {
        let (home, place) = (Scope::current().unwrap(), place());
        let parent = place.parent.upgrade().expect("oi-ui: a `for` needs an element around it");
        let axis = parent.along();
        let (eager, forget) = (Box::new(eager), Box::new(forget));
        let set = self.set.filter(|s| s.axis == axis);
        if self.set.is_some() && set.is_none() { warn(alloc::format!("a `for` in a {} sets how {} its rows are, but it's {} they go one after another", if axis == Axis::X { "row" } else { "column" }, if axis == Axis::X { "tall" } else { "wide" }, if axis == Axis::X { "sideways" } else { "down" })) }
        let list = Rc::new(Rows { scope: home, home: place.parent.clone(), axis, eager, built: OnceCell::new(), sizes: RefCell::default(), known: set.map(|s| s.known), also: Signal::new(0..0), tried: Cell::new(0) });
        let items = Box::new(Loop { source: self, build, seen: Rc::new(Items { rows: Vec::new(), keys: Vec::new() }) });
        let own = RefCell::new(Own { list: list.clone(), home, place: Place { set: None, ..place }, items, n: 0, kept: BTreeMap::new(), moved: true, forget, known: None, solved: false, middle: 0..0, stayed: BTreeSet::new() });
        let built = Signal::memo("rows", move |was| own.borrow_mut().solve(was));
        let _ = list.built.set(built);
        if let Some(to) = reveal {
            let list = list.clone();
            effect(move || {
                let Some(k) = to.get() else { return };
                untrack(|| if let Some(i) = self.items.it().keys.iter().position(|x| x.cmp(&k) == Ordering::Equal) { list.reveal(i) });
                to.set(None)
            })
        }
        push(Child::Rows(list));
    }
}

/// How big each row was when last built. Sums go by blocks, so finding a place in a long list is quick.
#[derive(Default)]
struct Sizes { all: Vec<f32>, /** What's known in each block, and how many are. */ blocks: Vec<(f64, u32)>, sum: f64, count: u32 }
impl Sizes {
    const BLOCK: usize = 256;
    fn new(all: Vec<f32>) -> Self {
        let blocks: Vec<_> = all.chunks(Self::BLOCK).map(|b| b.iter().filter(|s| !s.is_nan()).fold((0.0, 0), |(sum, n), s| (sum + *s as f64, n + 1))).collect();
        let (sum, count) = blocks.iter().fold((0.0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        Sizes { all, blocks, sum, count }
    }
    fn set(&mut self, i: usize, size: f32) {
        let old = core::mem::replace(&mut self.all[i], size);
        let (by, n) = if old.is_nan() { (size as f64, 1) } else { (size as f64 - old as f64, 0) };
        let b = &mut self.blocks[i / Self::BLOCK];
        (b.0, b.1, self.sum, self.count) = (b.0 + by, b.1 + n, self.sum + by, self.count + n);
    }
    /// What a row that was never built counts as.
    fn usual(&self) -> f64 { if self.count == 0 { 0.0 } else { self.sum / self.count as f64 } }
    fn block(&self, i: usize) -> f64 { let (sum, n) = self.blocks[i]; sum + (self.all.len().min((i + 1) * Self::BLOCK) - i * Self::BLOCK - n as usize) as f64 * self.usual() }
    fn one(&self, i: usize) -> f64 { let s = self.all[i]; if s.is_nan() { self.usual() } else { s as f64 } }
    fn before(&self, i: usize) -> f64 {
        let b = i / Self::BLOCK;
        (0..b).map(|b| self.block(b)).sum::<f64>() + (b * Self::BLOCK..i).map(|i| self.one(i)).sum::<f64>()
    }
    /// The last row that starts at `y` or above.
    fn find(&self, y: f64) -> usize {
        let (mut at, mut b) = (0.0, 0);
        while b + 1 < self.blocks.len() && at + self.block(b) <= y { at += self.block(b); b += 1 }
        let mut i = b * Self::BLOCK;
        while i + 1 < self.all.len() && at + self.one(i) <= y { at += self.one(i); i += 1 }
        i
    }
}

/// The rows there are elements for, in order, and what the rest take up: before each, and after the last.
pub(crate) struct Built { n: usize, rows: Vec<(usize, Vec<Child>)>, gaps: Vec<f64> }
impl Built { pub fn iter(&self) -> impl Iterator<Item = &Child> { self.rows.iter().flat_map(|r| &r.1) } }

/// What one loop has built, whatever it's of.
pub struct Rows {
    scope: Scope,
    home: Weak<El>,
    axis: Axis,
    eager: Box<dyn Fn() -> bool>,
    built: OnceCell<Signal<Built>>,
    sizes: RefCell<Sizes>,
    known: Option<Signal<Known>>,
    /// Rows wanted for some other reason than being in view.
    also: Signal<Range<usize>>,
    /// How many of those Tab has gone through without finding anything.
    pub(crate) tried: Cell<usize>,
}

impl Rows {
    pub(crate) fn built(&self) -> Rc<Built> { self.built.get().unwrap().it() }
    /// Whether it's still in the scroller `of`. A list in a row goes when the list around it drops the row.
    pub(crate) fn is_in(&self, of: &Rc<El>) -> bool { self.scope.is_live() && self.home.upgrade().is_some_and(|h| scroll::is_in(&h, of)) && self.scope.is_live() }
    pub(crate) fn len(&self) -> usize { self.built().n }
    /// The scroller to build only the near rows for, if there's one and nothing needs them all.
    pub(crate) fn window(&self) -> Option<Rc<El>> { if (self.eager)() { None } else { self.home.upgrade()?.window() } }
    pub(crate) fn axis(&self) -> Axis { self.axis }
    pub(crate) fn flatten(self: &Rc<Self>, out: &mut Vec<Rc<El>>, skips: &mut Vec<Skip>) {
        let (built, mut next) = (self.built(), 0);
        let skip = |rows: Range<usize>, size: f64, before: usize| (!rows.is_empty()).then(|| Skip { before, size, list: self.clone(), rows });
        for ((i, kids), gap) in built.rows.iter().zip(&built.gaps) {
            skips.extend(skip(next..*i, *gap, out.len()));
            next = i + 1;
            // Rows can hold loops of their own, whose rows go right here too.
            kids.iter().for_each(|c| c.flatten(out, skips));
        }
        skips.extend(skip(next..built.n, built.gaps[built.rows.len()], out.len()));
    }

    /// Where row `i` starts, counted from the first one's start.
    fn before(&self, i: usize) -> f64 {
        let gap = || self.home.upgrade().map_or(0.0, |h| h.gap() as f64);
        self.known.map_or_else(|| self.sizes.borrow().before(i), |k| k.it().before(i, gap()))
    }
    fn find(&self, y: f64, n: usize) -> usize {
        if self.known.is_none() { return self.sizes.borrow().find(y) }
        let (mut from, mut to) = (0, n);
        while to - from > 1 { let mid = (from + to) / 2; if self.before(mid) <= y { from = mid } else { to = mid } }
        from
    }
    /// Where a row starts in the scroller `of`. One with nothing in it, by the nearest that has.
    pub(crate) fn top(&self, i: usize, of: &Rc<El>) -> Option<f64> {
        let built = self.built();
        let at = built.rows.partition_point(|r| r.0 <= i);
        let mut near = built.rows[..at].iter().rev().chain(&built.rows[at..]);
        let (from, top) = near.find_map(|r| Some((r.0, self.start(&r.1, of)?)))?;
        Some(if from == i { top } else { top + self.before(i) - self.before(from) })
    }
    fn start(&self, kids: &[Child], of: &Rc<El>) -> Option<f64> {
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        kids.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        let i = els.iter().position(|e| e.in_flow())?;
        Some(scroll::place_in(&els[i], of, self.axis)? - skips.iter().take_while(|s| s.before <= i).map(|s| s.size).sum::<f64>())
    }
    /// The elements of a row, if it's built.
    pub(crate) fn elements(&self, i: usize) -> Vec<Rc<El>> {
        let (built, mut els) = (self.built(), Vec::new());
        if let Ok(at) = built.rows.binary_search_by_key(&i, |r| r.0) { built.rows[at].1.iter().for_each(|c| c.flatten(&mut els, &mut Vec::new())) }
        els
    }
    /// The last row that starts at `y` in the scroller `of` or above, and where it does.
    pub(crate) fn at(&self, y: f64, of: &Rc<El>) -> Option<(usize, f64)> {
        let built = self.built();
        let near = built.rows.iter().filter_map(|r| Some((r.0, self.start(&r.1, of)?)));
        // From the nearest that's built, by what the others are thought to be.
        let (from, top) = if self.known.is_some() { near.take(1).next() } else { let mut near = near.peekable(); let first = near.peek().copied(); near.take_while(|r| r.1 <= y).last().or(first) }?;
        let zero = top - self.before(from);
        let i = self.find(y - zero, built.n);
        // What's built is where it is, not where it was thought to be.
        let i = if self.known.is_some() || top > y { i } else { i.clamp(from, built.rows.iter().map(|r| r.0).find(|r| *r > from).map_or(built.n - 1, |next| next - 1)) };
        let top = if i == from { top } else { zero + self.before(i) };
        (top <= y).then_some((i, top))
    }
    /// Builds some rows too, wherever they are.
    pub(crate) fn want(&self, rows: Range<usize>) { self.also.set(rows) }
    pub(crate) fn wanted(&self) -> Range<usize> { (*self.also.peek()).clone() }
    fn reveal(&self, i: usize) {
        self.want(i..i + 1);
        // Rows between here and there are only guessed at until they're built, so the first go can miss.
        if let Some(e) = self.elements(i).iter().find(|e| e.in_flow()) { for _ in 0..3 { scroll::reveal(e) } }
        self.want(0..0)
    }
}

struct Kept { scope: Scope, kids: Vec<Child>, /** The signal that says what the item is. */ item: Id, owned: bool }
/// What became of the rows there were: how many there are now, how many are as they were at the start and the end, and where the others went.
struct Moves { new: usize, head: usize, tail: usize, to: BTreeMap<usize, usize> }
/// All that depends on what the items are. An app has many loops, and whatever isn't in here is only compiled once for all of them.
trait Ask {
    /// Takes up a new set of items, if there's one.
    fn next(&mut self) -> Option<Moves>;
    fn share_a_key(&self, i: usize, j: usize) -> bool;
    fn make(&self, i: usize, home: &Scope, place: Place) -> Kept;
    /// Brings a row up to date with item `i`. False if it can't be.
    fn keep(&self, i: usize, row: &Kept) -> bool;
}
struct Loop<T: 'static, K: 'static, B> { source: Source<T, K>, build: B, seen: Rc<Items<T, K>> }
impl<T: Clone + PartialEq + 'static, K: Ord + Clone + 'static, B: Fn(Signal<T>) + 'static> Ask for Loop<T, K, B> {
    fn next(&mut self) -> Option<Moves> {
        let items = self.source.items.it();
        if Rc::ptr_eq(&self.seen, &items) { return None }
        let old = core::mem::replace(&mut self.seen, items);
        let (old, new) = (&old.keys, &self.seen.keys);
        let (head, tail) = shared(old, new, |a, b| a.cmp(b) == Ordering::Equal);
        Some(Moves { new: new.len(), head, tail, to: matching(head..old.len() - tail, head..new.len() - tail, &|a, b| old[a].cmp(&old[b]), &|a, b| old[a].cmp(&new[b])) })
    }
    fn share_a_key(&self, i: usize, j: usize) -> bool { self.seen.keys[i].cmp(&self.seen.keys[j]) == Ordering::Equal }
    fn make(&self, i: usize, home: &Scope, mut place: Place) -> Kept {
        let scope = home.run(Scope::row);
        let (item, owned) = match &self.seen.rows[i] { Row::Item(s) => (*s, false), Row::Value(v) => (scope.run(|| Signal::new(v.clone())), true) };
        place.set = self.source.set.map(|s| (s.axis, s.of.peek())).map(|(a, of)| (a, Rc::new(move || of(&item.it())) as Rc<dyn Fn() -> Len>));
        let kids = collect(place, || scope.run(|| (self.build)(item)));
        Kept { scope, kids, item: item.id, owned }
    }
    fn keep(&self, i: usize, row: &Kept) -> bool {
        match &self.seen.rows[i] { Row::Item(s) => !row.owned && s.id == row.item, Row::Value(v) => { if row.owned { Signal::from_id(row.item).sync(v.clone()) } row.owned } }
    }
}
/// Where each of the rows `was` went among the rows `now`, if anywhere. Of any that share a key, only the first can be found.
fn matching(was: Range<usize>, now: Range<usize>, order: &dyn Fn(usize, usize) -> Ordering, find: &dyn Fn(usize, usize) -> Ordering) -> BTreeMap<usize, usize> {
    let mut to = BTreeMap::new();
    if was.is_empty() || now.is_empty() { return to }
    let mut was = sorted(was.collect(), order);
    was.dedup_by(|b, a| order(*a, *b) == Ordering::Equal);
    for i in now { if let Ok(at) = was.binary_search_by(|a| find(*a, i)) { to.entry(was[at]).or_insert(i); } }
    to
}

/// A merge sort. The one in `core` is 10 KB of wasm, and this only runs when a list has been rearranged.
fn sorted(mut all: Vec<usize>, order: &dyn Fn(usize, usize) -> Ordering) -> Vec<usize> {
    let (n, mut run) = (all.len(), 1);
    while run < n {
        let mut next = Vec::with_capacity(n);
        for pair in all.chunks(run * 2) {
            let (mut a, mut b) = pair.split_at(run.min(pair.len()));
            while let (Some(x), Some(y)) = (a.first(), b.first()) { let from = if order(*y, *x) == Ordering::Less { &mut b } else { &mut a }; next.push(from[0]); *from = &from[1..] }
            next.extend_from_slice(a);
            next.extend_from_slice(b);
        }
        (all, run) = (next, run * 2);
    }
    all
}

/// What only the loop itself needs.
struct Own {
    list: Rc<Rows>, home: Scope, place: Place, items: Box<dyn Ask>, /** How many rows there are. */ n: usize,
    kept: BTreeMap<usize, Kept>, /** Whether that's other rows than last time. */ moved: bool, forget: Box<dyn Fn() -> bool>, /** As it was last time. */ known: Option<Rc<Known>>,
    /// Whether there have been rows before. Those in the middle weren't there until now, but for some that stayed.
    solved: bool, middle: Range<usize>, stayed: BTreeSet<usize>,
}

impl Own {
    fn build(&mut self, i: usize) {
        if !self.kept.contains_key(&i) {
            // Only looked for among a screenful or so, or it would be most of the work.
            if self.kept.len() < 200 && self.kept.keys().any(|j| self.items.share_a_key(i, *j)) { warn("two rows of a `for` share a key, so either may end up with the other's state".into()) }
            let row = self.items.make(i, &self.home, self.place.clone());
            // One that only scrolls into view isn't something that arrives.
            if self.solved && (!self.middle.contains(&i) || self.stayed.contains(&i)) { for c in &row.kids { if let Child::El(e) = c { e.quiet.set(true) } } }
            self.kept.insert(i, row);
            self.moved = true;
        }
    }
    /// Builds a row if need be, and says what it takes up with the gap that follows.
    fn size(&mut self, i: usize, gap: f64) -> f64 {
        self.build(i);
        if self.list.known.is_some() { return self.list.before(i + 1) - self.list.before(i) }
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        self.kept[&i].kids.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        let each = els.iter().filter(|e| e.in_flow()).map(|e| if self.list.axis == Axis::X { e.max_w() } else { e.nat_h() } as f64 + gap);
        let size = each.sum::<f64>() + skips.iter().map(|s| s.size).sum::<f64>();
        self.list.sizes.borrow_mut().set(i, size as f32);
        size
    }

    /// Goes along with a new set of items: rows go with their keys, and so does the one the scroller holds on to.
    fn follow(&mut self, moves: Moves) {
        let Moves { new, head, tail, to } = moves;
        let old = core::mem::replace(&mut self.n, new);
        let was = head..old - tail;
        let shift = |i: usize| if i < head { Some(i) } else if i >= was.end { Some(i + new - old) } else { to.get(&i).copied() };
        // A row that's gone leaves its place to the next that isn't, which stays where it was.
        let gap = self.list.home.upgrade().map_or(0.0, |h| h.gap() as f64);
        if let Some(s) = scroll::around(&self.list.home, self.list.axis) {
            let before = |i| self.known.as_ref().map_or_else(|| self.list.sizes.borrow().before(i), |k| k.before(i, gap));
            scroll::repin(&s, &self.list, |i| {
                let next = (i..old).find_map(|j| Some((j, shift(j)?))).or_else(|| (0..i).rev().find_map(|j| Some((j, shift(j)?))));
                next.map_or((0, 0.0), |(j, to)| (to, if j == i { 0.0 } else { before(j) - before(i) }))
            })
        }
        (self.middle, self.stayed) = (head..new - tail, to.values().copied().collect());
        self.known = self.list.known.map(Signal::it);
        if self.list.known.is_none() {
            let sizes = &mut *self.list.sizes.borrow_mut();
            let mut middle = alloc::vec![f32::NAN; new - tail - head];
            for (from, i) in &to { middle[i - head] = sizes.all[*from] }
            let mut all = core::mem::take(&mut sizes.all);
            all.splice(was.clone(), middle);
            *sizes = Sizes::new(all);
        }
        for (i, k) in core::mem::take(&mut self.kept) {
            if let Some(i) = shift(i).filter(|i| self.items.keep(*i, &k)) { self.kept.insert(i, k); } else { k.scope.dispose() }
        }
        self.moved = true;
    }

    fn solve(&mut self, was: Option<&Built>) -> Option<Built> {
        self.solved = was.is_some();
        (self.middle, self.stayed) = (0..0, BTreeSet::new());
        if let Some(moves) = self.items.next() { self.follow(moves) }
        let n = self.n;
        let home = self.list.home.upgrade()?;
        let (a, gap) = (self.list.axis, home.gap() as f64);
        if let Some(s) = scroll::around(&self.list.home, a) { scroll::enlist(&s, &self.list) }
        let window = self.list.window().map(|s| (s.view(a) as f64, s)).filter(|w| w.0.is_finite());
        if n > 0 && let Some((view, scroller)) = window {
            let (at, past) = scroll::pinned(&scroller, a, &self.list).unwrap_or((0, 0.0));
            let at = at.min(n - 1);
            let (mut from, mut to, mut y) = (at, at, -past);
            // Both ways at once, a screen more on every side would be nine of them. So only what shows, and a
            // shadow's reach: rows are always there before they're drawn, and the rest is for screen readers.
            let (more, keep) = if scroller.scrolls(a.other()) { (16.0, view / 2.0) } else { (view, view * 2.0) };
            while to < n && (y < view + more || to == at) { y += self.size(to, gap); to += 1 }
            y = -past;
            while from > 0 && y > -more { from -= 1; y -= self.size(from, gap) }
            let also = (*self.list.also.it()).clone();
            for i in also.start..also.end.min(n) { self.size(i, gap); }
            let others: Vec<usize> = self.kept.keys().copied().filter(|i| !(from..to).contains(i) && !also.contains(i)).collect();
            let zero = self.list.before(at) + past;
            let mut held = None;
            for i in others {
                let (top, bottom) = (self.list.before(i) - zero, self.list.before(i + 1) - zero);
                let far = bottom < -keep || top > view + keep;
                let row = &self.kept[&i];
                if far && ((self.forget)() || !row.scope.touched()) && !held.get_or_insert_with(|| holding(&home)).iter().any(|e| row.kids.iter().any(|c| { let mut els = Vec::new(); c.flatten(&mut els, &mut Vec::new()); els.iter().any(|x| Rc::ptr_eq(x, e)) })) {
                    self.kept.remove(&i).unwrap().scope.dispose();
                    self.moved = true;
                } else { self.size(i, gap); }
            }
        } else { for i in 0..n { self.build(i) } }

        let mut gaps = Vec::with_capacity(self.kept.len() + 1);
        let mut next = 0;
        let between = |from: usize, to: usize| if from == to { 0.0 } else { self.list.before(to) - self.list.before(from) };
        for i in self.kept.keys() { gaps.push(between(next, *i)); next = i + 1 }
        gaps.push(between(next, n));
        if !core::mem::take(&mut self.moved) && was.is_some_and(|w| w.gaps == gaps) { return None }
        Some(Built { n, rows: self.kept.iter().map(|(i, k)| (*i, k.kids.clone())).collect(), gaps })
    }
}

/// The children of `home` that have the focus, a finger or the pointer somewhere in them.
fn holding(home: &Rc<El>) -> Vec<Rc<El>> {
    let up = |e: &Rc<El>| core::iter::successors(Some(e.clone()), |e| e.parent.upgrade()).find(|e| e.parent.upgrade().is_some_and(|p| Rc::ptr_eq(&p, home)));
    clocks().held.borrow().iter().filter_map(up).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_are_found_again_by_key() {
        for n in [0usize, 1, 2, 3, 7, 64, 501] {
            let old: Vec<usize> = (0..n).map(|i| i * 7919 % 211).collect();
            let new: Vec<usize> = (0..n + 3).map(|i| i * 104_729 % 307).collect();
            let got = matching(0..n, 0..n + 3, &|a, b| old[a].cmp(&old[b]), &|a, b| old[a].cmp(&new[b]));
            let mut want = BTreeMap::new();
            for (i, k) in new.iter().enumerate() { if let Some(at) = old.iter().position(|o| o == k) { want.entry(at).or_insert(i); } }
            assert_eq!(got, want, "{n}");
        }
    }
}
