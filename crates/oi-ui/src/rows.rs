//! The rows of a `for`. In a scroller only those near the view are built; the rest are remembered as a size.
//!
//! `Source` is the items, their keys and any size the loop sets. It knows nothing of elements, so loops that
//! say the same thing share one. `Rows` is what one loop has built of it, as a node: it starts at the row the
//! scroller holds on to and goes outwards, asking each row how big it is, until the view and as much again
//! either side are full. A row that was built stays until it's further away than that, and the app hasn't
//! written to anything in it.
//!
//! What makes no sense doesn't compile: a size for each row when a row is two things, a size both ways, forgetting
//! rows that are all kept, having those be `atomic`, or asking for the end of something that doesn't scroll.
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
//! oi_ui::ui! { A() = <v>for i in 0..9 eager atomic { <v /> }</> }
//! ```
//! ```compile_fail
//! oi_ui::ui! { A() = <v>for i in 0..9 atomic { for j in 0..9 atomic { <v /> } }</> }
//! ```
//! ```compile_fail
//! oi_ui::ui! { A() = <v onNearEnd={|| ()} /> }
//! ```
//! ```
//! use oi_ui::prelude::*;
//! ui! { A() = <v scroll onNearEnd={|| ()}>for i in 0..9 key=i h=8 forget atomic { <v label="{i}" /> }</> }
//! ```
use crate::window::Live;
use crate::{
    animate::{Alarm, Clocks, clocks},
    element::*,
    grid::{Arrange, Ask as To, Cell as Tile, Kid, Room},
    layout::{Axis, Skip, ends, units},
    list::{Each, Row},
    paint::{self, Likeness, Rest, Shows},
    reactive::*,
    scroll,
};
use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
    vec::Vec,
};
use core::{
    cell::{Cell, OnceCell, RefCell},
    cmp::Ordering,
    ops::Range,
};

/// Which row this is when it has no `key`: a list's own item, wherever it moves, or a plain value by its place.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nth {
    Item(Id),
    At(usize),
}

/// The items of a loop.
pub struct Source<T: 'static, K: 'static> {
    items: Signal<Items<T, K>>,
    set: Option<Set<T>>,
}
impl<T, K> Clone for Source<T, K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, K> Copy for Source<T, K> {}
struct Items<T: 'static, K> {
    rows: Vec<Row<T>>,
    keys: Vec<K>,
}

/// A size the loop gives its rows, and where that puts them.
type Of<T> = Rc<dyn Fn(&T) -> Len>;
struct Set<T: 'static> {
    axis: Axis,
    of: Signal<Of<T>>,
    known: Signal<Known>,
}
impl<T> Clone for Set<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Set<T> {}
/// All the same, or where each one starts and the last ends.
#[derive(PartialEq)]
enum Known {
    Same(f64),
    Each(Vec<f64>),
}
impl Known {
    fn before(&self, i: usize, gap: f64) -> f64 {
        match self {
            Known::Same(s) => (s + gap) * i as f64,
            Known::Each(at) => at[i] + gap * i as f64,
        }
    }
}

fn same<T: PartialEq>(a: &Row<T>, b: &Row<T>) -> bool {
    match (a, b) {
        (Row::Item(a), Row::Item(b)) => a == b,
        (Row::Value(a), Row::Value(b)) => a == b,
        _ => false,
    }
}
/// How much two lists share at the start, and then at the end.
fn shared<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> (usize, usize) {
    let head = a.iter().zip(b).take_while(|(a, b)| same(a, b)).count();
    (
        head,
        a[head..]
            .iter()
            .rev()
            .zip(b[head..].iter().rev())
            .take_while(|(a, b)| same(a, b))
            .count(),
    )
}

