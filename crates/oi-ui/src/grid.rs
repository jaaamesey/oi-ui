//! Layouts as functions. `<grid>` is one of them, and yours is another. Two columns, each child in the shorter one:
//!
//!   fn masonry(ask: &Ask) -> Vec<Cell> {
//!       let w = (ask.width - ask.gap) / 2.0;
//!       if ask.axis == Axis::X { return ask.kids.iter().map(|_| Cell::new(0.0, w)).collect() }
//!       let mut ends = [0.0; 2];
//!       ask.kids.iter().map(|k| {
//!           let c = (ends[1] < ends[0]) as usize;
//!           let cell = Cell::new(ends[c], k.most()).across(c as f32 * (w + ask.gap));
//!           ends[c] += cell.size + ask.gap;
//!           cell
//!       }).collect()
//!   }
//!
//!   <layout by={masonry} gap=4>..</>
//!
//! It runs with everything else's layout, in the same single pass, so nothing's measured twice or a frame late. It's asked
//! for one axis at a time, widths first, as in the rest of `layout.rs`. All lengths are in units. A layout that has more to
//! say than where things go implements `Arrange` itself.
//!
//! A loop in a scroller that's all there is in a layout has only the rows near the view built, as long as widths don't depend on
//! what's in them. The others are `kids` as well, as tall as the loop's `h=` says, or as they were, or as most are.
pub use crate::layout::Axis;
use crate::{
    element::{El, Len, Num},
    layout::{px, val},
    window::Window,
};
use alloc::{rc::Rc, vec::Vec};
use core::cell::{Cell as Flag, OnceCell};

/// Says where children go. It's given the axis, the children and the room there is, and gives back where each child's
/// cell starts and how big that is, in the same order.
pub trait Arrange: 'static {
    fn place(&self, ask: &Ask) -> Vec<Cell>;
    /// Whether cells along `axis` come out the same whatever is in them. Then what's inside can go by `space`, down to
    /// its own cell. Without `room` there's only ever `Room::Least` and `Room::Most` to go by, or a size that came of them.
    /// Saying so and asking a child for its size all the same is a loop.
    fn settled(&self, axis: Axis, room: bool) -> bool {
        let _ = (axis, room);
        false
    }
}

impl<F: Fn(&Ask) -> Vec<Cell> + 'static> Arrange for F {
    fn place(&self, ask: &Ask) -> Vec<Cell> {
        self(ask)
    }
}

