//! The rows of a `for`. In a scroller only those near the view are built; the rest are remembered as a size.
//!
//! `Source` is the items, their keys and any size the loop sets. It knows nothing of elements, so loops that
//! say the same thing share one. `Rows` is what one loop has built of it, as a node: it starts at the row the
//! scroller holds on to and goes outwards, asking each row how big it is, until the view and as much again
//! either side are full. A row that was built stays until it's further away than that, and the app hasn't
//! written to anything in it.
//!
//! Once a frame has been handed over, `make_ready` makes the rows that may be next. Those aren't in the list: nothing that shows knows of
//! them, so every frame is what it'd be without, as long as rows are made from signals and the library's own. One that then takes such a
//! row finds the work done. A row that can't be made without anyone noticing is left for the frame that needs it: see `Scope::is_spoilt`.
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
//! oi_ui::ui! { A() = <v>for i in 0..9 eager overhang=40 { <v /> }</> }
//! ```
//! ```compile_fail
//! oi_ui::ui! { A() = <v onNearEnd={|| ()} /> }
//! ```
//! ```
//! use oi_ui::prelude::*;
//! ui! { A() = <v scroll onNearEnd={|| ()}>for i in 0..9 key=i h=8 overhang=20 forget { <v label="{i}" /> }</> }
//! ```
use crate::window::Live;
use crate::{
    animate::clocks,
    element::*,
    grid::{Arrange, Ask as To, Cell as Tile, Kid, Room},
    layout::{Axis, Skip, ends, units},
    list::{Each, Row},
    reactive::*,
    scroll,
};
use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet, VecDeque},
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
    /** Puts a row that was written to back in what it came from. */
    back: Option<Signal<Back<T>>>,
}
/// Whether rows have a key of their own, and what puts one back if there's a place for it.
type Back<T> = (bool, Rc<dyn Fn(usize, T) -> bool>);
impl<T, K> Clone for Source<T, K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, K> Copy for Source<T, K> {}
struct Items<T: 'static, K> {
    rows: Vec<Row<T>>,
    keys: Vec<K>,
    /** The places in order of their keys, once one is looked for. */
    sorted: OnceCell<Vec<usize>>,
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
        Some(Items {
            rows,
            keys,
            sorted: OnceCell::new(),
        })
    });
    Source {
        items,
        set: None,
        back: None,
    }
}