/// A list's own items keep the key they came with, so adding to a long list only asks the new ones.
pub fn source<S: Each, K: Clone + 'static>(
    list: impl Fn() -> S + 'static,
    key: impl Fn(&S::Item, Nth) -> K + 'static,
) -> Source<S::Item, K>
where
    S::Item: Clone + PartialEq,
{
    let items = Signal::memo("each", move |old: Option<&Items<S::Item, K>>| {
        let rows = list().rows();
        let (head, tail) = old.map_or((0, 0), |o| shared(&o.rows, &rows, same));
        if old.is_some_and(|o| head == o.rows.len() && head == rows.len()) {
            return None;
        }
        let of = |(i, r): (usize, &Row<S::Item>)| match r {
            Row::Item(s) => key(&s.peek(), Nth::Item(s.id)),
            Row::Value(v) => key(v, Nth::At(i)),
        };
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
    pub fn h(self, each: bool, of: impl Fn(&T) -> Len + 'static) -> Self {
        self.set(Axis::Y, each, of)
    }
    /// `w=`, for rows side by side.
    pub fn w(self, each: bool, of: impl Fn(&T) -> Len + 'static) -> Self {
        self.set(Axis::X, each, of)
    }
    fn set(self, axis: Axis, each: bool, of: impl Fn(&T) -> Len + 'static) -> Self {
        let (items, of) = (self.items, Rc::new(of) as Of<T>);
        let size = of.clone();
        let known = Signal::named("set", move || {
            let (items, mut end) = (items.it(), 0.0);
            let ask = |r: &Row<T>| {
                units(match r {
                    Row::Item(s) => size(&s.it()),
                    Row::Value(v) => size(v),
                }) as f64
            };
            if !each {
                return Known::Same(items.rows.first().map_or(0.0, ask));
            }
            let ends = items.rows.iter().map(|r| {
                end += ask(r);
                end
            });
            Known::Each(core::iter::once(0.0).chain(ends).collect())
        })
        .rescaled();
        Source {
            items,
            set: Some(Set {
                axis,
                of: Signal::new(of),
                known,
            }),
        }
    }

    /// The loop itself. `eager` builds every row, `forget` lets rows go whatever was written in them, and those made while it's `atomic`
    /// are only how they look while nothing goes on in them. A key put in `reveal` is scrolled to, and taken out again.
    pub fn each(
        self,
        eager: impl Fn() -> bool + 'static,
        forget: impl Fn() -> bool + 'static,
        atomic: impl Fn() -> bool + 'static,
        reveal: Option<Signal<Option<K>>>,
        build: impl Fn(Signal<T>) + 'static,
    ) {
        let (home, place) = (Scope::current().unwrap(), place());
        let parent = place
            .parent
            .upgrade()
            .expect("oi-ui: a `for` needs an element around it");
        let axis = parent.along();
        let (eager, forget, atomic) = (Box::new(eager), Box::new(forget), Box::new(atomic));
        let set = self.set.filter(|s| s.axis == axis);
        if self.set.is_some() && set.is_none() {
            warn(alloc::format!(
                "a `for` in a {} sets how {} its rows are, but it's {} they go one after another",
                if axis == Axis::X { "row" } else { "column" },
                if axis == Axis::X { "tall" } else { "wide" },
                if axis == Axis::X { "sideways" } else { "down" }
            ))
        }
        let tiles = (parent.kind == Kind::Grid).then(|| {
            Box::new(Tiles {
                turn: OnceCell::new(),
                across: OnceCell::new(),
                whole: Signal::new(false),
                odd: Cell::new(false),
                rows: RefCell::default(),
            })
        });
        let list = Rc::new(Rows {
            tiles,
            scope: home,
            home: place.parent.clone(),
            axis,
            eager,
            built: OnceCell::new(),
            sizes: RefCell::default(),
            known: set.map(|s| s.known),
            also: Signal::new(0..0),
            rested: Signal::new(0),
            rests: OnceCell::new(),
            tried: Cell::new(0),
            late: Cell::new(false),
            now: RefCell::default(),
            into: Cell::new(None),
            fresh: Cell::new(0),
        });
        let items = Box::new(Loop {
            source: self,
            build,
            seen: Rc::new(Items {
                rows: Vec::new(),
                keys: Vec::new(),
            }),
            was: None,
        });
        let own = Rc::new_cyclic(|me: &Weak<RefCell<Own>>| {
            RefCell::new(Own {
                stays: {
                    let me = me.clone();
                    Rc::new(move || me.upgrade().is_none_or(|o| o.borrow().items.is_current()))
                },
                list: list.clone(),
                home,
                place: Place { set: None, ..place },
                items,
                n: 0,
                kept: BTreeMap::new(),
                resting: BTreeMap::new(),
                sources: Vec::new(),
                woken: BTreeMap::new(),
                moved: true,
                forget,
                atomic,
                enlisted: false,
                known: None,
                solved: false,
                middle: 0..0,
                stayed: BTreeSet::new(),
                down: None,
                guess: 0.0,
                spot: (0, 0.0),
                taken: 0.0,
                top: 0.0,
                view: 0.0,
                cut: false,
                ahead: true,
            })
        });
        if let Some(t) = &list.tiles {
            let (own, all) = (own.clone(), Rc::downgrade(&list));
            // Which item is in which row is settled before any of them is built, as their widths go by it.
            let _ = t.turn.set(Signal::memo("turn", move |was: Option<&(u32, usize)>| {
                let mut o = own.borrow_mut();
                (o.turn() || was.is_none()).then(|| (was.map_or(0, |w| w.0 + 1), o.n))
            }));
            let _ = t.across.set(
                Signal::memo("across", move |_| {
                    Some(all.upgrade().and_then(|l| l.place_across()).map(Rc::new))
                })
                .rescaled(),
            );
        }
        let me: Rc<dyn Rests> = own.clone();
        let _ = list.rests.set(Rc::downgrade(&me));
        let all = list.clone();
        let built = Signal::memo("rows", move |was| {
            all.rested.it();
            let across = all.tiles.as_ref().and_then(|t| {
                t.turn.get().unwrap().it();
                all.across()
            });
            own.borrow_mut().solve(was, across)
        })
        .rescaled();
        let _ = list.built.set(built);
        if let Some(to) = reveal {
            let list = list.clone();
            effect(move || {
                let Some(k) = to.get() else { return };
                untrack(|| {
                    if let Some(i) = self.items.it().keys.iter().position(|x| x.cmp(&k) == Ordering::Equal) {
                        list.reveal(i)
                    }
                });
                to.set(None)
            })
        }
        push(Child::Rows(list));
    }
}

/// How far past the view rows are built, and how much further than the view they're kept. A screen more on every side when it
/// scrolls both ways would be nine of them. So then only what shows, and a shadow's reach: rows are always there before they're
/// drawn, and the rest is for screen readers.
fn spare(view: f64, both: bool) -> (f64, f64) {
    let (build, keep) = if both {
        (0.0, 0.5)
    } else {
        let ahead = Live::ahead() as f64;
        (ahead, ahead * 2.0)
    };
    ((view * build).max(REACH), (view * keep).max(REACH))
}
/// How far a shadow reaches.
const REACH: f64 = 4.0;
/// The same for a scroller where it took hold: how much to build back and on from there. That goes by the stretch it's in and not by where in
/// that it is, so which rows are built, and how large others are thought to be, doesn't depend on when anyone looked.
fn around(scroller: &Rc<El>, a: Axis, view: f64) -> ([f64; 2], [f64; 2]) {
    let ((build, keep), (back, on)) = (spare(view, scroller.scrolls(a.other())), scroll::slack(scroller, a));
    let past = (build - back - on).max(REACH);
    let more = [back + past, on + past];
    // What's built from the next stretch is kept in this one, or going back and forth between them would make it again each time.
    (more, more.map(|m| (m + back + on).max(keep)))
}

/// How far a scroller can go along `a`, back and on, before its view starts among rows that haven't been built. When it goes both
/// ways that's hardly at all going back, where it's half a screen instead.
pub(crate) fn built(scroller: &Rc<El>, a: Axis) -> (f64, f64) {
    let view = scroller.view(a) as f64;
    let ([back, on], _) = around(scroller, a, view);
    (back.max(view / 2.0), view + on)
}

/// How big each row was when last built. Sums go by blocks, so finding a place in a long list is quick.
#[derive(Default)]
struct Sizes {
    all: Vec<f32>,
    /** What's known in each block, and how many are. */
    blocks: Vec<(f64, u32)>,
    sum: f64,
    count: u32,
    /** A row, and what those before it in its block come to: who asks about one asks about the next. */
    near: Cell<(usize, f64)>,
}
impl Sizes {
    const BLOCK: usize = 256;
    fn new(all: Vec<f32>) -> Self {
        let blocks: Vec<_> = all
            .chunks(Self::BLOCK)
            .map(|b| {
                b.iter()
                    .filter(|s| !s.is_nan())
                    .fold((0.0, 0), |(sum, n), s| (sum + *s as f64, n + 1))
            })
            .collect();
        let (sum, count) = blocks.iter().fold((0.0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        Sizes {
            all,
            blocks,
            sum,
            count,
            near: Cell::default(),
        }
    }
    fn set(&mut self, i: usize, size: f32) {
        let old = core::mem::replace(&mut self.all[i], size);
        if old == size {
            return;
        }
        self.near.take();
        let (by, n) = if old.is_nan() {
            (size as f64, 1)
        } else {
            (size as f64 - old as f64, 0)
        };
        let b = &mut self.blocks[i / Self::BLOCK];
        (b.0, b.1, self.sum, self.count) = (b.0 + by, b.1 + n, self.sum + by, self.count + n);
    }
    /// What a row that was never built counts as.
    fn usual(&self) -> f64 {
        if self.count == 0 {
            0.0
        } else {
            self.sum / self.count as f64
        }
    }
    fn block(&self, i: usize) -> f64 {
        let (sum, n) = self.blocks[i];
        sum + (self.all.len().min((i + 1) * Self::BLOCK) - i * Self::BLOCK - n as usize) as f64 * self.usual()
    }
    fn one(&self, i: usize) -> f64 {
        let s = self.all[i];
        if s.is_nan() { self.usual() } else { s as f64 }
    }
    fn before(&self, i: usize) -> f64 {
        let b = i / Self::BLOCK;
        let (from, sum) = Some(self.near.get())
            .filter(|n| n.0 / Self::BLOCK == b && n.0 <= i)
            .unwrap_or((b * Self::BLOCK, 0.0));
        let sum = (from..i).fold(sum, |sum, i| sum + self.one(i));
        self.near.set((i, sum));
        (0..b).map(|b| self.block(b)).sum::<f64>() + sum
    }
    /// The last row that starts at `y` or above.
    fn find(&self, y: f64) -> usize {
        let (mut at, mut b) = (0.0, 0);
        while b + 1 < self.blocks.len() && at + self.block(b) <= y {
            at += self.block(b);
            b += 1
        }
        let mut i = b * Self::BLOCK;
        while i + 1 < self.all.len() && at + self.one(i) <= y {
            at += self.one(i);
            i += 1
        }
        i
    }
}

/// The rows there are elements for, in order, and what the rest take up: before each, and after the last.
pub(crate) struct Built {
    n: usize,
    rows: Vec<(usize, Vec<Child>)>,
    gaps: Vec<f64>,
    /** Where all of them are, in a grid. */
    down: Option<Rc<Down>>,
    /** Those that rest. */
    rests: BTreeMap<usize, Rest>,
    /** The numbers of the rest of them, if the list is `atomic`. */
    names: Vec<u32>,
}
impl Built {
    pub fn iter(&self) -> impl Iterator<Item = &Child> {
        self.rows.iter().flat_map(|r| &r.1)
    }
}

/// What a loop needs to know when it's all there is in a grid. Every row has a cell, whether it's built or not.
struct Tiles {
    /// Goes up when it's other items, along with how many there are.
    turn: OnceCell<Signal<(u32, usize)>>,
    /// None if every row has to be built after all.
    across: OnceCell<Signal<Option<Rc<Across>>>>,
    /// Whether some row was more than one element, or says itself where it goes. Then any might, so they're all built.
    whole: Signal<bool>,
    odd: Cell<bool>,
    /// Which row an element is.
    rows: RefCell<BTreeMap<u32, usize>>,
}
/// Where rows are from left to right, and what that was made with. `ys` if the layout says without looking at them.
pub(crate) struct Across {
    by: Rc<dyn Arrange>,
    gap: f32,
    w: f32,
    pub xs: Vec<Tile>,
    ys: Option<Rc<Down>>,
}
/// Where they are from top to bottom, and where the last ends.
pub(crate) struct Down {
    pub cells: Vec<Tile>,
    pub end: f32,
}
fn sized(cells: Vec<Tile>, n: usize) -> Vec<Tile> {
    let mut all: Vec<_> = cells
        .into_iter()
        .map(|c| Tile {
            size: c.size.max(0.0),
            ..c
        })
        .collect();
    all.resize(n, Tile::default());
    all
}
impl Down {
    fn new(cells: Vec<Tile>, n: usize) -> Rc<Self> {
        let cells = sized(cells, n);
        Rc::new(Down {
            end: ends(&cells),
            cells,
        })
    }
}

/// What one loop has built, whatever it's of.
pub struct Rows {
    tiles: Option<Box<Tiles>>,
    scope: Scope,
    home: Weak<El>,
    axis: Axis,
    eager: Box<dyn Fn() -> bool>,
    built: OnceCell<Signal<Built>>,
    sizes: RefCell<Sizes>,
    known: Option<Signal<Known>>,
    /// Rows wanted for some other reason than being in view.
    also: Signal<Range<usize>>,
    /// What can have them rest.
    rests: OnceCell<Weak<dyn Rests>>,
    /// Goes up when rows come to rest, or have to be there again.
    rested: Signal<u32>,
    /// When there last were rows that hadn't been there, or fewer.
    pub(crate) fresh: Cell<u64>,
    /// How many of those Tab has gone through without finding anything.
    pub(crate) tried: Cell<usize>,
    /// Whether some that should be there aren't yet.
    pub(crate) late: Cell<bool>,
    /// The row it's building, and where the view is from there. That's for lists in it, which nothing holds on to yet.
    now: RefCell<Option<(Edge, Vec<Child>)>>,
    /// How far into it the view starts by that, once they're built.
    into: Cell<Option<f64>>,
}

/// How far below the start of something the view starts, or below its end. Whichever of the two is certain, as how large it is may not be.
#[derive(Clone, Copy)]
enum Edge {
    Start(f64),
    End(f64),
}
/// What's looked for among children: an element, or a loop.
enum Sought<'a> {
    El(&'a Rc<El>),
    Rows(&'a Rows),
}
impl Edge {
    /// The same for something in there, with these before and after it.
    fn between(self, before: &[Child], after: &[Child], gap: f64, a: Axis) -> Edge {
        let sum = |all: &[Child]| {
            let (mut els, mut skips) = (Vec::new(), Vec::new());
            all.iter().for_each(|c| c.flatten(&mut els, &mut skips));
            taken(&els, &skips, gap, a)
        };
        match self {
            Edge::End(y) => Edge::End(y + sum(after)),
            Edge::Start(y) => {
                // A loop before it knows better by now, as it goes by rows that are there.
                let last = before.iter().rposition(|c| matches!(c, Child::Rows(l) if l.axis == a));
                let known = last.and_then(|i| {
                    let Child::Rows(l) = &before[i] else { return None };
                    l.built();
                    Some((l.into.get()?, &before[i..]))
                });
                let (y, before) = known.unwrap_or((y, before));
                Edge::Start(y - sum(before))
            }
        }
    }
    /// Where the view is from what's in `p`. Only what's before or after that is asked for its size, as this is asked while it's built.
    fn of(it: &Sought, p: &Rc<El>, scroller: &Rc<El>, a: Axis) -> Option<Edge> {
        let own = || {
            let [left, top, right, bottom] = p.pad().map(f64::from);
            let (start, end) = if a == Axis::X { (left, right) } else { (top, bottom) };
            let around = match p.parent.upgrade() {
                _ if Rc::ptr_eq(p, scroller) => Edge::Start(scroll::about(scroller, a)),
                q => crate::deep(|| Edge::of(&Sought::El(p), &q?, scroller, a))?,
            };
            Some(match around {
                Edge::Start(y) => Edge::Start(y - start),
                Edge::End(y) => Edge::End(y + end),
            })
        };
        let kids: Vec<Child> = match p.content() {
            Content::Fixed(k) => k.0.iter().cloned().map(Child::El).collect(),
            Content::Live(k) => k.to_vec(),
        };
        // Things side by side all start where what they're in does.
        let gap = (p.along() == a && p.kind != Kind::Grid).then(|| p.gap() as f64);
        if gap.is_none() && !kids.iter().any(|c| matches!(c, Child::Rows(l) if l.axis == a)) {
            return own();
        }
        it.among(&kids, &own, gap, a)
    }
}
impl Sought<'_> {
    fn among(&self, kids: &[Child], around: &dyn Fn() -> Option<Edge>, gap: Option<f64>, a: Axis) -> Option<Edge> {
        kids.iter().enumerate().find_map(|(i, c)| {
            let here = || {
                Some(match gap {
                    Some(gap) => around()?.between(&kids[..i], &kids[i + 1..], gap, a),
                    None => around()?,
                })
            };
            match (c, self) {
                (Child::El(e), Sought::El(it)) if Rc::ptr_eq(e, it) => here(),
                (Child::Rows(l), Sought::Rows(it)) if core::ptr::eq(&**l, *it) => here(),
                (Child::Slot(s), _) => self.among(&s.it(), &here, gap, a),
                (Child::Rows(l), _) if l.axis == a => {
                    let (edge, kids) = l.now.borrow().clone()?;
                    self.among(&kids, &|| Some(edge), gap, a)
                }
                _ => None,
            }
        })
    }
}
/// How much room these take up in a list, with the gap that follows each.
fn taken(els: &[Rc<El>], skips: &[Skip], gap: f64, a: Axis) -> f64 {
    let each = els
        .iter()
        .filter(|e| e.in_flow())
        .map(|e| if a == Axis::X { e.max_w() } else { e.nat_h() } as f64 + gap);
    each.sum::<f64>() + skips.iter().map(|s| s.size).sum::<f64>()
}

impl Rows {
    /// How far into the list a row starts, as far as it knows by now.
    pub(crate) fn above(&self, i: usize) -> f64 {
        self.down().map_or_else(|| self.before(i), |d| d.cells[i].at as f64)
    }
    /// Whether it's somewhere in these.
    fn is_among(&self, kids: &[Child]) -> bool {
        kids.iter().any(|c| match c {
            Child::El(e) => self.home.upgrade().is_some_and(|h| scroll::is_in(&h, e)),
            Child::Slot(s) => self.is_among(&s.it()),
            Child::Rows(l) => core::ptr::eq(&**l, self) || l.built().rows.iter().any(|r| self.is_among(&r.1)),
            _ => false,
        })
    }
    pub(crate) fn built(&self) -> Rc<Built> {
        self.built.get().unwrap().it()
    }
    /// Whether it's still in the scroller `of`. A list in a row goes when the list around it drops the row.
    pub(crate) fn is_in(&self, of: &Rc<El>) -> bool {
        self.scope.is_live() && self.home.upgrade().is_some_and(|h| scroll::is_in(&h, of)) && self.scope.is_live()
    }
    /// What's at a point in a row that rests, from the row's own corner. That has it be there, as something is about to happen to it.
    pub(crate) fn in_resting(&self, row: u32, at: (f32, f32)) -> Option<Rc<El>> {
        self.rouse(row).then_some(())?;
        let home = self.home.upgrade()?;
        let (kids, placed) = (home.children(), home.positions());
        let built = self.built();
        let row = &built.rows[built.names.iter().position(|n| *n == row)?].1;
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        row.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        let place = |e: &Rc<El>| {
            let there = kids.0.get(e.index.get()).is_some_and(|k| Rc::ptr_eq(k, e));
            there.then(|| placed.at.get(e.index.get()).copied()).flatten()
        };
        let first = els.first().and_then(place)?;
        els.iter().rev().find_map(|e| {
            let p = place(e)?;
            let (x, y) = if self.axis == Axis::X {
                (p.0 - first.0, p.1)
            } else {
                (p.0, p.1 - first.1)
            };
            crate::paint::pressed_in(e, (at.0 - x as f32, at.1 - y as f32))
        })
    }
    /// Which of these rest.
    pub(crate) fn resting(&self, of: &Range<usize>) -> Vec<(usize, Rest)> {
        let built = self.built();
        built.rests.range(of.clone()).map(|(i, r)| (*i, r.clone())).collect()
    }
    /// Has a row that rests be there, by its number. Whether it did.
    pub(crate) fn rouse(&self, row: u32) -> bool {
        self.scope.is_live()
            && self
                .rests
                .get()
                .and_then(Weak::upgrade)
                .is_some_and(|l| l.rouse(Some(row)))
    }
    pub(crate) fn len(&self) -> usize {
        self.built().n
    }
    /// The scroller to build only the near rows for, if there's one and nothing needs them all.
    pub(crate) fn window(&self) -> Option<Rc<El>> {
        if (self.eager)() {
            None
        } else {
            self.home.upgrade()?.window()
        }
    }
    pub(crate) fn axis(&self) -> Axis {
        self.axis
    }
    pub(crate) fn flatten(self: &Rc<Self>, out: &mut Vec<Rc<El>>, skips: &mut Vec<Skip>) {
        let (built, mut next) = (self.built(), 0);
        let skip = |rows: Range<usize>, size: f64, before: usize| {
            (!rows.is_empty()).then(|| Skip {
                before,
                size,
                list: self.clone(),
                rows,
            })
        };
        for (at, ((i, kids), gap)) in built.rows.iter().zip(&built.gaps).enumerate() {
            skips.extend(skip(next..*i, *gap, out.len()));
            next = i + 1;
            // Rows can hold loops of their own, whose rows go right here too.
            let first = out.len();
            kids.iter().for_each(|c| c.flatten(out, skips));
            if let Some(n) = built.names.get(at) {
                out[first..].iter().for_each(|e| e.row.set(*n))
            }
        }
        skips.extend(skip(next..built.n, built.gaps[built.rows.len()], out.len()));
    }

    /// Where all rows of a grid go from left to right, if not all of them have to be built.
    pub(crate) fn across(&self) -> Option<Rc<Across>> {
        (*self.tiles.as_ref()?.across.get()?.it()).clone()
    }
    pub(crate) fn down(&self) -> Option<Rc<Down>> {
        self.built().down.clone()
    }
    /// Which row of a grid this is.
    pub(crate) fn row(&self, e: &El) -> Option<usize> {
        let t = self.tiles.as_ref()?;
        t.turn.get()?.it();
        t.rows.borrow().get(&e.id).copied()
    }
    /// Whether one of its rows turned out to need them all.
    pub(crate) fn is_odd(&self) -> bool {
        self.scope.is_live() && self.tiles.as_ref().is_some_and(|t| t.odd.get() && !*t.whole.peek())
    }
    pub(crate) fn give_in(&self) {
        let Some(t) = &self.tiles else { return };
        if self.len() > 200 {
            warn("every row of a `for` in a grid is built, as one of them says its own `col`, `row` or span, or isn't a single element".into())
        }
        t.whole.set(true)
    }
    fn place_across(&self) -> Option<Across> {
        let (t, home) = (self.tiles.as_ref()?, self.home.upgrade()?);
        let n = t.turn.get()?.it().1;
        if n == 0 || *t.whole.it() || self.window().is_none() || !home.is_only(self) {
            return None;
        }
        let (by, asked) = (home.arranger(), Cell::new(false));
        let (gap, w) = (home.gap(), home.inner_w());
        let place = |axis, room| {
            by.place(&To {
                axis,
                room,
                width: w,
                gap,
                kids: &(0..n).map(|_| Kid::far(axis, 0.0, 0.0, &asked)).collect::<Vec<_>>(),
            })
        };
        let xs = sized(place(Axis::X, Room::Of(w)), n);
        if asked.get() {
            return None;
        }
        let ys = by
            .settled(Axis::Y, false)
            .then(|| Down::new(place(Axis::Y, Room::Most), n));
        Some(Across { by, gap, w, xs, ys })
    }
    /// Where the first row would start if the list is all there is in there, as in a grid, in the scroller `of`.
    fn origin(&self, of: &Rc<El>) -> Option<f64> {
        let home = self.home.upgrade()?;
        Some(scroll::place_in(&home, of, self.axis)? + home.pad()[1] as f64)
    }
    /// Whether another row starts further down than this one, but still above `y`.
    pub(crate) fn passed(&self, i: usize, y: f64, of: &Rc<El>) -> bool {
        if let Some(d) = self.down() {
            return self
                .origin(of)
                .is_some_and(|zero| d.cells.iter().any(|c| c.at > d.cells[i].at && zero + (c.at as f64) < y));
        }
        i + 1 < self.len() && self.top(i + 1, of).is_some_and(|n| n < y)
    }

    /// Where row `i` starts, counted from the first one's start.
    fn before(&self, i: usize) -> f64 {
        let gap = || self.home.upgrade().map_or(0.0, |h| h.gap() as f64);
        self.known
            .map_or_else(|| self.sizes.borrow().before(i), |k| k.it().before(i, gap()))
    }
    fn find(&self, y: f64, n: usize) -> usize {
        if self.known.is_none() {
            return self.sizes.borrow().find(y);
        }
        let (mut from, mut to) = (0, n);
        while to - from > 1 {
            let mid = (from + to) / 2;
            if self.before(mid) <= y { from = mid } else { to = mid }
        }
        from
    }
    /// Where a row starts in the scroller `of`. One with nothing in it, by the nearest that has.
    pub(crate) fn top(&self, i: usize, of: &Rc<El>) -> Option<f64> {
        let built = self.built();
        if let Some(d) = &built.down {
            return Some(self.origin(of)? + d.cells.get(i)?.at as f64);
        }
        let at = built.rows.partition_point(|r| r.0 <= i);
        let mut near = built.rows[..at].iter().rev().chain(&built.rows[at..]);
        let near = near.find_map(|r| Some((r.0, self.start(&r.1, of)?)));
        let (from, top) = near.or_else(|| self.guessed(&built, of))?;
        Some(if from == i {
            top
        } else {
            top + self.before(i) - self.before(from)
        })
    }
    /// Where the first row is while none are built, as after a long way in one go or when all of them rest: where the room for them starts. What
    /// the scroller holds on to is the row, so being a little off moves nothing once it's there.
    fn guessed(&self, built: &Built, of: &Rc<El>) -> Option<(usize, f64)> {
        if !built.rows.is_empty() || built.n == 0 {
            return None;
        }
        let home = self.home.upgrade()?;
        let (all, placed) = (home.children(), home.positions());
        let mut room = all.skips().iter().zip(&placed.skips);
        match room.find(|r| core::ptr::eq(&*r.0.list, self)) {
            Some((s, at)) => Some((s.rows.start, scroll::place_in(&home, of, self.axis)? + at)),
            _ if home.is_only(self) => Some((0, self.origin(of)?)),
            _ => None,
        }
    }
    fn start(&self, kids: &[Child], of: &Rc<El>) -> Option<f64> {
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        kids.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        let i = els.iter().position(|e| e.in_flow())?;
        Some(
            scroll::place_in(&els[i], of, self.axis)?
                - skips.iter().take_while(|s| s.before <= i).map(|s| s.size).sum::<f64>(),
        )
    }
    /// The first row from `i` on that's built, and where that is, if it starts before `end`. One that's there is worth more than one that's
    /// thought to be somewhere.
    pub(crate) fn sure(&self, i: usize, of: &Rc<El>, end: f64) -> Option<(usize, f64)> {
        let built = self.built();
        let rows = &built.rows[built.rows.partition_point(|r| r.0 < i)..];
        rows.iter()
            .find_map(|r| Some((r.0, self.start(&r.1, of)?)))
            .filter(|r| r.0 > i && r.1 < end)
    }
    /// Which of the rows that are built something is in.
    pub(crate) fn row_of(&self, it: &Rc<El>) -> Option<usize> {
        let is_in = |i: &usize| self.elements(*i).iter().any(|e| scroll::is_in(it, e));
        self.built().rows.iter().map(|r| r.0).find(is_in)
    }
    /// The elements of a row, if it's built.
    pub(crate) fn elements(&self, i: usize) -> Vec<Rc<El>> {
        let (built, mut els) = (self.built(), Vec::new());
        if let Ok(at) = built.rows.binary_search_by_key(&i, |r| r.0) {
            built.rows[at]
                .1
                .iter()
                .for_each(|c| c.flatten(&mut els, &mut Vec::new()))
        }
        els
    }
    /// The last row that starts at `y` in the scroller `of` or above, and where it does.
    pub(crate) fn at(&self, y: f64, of: &Rc<El>) -> Option<(usize, f64)> {
        let built = self.built();
        if let Some(d) = &built.down {
            let zero = self.origin(of)?;
            // They needn't be in order: the one that starts last, and the first of those.
            let tops = d
                .cells
                .iter()
                .enumerate()
                .map(|(i, c)| (i, zero + c.at as f64))
                .filter(|c| c.1 <= y);
            return tops.reduce(|a, b| if b.1 > a.1 { b } else { a });
        }
        let near = built.rows.iter().filter_map(|r| Some((r.0, self.start(&r.1, of)?)));
        // From the nearest that's built, by what the others are thought to be.
        let near = if self.known.is_some() {
            near.take(1).next()
        } else {
            let mut near = near.peekable();
            let first = near.peek().copied();
            near.take_while(|r| r.1 <= y).last().or(first)
        };
        let (from, top) = near.or_else(|| self.guessed(&built, of))?;
        let zero = top - self.before(from);
        let i = self.find(y - zero, built.n);
        // What's built is where it is, not where it was thought to be.
        let i = if self.known.is_some() || top > y {
            i
        } else {
            i.clamp(
                from,
                built
                    .rows
                    .iter()
                    .map(|r| r.0)
                    .find(|r| *r > from)
                    .map_or(built.n - 1, |next| next - 1),
            )
        };
        let top = if i == from { top } else { zero + self.before(i) };
        (top <= y).then_some((i, top))
    }
    /// Builds some rows too, wherever they are.
    pub(crate) fn want(&self, rows: Range<usize>) {
        self.also.set(rows)
    }
    pub(crate) fn wanted(&self) -> Range<usize> {
        (*self.also.peek()).clone()
    }
    fn reveal(&self, i: usize) {
        self.want(i..i + 1);
        // Rows between here and there are only guessed at until they're built, so the first go can miss.
        if let Some(e) = self.elements(i).iter().find(|e| e.in_flow()) {
            for _ in 0..3 {
                scroll::reveal(e)
            }
        }
        self.want(0..0)
    }
}

/// A row that's nothing but how it looks, until something needs more of it.
struct Resting {
    row: u32,
    look: Shows,
    /** What its item was, if that's a value of its own. */
    item: Option<Was>,
}
impl Resting {
    fn rest(&self, size: f32) -> Rest {
        Rest {
            row: self.row,
            size,
            look: self.look.clone(),
        }
    }
}
/// A loop that can let go of rows between frames.
pub(crate) trait Rests {
    /// Has the rows rest that nothing goes on in. Whether there were any.
    fn rest(&self, shown: &paint::Frame) -> bool;
    /// Builds a row that rests next to one that's in use, as that's likely to be next. Whether there was one.
    fn ready(&self) -> bool;
    /// Builds the row with this number if it rests, or all that do. Whether there was one.
    fn rouse(&self, row: Option<u32>) -> bool;
    /// A screen reader was told of the rows there are.
    fn tell(&self);
}
struct Kept {
    scope: Scope,
    kids: Vec<Child>,
    /** The signal that says what the item is. */
    item: Id,
    owned: bool,
    /** Whether it's still being made ready, and not in the list yet. */
    coming: bool,
    /** Whether that has begun. */
    begun: bool,
    /** Whether it's new, and not one that rested until something went on in it. */
    fresh: bool,
    /** Its number in frames, or 0. */
    row: u32,
    /** Whether something outside was told what's in it, and can ask for that by name. */
    told: Cell<bool>,
}
impl Kept {
    /// Takes it apart, and lets go of what's in it. What the loop had before still points at it, until all the new ones are there.
    fn end(self) {
        self.scope.dispose();
        for c in &self.kids {
            if let Child::El(e) = c {
                e.empty()
            }
        }
    }
}
/// What became of the rows there were: how many there are now, how many are as they were at the start and the end, and where the others went.
struct Moves {
    new: usize,
    head: usize,
    tail: usize,
    to: BTreeMap<usize, usize>,
}
/// All that depends on what the items are. An app has many loops, and whatever isn't in here is only compiled once for all of them.
trait Ask {
    /// Takes up a new set of items, if there's one.
    fn next(&mut self) -> Option<Moves>;
    fn share_a_key(&self, i: usize, j: usize) -> bool;
    /// Whether what the items are is what it was when they were last taken up.
    fn is_current(&self) -> bool;
    /// Whether item `i` of those before the last is the same as `to` is now.
    fn is_same(&self, i: usize, to: usize) -> bool;
    /// Lets go of those.
    fn followed(&mut self);
    fn make(&self, i: usize, scope: Scope, place: Place) -> Kept;
    /// Brings a row up to date with item `i`. False if it can't be.
    fn keep(&self, i: usize, row: &Kept) -> bool;
}
struct Loop<T: 'static, K: 'static, B> {
    source: Source<T, K>,
    build: B,
    seen: Rc<Items<T, K>>,
    /** Those before, for as long as the rows are still following. */
    was: Option<Rc<Items<T, K>>>,
}
impl<T: Clone + PartialEq + 'static, K: Ord + Clone + 'static, B: Fn(Signal<T>) + 'static> Ask for Loop<T, K, B> {
    fn next(&mut self) -> Option<Moves> {
        let items = self.source.items.it();
        if Rc::ptr_eq(&self.seen, &items) {
            return None;
        }
        let old = core::mem::replace(&mut self.seen, items);
        let old = &self.was.insert(old).keys;
        let new = &self.seen.keys;
        let (head, tail) = shared(old, new, |a, b| a.cmp(b) == Ordering::Equal);
        Some(Moves {
            new: new.len(),
            head,
            tail,
            to: matching(
                head..old.len() - tail,
                head..new.len() - tail,
                &|a, b| old[a].cmp(&old[b]),
                &|a, b| old[a].cmp(&new[b]),
            ),
        })
    }
    fn share_a_key(&self, i: usize, j: usize) -> bool {
        self.seen.keys[i].cmp(&self.seen.keys[j]) == Ordering::Equal
    }
    fn is_current(&self) -> bool {
        Rc::ptr_eq(&self.seen, &self.source.items.it())
    }
    fn is_same(&self, i: usize, to: usize) -> bool {
        match (self.was.as_ref().map(|w| &w.rows[i]), &self.seen.rows[to]) {
            (Some(Row::Item(a)), Row::Item(b)) => a.id == b.id,
            (Some(Row::Value(a)), Row::Value(b)) => a == b,
            _ => false,
        }
    }
    fn followed(&mut self) {
        self.was = None
    }
    fn make(&self, i: usize, scope: Scope, mut place: Place) -> Kept {
        let (item, owned) = match &self.seen.rows[i] {
            Row::Item(s) => {
                scope.shows(*s);
                (*s, false)
            }
            Row::Value(v) => (scope.run(|| Signal::new(v.clone())), true),
        };
        place.set = self
            .source
            .set
            .map(|s| (s.axis, s.of.peek()))
            .map(|(a, of)| (a, Rc::new(move || of(&item.it())) as Rc<dyn Fn() -> Len>));
        let kids = collect(place, || scope.run(|| (self.build)(item)));
        Kept {
            scope,
            kids,
            item: item.id,
            owned,
            coming: false,
            begun: false,
            fresh: false,
            row: 0,
            told: Cell::new(false),
        }
    }
    fn keep(&self, i: usize, row: &Kept) -> bool {
        match &self.seen.rows[i] {
            Row::Item(s) => !row.owned && s.id == row.item,
            Row::Value(v) => {
                if row.owned {
                    Signal::from_id(row.item).sync(v.clone())
                }
                row.owned
            }
        }
    }
}
/// Where each of the rows `was` went among the rows `now`, if anywhere. Of any that share a key, only the first can be found.
fn matching(
    was: Range<usize>,
    now: Range<usize>,
    order: &dyn Fn(usize, usize) -> Ordering,
    find: &dyn Fn(usize, usize) -> Ordering,
) -> BTreeMap<usize, usize> {
    let mut to = BTreeMap::new();
    if was.is_empty() || now.is_empty() {
        return to;
    }
    let mut was = sorted(was.collect(), order);
    was.dedup_by(|b, a| order(*a, *b) == Ordering::Equal);
    for i in now {
        if let Ok(at) = was.binary_search_by(|a| find(*a, i)) {
            to.entry(was[at]).or_insert(i);
        }
    }
    to
}

/// A merge sort. The one in `core` is 10 KB of wasm, and this only runs when a list has been rearranged.
fn sorted(mut all: Vec<usize>, order: &dyn Fn(usize, usize) -> Ordering) -> Vec<usize> {
    let (n, mut run) = (all.len(), 1);
    while run < n {
        let mut next = Vec::with_capacity(n);
        for pair in all.chunks(run * 2) {
            let (mut a, mut b) = pair.split_at(run.min(pair.len()));
            while let (Some(x), Some(y)) = (a.first(), b.first()) {
                let from = if order(*y, *x) == Ordering::Less {
                    &mut b
                } else {
                    &mut a
                };
                next.push(from[0]);
                *from = &from[1..]
            }
            next.extend_from_slice(a);
            next.extend_from_slice(b);
        }
        (all, run) = (next, run * 2);
    }
    all
}

type Placed = (Rc<Across>, Option<Rc<Known>>, Rc<Down>);
/// What only the loop itself needs.
struct Own {
    /// Given to each row: whether they're all sure to stay.
    stays: Rc<dyn Fn() -> bool>,
    list: Rc<Rows>,
    home: Scope,
    place: Place,
    items: Box<dyn Ask>,
    /** How many rows there are. */
    n: usize,
    kept: BTreeMap<usize, Kept>,
    resting: BTreeMap<usize, Resting>,
    /** All that those go by together, besides each its own item. There's nothing for each row in the graph. */
    sources: Vec<Was>,
    /** The numbers of those that did until something changed, as they're still the same rows. */
    woken: BTreeMap<usize, u32>,
    /** Whether that's other rows than last time. */
    moved: bool,
    forget: Box<dyn Fn() -> bool>,
    /** Whether rows that are made now are. */
    atomic: Box<dyn Fn() -> bool>,
    /** Whether the stage knows that some of its rows could rest. */
    enlisted: bool,
    /** As it was last time. */
    known: Option<Rc<Known>>,
    /// Whether there have been rows before. Those in the middle weren't there until now, but for some that stayed.
    solved: bool,
    middle: Range<usize>,
    stayed: BTreeSet<usize>,
    /// In a grid: where rows are, what with, and how tall one that was never built is thought to be. That stays as it is, or those in view could move.
    down: Option<Placed>,
    guess: f32,
    /// The row it was built around last time, where the view was, and whether that was on the way down.
    spot: (usize, f64),
    /** Where the scroller had taken hold by then. */
    taken: f64,
    top: f64,
    /// How much of it the view took in.
    view: f64,
    /** Whether it's to be full, as the list got shorter or the view taller there. */
    cut: bool,
    ahead: bool,
}

impl Own {
    /// Has a row in the list, whatever it takes.
    fn build(&mut self, i: usize) {
        self.begin(i);
        self.moved |= core::mem::take(&mut self.kept.get_mut(&i).unwrap().coming)
    }
    fn has(&self, i: usize) -> bool {
        self.kept.get(&i).is_some_and(|k| !k.coming)
    }
    /// The same for one that has begun, but if it isn't wanted `whole` only a piece of it. Whether it's there.
    fn build_slowly(&mut self, i: usize, whole: bool) -> bool {
        if !whole && !self.has(i) {
            let row = &mut self.kept.get_mut(&i).unwrap();
            let is_new = !core::mem::replace(&mut row.begun, true);
            let mut els = Vec::new();
            row.kids.iter().for_each(|c| c.flatten(&mut els, &mut Vec::new()));
            if !crate::slow::ready(&els, self.list.axis, is_new) {
                return false;
            }
        }
        self.build(i);
        true
    }
    fn begin(&mut self, i: usize) {
        if !self.kept.contains_key(&i) {
            self.wake(i);
            // Only looked for among a screenful or so, or it would be most of the work.
            if self.kept.len() < 200 && self.kept.keys().any(|j| self.items.share_a_key(i, *j)) {
                warn("two rows of a `for` share a key, so either may end up with the other's state".into())
            }
            let atomic = untrack(|| (self.atomic)());
            let scope = self.home.run(Scope::row);
            if atomic {
                scope.is_atomic();
                if !core::mem::replace(&mut self.enlisted, true) {
                    clocks().atomic.borrow_mut().extend(self.list.rests.get().cloned())
                }
            }
            let mut row = self.items.make(i, scope, self.place.clone());
            let woken = self.woken.remove(&i);
            row.coming = true;
            if atomic {
                row.row = woken.unwrap_or_else(new_id)
            }
            // Those a list begins with are to be seen first.
            row.fresh = atomic && woken.is_none() && self.solved;
            row.scope.stays(self.stays.clone());
            // One that only scrolls into view isn't something that arrives.
            if self.solved && (!self.middle.contains(&i) || self.stayed.contains(&i)) {
                for c in &row.kids {
                    if let Child::El(e) = c {
                        e.quiet.set(true)
                    }
                }
            }
            if let Some(t) = &self.list.tiles {
                // Whatever isn't in the flow takes no cell. Anything that can change which element it is could be more of them.
                let mut cells = row.kids.iter().filter(|c| !matches!(c, Child::El(e) if !e.in_flow()));
                if let (Some(Child::El(e)), None) = (cells.next(), cells.next()) {
                    t.rows.borrow_mut().insert(e.id, i);
                    let s = &e.style;
                    if s.col().is_some() || s.row().is_some() || s.col_span().is_some() || s.row_span().is_some() {
                        t.odd.set(true)
                    }
                } else {
                    t.odd.set(true)
                }
            }
            self.kept.insert(i, row);
        }
    }
    /// From here on it's a row like any other that isn't built.
    fn wake(&mut self, i: usize) {
        if let Some(r) = self.resting.remove(&i) {
            self.woken.insert(i, r.row);
            self.moved = true
        }
    }
    /// Has a row be nothing but how it looks, if that's all there is to it.
    fn lay_down(&mut self, i: usize, home: &Rc<El>) -> bool {
        let row = &self.kept[&i];
        let waits = |a: &Alarm| a.scope.is_live() && a.scope.is_in(row.scope);
        if row.coming || row.told.get() || clocks().alarms.borrow().iter().any(waits) {
            return false;
        }
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        row.kids.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        // Without a number it was made while the list wasn't `atomic`.
        if els.is_empty() || !skips.is_empty() || row.row == 0 {
            return false;
        }
        // Some of how it looks is only read when it's drawn, so what it goes by is all that's read for that.
        let (a, of) = (self.list.axis, home.clone());
        let (picture, read) = reads_of(move || {
            let spread = els.len() > 1 && of.style.justify().is_some_and(|j| j.get() == Align::Between);
            if spread || of.wraps() || els.iter().any(|e| !e.in_flow() || !e.is_its_own_size(a)) {
                return None;
            }
            // From how large they are, as going by where they are would be going by the rows before them.
            let (mut next, gap) = (0.0, of.gap() as f64);
            let at = els.iter().map(|e| {
                let (along, across) = (next, of.across(e));
                next += taken(core::slice::from_ref(e), &[], gap, a);
                if a == Axis::X { (along, across) } else { (across, along) }
            });
            let at: Vec<_> = at.collect();
            Likeness::of(&els, &at)
        });
        let sources = row.scope.sources(clocks().now, &read);
        let (Some(picture), Some(mut sources)) = (picture, sources) else {
            return false;
        };
        // Where it is among the others doesn't change how it looks, as long as it's as large as it wants to be. If anything else goes by
        // which rows there are, it can't be one of the things that say whether this one has to be.
        let own = |id: &Id| ["children", "main"].iter().any(|n| home.property_id(n) == Some(*id));
        sources.retain(|id| !own(id) && !self.sources.iter().any(|s| s.id() == *id));
        if go_by(&sources, home) {
            return false;
        }
        let (row, item) = (row.row, sources.iter().position(|id| *id == row.item));
        let item = item.map(|at| Was::of(sources.swap_remove(at)));
        self.drop(i);
        self.sources.extend(sources.into_iter().map(Was::of));
        self.resting.insert(
            i,
            Resting {
                row,
                item,
                look: Shows::Picture(Rc::new(picture)),
            },
        );
        true
    }
    /// Lets go of the pictures of rows that are all on screen, going by how those look there. Whether there were any.
    fn let_go(&mut self, gap: f64, shown: &paint::Frame) -> bool {
        let (top, end, mut any) = (self.top - 0.01, self.top + self.view + 0.01, false);
        for (i, r) in &mut self.resting {
            if matches!(r.look, Shows::Picture(_))
                && self.list.before(*i) >= top
                && self.list.before(i + 1) - gap <= end
                && let Some(look) = shown.look(r.row)
            {
                r.look = Shows::Pixels(look);
                any = true
            }
        }
        self.moved |= any;
        any
    }
    fn drop(&mut self, i: usize) {
        let row = self.kept.remove(&i).unwrap();
        if let Some(t) = &self.list.tiles {
            for c in &row.kids {
                if let Child::El(e) = c {
                    t.rows.borrow_mut().remove(&e.id);
                }
            }
        }
        self.moved |= !row.coming;
        row.end()
    }
    /// Takes up new items, if there are any.
    fn turn(&mut self) -> bool {
        let Some(moves) = self.items.next() else { return false };
        self.follow(moves);
        self.items.followed();
        release();
        true
    }
    /// Builds a row of a grid if need be. True if it's not as tall as it was taken to be.
    fn tile(&mut self, i: usize, across: &Across) -> bool {
        self.build(i);
        if across.ys.is_some() || self.list.known.is_some() {
            return false;
        }
        let Some(h) = self.kept[&i].kids.iter().find_map(|c| {
            if let Child::El(e) = c {
                e.in_flow().then(|| e.nat_h())
            } else {
                None
            }
        }) else {
            return false;
        };
        let sizes = &mut *self.list.sizes.borrow_mut();
        let was = if sizes.all[i].is_nan() {
            self.guess
        } else {
            sizes.all[i]
        };
        sizes.set(i, h);
        (h - was).abs() > 0.0025
    }
    /// Where all rows of a grid are, with those that aren't built as they were or probably are.
    fn place_down(&self, across: &Across) -> Rc<Down> {
        if let Some(d) = &across.ys {
            return d.clone();
        }
        let (asked, known, sizes) = (
            Cell::new(false),
            self.list.known.map(Signal::it),
            self.list.sizes.borrow(),
        );
        let kids: Vec<_> = (0..self.n)
            .map(|i| {
                let el = self.kept.get(&i).and_then(|k| {
                    k.kids.iter().find_map(|c| {
                        if let Child::El(e) = c {
                            e.in_flow().then_some(e)
                        } else {
                            None
                        }
                    })
                });
                if let Some(e) = el {
                    return Kid::new(e, Axis::Y);
                }
                let h = match known.as_deref() {
                    Some(k) => (k.before(i + 1, 0.0) - k.before(i, 0.0)) as f32,
                    None if sizes.all[i].is_nan() => self.guess,
                    None => sizes.all[i],
                };
                Kid::far(Axis::Y, across.xs[i].size, h, &asked)
            })
            .collect();
        Down::new(
            across.by.place(&To {
                axis: Axis::Y,
                room: Room::Most,
                width: across.w,
                gap: across.gap,
                kids: &kids,
            }),
            self.n,
        )
    }
    /// The rows of a grid that are near the view. As each is built it may turn out taller or not, which moves others there or away.
    fn solve_tiles(&mut self, across: Rc<Across>, home: &Rc<El>, scroller: &Rc<El>, view: f64, all: bool, cut: bool) {
        let (n, known) = (self.n, self.list.known.map(Signal::it));
        let pin = scroll::pinned(scroller, Axis::Y, &self.list);
        // Where the view starts, with rows where these are.
        let edge = || Edge::of(&Sought::Rows(&self.list), home, scroller, Axis::Y).unwrap_or(Edge::Start(0.0));
        let edge = pin.is_none().then(|| untrack(edge));
        let at = pin.map_or(0, |p| p.0.min(n - 1));
        let top = |d: &Down| match edge {
            Some(Edge::Start(y)) => y,
            Some(Edge::End(y)) => d.end as f64 + y,
            None => d.cells[at].at as f64 + pin.unwrap().1,
        };
        let also = (*self.list.also.it()).clone();
        let was = self.down.take();
        if self.list.sizes.borrow().count == 0 {
            for i in at..n.min(at + 8) {
                self.tile(i, &across);
            }
        }
        // Another width is another height.
        if was.as_ref().is_none_or(|w| w.0.w != across.w) || self.guess == 0.0 {
            self.guess = self.list.sizes.borrow().usual().max(0.25) as f32
        }
        let mut stale = false;
        let had: Vec<usize> = self.kept.keys().copied().chain(also.start..also.end.min(n)).collect();
        for i in had {
            stale |= self.tile(i, &across)
        }
        let same = |w: &Placed| {
            Rc::ptr_eq(&w.0, &across)
                && match (&w.1, &known) {
                    (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                }
        };
        let mut down = was
            .filter(|w| !stale && same(w))
            .map_or_else(|| self.place_down(&across), |w| w.2);
        let (more, keep) = around(scroller, Axis::Y, view);
        let [more, keep] = [more, keep].map(|m| m[0].max(m[1]));
        let near = |d: &Down, i: usize, by: f64| {
            let (c, top) = (d.cells[i], top(d));
            // With less in it than there was, it shows the end of what there is, which is further up.
            let end = if cut { (d.end as f64 - view).max(0.0) } else { top };
            (c.at as f64) <= top + view + by && (c.at + c.size) as f64 >= top.min(end) - by
        };
        let slow = !all && scroll::can_be_late(scroller) && !home.is_deferred();
        // What can come into view before anyone looks at its rows again is there, however long that takes.
        let (back, on) = scroll::slack(scroller, Axis::Y);
        let seen = back.max(on);
        // Once there's no more time, only what others make way for still has to be there.
        let mut enough = false;
        loop {
            let by = if enough { seen } else { more };
            let mut new: Vec<usize> = (0..n)
                .filter(|i| !self.kept.contains_key(i) && near(&down, *i, by))
                .collect();
            // Those in view before the ones around it.
            new.sort_by_key(|i| !near(&down, *i, seen));
            let (mut stale, was) = (false, enough);
            for i in new {
                enough = slow && !near(&down, i, seen) && !crate::slow::has_room();
                if enough {
                    clocks().slices.it();
                    self.list.late.set(true);
                    break;
                }
                stale |= self.tile(i, &across)
            }
            enough |= was;
            if stale {
                down = self.place_down(&across)
            } else if enough == was {
                break;
            }
        }
        let mut held = None;
        for i in self.kept.keys().copied().collect::<Vec<_>>() {
            if !near(&down, i, keep) && !also.contains(&i) && self.can_go(i, home, &mut held) {
                self.drop(i)
            }
        }
        self.list.into.set(Some(top(&down)));
        self.down = Some((across, known, down));
    }
    fn can_go(&self, i: usize, home: &Rc<El>, held: &mut Option<Vec<Rc<El>>>) -> bool {
        ((self.forget)() || !self.kept[&i].scope.touched())
            && !self.is_in_use(i, held.get_or_insert_with(|| holding(home)))
    }
    /// Whether one of these is in there: what has the focus or the pointer.
    fn is_in_use(&self, i: usize, held: &[Rc<El>]) -> bool {
        held.iter().any(|e| {
            self.kept[&i].kids.iter().any(|c| {
                let mut els = Vec::new();
                c.flatten(&mut els, &mut Vec::new());
                els.iter().any(|x| Rc::ptr_eq(x, e))
            })
        })
    }
    fn in_use(&self, home: &Rc<El>) -> Vec<usize> {
        let held = holding(home);
        let all = self.kept.keys().copied();
        all.filter(|i| !held.is_empty() && self.is_in_use(*i, &held)).collect()
    }
    /// Has rows that rest be there again.
    fn rise(&mut self, rows: &[usize]) {
        for i in rows {
            self.wake(*i);
            self.build(*i)
        }
    }
    /// What a row that's built takes up, with the gap that follows.
    fn size(&self, i: usize, gap: f64) -> f64 {
        if self.list.known.is_some() {
            return self.list.before(i + 1) - self.list.before(i);
        }
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        self.kept[&i].kids.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        let size = taken(&els, &skips, gap, self.list.axis);
        self.list.sizes.borrow_mut().set(i, size as f32);
        size
    }
    /// Has a row in the list and says what it takes up. If it's only wanted for later it's `None` once this frame has no more time for that.
    fn place(&mut self, i: usize, edge: Edge, gap: f64, whole: bool) -> Option<f64> {
        if let Some(r) = self.resting.get(&i) {
            if r.item.as_ref().is_none_or(Was::holds) && !self.list.also.peek().contains(&i) {
                return Some(self.list.before(i + 1) - self.list.before(i));
            }
            self.wake(i)
        }
        self.begin(i);
        let row = self.kept[&i].kids.clone();
        let was = self.list.now.replace(Some((edge, row)));
        let size = self.build_slowly(i, whole).then(|| self.size(i, gap));
        *self.list.now.borrow_mut() = was;
        // A new one rests as soon as it's known what it looks like, so that there's never more than one of those at a time. Side by side, how
        // wide each is hangs on all of them, so those have to wait.
        if size.is_some()
            && self.list.axis == Axis::Y
            && !clocks().read.get()
            && core::mem::take(&mut self.kept.get_mut(&i).unwrap().fresh)
            && !self.list.also.peek().contains(&i)
            && let Some(home) = self.list.home.upgrade()
            && !self.in_use(&home).iter().any(|u| u.abs_diff(i) <= 1)
        {
            untrack(|| self.lay_down(i, &home));
            // The list goes by it from here on, as by any that rests.
            if let Some(r) = self.resting.get(&i) {
                self.sources.iter().chain(&r.item).for_each(|s| {
                    s.holds();
                })
            }
        }
        size
    }

    /// Builds the rows around the view, outwards from the one it starts `past` the start of. That's the one thing that's certain: where
    /// the others are follows from that and from those in between, and not from how large any was thought to be.
    ///
    /// What can be seen before anyone looks at the rows again is there, however long that takes: first the way it's scrolling, then the
    /// other. Then come those further on, for as long as this frame has time if it's `slowly`. With `cut`, there may be less from there
    /// on than fits, and it shows the end of what there is, which is further up.
    fn outwards(
        &mut self,
        spot: (usize, f64),
        view: f64,
        [back, on]: [f64; 2],
        gap: f64,
        cut: bool,
        slowly: bool,
    ) -> (Range<usize>, (usize, f64)) {
        let at = spot.0;
        let scroller = scroll::around(&self.list.home, self.list.axis);
        let seen = scroller
            .as_ref()
            .map_or((0.0, 0.0), |s| scroll::slack(s, self.list.axis));
        let size = self.place(at, Edge::Start(spot.1), gap, true).unwrap();
        let past = scroller.and_then(|s| {
            scroll::settle(&s, &self.list, if at + 1 < self.n { size } else { f64::MAX }, |l| {
                self.kept.get(&at).is_some_and(|k| l.is_among(&k.kids))
            })
        });
        let past = past.unwrap_or(spot.1);
        let (mut from, mut to, mut up, mut down) = (at, at + 1, -past, size - past);
        let first = self.ahead || cut;
        for (nth, forward) in [first, !first, first, !first].into_iter().enumerate() {
            let by = match (nth < 2, forward) {
                (true, true) => seen.1,
                (true, false) => seen.0,
                (false, true) => on,
                (false, false) => back,
            };
            let short = if cut && to == self.n {
                (view - down).max(0.0)
            } else {
                0.0
            };
            while if forward {
                to < self.n && down < view + by
            } else {
                from > 0 && up + short > -by
            } {
                let (i, edge) = if forward {
                    (to, Edge::Start(-down))
                } else {
                    (from - 1, Edge::End(gap - up))
                };
                let whole = nth < 2 || !slowly;
                let Some(size) = (whole || self.has(i) || crate::slow::has_room())
                    .then(|| self.place(i, edge, gap, whole))
                    .flatten()
                else {
                    clocks().slices.it();
                    self.list.late.set(true);
                    return (from..to, (at, past));
                };
                if forward {
                    down += size;
                    to += 1
                } else {
                    up -= size;
                    from -= 1
                }
            }
        }
        (from..to, (at, past))
    }
    /// The same for a list that's new, which nothing holds on to yet. What's certain is where its start or its end is.
    fn first_rows(&mut self, edge: Edge, view: f64, more: [f64; 2], gap: f64) -> (Range<usize>, (usize, f64)) {
        let last = self.n - 1;
        let from = |s: &mut Self, spot| s.outwards(spot, view, more, gap, false, false);
        let y = match edge {
            Edge::End(y) => {
                let size = self.place(last, Edge::End(y), gap, true).unwrap();
                return from(self, (last, y + size - gap));
            }
            Edge::Start(y) if y <= 0.0 => return from(self, (0, y)),
            Edge::Start(y) => y,
        };
        if self.list.known.is_none() && self.list.sizes.borrow().count == 0 {
            self.place(0, Edge::Start(y), gap, true);
        }
        // Which rows are in view hangs on how large those before them are thought to be, and that's known better with each that's built.
        loop {
            let i = self.list.find(y, self.n);
            let (rows, spot) = from(self, (i, y - self.list.before(i)));
            let (start, end) = (self.list.before(rows.start), self.list.before(rows.end));
            if (rows.start == 0 || start <= y + 0.0025) && (rows.end == self.n || end >= y + view - 0.0025) {
                return (rows, spot);
            }
        }
    }

    /// Goes along with a new set of items: rows go with their keys, and so does the one the scroller holds on to.
    fn follow(&mut self, moves: Moves) {
        let Moves { new, head, tail, to } = moves;
        let old = core::mem::replace(&mut self.n, new);
        let was = head..old - tail;
        if new != old || new > head + tail + to.len() {
            self.list.fresh.set(writes())
        }
        let shift = |i: usize| {
            if i < head {
                Some(i)
            } else if i >= was.end {
                Some(i + new - old)
            } else {
                to.get(&i).copied()
            }
        };
        // A row that's gone leaves its place to the next that isn't, which stays where it was.
        let gap = self.list.home.upgrade().map_or(0.0, |h| h.gap() as f64);
        if let Some(s) = scroll::around(&self.list.home, self.list.axis) {
            let cells = self.down.as_ref().map(|d| &d.2.cells);
            let before = |i: usize| {
                if let Some(c) = cells {
                    c[i].at as f64
                } else {
                    self.known
                        .as_ref()
                        .map_or_else(|| self.list.sizes.borrow().before(i), |k| k.before(i, gap))
                }
            };
            scroll::repin(&s, &self.list, |i| {
                let next = (i..old)
                    .find_map(|j| Some((j, shift(j)?)))
                    .or_else(|| (0..i).rev().find_map(|j| Some((j, shift(j)?))));
                next.map_or((0, 0.0), |(j, to)| {
                    (to, if j == i { 0.0 } else { before(j) - before(i) })
                })
            })
        }
        (self.middle, self.stayed) = (head..new - tail, to.values().copied().collect());
        self.known = self.list.known.map(Signal::it);
        if self.list.known.is_none() {
            let sizes = &mut *self.list.sizes.borrow_mut();
            let mut middle = alloc::vec![f32::NAN; new - tail - head];
            for (from, i) in &to {
                middle[i - head] = sizes.all[*from]
            }
            let mut all = core::mem::take(&mut sizes.all);
            all.splice(was.clone(), middle);
            *sizes = Sizes::new(all);
        }
        for (i, k) in core::mem::take(&mut self.kept) {
            if let Some(i) = shift(i).filter(|i| self.items.keep(*i, &k)) {
                self.kept.insert(i, k);
            } else {
                k.end()
            }
        }
        if let Some(t) = &self.list.tiles {
            let els = |(i, k): (&usize, &Kept)| {
                k.kids
                    .iter()
                    .filter_map(|c| {
                        if let Child::El(e) = c {
                            e.in_flow().then_some(e.id)
                        } else {
                            None
                        }
                    })
                    .map(|id| (id, *i))
                    .collect::<Vec<_>>()
            };
            *t.rows.borrow_mut() = self.kept.iter().flat_map(els).collect();
        }
        for (i, r) in core::mem::take(&mut self.resting) {
            match shift(i) {
                Some(to) if self.items.is_same(i, to) => drop(self.resting.insert(to, r)),
                _ => {}
            }
        }
        self.down = None;
        self.moved = true;
    }

    fn solve(&mut self, was: Option<&Built>, across: Option<Rc<Across>>) -> Option<Built> {
        self.solved = was.is_some();
        let late = self.list.late.replace(false);
        self.list.into.set(None);
        let had = was.map_or(0, |w| w.n);
        self.turn();
        // What all of them go by has changed, so they all have to be made again.
        if !self.sources.iter().fold(true, |all, s| s.holds() && all) || self.resting.is_empty() {
            for i in self.resting.keys().copied().collect::<Vec<_>>() {
                self.wake(i)
            }
            self.sources.clear()
        }
        let n = self.n;
        let home = self.list.home.upgrade()?;
        let (a, gap) = (self.list.axis, home.gap() as f64);
        if let Some(s) = scroll::around(&self.list.home, a) {
            scroll::enlist(&s, &self.list)
        }
        let window = self
            .list
            .window()
            .map(|s| (s.view(a) as f64, s))
            .filter(|w| w.0.is_finite());
        if n > 0
            && let Some(across) = across
            && let Some(s) = self.list.window()
        {
            let spot = scroll::pinned(&s, a, &self.list).unwrap_or((0, 0.0));
            // Only scrolling may leave some for later, not what changes in the list.
            let moved = core::mem::replace(&mut self.spot, spot) != spot;
            let view = s.view(a) as f64;
            let cut = n < had || core::mem::replace(&mut self.view, view) < view;
            self.solve_tiles(across, &home, &s, view, was.is_none() || !moved && !late, cut)
        } else if self.list.tiles.is_some() {
            self.down = None;
            for i in 0..n {
                self.build(i)
            }
        } else if n > 0
            && let Some((view, scroller)) = window
        {
            let (more, keep) = around(&scroller, a, view);
            let far = |list: &Rows, i: usize, zero: f64| {
                list.before(i) - zero > view + keep[1] || list.before(i + 1) - zero < -keep[0]
            };
            let mut held = None;
            let taken = scroll::about(&scroller, a);
            let same = core::mem::replace(&mut self.taken, taken) == taken && was.is_some();
            // Nothing holds on to a list that starts below the view, or that's in a row that isn't there yet. Then it goes by where that's
            // to be. It mustn't be built again for that, as it's asked for while the rows around it are.
            let pin = scroll::pinned(&scroller, a, &self.list).or(same.then_some(self.spot));
            let edge = || Edge::of(&Sought::Rows(&self.list), &home, &scroller, a);
            let edge = if pin.is_none() { untrack(edge) } else { None };
            let pin = pin
                .or(edge.is_none().then_some((0, 0.0)))
                .map(|(at, past)| (at.min(n - 1), past));
            // The row it's built around, which stays, and where the view starts.
            let (first, top) = match (pin, edge) {
                (Some((at, past)), _) => (at, self.list.before(at) + past),
                (None, Some(Edge::End(y))) => (n - 1, self.list.before(n) + y - gap),
                (None, Some(Edge::Start(y))) => (self.list.find(y.max(0.0), n), y),
                (None, None) => unreachable!(),
            };
            // What's far off goes first, so that there are never the old rows and the new ones at once.
            for i in self.kept.keys().copied().collect::<Vec<_>>() {
                if i != first && far(&self.list, i, top) && self.can_go(i, &home, &mut held) {
                    self.drop(i)
                }
            }
            for i in self.resting.keys().copied().collect::<Vec<_>>() {
                if far(&self.list, i, top) {
                    self.wake(i)
                }
            }
            let (rows, (at, past)) = if let Some((at, past)) = pin {
                if top != self.top {
                    self.ahead = top > self.top
                }
                let moved = self.spot != (at, past);
                // Otherwise it's where it was scrolled to, and whatever else is in the view is something below the list.
                let cut = n < had || view > self.view || self.cut && !moved;
                self.cut = cut;
                let slowly = was.is_some() && (moved || late) && scroll::can_be_late(&scroller) && !home.is_deferred();
                self.spot = (at, past);
                self.outwards((at, past), view, more, gap, cut, slowly)
            } else {
                let first = self.first_rows(edge.unwrap(), view, more, gap);
                self.spot = first.1;
                first
            };
            let start = self.list.before(at) + past;
            (self.view, self.top) = (view, start);
            let also = (*self.list.also.it()).clone();
            for i in also.start..also.end.min(n) {
                self.place(i, Edge::Start(start - self.list.before(i)), gap, true);
            }
            let others: Vec<usize> = self
                .kept
                .keys()
                .copied()
                .filter(|i| !rows.contains(i) && !also.contains(i))
                .collect();
            for i in others {
                if far(&self.list, i, start) && self.can_go(i, &home, &mut held) {
                    self.drop(i)
                } else if self.has(i) {
                    self.place(i, Edge::Start(start - self.list.before(i)), gap, true);
                }
            }
            self.list.into.set(Some(self.list.before(at) + past))
        } else {
            for i in 0..n {
                self.build(i)
            }
        }

        self.woken.clear();
        let mut gaps = Vec::with_capacity(self.kept.len() + 1);
        let mut next = 0;
        (self.middle, self.stayed) = (0..0, BTreeSet::new());
        let down = self.down.as_ref().map(|d| d.2.clone());
        let between = |from: usize, to: usize| {
            if from == to || self.list.tiles.is_some() {
                0.0
            } else {
                self.list.before(to) - self.list.before(from)
            }
        };
        let there = || self.kept.iter().filter(|k| !k.1.coming);
        for (i, _) in there() {
            gaps.push(between(next, *i));
            next = i + 1
        }
        gaps.push(between(next, n));
        if !core::mem::take(&mut self.moved)
            && was.is_some_and(|w| {
                w.gaps == gaps
                    && match (&w.down, &down) {
                        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                        (a, b) => a.is_none() && b.is_none(),
                    }
            })
        {
            return None;
        }
        Some(Built {
            n,
            rows: there().map(|(i, k)| (*i, k.kids.clone())).collect(),
            gaps,
            down,
            rests: self
                .resting
                .iter()
                .map(|(i, r)| {
                    (
                        *i,
                        r.rest((self.list.before(i + 1) - self.list.before(*i) - gap) as f32),
                    )
                })
                .collect(),
            names: if self.enlisted {
                there().map(|k| k.1.row).collect()
            } else {
                Vec::new()
            },
        })
    }
}

impl Rests for RefCell<Own> {
    fn tell(&self) {
        self.borrow().kept.values().for_each(|k| k.told.set(true))
    }
    fn rouse(&self, row: Option<u32>) -> bool {
        let Ok(mut own) = self.try_borrow_mut() else {
            return false;
        };
        let all = own.resting.iter().filter(|(_, r)| row.is_none_or(|n| n == r.row));
        let rows: Vec<_> = all.map(|r| *r.0).collect();
        own.rise(&rows);
        let rested = own.list.rested;
        drop(own);
        if !rows.is_empty() {
            quietly(|| rested.sync(*rested.peek() + 1))
        }
        !rows.is_empty()
    }
    fn ready(&self) -> bool {
        let Ok(mut own) = self.try_borrow_mut() else {
            return false;
        };
        let Some(home) = own
            .list
            .home
            .upgrade()
            .filter(|_| !own.resting.is_empty() && own.list.scope.is_live())
        else {
            return false;
        };
        let near = own.in_use(&home).into_iter().flat_map(|i| [i + 1, i.wrapping_sub(1)]);
        let Some(i) = near.into_iter().find(|i| own.resting.contains_key(i)) else {
            return false;
        };
        own.rise(&[i]);
        let rested = own.list.rested;
        drop(own);
        quietly(|| rested.sync(*rested.peek() + 1));
        true
    }
    fn rest(&self, shown: &paint::Frame) -> bool {
        let Ok(list) = self.try_borrow().map(|o| o.list.clone()) else {
            return false;
        };
        let home = list
            .home
            .upgrade()
            .filter(|_| list.scope.is_live() && list.tiles.is_none());
        // Only once the rows are what they'd be if they were asked for, as that takes all of this.
        let Some(home) = home.filter(|_| list.window().is_some() && !list.built.get().unwrap().is_stale()) else {
            return false;
        };
        home.positions();
        let mut own = self.borrow_mut();
        let used = own.in_use(&home);
        let mut any = false;
        for i in own.kept.keys().copied().collect::<Vec<_>>() {
            any |= !used.iter().any(|u| u.abs_diff(i) <= 1) && own.lay_down(i, &home)
        }
        any |= own.let_go(home.gap() as f64, shown);
        if any {
            let rested = own.list.rested;
            drop(own);
            quietly(|| rested.sync(*rested.peek() + 1))
        }
        any
    }
}
/// Has all rows that rest be there again. Whether there were any.
pub(crate) fn rouse(clocks: &Clocks) -> bool {
    let all: Vec<_> = clocks.atomic.borrow().iter().filter_map(Weak::upgrade).collect();
    untrack(|| all.iter().filter(|l| l.rouse(None)).count() > 0)
}
/// How long nothing has to happen for that, in milliseconds.
pub(crate) const QUIET: f64 = 300.0;
/// Gets a row ready that's likely to be next. Whether there was one.
pub(crate) fn tell(clocks: &Clocks) {
    clocks
        .atomic
        .borrow()
        .iter()
        .filter_map(Weak::upgrade)
        .for_each(|l| l.tell())
}
pub(crate) fn ready(clocks: &Clocks) -> bool {
    let all: Vec<_> = clocks.atomic.borrow().iter().filter_map(Weak::upgrade).collect();
    untrack(|| all.iter().any(|l| l.ready()))
}
/// Has all rows rest that can, now that a frame shows what they look like.
pub(crate) fn rest(clocks: &Clocks, shown: &paint::Frame) {
    let all = core::mem::take(&mut *clocks.atomic.borrow_mut());
    let there: Vec<_> = all.into_iter().filter(|l| l.strong_count() > 0).collect();
    untrack(|| {
        for l in there.iter().filter_map(Weak::upgrade) {
            l.rest(shown);
        }
    });
    trim();
    clocks.atomic.borrow_mut().extend(there)
}

/// The children of `home` that have the focus, a finger or the pointer somewhere in them.
fn holding(home: &Rc<El>) -> Vec<Rc<El>> {
    let up = |e: &Rc<El>| {
        core::iter::successors(Some(e.clone()), |e| e.parent.upgrade())
            .find(|e| e.parent.upgrade().is_some_and(|p| Rc::ptr_eq(&p, home)))
    };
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
            for (i, k) in new.iter().enumerate() {
                if let Some(at) = old.iter().position(|o| o == k) {
                    want.entry(at).or_insert(i);
                }
            }
            assert_eq!(got, want, "{n}");
        }
    }
}