pub struct Ask<'a> {
    pub axis: Axis,
    pub room: Room,
    /// How wide everything together is: what there's room for at first, and by the time heights are asked for, how it turned out.
    pub width: f32,
    pub gap: f32,
    pub kids: &'a [Kid<'a>],
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Room {
    /** As little as there can be without cutting anything. */
    Least,
    /** As much as anything could use. */
    Most,
    /** This much. */
    Of(f32),
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cell {
    pub at: f32,
    pub size: f32,
    /// Heights are known only after widths. So a height's cell may still say where it starts from the left, instead of what
    /// was said along with the widths.
    pub x: Option<f32>,
}
impl Cell {
    pub fn new(at: f32, size: f32) -> Self {
        Cell { at, size, x: None }
    }
    pub fn across(self, x: f32) -> Self {
        Cell { x: Some(x), ..self }
    }
}

/// A child, as a layout sees it.
pub struct Kid<'a> {
    of: Of<'a>,
    axis: Axis,
    size: OnceCell<f32>,
}
/// The child, or a row that's too far away to have been built: how wide it'd be, and how tall it was or probably is. How
/// wide it'd like to be nobody knows, so if a layout asks, that's noted.
#[derive(Clone, Copy)]
enum Of<'a> {
    El(&'a Rc<El>),
    Far { w: f32, h: f32, asked: &'a Flag<bool> },
}
impl<'a> Kid<'a> {
    pub(crate) fn new(el: &'a Rc<El>, axis: Axis) -> Self {
        Kid {
            of: Of::El(el),
            axis,
            size: OnceCell::new(),
        }
    }
    pub(crate) fn far(axis: Axis, w: f32, h: f32, asked: &'a Flag<bool>) -> Self {
        Kid {
            of: Of::Far { w, h, asked },
            axis,
            size: OnceCell::new(),
        }
    }
    fn ask(&self, of: impl FnOnce(&Rc<El>) -> f32, far: impl FnOnce(f32, f32, &Flag<bool>) -> f32) -> f32 {
        match self.of {
            Of::El(e) => of(e) / Window::unit(),
            Of::Far { w, h, asked } => far(w, h, asked),
        }
    }
    /// The smallest it goes without cutting its content.
    pub fn least(&self) -> f32 {
        if self.axis == Axis::X {
            self.ask(El::min_w, |_, _, asked| {
                asked.set(true);
                0.0
            })
        } else {
            self.most()
        }
    }
    /// What it'd like to be. A height is for the width it was given.
    pub fn most(&self) -> f32 {
        *self.size.get_or_init(|| {
            if self.axis == Axis::X {
                self.ask(El::max_w, |_, _, asked| {
                    asked.set(true);
                    0.0
                })
            } else {
                self.ask(El::nat_h, |_, h, _| h)
            }
        })
    }
    /// How wide it turned out, once heights are asked for.
    pub fn width(&self) -> f32 {
        self.ask(El::w, |w, _, _| w)
    }
    /// `col` or `row`, counted from 0, if it says.
    pub fn at(&self) -> Option<usize> {
        self.at_on(self.axis)
    }
    /// `colSpan` or `rowSpan`.
    pub fn span(&self) -> usize {
        self.span_on(self.axis)
    }
    fn at_on(&self, a: Axis) -> Option<usize> {
        let Of::El(el) = self.of else { return None };
        let s = &el.style;
        if a == Axis::X { s.col() } else { s.row() }.map(|v| v.get().0.max(0.0) as usize)
    }
    fn span_on(&self, a: Axis) -> usize {
        let Of::El(el) = self.of else { return 1 };
        let s = &el.style;
        val(if a == Axis::X { s.col_span() } else { s.row_span() }, Num(1.0))
            .0
            .max(1.0) as usize
    }
}

/// A layout, for the `by` of a `<layout>`.
#[derive(Clone)]
pub struct Layout(pub(crate) Rc<dyn Arrange>);
impl<T: Arrange> From<T> for Layout {
    fn from(v: T) -> Self {
        Layout(Rc::new(v))
    }
}

/// The columns or rows of a grid. A number is that many of the same size, `(48, fill, fit)` says each one's, and
/// `at_least(60)` has as many as fit when none is narrower than that. Rows past the ones given start over with the first.
#[derive(Clone, PartialEq, Debug)]
pub enum Tracks {
    Each(Rc<[Len]>),
    AtLeast(Len),
}
impl From<Len> for Tracks {
    fn from(l: Len) -> Self {
        Tracks::Each([l].into())
    }
}
impl From<Num> for Tracks {
    fn from(n: Num) -> Self {
        (n.0 as usize).into()
    }
}
impl From<usize> for Tracks {
    fn from(n: usize) -> Self {
        Tracks::Each((0..n.max(1)).map(|_| Len::Fill(1.0)).collect())
    }
}
impl From<i32> for Tracks {
    fn from(n: i32) -> Self {
        (n.max(1) as usize).into()
    }
}
impl From<Vec<Len>> for Tracks {
    fn from(v: Vec<Len>) -> Self {
        if v.is_empty() { 1.into() } else { Tracks::Each(v.into()) }
    }
}
macro_rules! tuples { ($($($t:ident)*;)*) => { $(#[allow(non_snake_case)] impl<$($t: Into<Len>),*> From<($($t,)*)> for Tracks { fn from(($($t,)*): ($($t,)*)) -> Self { Tracks::Each([$($t.into()),*].into()) } })* } }
tuples! { A; A B; A B C; A B C D; A B C D E; A B C D E F; A B C D E F G; A B C D E F G H; }
/// As many columns as fit with none narrower than `min`, sharing what's left.
pub fn at_least(min: impl Into<Len>) -> Tracks {
    Tracks::AtLeast(min.into())
}
/// Tracks that are all this big, however many there turn out to be: `rows={each(10)}`.
pub fn each(size: impl Into<Len>) -> Tracks {
    size.into().into()
}
/// A share of what's left: `fr(2)` gets twice what a `fill` does.
pub fn fr(share: impl Into<Num>) -> Len {
    Len::Fill(share.into().0)
}

impl Room {
    /// How many columns no narrower than `min` fit, and how wide each is then.
    pub fn columns(self, min: f32, gap: f32, kids: &[Kid]) -> (usize, f32) {
        let of = |n: usize, w: f32| (n, ((w - gap * (n - 1) as f32) / n as f32).max(0.0));
        match self {
            Room::Of(w) => of((((w + gap + 1e-3) / (min + gap).max(0.1)) as usize).max(1), w),
            Room::Least => (1, kids.iter().map(Kid::least).fold(min, f32::max)),
            Room::Most => (kids.len().max(1), kids.iter().map(Kid::most).fold(min, f32::max)),
        }
    }
}

pub(crate) struct Grid {
    pub cols: Tracks,
    pub rows: Tracks,
}

const BOTH: [Axis; 2] = [Axis::X, Axis::Y];
/// Where a child is among the tracks: the first of them, and how many.
type Tile = [(usize, usize); 2];

impl Grid {
    fn columns(&self, room: Room, gap: f32, kids: usize) -> usize {
        match (&self.cols, room) {
            (Tracks::Each(t), _) => t.len(),
            (Tracks::AtLeast(min), Room::Of(w)) => {
                let min = px(*min) / Window::unit();
                (((w + gap + 1e-3) / (min + gap).max(0.1)) as usize).max(1)
            }
            (_, Room::Least) => 1,
            (_, Room::Most) => kids.max(1),
        }
    }
    /// Whoever says where goes there. The rest follow each other into what's free, row by row, never going back.
    fn tiles(&self, kids: &[Kid], cols: usize) -> Vec<Tile> {
        // Mostly it's just one after the other.
        if kids
            .iter()
            .all(|k| BOTH.iter().all(|a| k.at_on(*a).is_none() && k.span_on(*a) == 1))
        {
            return (0..kids.len()).map(|i| [(i % cols, 1), (i / cols, 1)]).collect();
        }
        let mut taken: Vec<Vec<bool>> = Vec::new();
        let mut take = |(x, y): (usize, usize), (w, h): (usize, usize), must: bool| {
            if taken.len() < y + h {
                taken.resize(y + h, alloc::vec![false; cols])
            }
            let free = taken[y..y + h].iter().all(|r| r[x..x + w].iter().all(|t| !t));
            if free || must {
                taken[y..y + h].iter_mut().for_each(|r| r[x..x + w].fill(true))
            }
            free || must
        };
        let size = |k: &Kid| (k.span_on(Axis::X).min(cols), k.span_on(Axis::Y));
        let mut out = alloc::vec![[(0, 1); 2]; kids.len()];
        for (k, out) in kids.iter().zip(&mut out) {
            let (w, h) = size(k);
            if let (Some(x), Some(y)) = (k.at_on(Axis::X), k.at_on(Axis::Y)) {
                let x = x.min(cols - w);
                take((x, y), (w, h), true);
                *out = [(x, w), (y, h)]
            }
        }
        let (mut x, mut y) = (0, 0);
        for (k, out) in kids.iter().zip(&mut out) {
            let (w, h) = size(k);
            match (k.at_on(Axis::X).map(|x| x.min(cols - w)), k.at_on(Axis::Y)) {
                (Some(_), Some(_)) => continue,
                (Some(to), None) => {
                    if to < x {
                        y += 1
                    }
                    x = to;
                    while !take((x, y), (w, h), false) {
                        y += 1
                    }
                }
                // In a row of its choice it takes the first place, or lies over what's there.
                (None, Some(row)) => {
                    let at = (0..=cols - w).find(|x| take((*x, row), (w, h), false));
                    if at.is_none() {
                        take((0, row), (w, h), true);
                    }
                    *out = [(at.unwrap_or(0), w), (row, h)];
                    continue;
                }
                (None, None) => {
                    while x + w > cols || !take((x, y), (w, h), false) {
                        x += 1;
                        if x + w > cols {
                            (x, y) = (0, y + 1)
                        }
                    }
                }
            }
            *out = [(x, w), (y, h)];
            x += w;
        }
        out
    }
}

impl Arrange for Grid {
    fn settled(&self, axis: Axis, room: bool) -> bool {
        match if axis == Axis::X { &self.cols } else { &self.rows } {
            Tracks::Each(t) => t
                .iter()
                .all(|l| matches!(l, Len::U(_) | Len::Hairline) || room && *l != Len::Fit),
            Tracks::AtLeast(_) => room,
        }
    }
    fn place(&self, ask: &Ask) -> Vec<Cell> {
        let (kids, gap, x) = (ask.kids, ask.gap, ask.axis == Axis::X);
        let cols = self.columns(if x { ask.room } else { Room::Of(ask.width) }, gap, kids.len());
        let tiles = self.tiles(kids, cols);
        let on = |t: &Tile| t[!x as usize];
        let count = if x {
            cols
        } else {
            tiles.iter().map(|t| on(t).0 + on(t).1).max().unwrap_or(0)
        };
        let track = |i: usize| match if x { &self.cols } else { &self.rows } {
            Tracks::Each(t) => t[i % t.len()],
            Tracks::AtLeast(_) => Len::Fill(1.0),
        };
        let gaps = gap * count.saturating_sub(1) as f32;
        let full = if let Room::Of(v) = ask.room { Some(v) } else { None };
        // What each track is, and how much of that it can give up.
        let mut sizes = alloc::vec![(0.0f32, 0.0f32); count];
        let mut shares = alloc::vec![0.0f32; count];
        for i in 0..count {
            match track(i) {
                l @ (Len::U(_) | Len::Hairline) => sizes[i].0 = px(l) / Window::unit(),
                Len::Pct(f) if let Some(full) = full => sizes[i].0 = f * full,
                Len::Fill(w) => shares[i] = w.max(0.0),
                Len::Fit | Len::Pct(_) => {}
            }
        }
        let fits = |i: usize| matches!((track(i), full), (Len::Fit, _) | (Len::Pct(_), None));
        // For those that go by their content, what it could give up is the least of it at first.
        for (k, t) in kids.iter().zip(&tiles) {
            let (i, n) = on(t);
            if n != 1 || !fits(i) {
                continue;
            }
            sizes[i].1 = f32::max(sizes[i].1, if ask.room == Room::Most || !x { 0.0 } else { k.least() });
            sizes[i].0 = sizes[i]
                .0
                .max(if ask.room == Room::Least { k.least() } else { k.most() });
        }
        for i in (0..count).filter(|i| fits(*i)) {
            sizes[i].1 = if full.is_some() && x {
                sizes[i].0 - sizes[i].1
            } else {
                0.0
            }
        }
        // What lies across several is spread over those that go by their content.
        for (k, t) in kids.iter().zip(&tiles).filter(|k| on(k.1).1 > 1) {
            let (from, n) = on(t);
            let bend: Vec<usize> = (from..from + n).filter(|i| fits(*i)).collect();
            if bend.is_empty() || (from..from + n).any(|i| shares[i] > 0.0) {
                continue;
            }
            let short = if ask.room == Room::Least { k.least() } else { k.most() }
                - sizes[from..from + n].iter().map(|s| s.0).sum::<f32>()
                - gap * (n - 1) as f32;
            if short > 0.0 {
                bend.iter().for_each(|i| sizes[*i].0 += short / bend.len() as f32)
            }
        }
        let used: f32 = sizes.iter().map(|s| s.0).sum::<f32>() + gaps;
        // How big one share is: what's left, or what the hungriest child needs.
        let share = if let Some(full) = full {
            (full - used).max(0.0) / shares.iter().sum::<f32>().max(1e-6)
        } else {
            kids.iter()
                .zip(&tiles)
                .filter_map(|(k, t)| {
                    let (from, n) = on(t);
                    let weight: f32 = shares[from..from + n].iter().sum();
                    let rest: f32 = sizes[from..from + n].iter().map(|s| s.0).sum::<f32>() + gap * (n - 1) as f32;
                    (weight > 0.0).then(|| (if ask.room == Room::Least { k.least() } else { k.most() } - rest) / weight)
                })
                .fold(0.0, f32::max)
        };
        let give: f32 = sizes.iter().map(|s| s.1).sum();
        let over = full.map_or(0.0, |full| {
            if used - full <= full * 1e-6 {
                0.0
            } else {
                (used - full).min(give)
            }
        });
        let (mut at, mut starts) = (0.0, Vec::with_capacity(count));
        for i in 0..count {
            let size = sizes[i].0 + shares[i] * share - if over > 0.0 { over * sizes[i].1 / give } else { 0.0 };
            starts.push((at, at + size));
            at += size + gap;
        }
        tiles
            .iter()
            .map(|t| {
                let (from, n) = on(t);
                let at = starts[from].0;
                Cell::new(at, starts[from + n - 1].1 - at)
            })
            .collect()
    }
}