impl<T: Clone + PartialEq + 'static, K: Ord + Clone + 'static> Source<T, K> {
    /// For a `mut` row of something with a place of its own: how one that's written to goes back in there.
    pub fn back(mut self, keyed: bool, put: impl Fn(usize, T) -> bool + 'static) -> Self {
        self.back = Some(Signal::new((keyed, Rc::new(put))));
        self
    }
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
            ..self
        }
    }

    /// The loop itself. `eager` builds every row, and `forget` lets rows go whatever was written in them.
    /// `overhang` is how far something may hang out of a row, before or after it. Which rows to build goes by how much room they take, as
    /// that's all there is to go by until one is built. So what hangs into view from one that isn't would be missing, and nothing could tell.
    /// A key put in `reveal` is scrolled to, and taken out again.
    pub fn each(
        self,
        eager: impl Fn() -> bool + 'static,
        forget: impl Fn() -> bool + 'static,
        overhang: impl Fn() -> Len + 'static,
        reveal: Option<Signal<Option<K>>>,
        build: impl Fn(Signal<T>) + 'static,
    ) {
        let (home, place) = (
            Scope::current().expect("elements are only made inside a component"),
            place(),
        );
        let parent = place
            .parent
            .upgrade()
            .expect("oi-ui: a `for` needs an element around it");
        let axis = parent.along();
        let (eager, forget) = (Box::new(eager), Box::new(forget));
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
            overhang: Box::new(overhang),
            built: OnceCell::new(),
            sizes: RefCell::default(),
            known: set.map(|s| s.known),
            also: Signal::new(0..0),
            tried: Cell::new(0),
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
                sorted: OnceCell::new(),
            }),
        });
        let own = Rc::new_cyclic(|me: &Weak<RefCell<Own>>| {
            RefCell::new(Own {
                me: me.clone(),
                stays: {
                    let me = me.clone();
                    Rc::new(move || {
                        me.upgrade()
                            .is_none_or(|o| o.try_borrow().is_ok_and(|o| o.items.is_current()))
                    })
                },
                list: list.clone(),
                home,
                place: Place { set: None, ..place },
                items,
                n: 0,
                kept: BTreeMap::new(),
                moved: true,
                forget,
                known: None,
                solved: false,
                last: Last::default(),
                early: false,
                broke: false,
                in_line: false,
                next: None,
                over: Vec::new(),
            })
        });
        if let Some(t) = &list.tiles {
            let (own, all) = (own.clone(), Rc::downgrade(&list));
            // Which item is in which row is settled before any of them is built, as their widths go by it.
            let _ = t.turn.set(Signal::memo("turn", move |was: Option<&(u32, usize)>| {
                held(&own, |o| {
                    (o.turn() || was.is_none()).then(|| (was.map_or(0, |w| w.0 + 1), o.n))
                })
            }));
            let _ = t.across.set(
                Signal::memo("across", move |_| {
                    Some(all.upgrade().and_then(|l| l.place_across()).map(Rc::new))
                })
                .rescaled(),
            );
        }
        let all = list.clone();
        let built = Signal::memo("rows", move |was| {
            let across = all.tiles.as_ref().and_then(|t| {
                t.turn.get().expect("a list has one from the start").it();
                all.across()
            });
            held(&own, |o| o.solve(was, across))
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

/// Whether memory is short, so that there can't be a whole screen of rows on either side.
fn is_short() -> bool {
    Live::ahead() < 1.0
}
/// How far past the view, and past what else there is to be, rows are made ready, and how much further than the view they're kept. A screen more on every side when it
/// scrolls both ways would be nine of them, so then it's half of one.
fn spare(view: f64, both: bool) -> (f64, f64) {
    let ahead = Live::ahead() as f64;
    let (ready, keep) = if both {
        (ahead.min(0.5), 0.5)
    } else {
        // Keeping more than that saves work for whoever goes back, where there's memory for it.
        (ahead, if is_short() { ahead } else { ahead * 2.0 })
    };
    (view * ready, (view * keep).max(REACH))
}
/// How far a shadow reaches.
const REACH: f64 = 4.0;
/// The same for a scroller where it took hold: how much to build back and on from there. That goes by the stretch it's in and not by where in
/// that it is, so which rows are built, and how large others are thought to be, doesn't depend on when anyone looked. What hangs out of rows
/// by up to `overhang` is in view before they are.
fn around(scroller: &Rc<El>, a: Axis, view: f64, overhang: f64) -> ([f64; 2], [f64; 2]) {
    let both = scroller.scrolls(a.other());
    let ((ready, keep), (back, on)) = (spare(view, both), scroll::slack(scroller, a));
    // A little is always there, and the rest is for in between frames, unless a screen reader is to know of it.
    let past = if both {
        REACH
    } else if *clocks().read.it() {
        ready.max(REACH)
    } else {
        (ready / 4.0).clamp(REACH, crate::paint::SLACK)
    }
    .max(overhang)
        + scroll::margin(scroller, a);
    let more = [back + past, on + past];
    // What's built from the next stretch is kept in this one, or going back and forth between them would make it again each time.
    (
        more,
        more.map(|m| (m + back + on).max(keep + overhang + scroll::margin(scroller, a))),
    )
}

/// How far a scroller can go along `a`, back and on, before its view starts among rows that haven't been built. When it goes both
/// ways that's half a screen going back, as every row on the way would be a lot of them.
pub(crate) fn built(scroller: &Rc<El>, a: Axis) -> (f64, f64) {
    let view = scroller.view(a) as f64;
    let ([back, on], _) = around(scroller, a, view, 0.0);
    let least = if scroller.scrolls(a.other()) { view / 2.0 } else { 0.0 };
    (back.max(least), view + on)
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
    overhang: Box<dyn Fn() -> Len>,
    built: OnceCell<Signal<Built>>,
    sizes: RefCell<Sizes>,
    known: Option<Signal<Known>>,
    /// Rows wanted for some other reason than being in view.
    also: Signal<Range<usize>>,
    /// When there last were rows that hadn't been there, or fewer.
    pub(crate) fresh: Cell<u64>,
    /// How many of those Tab has gone through without finding anything.
    pub(crate) tried: Cell<usize>,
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
        self.built.get().expect("a list has it from the start").it()
    }
    /// Whether it's still in the scroller `of`. A list in a row goes when the list around it drops the row.
    pub(crate) fn is_in(&self, of: &Rc<El>) -> bool {
        self.scope.is_live() && self.home.upgrade().is_some_and(|h| scroll::is_in(&h, of)) && self.scope.is_live()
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
        for ((i, kids), gap) in built.rows.iter().zip(&built.gaps) {
            skips.extend(skip(next..*i, *gap, out.len()));
            next = i + 1;
            // Rows can hold loops of their own, whose rows go right here too.
            kids.iter().for_each(|c| c.flatten(out, skips));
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
    /// Where the first row about is while none are built, as after a long way in one go. What the scroller holds on to is the row, so being
    /// a little off moves nothing once it's there.
    fn guessed(&self, built: &Built, of: &Rc<El>) -> Option<(usize, f64)> {
        (built.rows.is_empty() && built.n > 0).then_some((0, self.origin(of)?))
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
            // There's a limit in case of rows that are never the same size twice.
            let mut tries = 0..16;
            while scroll::reveal(e) && tries.next().is_some() {}
        }
        self.want(0..0)
    }
}

struct Kept {
    scope: Scope,
    kids: Vec<Child>,
    /** The signal that says what the item is. */
    item: Id,
    owned: bool,
    /** Whether it was only made ready, and isn't in the list. */
    coming: bool,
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
    fn many(&self) -> usize;
    fn share_a_key(&self, i: usize, j: usize) -> bool;
    /// Whether what the items are is what it was when they were last taken up.
    fn is_current(&self) -> bool;
    fn make(&self, i: usize, home: &Scope, place: Place, ahead: bool) -> Kept;
    /// Brings a row up to date with item `i`. False if it can't be.
    fn keep(&self, i: usize, row: &Kept) -> bool;
}
struct Loop<T: 'static, K: 'static, B> {
    source: Source<T, K>,
    build: B,
    seen: Rc<Items<T, K>>,
}
impl<T: Clone + PartialEq + 'static, K: Ord + Clone + 'static, B: Fn(Signal<T>) + 'static> Ask for Loop<T, K, B> {
    fn many(&self) -> usize {
        self.seen.keys.len()
    }
    fn next(&mut self) -> Option<Moves> {
        let items = self.source.items.it();
        if Rc::ptr_eq(&self.seen, &items) {
            return None;
        }
        let old = core::mem::replace(&mut self.seen, items);
        let (old, new) = (&old.keys, &self.seen.keys);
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
    fn make(&self, i: usize, home: &Scope, mut place: Place, ahead: bool) -> Kept {
        let scope = home.run(|| Scope::row(ahead));
        let (item, owned) = match &self.seen.rows[i] {
            Row::Item(s) => {
                scope.shows(*s);
                (*s, false)
            }
            Row::Value(v) => (scope.run(|| self.row(i, v)), true),
        };
        place.set = self
            .source
            .set
            .map(|s| (s.axis, s.of.peek()))
            .map(|(a, of)| (a, Val::of(move || of(&item.it()))));
        let build = || scope.run(|| collect(place, || (self.build)(item)));
        // One that can't be made ahead is made when it's needed, and found out then.
        let kids = if ahead {
            crate::fail::guard(build).unwrap_or_else(|_| {
                scope.spoil();
                Vec::new()
            })
        } else {
            build()
        };
        Kept {
            scope,
            kids,
            item: item.id,
            owned,
            coming: true,
        }
    }
    fn keep(&self, i: usize, row: &Kept) -> bool {
        match &self.seen.rows[i] {
            Row::Item(s) => !row.owned && s.id == row.item,
            Row::Value(v) => {
                if row.owned {
                    Signal::from_id(row.item).follow(v.clone())
                }
                row.owned
            }
        }
    }
}
impl<T: Clone + PartialEq + 'static, K: Ord + Clone + 'static, B> Loop<T, K, B> {
    /// The signal of a row that isn't one by itself. What's written to it goes back in what it came from. By then that may have changed in
    /// the same callback: with a `key=` the row is still found in there, and otherwise it's only known by its place.
    fn row(&self, i: usize, v: &T) -> Signal<T> {
        let Some(back) = self.source.back else {
            return Signal::new(v.clone());
        };
        let (keyed, put) = (*back.peek()).clone();
        let (items, v) = (self.source.items, v.clone());
        // Its key, and where it was the last time.
        let id = Rc::new((RefCell::new(self.seen.keys[i].clone()), Cell::new(i)));
        let is = id.clone();
        let find = move |items: &Items<T, K>| {
            let at = items.find(&is.0.borrow(), is.1.get())?;
            is.1.set(at);
            items.value(at).map(|v| (at, v.clone()))
        };
        let row = if keyed {
            let find = find.clone();
            // What's gone stays what it was.
            Signal::memo("row", move |was: Option<&T>| {
                let now = find(&items.it()).map(|f| f.1);
                now.or_else(|| was.is_none().then(|| v.clone()))
            })
        } else {
            Signal::new(v)
        };
        row.written(move |v| {
            let before = items.peek();
            let Some((i, now)) = find(&before) else { return };
            if !keyed && now != *row.peek() {
                return warn(MOVED.into());
            }
            if !put(i, v.clone()) {
                return row.follow(v.clone());
            }
            let items = items.peek();
            if !keyed {
                // Only its place is known, and by now that may be another one's, which the next write finds out. What the loop goes
                // through brings this up to date once it has changed. If it hasn't, it didn't take what was written.
                return row.follow(if Rc::ptr_eq(&before, &items) { now } else { v.clone() });
            }
            // It may just have been given another key, or been moved or taken out by that.
            if find(&items).is_none()
                && let Some(at) = core::iter::once(i)
                    .chain(0..items.rows.len())
                    .find(|i| *i < items.rows.len() && items.value(*i) == Some(v))
            {
                id.0.replace(items.keys[at].clone());
                id.1.set(at)
            }
        })
    }
}
impl<T, K> Items<T, K> {
    fn value(&self, i: usize) -> Option<&T> {
        match &self.rows[i] {
            Row::Value(v) => Some(v),
            Row::Item(_) => None,
        }
    }
    /// Where the one with this key is, which is probably where it was.
    fn find(&self, key: &K, was: usize) -> Option<usize>
    where
        K: Ord,
    {
        let is = |i: &usize| self.keys.get(*i).is_some_and(|k| k.cmp(key) == Ordering::Equal);
        Some(was).filter(is).or_else(|| {
            let all = self
                .sorted
                .get_or_init(|| sorted((0..self.keys.len()).collect(), &|a, b| self.keys[a].cmp(&self.keys[b])));
            let at = all.partition_point(|i| self.keys[*i].cmp(key) == Ordering::Less);
            all.get(at).copied().filter(is)
        })
    }
}
const MOVED: &str = "a row of a `for` was written to after what it goes through had changed, so it may be another one by now and that write is lost. Give the loop a `key=`, by which it's found again.";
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
/// What a list has found out so far, which how large it takes rows to be hangs on.
#[derive(Default)]
struct Last {
    /// Those in the middle weren't there until now, but for some that stayed.
    middle: Range<usize>,
    stayed: BTreeSet<usize>,
    /// In a grid: where rows are, what with, and how tall one that was never built is thought to be. That stays as it is, or those in view could move.
    down: Option<Placed>,
    guess: f32,
    /// The row it was built around, where the view was, and whether that was on the way back.
    spot: (usize, f64),
    /** Where the scroller had taken hold by then. */
    taken: f64,
    top: f64,
    /// How much of it the view took in.
    view: f64,
    back: bool,
    /// The rows around the view, without gaps.
    there: Range<usize>,
}
/// What only the loop itself needs.
pub(crate) struct Own {
    me: Weak<RefCell<Own>>,
    /// Given to each row: whether they're all sure to stay.
    stays: Rc<dyn Fn() -> bool>,
    list: Rc<Rows>,
    home: Scope,
    place: Place,
    items: Box<dyn Ask>,
    /** How many rows there are. */
    n: usize,
    kept: BTreeMap<usize, Kept>,
    /** Whether that's other rows than last time. */
    moved: bool,
    forget: Box<dyn Fn() -> bool>,
    /** As it was last time. */
    known: Option<Rc<Known>>,
    /// Whether there have been rows before.
    solved: bool,
    last: Last,
    /// Whether it was left halfway, so nothing in here can be counted on.
    broke: bool,
    /// Whether it's in a row that was only made ready.
    early: bool,
    /// Whether it waits for its turn to make rows ready, and which are left. What those are is worked out when it's first its turn.
    in_line: bool,
    next: Option<VecDeque<usize>>,
    /// Rows that were made ready for nothing. No frame is held up by letting go of them.
    over: Vec<Kept>,
}

/// Has `f` do something with a list. If that breaks, all of the list is made again should it still be needed, as nobody knows how far it got.
fn held<R>(own: &RefCell<Own>, f: impl FnOnce(&mut Own) -> R) -> R {
    let mut o = own.borrow_mut();
    if core::mem::replace(&mut o.broke, true) {
        o.start_over()
    }
    let done = crate::fail::guard(|| f(&mut o));
    o.broke = done.is_err();
    drop(o);
    done.unwrap_or_else(|e| e.throw())
}

impl Own {
    fn start_over(&mut self) {
        for (_, k) in core::mem::take(&mut self.kept) {
            k.end()
        }
        self.n = self.items.many();
        *self.list.now.borrow_mut() = None;
        *self.list.sizes.borrow_mut() = Sizes::new(alloc::vec![f32::NAN; self.n]);
        (self.moved, self.next, self.last) = (true, None, Last::default())
    }
    /// Works out something that goes by what's inside of rows. What breaks in there and has a `failed` in the row is that row's. The list
    /// goes on, and has the row be as large as what shows instead.
    fn of_rows<R>(&self, f: impl Fn() -> R) -> R {
        loop {
            match crate::fail::guard(&f) {
                Ok(r) => return r,
                Err(e) => e.settle_in(self.home),
            }
        }
    }
    /// Has a row in the list, whatever it takes.
    fn build(&mut self, i: usize) {
        // One that was made ready is as good as new, or it isn't used.
        if self
            .kept
            .get(&i)
            .is_some_and(|k| k.coming && (!k.scope.is_good() || clocks().meddles.get()))
        {
            self.drop(i)
        }
        self.make(i, false);
        let row = self.kept.get_mut(&i).expect("it was just made, if it was not kept");
        if !core::mem::take(&mut row.coming) {
            return;
        }
        row.scope.used();
        self.moved = true;
        // One that only scrolls into view isn't something that arrives.
        if self.solved && (!self.last.middle.contains(&i) || self.last.stayed.contains(&i)) {
            for c in &row.kids {
                if let Child::El(e) = c {
                    e.quiet.set(true)
                }
            }
        }
        if let Some(t) = &self.list.tiles {
            // Anything that can change which element it is could be more of them.
            let is_odd = Self::cell(&row.kids).is_none_or(|e| {
                let s = &e.style;
                s.col().is_some() || s.row().is_some() || s.col_span().is_some() || s.row_span().is_some()
            });
            if is_odd {
                t.odd.set(true)
            }
        }
    }
    fn has(&self, i: usize) -> bool {
        self.kept.get(&i).is_some_and(|k| !k.coming)
    }
    /// The one element of a row that takes a cell of a grid. What isn't in the flow takes none.
    fn cell(kids: &[Child]) -> Option<&Rc<El>> {
        let mut cells = kids.iter().filter(|c| !matches!(c, Child::El(e) if !e.in_flow()));
        match (cells.next(), cells.next()) {
            (Some(Child::El(e)), None) => Some(e),
            _ => None,
        }
    }
    /// Makes a row, which doesn't put it in the list yet. Whether there was none.
    fn make(&mut self, i: usize, ahead: bool) -> bool {
        let is_new = !self.kept.contains_key(&i);
        if is_new {
            // Only looked for among a screenful or so, or it would be most of the work.
            if self.kept.len() < 200 && self.kept.keys().any(|j| self.items.share_a_key(i, *j)) {
                warn("two rows of a `for` share a key, so either may end up with the other's state".into())
            }
            let row = self.items.make(i, &self.home, self.place.clone(), ahead);
            row.scope.stays(self.stays.clone());
            if let Some(t) = &self.list.tiles
                && let Some(e) = Self::cell(&row.kids)
            {
                t.rows.borrow_mut().insert(e.id, i);
            }
            self.kept.insert(i, row);
        }
        is_new
    }
    /// Rows that aren't in the list but may be soon, the nearest first, and first those the way it's scrolling. How large they are is only
    /// guessed, as nothing hangs on it.
    fn next_ones(&self) -> VecDeque<usize> {
        let Some(scroller) = self.list.window() else {
            return VecDeque::new();
        };
        let by = self.reach(&scroller);
        let (from, to) = (self.last.top - by, self.last.top + self.last.view + by);
        if let Some((_, _, down)) = &self.last.down {
            let far = |i: &usize| {
                let (at, size) = (down.cells[*i].at as f64, down.cells[*i].size as f64);
                (at - self.last.top - self.last.view).max(self.last.top - at - size)
            };
            let mut all: Vec<_> = (0..self.n).filter(|i| !self.has(*i) && far(i) < by).collect();
            all.sort_by(|i, j| far(i).total_cmp(&far(j)));
            return all.into();
        }
        let on = (self.last.there.end..self.n).take_while(|i| self.list.before(*i) < to);
        let back = (0..self.last.there.start)
            .rev()
            .take_while(|i| self.list.before(i + 1) > from);
        let (first, then): (Vec<_>, Vec<_>) = if self.last.back {
            (back.collect(), on.collect())
        } else {
            (on.collect(), back.collect())
        };
        // With both ways that's a lot, of which most would be for nothing. Nor is there always the memory.
        let then = if scroller.scrolls(self.list.axis.other()) || is_short() {
            Vec::new()
        } else {
            then
        };
        first.into_iter().chain(then).filter(|i| !self.has(*i)).collect()
    }
    /// Goes on making those, for as long as there's time. Whether that's all of them.
    fn make_ready(&mut self) -> bool {
        // What it goes by has changed, so the next frame looks again first.
        if !self.list.scope.is_live() || self.list.built.get().is_none_or(|b| b.is_stale()) {
            return true;
        }
        while let Some(row) = self.over.pop() {
            row.end();
            if !crate::slow::has_time() {
                return false;
            }
        }
        let mut goes_on = self.next.is_some();
        if !crate::slow::has_memory() {
            // What there is stays for the next frame. If there's still too little after that, it goes.
            if !goes_on {
                for i in self.kept.keys().copied().filter(|i| !self.has(*i)).collect::<Vec<_>>() {
                    self.drop(i)
                }
                self.over.drain(..).for_each(Kept::end)
            }
            self.next = None;
            return true;
        }
        let mut next = self.next.take().unwrap_or_else(|| self.next_ones());
        while let Some(i) = next.pop_front() {
            // There's no use in that, as has turned out. It stays, so that it isn't tried again for as long as it's near.
            if !goes_on && self.kept.get(&i).is_some_and(|k| k.coming && k.scope.is_spoilt()) {
                continue;
            }
            // Made from something that has changed since. If that goes on while it's being made, it waits for the next frame.
            if self.kept.get(&i).is_some_and(|k| k.coming && !k.scope.is_good()) {
                self.drop(i);
                if core::mem::take(&mut goes_on) {
                    continue;
                }
            }
            goes_on = false;
            let is_new = crate::reactive::unnoticed(|| self.make(i, true));
            let Kept { scope, kids: row, .. } = &self.kept[&i];
            // What it was made from has changed. Once it's needed it's made again. One that's no use is still gone through once, as it may
            // write to what others go by.
            if !scope.is_good() && !scope.is_spoilt() {
                if crate::slow::has_room() {
                    continue;
                }
                self.next = Some(next);
                return false;
            }
            let at = self
                .last
                .down
                .as_ref()
                .map_or_else(|| self.list.before(i), |d| d.2.cells[i].at as f64);
            let edge = Edge::Start(self.last.top - at);
            let was = self.list.now.replace(Some((edge, row.clone())));
            let is_done = crate::reactive::unnoticed(|| {
                scope.goes_on();
                let mut els = Vec::new();
                crate::fail::guard(|| {
                    row.iter().for_each(|c| c.flatten(&mut els, &mut Vec::new()));
                    crate::slow::ready(&els, self.list.axis, is_new)
                })
                .unwrap_or_else(|_| {
                    scope.spoil();
                    true
                })
            });
            *self.list.now.borrow_mut() = was;
            // The frame that needs it makes it again. The next ones are likely no use either, so at most one is made for nothing in each go.
            if is_done && self.kept[&i].scope.is_spoilt() {
                return true;
            }
            if !is_done {
                next.push_front(i)
            }
            if !is_done || is_new && !crate::slow::has_room() {
                self.next = Some(next);
                return false;
            }
        }
        true
    }
    fn drop(&mut self, i: usize) {
        let Some(row) = self.kept.remove(&i) else { return };
        if let Some(t) = &self.list.tiles {
            for c in &row.kids {
                if let Child::El(e) = c {
                    t.rows.borrow_mut().remove(&e.id);
                }
            }
        }
        if row.coming {
            return self.over.push(row);
        }
        self.moved = true;
        row.end()
    }
    /// Takes up new items, if there are any.
    fn turn(&mut self) -> bool {
        let Some(moves) = self.items.next() else { return false };
        self.follow(moves);
        release();
        true
    }
    /// Builds a row of a grid if need be. True if it's not as tall as it was taken to be.
    fn tile(&mut self, i: usize, across: &Across) -> bool {
        self.build(i);
        if across.ys.is_some() || self.list.known.is_some() {
            return false;
        }
        let kids = &self.kept[&i].kids;
        let h = || {
            kids.iter().find_map(|c| {
                if let Child::El(e) = c {
                    e.in_flow().then(|| e.nat_h())
                } else {
                    None
                }
            })
        };
        let Some(h) = self.of_rows(h) else {
            return false;
        };
        let sizes = &mut *self.list.sizes.borrow_mut();
        let was = if sizes.all[i].is_nan() {
            self.last.guess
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
        self.of_rows(|| self.down_by(across))
    }
    fn down_by(&self, across: &Across) -> Rc<Down> {
        let (asked, known) = (Cell::new(false), self.list.known.map(Signal::it));
        let size = |i: usize| self.list.sizes.borrow().all[i];
        let kids: Vec<_> = (0..self.n)
            .map(|i| {
                let el = self.kept.get(&i).filter(|k| !k.coming).and_then(|k| {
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
                    None if size(i).is_nan() => self.last.guess,
                    None => size(i),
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
    fn solve_tiles(&mut self, across: Rc<Across>, home: &Rc<El>, scroller: &Rc<El>, view: f64, cut: bool) {
        let (n, known) = (self.n, self.list.known.map(Signal::it));
        let pin = scroll::pinned(scroller, Axis::Y, &self.list);
        // Where the view starts, with rows where these are.
        let edge = || Edge::of(&Sought::Rows(&self.list), home, scroller, Axis::Y).unwrap_or(Edge::Start(0.0));
        let edge = pin.is_none().then(|| untrack(edge));
        let at = pin.map_or(0, |p| p.0.min(n - 1));
        let top = |d: &Down| match edge {
            Some(Edge::Start(y)) => y,
            Some(Edge::End(y)) => d.end as f64 + y,
            None => d.cells[at].at as f64 + pin.expect("without an edge there is a pin").1,
        };
        let also = (*self.list.also.it()).clone();
        let was = self.last.down.take();
        if self.list.sizes.borrow().count == 0 {
            for i in at..n.min(at + 8) {
                self.tile(i, &across);
            }
        }
        // Another width is another height.
        if was.as_ref().is_none_or(|w| w.0.w != across.w) || self.last.guess == 0.0 {
            self.last.guess = self.list.sizes.borrow().usual().max(0.25) as f32
        }
        let mut stale = false;
        let there = self.kept.iter().filter(|k| !k.1.coming).map(|k| *k.0);
        let had: Vec<usize> = there.chain(also.start..also.end.min(n)).collect();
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
        let (more, keep) = around(scroller, Axis::Y, view, self.overhang());
        let [more, keep] = [more, keep].map(|m| m[0].max(m[1]));
        let near = |d: &Down, i: usize, by: f64| {
            let (c, top) = (d.cells[i], top(d));
            // With less in it than there was, it shows the end of what there is, which is further up.
            let end = if cut { (d.end as f64 - view).max(0.0) } else { top };
            (c.at as f64) <= top + view + by && (c.at + c.size) as f64 >= top.min(end) - by
        };
        loop {
            let new: Vec<usize> = (0..n).filter(|i| !self.has(*i) && near(&down, *i, more)).collect();
            let mut stale = false;
            for i in new {
                stale |= self.tile(i, &across)
            }
            if !stale {
                break;
            }
            down = self.place_down(&across)
        }
        let mut held = None;
        for i in self.kept.keys().copied().collect::<Vec<_>>() {
            if !near(&down, i, keep) && !also.contains(&i) && self.can_go(i, home, &mut held) {
                self.drop(i)
            }
        }
        self.last.top = top(&down);
        self.list.into.set(Some(self.last.top));
        self.last.down = Some((across, known, down));
    }
    fn can_go(&self, i: usize, home: &Rc<El>, held: &mut Option<Vec<Rc<El>>>) -> bool {
        let row = &self.kept[&i];
        ((self.forget)() || !row.scope.touched())
            && !held.get_or_insert_with(|| holding(home)).iter().any(|e| {
                row.kids.iter().any(|c| {
                    let mut els = Vec::new();
                    c.flatten(&mut els, &mut Vec::new());
                    els.iter().any(|x| Rc::ptr_eq(x, e))
                })
            })
    }
    /// What a row that's built takes up, with the gap that follows.
    fn size(&self, i: usize, gap: f64) -> f64 {
        if self.list.known.is_some() {
            return self.list.before(i + 1) - self.list.before(i);
        }
        let (mut els, mut skips) = (Vec::new(), Vec::new());
        self.kept[&i].kids.iter().for_each(|c| c.flatten(&mut els, &mut skips));
        let size = self.of_rows(|| taken(&els, &skips, gap, self.list.axis));
        self.list.sizes.borrow_mut().set(i, size as f32);
        size
    }
    /// Has a row in the list and says what it takes up.
    fn place(&mut self, i: usize, edge: Edge, gap: f64) -> f64 {
        self.build(i);
        let row = self.kept[&i].kids.clone();
        let was = self.list.now.replace(Some((edge, row)));
        let size = self.size(i, gap);
        *self.list.now.borrow_mut() = was;
        size
    }

    /// Builds the rows around the view, outwards from the one it starts `past` the start of. That's the one thing that's certain: where
    /// the others are follows from that and from those in between, and not from how large any was thought to be.
    ///
    /// With `cut`, there may be less from there on than fits, and it shows the end of what there is, which is further up.
    fn outwards(
        &mut self,
        spot: (usize, f64),
        view: f64,
        [back, on]: [f64; 2],
        gap: f64,
        cut: bool,
    ) -> (Range<usize>, (usize, f64)) {
        let at = spot.0;
        let scroller = scroll::around(&self.list.home, self.list.axis);
        let size = self.place(at, Edge::Start(spot.1), gap);
        let past = scroller.and_then(|s| {
            scroll::settle(&s, &self.list, if at + 1 < self.n { size } else { f64::MAX }, |l| {
                l.is_among(&self.kept[&at].kids)
            })
        });
        let past = past.unwrap_or(spot.1);
        let (mut from, mut to, mut up, mut down) = (at, at + 1, -past, size - past);
        let first = !self.last.back || cut;
        for forward in [first, !first] {
            let short = if cut && to == self.n {
                (view - down).max(0.0)
            } else {
                0.0
            };
            while if forward {
                to < self.n && down < view + on
            } else {
                from > 0 && up + short > -back
            } {
                let (i, edge) = if forward {
                    (to, Edge::Start(-down))
                } else {
                    (from - 1, Edge::End(gap - up))
                };
                let size = self.place(i, edge, gap);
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
        let from = |s: &mut Self, spot| s.outwards(spot, view, more, gap, false);
        let y = match edge {
            Edge::End(y) => {
                let size = self.place(last, Edge::End(y), gap);
                return from(self, (last, y + size - gap));
            }
            Edge::Start(y) if y <= 0.0 => return from(self, (0, y)),
            Edge::Start(y) => y,
        };
        if self.list.known.is_none() && self.list.sizes.borrow().count == 0 {
            self.place(0, Edge::Start(y), gap);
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
        // What they show may be about to go.
        self.over.drain(..).for_each(Kept::end);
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
        if old > 0
            && let Some(s) = scroll::around(&self.list.home, self.list.axis)
        {
            let cells = self.last.down.as_ref().map(|d| &d.2.cells);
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
        (self.last.middle, self.last.stayed) = (head..new - tail, to.values().copied().collect());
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
        self.last.down = None;
        self.moved = true;
    }

    fn overhang(&self) -> f64 {
        units((self.list.overhang)()) as f64
    }
    /// How far past the view rows are made ready. Those that something hangs out of are there by themselves.
    fn reach(&self, scroller: &Rc<El>) -> f64 {
        match spare(self.last.view, scroller.scrolls(self.list.axis.other())).0 {
            0.0 => 0.0,
            by => by + self.overhang() + scroll::margin(scroller, self.list.axis),
        }
    }
    /// There may be something to make ready, once there's time for it.
    fn look_ahead(&mut self, scroller: &Rc<El>) {
        self.next = None;
        if clocks().meddles.get() {
            for i in self.kept.keys().copied().filter(|i| !self.has(*i)).collect::<Vec<_>>() {
                self.drop(i)
            }
            return;
        }
        if !self.early && self.reach(scroller) > 0.0 && !core::mem::replace(&mut self.in_line, true) {
            clocks().ahead.borrow_mut().push_back(self.me.clone())
        }
    }

    /// The row this is in was made ready and is now used. How large rows are thought to be goes by which were there before, so that starts
    /// over. The rows themselves are ready.
    fn begin_again(&mut self) {
        for k in self.kept.values_mut() {
            k.coming = true;
            k.scope.set_aside();
            for c in &k.kids {
                if let Child::El(e) = c {
                    e.quiet.set(false)
                }
            }
        }
        *self.list.sizes.borrow_mut() = Sizes::new(alloc::vec![f32::NAN; self.n]);
        (self.moved, self.last) = (true, Last::default())
    }

    fn solve(&mut self, was: Option<&Built>, across: Option<Rc<Across>>) -> Option<Built> {
        let early = crate::reactive::is_early();
        let anew = core::mem::replace(&mut self.early, early) && !early;
        if anew {
            self.begin_again()
        }
        let was = was.filter(|_| !anew);
        self.solved = was.is_some();
        self.list.into.set(None);
        let had = was.map_or(0, |w| w.n);
        self.turn();
        let n = self.n;
        let home = self.list.home.upgrade()?;
        let (a, gap) = (self.list.axis, home.gap() as f64);
        if let Some(s) = scroll::around(&self.list.home, a).filter(|_| !early) {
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
            self.last.spot = spot;
            let view = s.view(a) as f64;
            let cut = n < had || core::mem::replace(&mut self.last.view, view) < view;
            self.solve_tiles(across, &home, &s, view, cut);
            self.look_ahead(&s)
        } else if self.list.tiles.is_some() {
            self.last.down = None;
            for i in 0..n {
                self.build(i)
            }
        } else if n > 0
            && let Some((view, scroller)) = window
        {
            let (more, mut keep) = around(&scroller, a, view, self.overhang());
            if is_short() {
                // What it has gone past makes room for what's next.
                let (back, on) = scroll::slack(&scroller, a);
                let past = self.last.back as usize;
                keep[past] = more[past] + back + on
            }
            let far = |list: &Rows, i: usize, zero: f64| {
                list.before(i) - zero > view + keep[1] || list.before(i + 1) - zero < -keep[0]
            };
            let mut held = None;
            let taken = scroll::about(&scroller, a);
            let same = core::mem::replace(&mut self.last.taken, taken) == taken && was.is_some();
            // Nothing holds on to a list that starts below the view, or that's in a row that isn't there yet. Then it goes by where that's
            // to be. It mustn't be built again for that, as it's asked for while the rows around it are.
            let pin = scroll::pinned(&scroller, a, &self.list).or(same.then_some(self.last.spot));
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
            // What's far off goes first, so that there are never the old rows and the new ones at once. When it starts over it isn't known what that is.
            for i in self.kept.keys().copied().collect::<Vec<_>>() {
                if !anew && i != first && far(&self.list, i, top) && self.can_go(i, &home, &mut held) {
                    self.drop(i)
                }
            }
            let (rows, (at, past)) = if let Some((at, past)) = pin {
                if top != self.last.top {
                    self.last.back = top < self.last.top
                }
                // Otherwise it's where it was scrolled to, and whatever else is in the view is something below the list.
                let cut = n < had || view > self.last.view;
                self.last.spot = (at, past);
                self.outwards((at, past), view, more, gap, cut)
            } else {
                let first = self.first_rows(edge.expect("without a pin there is an edge"), view, more, gap);
                self.last.spot = first.1;
                first
            };
            let start = self.list.before(at) + past;
            (self.last.view, self.last.top, self.last.there) = (view, start, rows.clone());
            let also = (*self.list.also.it()).clone();
            for i in also.start..also.end.min(n) {
                self.place(i, Edge::Start(start - self.list.before(i)), gap);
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
                    self.place(i, Edge::Start(start - self.list.before(i)), gap);
                }
            }
            self.list.into.set(Some(self.list.before(at) + past));
            self.look_ahead(&scroller)
        } else {
            for i in 0..n {
                self.build(i)
            }
        }

        // Only what was ready for this very frame is as good as new.
        if anew {
            for i in self.kept.keys().copied().collect::<Vec<_>>() {
                if !self.has(i) {
                    self.drop(i)
                }
            }
        }

        let mut gaps = Vec::with_capacity(self.kept.len() + 1);
        let mut next = 0;
        (self.last.middle, self.last.stayed) = (0..0, BTreeSet::new());
        let down = self.last.down.as_ref().map(|d| d.2.clone());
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
        })
    }
}

/// Makes rows that lists may need next, for as long as there's time. They aren't in any list, so nothing looks different for it.
pub(crate) fn make_ready() {
    let clocks = clocks();
    loop {
        let Some(own) = clocks.ahead.borrow().front().cloned() else {
            return;
        };
        let is_done = readying(|| {
            own.upgrade().is_none_or(|o| {
                // One that broke halfway is on its way out.
                let Ok(mut o) = o.try_borrow_mut() else { return true };
                o.in_line = !o.make_ready();
                !o.in_line
            })
        });
        if crate::reactive::meddled() {
            clocks.meddles.set(true);
            clocks.ahead.borrow_mut().clear();
            return;
        }
        if is_done {
            clocks.ahead.borrow_mut().pop_front();
        }
        if !is_done || !crate::slow::has_room() {
            return;
        }
    }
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
