//! Layout, one property at a time.
//!
//! Every size is its own lazy node, and each only reads properties earlier in this order:
//!
//!   style → min_w, max_w (children first) → w (parents first) → nat_h (children first) → h (parents first) → positions
//!
//! Text needs its width to know its height, and heights never feed back into widths, so this can't
//! loop: one evaluation per property gives the final answer. A fill or percentage inside a parent
//! that fits its content counts as its natural size while that parent is being sized.
//!
//! Content may depend on `space`, which would let sizes reach back into content. So `space` only ever
//! comes from above: a size that depends on content is skipped in favour of the parent's own offer.
//!   space.w: a fixed, filled or percentage width, else whatever the parent offers.
//!   space.h: the same, or unbounded where nothing above settles it.
//! The rows of a `for` in a scroller are built as they come near its view (`rows.rs`). Which those are
//! follows from the scroller's own size, which never depends on its content where that's done, the place
//! it's scrolled to, and the natural sizes of the rows themselves, asked one after another outwards from
//! there. So it comes before the size of whatever holds them, and the rest are a number: a `Skip`.
//! Elements build what's inside them only when it's first needed, so asking for room always finds the
//! surroundings in place. One case is a contradiction by nature: filling the height left in a column by content that wraps,
//! while the column's width comes from its content. Style alone shows it, so it's settled before
//! anything is solved: `space.h` is unbounded there, and a warning says so.
use crate::{
    animate::clocks,
    element::*,
    grid::{Arrange, Ask, Cell as Tile, Grid, Kid, Room, Tracks},
    image::{self, Fit},
    morph::{Form, Pose},
    paint::{Haze, Item, REACH, Rect, SLACK},
    reactive::{Id, Scope, Value, ctx, property},
    rows::{Across, Rows},
    slow::{Phase, Why},
    text::{Set, Shaped, Track, Wrap, shape, shape_unless, spans},
    theme::Motions,
    window::{Live, Window},
};
use alloc::{boxed::Box, rc::Rc, vec::Vec};
use core::{
    cell::{Cell, OnceCell},
    ops::Range,
};

/// The nodes behind an element's properties, made when first asked for. Few elements have any of the second half, so there's
/// only room for those once one does.
#[derive(Default)]
pub struct Slots {
    usual: [Cell<Id>; HALF],
    rare: OnceCell<Box<[Cell<Id>; HALF]>>,
}
const HALF: usize = 10;
impl Slots {
    pub(crate) fn get(&self, slot: Slot) -> Option<Id> {
        let at = slot as usize;
        let of = self.usual.get(at).or_else(|| self.rare.get()?.get(at - HALF))?;
        Some(of.get()).filter(|id| *id != Id::NONE)
    }
    fn at(&self, slot: Slot) -> &Cell<Id> {
        let at = slot as usize;
        self.usual
            .get(at)
            .unwrap_or_else(|| &self.rare.get_or_init(Default::default)[at - HALF])
    }
}
#[derive(Clone, Copy)]
#[expect(non_camel_case_types, reason = "named after the properties")]
pub(crate) enum Slot {
    min_w,
    max_w,
    w,
    nat_h,
    children,
    main,
    positions,
    shaped,
    lines,
    paint,
    // The first `HALF` are up to here, and few elements have any of the rest.
    h,
    offer_w,
    offer_h,
    rows,
    suspended,
    measured,
    solved,
    faces,
    spill,
    strays,
}

/// The elements inside another, and where rows that aren't built would be between them.
#[derive(Clone)]
pub struct Kids(pub Rc<Vec<Rc<El>>>, pub(crate) Option<Rc<Vec<Skip>>>);
/// Rows that aren't built, ahead of the child at `before`. `size` is what they take up along the container,
/// each with the gap that follows it.
#[derive(Clone)]
pub(crate) struct Skip {
    pub before: usize,
    pub size: f64,
    pub list: Rc<Rows>,
    pub rows: Range<usize>,
}
impl PartialEq for Skip {
    fn eq(&self, o: &Self) -> bool {
        (self.before, self.size, &self.rows) == (o.before, o.size, &o.rows) && Rc::ptr_eq(&self.list, &o.list)
    }
}
impl Kids {
    pub(crate) fn new(kids: Vec<Rc<El>>, skips: Vec<Skip>) -> Self {
        kids.iter().enumerate().for_each(|(i, e)| e.index.set(i));
        Kids(
            if kids.is_empty() {
                NONE.with(|k| k.clone())
            } else {
                Rc::new(kids)
            },
            (!skips.is_empty()).then(|| Rc::new(skips)),
        )
    }
    pub(crate) fn skips(&self) -> &[Skip] {
        self.1.as_ref().map_or(&[], |s| s)
    }
    fn skipped(&self) -> f64 {
        self.skips().iter().map(|s| s.size).sum()
    }
}
local!(static NONE: Rc<Vec<Rc<El>>> = Rc::new(Vec::new()));
local!(static NOWHERE: Rc<Placed> = Rc::default());
impl PartialEq for Kids {
    fn eq(&self, o: &Self) -> bool {
        self.1 == o.1 && self.0.len() == o.0.len() && self.0.iter().zip(o.0.iter()).all(|(a, b)| Rc::ptr_eq(a, b))
    }
}

/// Sizes along the container's main axis, and which wrapped line each child is on.
#[derive(Clone, PartialEq, Default)]
pub struct Main {
    sizes: Vec<f32>,
    line: Vec<usize>,
}

/// Where each child goes. The far end of a long list is too far for an `f32` to say exactly.
#[derive(Clone, PartialEq, Default)]
pub struct Placed {
    pub at: Vec<(f64, f64)>,
    /** Where the last of them ends along the container. */
    end: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub enum Axis {
    X,
    Y,
}
use Axis::*;
impl Axis {
    pub(crate) fn other(self) -> Self {
        if self == X { Y } else { X }
    }
    pub(crate) fn of(self, at: (f64, f64)) -> f64 {
        if self == X { at.0 } else { at.1 }
    }
}

/// Declares a stored property. Sizes sit in the graph as plain numbers, the rest behind a pointer.
macro_rules! property {
    ($(#[$doc:meta])* $vis:vis $name:ident -> f32 = $slot:ident $compute:ident) => {
        $(#[$doc])*
        $vis fn $name(self: &Rc<Self>) -> f32 {
            let v = property(self.slots.at(Slot::$slot), stringify!($slot), self, |el, old| {
                let new = el.$compute();
                (!matches!(old, Some(Value::Size(o)) if o == new)).then_some(Value::Size(new))
            });
            match v { Value::Size(v) => v, _ => unreachable!() }
        }
    };
    ($(#[$doc:meta])* $vis:vis $name:ident -> Rc<$t:ty> = $slot:ident $compute:ident) => {
        $(#[$doc])*
        $vis fn $name(self: &Rc<Self>) -> Rc<$t> {
            let v = property(self.slots.at(Slot::$slot), stringify!($slot), self, |el, old| {
                let new = el.$compute();
                (!matches!(&old, Some(Value::Shared(o)) if o.downcast_ref::<$t>() == Some(&new))).then(|| Value::Shared(Rc::new(new)))
            });
            match v { Value::Shared(v) => v.downcast().expect("it was solved as one of these"), _ => unreachable!() }
        }
    };
}

/// A hairline is as thin as can be. Whatever draws it makes any line at least as thick as the screen can show, so how thick that is
/// never matters here. It takes no room to speak of.
const HAIR: f32 = 1.0 / 1024.0;
/// How long that is, if it says so itself.
pub fn units(l: Len) -> f32 {
    match l {
        Len::U(u) => u,
        Len::Hairline => HAIR,
        _ => 0.0,
    }
}
pub fn val<T: Clone>(v: Option<&Val<T>>, or: T) -> T {
    v.map_or(or, Val::get)
}

/// How tall something was when it still waited, and since when it's growing from that, if it is.
#[derive(Clone, Copy)]
pub(crate) struct Grows {
    from: f32,
    since: Option<f64>,
}

impl El {
    property!(min_w_of_content -> f32 = min_w compute_min_w);
    property!(max_w_of_content -> f32 = max_w compute_max_w);
    property!(shared_w -> f32 = w compute_w);
    property!(nat_h_of_content -> f32 = nat_h compute_nat_h);
    property!(shared_h -> f32 = h compute_h);
    property!(/// Content width this element could give a child, without asking what's inside.
        pub offer_w -> f32 = offer_w compute_offer_w);
    property!(pub offer_h -> f32 = offer_h compute_offer_h);
    property!(main -> Rc<Main> = main compute_main);
    property!(line_heights -> Rc<Vec<f32>> = rows compute_line_heights);
    // A grid has cells instead of a line. It's never both, so they share a place.
    property!(cells_x -> Rc<Vec<Tile>> = main compute_cells_x);
    property!(cells_y -> Rc<Vec<Tile>> = rows compute_cells_y);
    property!(placed -> Rc<Placed> = positions compute_positions);
    property!(live_children -> Rc<Kids> = children compute_children);
    property!(/// What a field shows while there's nothing in it. It has no children to size, so it uses their place.
        pub(crate) hint -> Rc<Shaped> = main compute_hint);
    property!(/// The text, broken into lines at the final width.
        pub(crate) lines -> Rc<Shaped> = lines compute_lines);
    property!(/// Has it that everything in here knows how wide it wants to be, and then what size it is. See `slow.rs`.
        pub(crate) measured -> f32 = measured compute_measured);
    property!(pub(crate) solved -> f32 = solved compute_solved);
    property!(/// 1 while the `fallback` shows instead of what's inside, and 2 while `failed` does.
        pub(crate) suspended -> f32 = suspended compute_suspended);
    property!(pub(crate) painted -> Rc<crate::paint::Items> = paint compute_paint);
    property!(/// What all in it looks like, if it's a row that a frame can take over whole.
        pub(crate) faces -> Rc<crate::paint::Faces> = faces compute_faces);
    property!(/// Around everything in it that can be seen or pressed, from where it was placed. `None` if more hangs on it being gone
        /// through than that, as for what scrolls, is on its way somewhere, takes several frames, or has a layer in it.
        pub(crate) spill -> Rc<Option<crate::paint::Rect>> = spill compute_spill);
    property!(/// 1 if something sticks further out of it than a list looks for by itself, the way its siblings go. 0 if not.
        strays -> f32 = strays compute_strays);
    property!(/// All that a walk finds in it, from its own corner. A container has no text to shape, so it uses that place.
        pub(crate) parts -> Rc<Option<crate::paint::Parts>> = shaped compute_parts);

    /// The text on one line.
    pub(crate) fn shaped(self: &Rc<Self>) -> Rc<Shaped> {
        let v = property(self.slots.at(Slot::shaped), "shaped", self, |el, old| {
            let old = old.as_ref().and_then(|o| match o {
                Value::Shared(o) => o.downcast_ref::<Shaped>(),
                _ => None,
            });
            el.compute_shaped(old)
                .filter(|new| old != Some(new))
                .map(|new| Value::Shared(Rc::new(new)))
        });
        match v {
            Value::Shared(v) => v.downcast().expect("it was solved as one of these"),
            _ => unreachable!(),
        }
    }

    // Only values that combine something are stored. The rest follow directly from style or a neighbour.

    /// Child elements, with branches and loops flattened out.
    pub fn children(self: &Rc<Self>) -> Kids {
        match self.content() {
            Content::Fixed(k) => k.clone(),
            Content::Live(_) => (*self.live_children()).clone(),
        }
    }
    /// Where each child goes, relative to this element. Most elements never have any, so there's nothing to keep for those.
    pub fn positions(self: &Rc<Self>) -> Rc<Placed> {
        match self.content() {
            Content::Fixed(k) if k.0.is_empty() => NOWHERE.with(|n| n.clone()),
            _ => self.placed(),
        }
    }
    /// Narrowest width that doesn't cut content.
    pub fn min_w(self: &Rc<Self>) -> f32 {
        self.own_size(X).unwrap_or_else(|| self.min_w_of_content())
    }
    /// Width with nothing wrapped.
    pub fn max_w(self: &Rc<Self>) -> f32 {
        self.own_size(X).unwrap_or_else(|| self.max_w_of_content())
    }
    /// Height the content wants at the final width.
    pub fn nat_h(self: &Rc<Self>) -> f32 {
        self.own_size(Y).unwrap_or_else(|| self.nat_h_of_content())
    }
    /// Final width.
    pub fn w(self: &Rc<Self>) -> f32 {
        let Some(p) = self.parent.upgrade() else {
            return Live::w();
        };
        if self.layer {
            return self.layer_size(X, &p);
        }
        if self.kind == Kind::Part {
            return self.part_box().w;
        }
        if self.pinned() {
            return self.styled(X).unwrap_or_else(|| match self.pin_len(X) {
                Len::Fill(_) => self.limit(X, p.w()),
                Len::Pct(f) => self.limit(X, f * p.w()),
                _ => self.max_w().min(self.min_w().max(p.w())),
            });
        }
        if !self.in_flow() {
            return p.w();
        }
        if let Some(w) = if p.kind != Kind::H && self.stretches(X, &p) {
            self.styled(X)
        } else {
            self.own_size(X)
        } {
            return w;
        }
        self.shared_w()
    }
    /// Final height.
    pub fn h(self: &Rc<Self>) -> f32 {
        let Some(p) = self.parent.upgrade() else {
            return Live::h();
        };
        if self.layer {
            return self.layer_size(Y, &p);
        }
        if self.kind == Kind::Part {
            return self.part_box().h;
        }
        if self.pinned() {
            return self.styled(Y).unwrap_or_else(|| match self.pin_len(Y) {
                Len::Fill(_) => self.limit(Y, p.h()),
                Len::Pct(f) => self.limit(Y, f * p.h()),
                _ => self.nat_h(),
            });
        }
        if !self.in_flow() {
            return p.h();
        }
        if let Some(h) = self.styled(Y) {
            return h;
        }
        let own = if p.kind == Kind::V {
            !self.shares_height()
        } else {
            !matches!(self.len(Y), Len::Pct(_)) && !self.stretches(Y, &p)
        };
        if own { self.nat_h() } else { self.shared_h() }
    }
    /// Lies over or under what else is in its container, whose size doesn't depend on it. Its own can depend on that.
    pub(crate) fn pinned(&self) -> bool {
        self.style.pin().is_some() && !self.covers && !self.layer
    }
    fn pin_on(&self, a: Axis) -> Align {
        val(self.style.pin(), Align::Start.into()).on(a)
    }
    fn pin_len(&self, a: Axis) -> Len {
        match self.len(a) {
            Len::Fit if self.pin_on(a) == Align::Stretch => Len::Fill(1.0),
            l => l,
        }
    }
    /// Which bytes of the text this is part of are its own.
    fn part(&self) -> Option<(Rc<El>, Range<usize>)> {
        let (p, i) = (self.parent.upgrade()?, val(self.style.part(), Num(0.0)).0 as usize);
        let parts = p.style.spans()?.get();
        let from = parts[..i].iter().map(|p| p.text.get().len()).sum();
        Some((p, from..from + parts[i].text.get().len()))
    }
    /// What it says, and its colour if it has one.
    pub(crate) fn said(&self) -> Option<(crate::Str, Option<crate::theme::Color>)> {
        let p = self.parent.upgrade()?.style.spans()?.get();
        let p = &p[val(self.style.part(), Num(0.0)).0 as usize];
        Some((p.text.get(), p.style.color().map(|c| c.get().first())))
    }
    /// Where that is in the text, a rectangle for each line it's on. On a curve it's nowhere in particular.
    pub(crate) fn pieces(&self) -> Vec<Rect> {
        let Some((p, part)) = self.part() else {
            return Vec::new();
        };
        let ([left, top, ..], lines) = (p.pad(), p.lines());
        if lines.curved() {
            return Vec::new();
        }
        lines
            .stretches(part)
            .into_iter()
            .map(|(x, w, base)| Rect::new(left + x, top + base - lines.ascent(), w, lines.line_height()))
            .collect()
    }
    fn part_box(&self) -> Rect {
        self.pieces()
            .into_iter()
            .reduce(Rect::union)
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
    }
    /// All of the window, or as big as what's in it if it's next to something.
    fn layer_size(self: &Rc<Self>, a: Axis, by: &Rc<El>) -> f32 {
        let all = if a == X { Live::w() } else { Live::h() };
        if self.style.at().is_none() {
            return all;
        }
        let beside = matches!(self.style.at().map(Val::get), Some(Side::Before | Side::After));
        let least = if val(self.style.align(), Align::Start) == Align::Stretch && beside == (a == Y) {
            by.size(a)
        } else {
            0.0
        };
        self.limit(
            a,
            self.styled(a)
                .unwrap_or_else(|| if a == X { self.max_w() } else { self.nat_h() })
                .max(least),
        )
        .min(all - 2.0 * self.margin(a))
    }
    fn margin(&self, a: Axis) -> f32 {
        let s = Window::signal().peek().safe;
        2.0 + if a == X { s[0].max(s[2]) } else { s[1].max(s[3]) }
    }
    /// Where a layer goes, next to `by`. Only what's drawn asks, so nothing's size can depend on it.
    pub(crate) fn beside(self: &Rc<Self>, by: Rect) -> (f64, f64) {
        let Some(side) = self.style.at().map(Val::get) else {
            return (0.0, 0.0);
        };
        let away = units(val(self.style.away(), Len::U(1.0)));
        let main = if matches!(side, Side::Before | Side::After) {
            X
        } else {
            Y
        };
        let part = |r: Rect, a: Axis| if a == X { (r.x, r.w) } else { (r.y, r.h) };
        let along = |a: Axis| {
            let ((at, long), size, margin) = (part(by, a), self.size(a), self.margin(a));
            let last = (if a == X { Live::w() } else { Live::h() }) - margin - size;
            let to = if a == main {
                let (first, second) = (at - away - size, at + long + away);
                let (want, other) = if matches!(side, Side::Above | Side::Before) {
                    (first, second)
                } else {
                    (second, first)
                };
                let fits = |v: f32| v >= margin && v <= last;
                if fits(want) || !fits(other) { want } else { other }
            } else {
                match val(self.style.align(), Align::Start) {
                    Align::Center => at + (long - size) / 2.0,
                    Align::End => at + long - size,
                    _ => at,
                }
            };
            to.min(last).max(margin) as f64
        };
        (along(X), along(Y))
    }
    /// How far anything in here sticks out of it along `a`, before and after, without what little is drawn around each. A layer
    /// shows wherever this is, so that's endless. `whole` says whether it's sure to be as large as its content, and sizes are only
    /// asked for where that's not so: rows can be many, and most hold what's in them.
    fn sticks_out(self: &Rc<Self>, a: Axis, whole: bool) -> (f32, f32) {
        let (s, mut out) = (&self.style, (0.0f32, 0.0f32));
        let past = |all: Rect| match a {
            X => (-all.x, all.right() - self.w()),
            Y => (-all.y, all.bottom() - self.h()),
        };
        if s.shadow().is_some_and(|d| d.get().0 > 4.0) {
            out = past(
                self.painted()
                    .iter()
                    .map(Item::bounds)
                    .fold(Rect::new(0.0, 0.0, 0.0, 0.0), Rect::union),
            )
        }
        if self.kind != Kind::Text && !self.is_covered() {
            let whole = whole && a == Y && self.kind != Kind::Grid;
            let cut = self.scroll.is_some() || val(s.clip(), false);
            let shapes = |k: &El| k.mask || matches!(k.kind, Kind::Fill | Kind::Stroke);
            for (i, k) in self.children().0.iter().enumerate().filter(|k| !shapes(k.1)) {
                let mut by = if k.layer {
                    (f32::INFINITY, f32::INFINITY)
                } else {
                    crate::deep(|| k.sticks_out(a, self.is_whole(k, whole)))
                };
                if cut && by.0.max(by.1) < f32::INFINITY {
                    continue;
                }
                // An icon in a button, say.
                let fits =
                    || a == Y && self.kind == Kind::H && k.own_size(Y).zip(self.styled(Y)).is_some_and(|(k, h)| k <= h);
                if !k.in_flow() || !(whole && !matches!(k.len(Y), Len::Pct(_)) || fits()) {
                    let at = a.of(self.positions().at[i]) as f32;
                    by = (by.0 - at, by.1 + at + k.size(a) - self.size(a))
                }
                out = (out.0.max(by.0), out.1.max(by.1))
            }
        }
        if let Some(p) = s.pose().map(Val::get).filter(|p| *p != Pose::default())
            && out.0.max(out.1) < f32::INFINITY
        {
            let (own, more) = (Rect::new(0.0, 0.0, self.w(), self.h()), out.0 + out.1);
            out = past(Form::new(&p, own).bounds(match a {
                X => Rect::new(-out.0, 0.0, own.w + more, own.h),
                Y => Rect::new(0.0, -out.0, own.w, own.h + more),
            }))
        }
        let (by, blur) = (a.of(self.moved()) as f32, Haze::of(s.blur()).most() * REACH);
        (out.0 + blur - by, out.1 + blur + by)
    }
    /// Whether a child is as high as its content, given whether this is.
    fn is_whole(&self, k: &Rc<El>, whole: bool) -> bool {
        k.scroll.is_none()
            && k.limits(Y).1 == f32::INFINITY
            && match k.len(Y) {
                Len::Fit => whole || self.kind == Kind::V,
                Len::Fill(_) => whole,
                _ => false,
            }
    }
    fn compute_strays(self: &Rc<Self>) -> f32 {
        let by = self
            .parent
            .upgrade()
            .map(|p| self.sticks_out(p.along(), p.is_whole(self, false)));
        by.is_some_and(|by| by.0.max(by.1) as f64 > SLACK) as u8 as f32
    }
    pub(crate) fn is_stray(self: &Rc<Self>) -> bool {
        self.strays() > 0.0
    }

    /// Only heights that share space need their siblings.
    pub(crate) fn shares_height(&self) -> bool {
        matches!(self.len(Y), Len::Fill(_) | Len::Pct(_)) || self.scrolls(Y)
    }
    /// A size that style alone decides.
    fn styled(&self, a: Axis) -> Option<f32> {
        match self.len(a) {
            l @ (Len::U(_) | Len::Hairline) => Some(self.limit(a, units(l))),
            _ => None,
        }
    }

    /// The same, and an icon's, which has nothing in it to ask. It may still be stretched.
    fn own_size(&self, a: Axis) -> Option<f32> {
        self.styled(a).or_else(|| {
            (self.kind == Kind::Icon && self.slow.is_none() && matches!(self.len(a), Len::Fit))
                .then(|| self.limit(a, self.icon_size() + if a == X { self.pad_x() } else { self.pad_y() }))
        })
    }

    /// A property's node by name, if it has one.
    pub(crate) fn property_id(&self, name: &str) -> Option<Id> {
        use Slot::*;
        let all = [
            ("min_w", min_w),
            ("max_w", max_w),
            ("w", w),
            ("nat_h", nat_h),
            ("h", h),
            ("offer_w", offer_w),
            ("offer_h", offer_h),
            ("main", main),
            ("positions", positions),
            ("paint", paint),
        ];
        all.iter().find(|p| p.0 == name).and_then(|p| self.slots.get(p.1))
    }

    /// How far it's drawn from where it was laid out, along with all that's in it.
    pub(crate) fn moved(&self) -> (f64, f64) {
        let by = |v: Option<&Val<Len>>| v.map_or(0.0, |v| units(v.get())) as f64;
        (by(self.style.dx()), by(self.style.dy()))
    }
    /// Where this is in its parent.
    pub(crate) fn offset(self: &Rc<Self>) -> (f64, f64) {
        let Some(p) = self.parent.upgrade().filter(|_| !self.covers) else {
            return (0.0, 0.0);
        };
        p.children();
        p.positions().at[self.index.get()]
    }
    pub(crate) fn size(self: &Rc<Self>, a: Axis) -> f32 {
        if a == X { self.w() } else { self.h() }
    }

    /// Whether anything in here can't be shown yet. Asks only what text says, never how big anything is.
    /// `deferred` says whether one that isn't measured counts. It doesn't for what's still to go in: only what's in is measured.
    fn waits(self: &Rc<Self>, deferred: bool) -> bool {
        if !self.is_ready() {
            return deferred;
        }
        val(self.style.waiting(), false)
            | match self.kind {
                Kind::Input if self.style.value().is_none_or(|v| v.it().is_empty()) => self.hint().pending,
                Kind::Text | Kind::Input => self.shaped().pending,
                Kind::Img => self.picture().is_some_and(|p| p.pending),
                // Asks everything, even once the answer is known and behind fallbacks of their own, so it all loads
                // at the same time. Only a picture with a fallback is left until it's seen.
                _ => {
                    fn late(c: &Child) -> bool {
                        match c {
                            Child::Late => true,
                            Child::Slot(s) => s.it().iter().any(late),
                            Child::Rows(r) => r.built().iter().any(late),
                            Child::El(_) | Child::Fails(..) => false,
                        }
                    }
                    let kids = self.children();
                    let ask = kids
                        .0
                        .iter()
                        .filter(|k| k.kind != Kind::Img || k.style.fallback().is_none());
                    let any = ask.fold(false, |any, k| k.holds_up(deferred) | any);
                    any || matches!(self.content(), Content::Live(c) if c.iter().any(late))
                }
            }
    }
    /// Whether what's around it has to wait for this, rather than this showing something else meanwhile.
    fn holds_up(self: &Rc<Self>, deferred: bool) -> bool {
        self.waits(deferred) && self.style.fallback().is_none() && !self.has_failed()
    }
    /// Whether something that's about to go in here still waits. How long measuring it takes is only known once it's in.
    pub(crate) fn any_waits(kids: &[Child]) -> bool {
        kids.iter().fold(false, |any, c| match c {
            Child::Late => true, Child::El(e) => (e.kind != Kind::Img || e.style.fallback().is_none()) && e.holds_up(false),
            Child::Slot(s) => Self::any_waits(&s.it()), Child::Rows(r) => r.built().iter().any(|c| Self::any_waits(core::slice::from_ref(c))), Child::Fails(..) => false,
        } | any)
    }
    /// The first time it waits for everything. After that only values that are still to come bring the fallback back, as
    /// when it's another page that shows: see `late`.
    /// A picture's own fallback is only about that picture, so it comes back for the next one.
    fn compute_suspended(self: &Rc<Self>) -> f32 {
        let Some(cover) = &self.cover else { return 0.0 };
        let now = if self.kind == Kind::Img {
            self.waits(true) as u8 as f32
        } else if !self.is_ready() {
            1.0
        } else if self.has_failed() {
            2.0
        } else if self.style.fallback().is_none() {
            0.0
        } else if cover.settled.get() {
            self.has_late() as u8 as f32
        } else {
            let waits = self.waits(true);
            cover.settled.set(!waits);
            waits as u8 as f32
        };
        if now > 0.0 {
            cover.opened.set(f64::INFINITY)
        } else if cover.opened.get() == f64::INFINITY {
            cover.opened.set(*clocks().now.peek())
        }
        // What it was still shows while it's only being measured, unless there's something else in it now.
        let late = self.keeps();
        self.waits_for(Why::Slow, late);
        self.waits_for(Why::Hidden, now > 0.0 && !late);
        now
    }

    fn compute_children(self: &Rc<Self>) -> Kids {
        let (mut out, mut skips) = (Vec::new(), Vec::new());
        if let Content::Live(kids) = self.content() {
            kids.iter().for_each(|c| c.flatten(&mut out, &mut skips))
        }
        Kids::new(out, skips)
    }

    /// Strokes and fills follow their container's shape and take no part in layout.
    pub fn in_flow(&self) -> bool {
        !matches!(self.kind, Kind::Fill | Kind::Stroke) && !self.covers && !self.layer && self.style.pin().is_none()
    }
    fn flow(self: &Rc<Self>) -> Vec<Rc<El>> {
        self.children().0.iter().filter(|c| c.in_flow()).cloned().collect()
    }

    /// Left, top, right, bottom.
    pub fn pad(&self) -> [f32; 4] {
        let s = &self.style;
        let all = val(s.pad(), Len::U(0.0));
        let (x, y) = (val(s.px(), all), val(s.py(), all));
        [val(s.pl(), x), val(s.pt(), y), val(s.pr(), x), val(s.pb(), y)].map(units)
    }
    fn pad_x(&self) -> f32 {
        let p = self.pad();
        p[0] + p[2]
    }
    fn pad_y(&self) -> f32 {
        let p = self.pad();
        p[1] + p[3]
    }
    pub(crate) fn gap(&self) -> f32 {
        units(val(self.style.gap(), Len::U(0.0)))
    }
    fn gaps(&self, n: usize) -> f32 {
        self.gap() * n.saturating_sub(1) as f32
    }
    fn len(&self, a: Axis) -> Len {
        // Unbounded room, passed on as a size, says nothing.
        match val(if a == X { self.style.w() } else { self.style.h() }, Len::Fit) {
            Len::U(u) if !u.is_finite() => Len::Fit,
            // Pictures have no size of their own, so unless its height or its tiles say, it's as wide as there's room for.
            Len::Fit
                if self.kind == Kind::Img
                    && a == X
                    && !matches!(self.fits(), Fit::Tiled(_))
                    && (self.fits() == Fit::TileY || self.styled(Y).is_none()) =>
            {
                Len::Fill(1.0)
            }
            l => l,
        }
    }
    fn limits(&self, a: Axis) -> (f32, f32) {
        let (min, max) = if a == X {
            (self.style.min_w(), self.style.max_w())
        } else {
            (self.style.min_h(), self.style.max_h())
        };
        (
            min.map(|v| units(v.get())).filter(|v| v.is_finite()).unwrap_or(0.0),
            max.map_or(f32::INFINITY, |v| units(v.get())),
        )
    }
    fn limit(&self, a: Axis, v: f32) -> f32 {
        let (min, max) = self.limits(a);
        v.min(max).max(min)
    }
    fn natural(self: &Rc<Self>, a: Axis, narrow: bool, content: impl FnOnce() -> f32) -> f32 {
        // What failed may be gone altogether, so there has to be room for what says so.
        let content = || {
            let v = content();
            let fails = self.style.failed().is_some() && self.suspended() > 1.0;
            match fails.then(|| self.cover()).flatten() {
                Some(c) if a == Y => v.max(c.nat_h()),
                Some(c) => v.max(if narrow { c.min_w() } else { c.max_w() }),
                None => v,
            }
        };
        let Some(s) = &self.slow else {
            return self.limit(a, content());
        };
        if *s.phase.it() >= if a == X { Phase::Widths } else { Phase::Done } {
            let v = content();
            if !narrow {
                let (w, h) = s.known.get().unwrap_or_default();
                s.known.set(Some(if a == X { (v, h) } else { (w, v) }))
            }
            return self.limit(a, v);
        }
        self.limit(
            a,
            if narrow {
                0.0
            } else if let Some(k) = s.known.get() {
                a.of((k.0 as f64, k.1 as f64)) as f32
            } else {
                self.cover().map_or(0.0, |c| if a == X { c.max_w() } else { c.nat_h() })
            },
        )
    }
    fn compute_measured(self: &Rc<Self>) -> f32 {
        for k in self.children().0.iter().filter(|k| k.slow.is_none()) {
            k.measured();
        }
        if self.slow.is_none() {
            self.max_w_of_content();
            self.min_w_of_content();
        }
        0.0
    }
    fn compute_solved(self: &Rc<Self>) -> f32 {
        for k in self.children().0.iter().filter(|k| k.slow.is_none()) {
            k.solved();
        }
        if self.slow.is_none() {
            self.nat_h_of_content();
        }
        0.0
    }
    pub(crate) fn wraps(&self) -> bool {
        self.kind == Kind::H && val(self.style.wrap(), Wrap::Off) != Wrap::Off
    }
    /// Which way children go.
    pub(crate) fn along(&self) -> Axis {
        if self.kind == Kind::H { X } else { Y }
    }
    /// Whether what's inside can move along `a`. Left to itself that's the way it grows, which for a row that wraps is down.
    pub(crate) fn scrolls(&self, a: Axis) -> bool {
        self.scroll.is_some()
            && match val(self.style.scroll(), Scroll::Off) {
                Scroll::Off => false,
                Scroll::Both => true,
                Scroll::Only(only) => a == only,
                Scroll::Along => a == if self.wraps() { Y } else { self.along() },
            }
    }
    /// What a list here moves in, if style alone says how much of it shows and that nothing's place or width depends on
    /// every row: then only those near the view need to exist.
    pub(crate) fn window(self: &Rc<Self>) -> Option<Rc<El>> {
        let a = self.along();
        let starts = |e: &El| val(e.style.justify(), Align::Start) == Align::Start;
        if self.kind == Kind::Grid {
            // As tall as its rows make it, or it's them that go by how tall it is. Where things are in it is up to its layout.
            if self.scrolls(X) || !self.definite(X) || !self.scrolls(Y) && self.definite(Y) {
                return None;
            }
        } else if self.wraps() || !starts(self) || !self.definite(a.other()) {
            return None;
        }
        let mut at = self.clone();
        while !at.scrolls(a) {
            if at.layer {
                return None;
            }
            let p = at.parent.upgrade()?;
            let settled = !at.covers
                && !at.pinned()
                && !p.wraps()
                && p.kind != Kind::Grid
                && if p.along() == a {
                    starts(&p)
                } else {
                    !matches!(at.cross_align(&p), Align::Center | Align::End)
                };
            if !settled {
                return None;
            }
            at = p;
        }
        Some(at)
    }
    /// The loop that's all there is in this grid, if only its rows near the view are built, and where all of them go across.
    fn tiled(self: &Rc<Self>) -> Option<(Rc<Rows>, Rc<Across>)> {
        fn find(c: &Child) -> Option<Rc<Rows>> {
            match c {
                Child::Rows(r) => Some(r.clone()),
                Child::Slot(s) => s.it().iter().find_map(find),
                _ => None,
            }
        }
        let Content::Live(kids) = self.content() else {
            return None;
        };
        if self.kind != Kind::Grid {
            return None;
        }
        let list = kids.iter().find_map(find)?;
        Some((list.clone(), list.across()?))
    }
    /// Whether a loop is all there is in here.
    pub(crate) fn is_only(self: &Rc<Self>, list: &Rows) -> bool {
        fn only(c: &Child, list: &Rows) -> bool {
            match c {
                Child::Rows(r) => core::ptr::eq(&**r, list),
                Child::Slot(s) => s.it().iter().all(|c| only(c, list)),
                Child::El(e) => !e.in_flow(),
                Child::Late | Child::Fails(..) => true,
            }
        }
        matches!(self.content(), Content::Live(kids) if kids.iter().all(|c| only(c, list)))
    }
    /// How much of what's inside can show at once along `a`, without asking what that is. A scroller that fits its content counts as full.
    pub(crate) fn view(self: &Rc<Self>, a: Axis) -> f32 {
        if self.definite(a) {
            return self.size(a);
        }
        let offer = self
            .parent
            .upgrade()
            .map_or(f32::INFINITY, |p| if a == X { p.offer_w() } else { p.offer_h() });
        self.limit(a, offer)
    }
    /// How this element sits across its parent.
    pub(crate) fn cross_align(&self, parent: &El) -> Align {
        let own = self.style.place().map(Val::get);
        own.unwrap_or_else(|| {
            val(
                parent.style.align(),
                if parent.kind == Kind::H {
                    Align::Center
                } else {
                    Align::Stretch
                },
            )
        })
    }
    /// How it sits in its cell of a grid, which fills it unless something says otherwise.
    fn cell_align(&self, a: Axis, grid: &El) -> Align {
        let own = self.style.place().map(Val::get);
        own.unwrap_or_else(|| {
            val(
                if a == X {
                    grid.style.justify()
                } else {
                    grid.style.align()
                },
                Align::Stretch,
            )
        })
    }
    fn stretches(&self, a: Axis, parent: &El) -> bool {
        match self.len(a) {
            Len::Fill(_) => true,
            Len::Fit => {
                (if parent.kind == Kind::Grid {
                    self.cell_align(a, parent)
                } else {
                    self.cross_align(parent)
                }) == Align::Stretch
            }
            _ => false,
        }
    }

    /// Whether this size comes from above rather than from content. Decided by style alone.
    pub(crate) fn definite(&self, a: Axis) -> bool {
        let Some(p) = self.parent.upgrade() else { return true };
        if self.layer {
            return self.style.at().is_none() || self.styled(a).is_some();
        }
        if self.covers {
            return p.definite(a);
        }
        if self.pinned() {
            return match self.pin_len(a) {
                Len::Fit => false,
                Len::Fill(_) | Len::Pct(_) => p.definite(a),
                _ => true,
            };
        }
        let main = (p.kind == Kind::H) == (a == X);
        match self.len(a) {
            Len::U(_) | Len::Hairline => true,
            // A cell can be, whatever the grid is. Which row it's in may depend on how wide the grid is.
            l if p.kind == Kind::Grid => {
                (l != Len::Fit || self.stretches(a, &p))
                    && p.arranger().settled(a, p.definite(a) && !p.scrolls(a))
                    && (a == X || p.definite(X))
            }
            Len::Fill(_) | Len::Fit if p.scrolls(a) => false,
            // Lines are as tall as what's on them.
            _ if a == Y && p.wraps() => false,
            Len::Fill(_) | Len::Pct(_) => p.definite(a),
            Len::Fit => !main && self.stretches(a, &p) && p.definite(a),
        }
    }
    /// The width inside, and what it offers. One that's `deferred` has those stay as they are until it's done: see `slow.rs`.
    pub(crate) fn free_room(self: &Rc<Self>) -> (f32, f32) {
        ((self.w() - self.pad_x()).max(0.0), self.free_w())
    }
    fn held(&self) -> Option<(f32, f32)> {
        *self.slow.as_ref()?.room.it()
    }
    fn compute_offer_w(self: &Rc<Self>) -> f32 {
        self.held().map_or_else(|| self.free_w(), |r| r.1)
    }
    fn free_w(self: &Rc<Self>) -> f32 {
        let outer = match self.parent.upgrade() {
            Some(_) if let Some(w) = self.styled(X) => w,
            Some(_) if self.layer => self.limit(
                X,
                Live::w()
                    - if self.style.at().is_some() {
                        2.0 * self.margin(X)
                    } else {
                        0.0
                    },
            ),
            Some(p) if !self.definite(X) => self.limit(X, p.offer_w()),
            _ => self.w(),
        };
        (outer - self.pad_x()).max(0.0)
    }
    fn compute_offer_h(self: &Rc<Self>) -> f32 {
        if !self.definite(Y) {
            return f32::INFINITY;
        }
        if let Some(column) = self.contradiction() {
            crate::reactive::warn(alloc::format!(
                "circular layout: `space.h` in element #{} depends on the width of column #{}, which depends on its content. Treating the height as unbounded. To fix this, give the column a width.",
                self.id,
                column.id
            ));
            return f32::INFINITY;
        }
        (self.h() - self.pad_y()).max(0.0)
    }
    /// Whether the height wanted depends on the width given.
    fn bends(self: &Rc<Self>) -> bool {
        match self.kind {
            Kind::Input => self.wraps_text(),
            Kind::Text => {
                !val(self.style.nowrap(), false) && self.style.path().is_none() && {
                    let s = self.shaped();
                    s.min < s.max
                }
            }
            Kind::Img => true,
            // Which row something is in can depend on how many columns fit.
            Kind::Grid => true,
            Kind::V | Kind::H => self.wraps() || self.flow().iter().any(|k| k.styled(Y).is_none() && k.bends()),
            _ => false,
        }
    }
    /// The column, if any, whose content decides both its width and what's left of its height for this.
    fn contradiction(self: &Rc<Self>) -> Option<Rc<El>> {
        let p = self.parent.upgrade().filter(|_| !self.layer)?;
        match self.len(Y) {
            Len::U(_) | Len::Hairline => None,
            Len::Fill(_)
                if p.kind == Kind::V
                    && !p.definite(X)
                    && p.flow().iter().any(|k| k.len(Y) == Len::Fit && k.bends()) =>
            {
                Some(p)
            }
            _ => p.contradiction(),
        }
    }

    fn compute_min_w(self: &Rc<Self>) -> f32 {
        self.content_width(true)
    }
    fn compute_max_w(self: &Rc<Self>) -> f32 {
        self.content_width(false)
    }
    fn content_width(self: &Rc<Self>, narrow: bool) -> f32 {
        self.natural(X, narrow, || {
            self.pad_x()
                + match self.kind {
                    Kind::Grid if narrow && self.scrolls(X) => 0.0,
                    Kind::Grid => ends(&self.arranged(X, if narrow { Room::Least } else { Room::Most }, 0.0)),
                    Kind::V | Kind::H => {
                        // What scrolls can always be narrower.
                        if narrow && self.scrolls(X) {
                            return 0.0;
                        }
                        // A row that's only partly built doesn't bend: its columns are where the list says they are.
                        let narrow = narrow && !(self.kind == Kind::H && self.lists());
                        let width = |k: &Rc<El>| if narrow { k.min_w() } else { k.max_w() };
                        let stacked = self.kind == Kind::V || (narrow && self.wraps());
                        if stacked {
                            self.flow().iter().map(width).fold(0.0, f32::max)
                        } else {
                            self.total(width)
                        }
                    }
                    Kind::Text if self.style.path().is_some() => self.track().w,
                    // What's cut off can be cut shorter.
                    Kind::Text if narrow && val(self.style.lines(), Num(0.0)).0 == 1.0 => 0.0,
                    Kind::Text if narrow && !val(self.style.nowrap(), false) => self.shaped().min,
                    Kind::Text => self.shaped().max,
                    Kind::Input => {
                        if narrow {
                            0.0
                        } else {
                            48.0
                        }
                    }
                    Kind::Icon => self.icon_size(),
                    // A picture gives way before anything spills over, and keeps its shape.
                    Kind::Img if narrow => 0.0,
                    Kind::Img => match (self.fits(), self.styled(Y)) {
                        (Fit::Tiled(w), _) => w,
                        (Fit::TileY, _) | (_, None) => 0.0,
                        (_, Some(h)) => (h - self.pad_y()).max(0.0) * self.aspect().unwrap_or(0.0),
                    },
                    Kind::Fill | Kind::Stroke | Kind::Layer | Kind::Mask | Kind::Part => 0.0,
                }
        })
    }
    /// The picture, asked for if this is the first anyone's heard of it.
    pub(crate) fn picture(&self) -> Option<image::Known> {
        // No size is known yet. What style says is a good guess, and it's never bigger than the window.
        let room = match (self.styled(X), self.styled(Y)) {
            (None, None) => (Live::w(), 0.0),
            (w, h) => (w.unwrap_or(0.0), h.unwrap_or(0.0)),
        };
        Some(image::get(&self.style.src()?.get(), room))
    }
    /// What it's said to be, or else that of the picture once it's here.
    fn aspect(&self) -> Option<f32> {
        let known = self.picture()?.aspect;
        self.style.aspect().map(|a| a.get().0).filter(|a| *a > 0.0).or(known)
    }
    fn fits(&self) -> Fit {
        val(self.style.fit(), Fit::Cover)
    }
    pub(crate) fn icon_size(&self) -> f32 {
        val(self.style.size(), Num(5.0)).0
    }

    pub(crate) fn inner_w(self: &Rc<Self>) -> f32 {
        self.held().map_or_else(|| (self.w() - self.pad_x()).max(0.0), |r| r.0)
    }
    fn inner_h(self: &Rc<Self>) -> f32 {
        (self.h() - self.pad_y()).max(0.0)
    }

    fn compute_w(self: &Rc<Self>) -> f32 {
        let p = self
            .parent
            .upgrade()
            .expect("only the stage asks about what nothing is around");
        let cell = (p.kind == Kind::Grid).then(|| {
            if let Some((list, across)) = p.tiled() {
                list.row(self).map_or(0.0, |i| across.xs[i].size)
            } else {
                p.children();
                p.cells_x()[self.index.get()].size
            }
        });
        if let Len::Pct(f) = self.len(X) {
            return self.limit(X, f * cell.unwrap_or_else(|| p.inner_w()));
        }
        if p.kind == Kind::H {
            p.children();
            return p.main().sizes[self.index.get()];
        }
        let full = cell.unwrap_or_else(|| p.inner_w());
        // Sideways there's room for whatever can't bend.
        let full = if p.scrolls(X) && self.stretches(X, &p) {
            full.max(self.min_w())
        } else {
            full
        };
        self.limit(
            X,
            match self.len(X) {
                _ if self.stretches(X, &p) => full,
                _ => self.max_w().min(self.min_w().max(full)),
            },
        )
    }

    fn compute_nat_h(self: &Rc<Self>) -> f32 {
        let h = self.settled_h();
        let waits = match self.kind {
            Kind::Img => self.picture().is_some_and(|p| p.pending),
            Kind::Text => self.shaped().pending,
            _ => self.style.fallback().is_some() && self.is_covered(),
        };
        self.arrive(h, waits)
    }
    /// What waited for something grows to the height it has with that, so nothing around it jumps. If it never had to wait, it's
    /// that tall from the start, and so it is if nobody saw it wait.
    fn arrive(&self, h: f32, waits: bool) -> f32 {
        if waits {
            self.late
                .get_or_init(Default::default)
                .set(Some(Grows { from: h, since: None }));
            return h;
        }
        let Some((late, Grows { from, since })) = self.late.get().and_then(|l| Some((l, l.get()?))) else {
            return h;
        };
        let now = *clocks().now.peek();
        let mut around = core::iter::successors(self.parent.upgrade(), |e| e.parent.upgrade());
        if since.is_none()
            && around.any(|e| e.style.fallback().is_some() && e.cover.as_ref().is_some_and(|c| c.opened.get() >= now))
        {
            late.set(None);
            return h;
        }
        let since = since.unwrap_or(now);
        let motion = Scope::run(self.scope, ctx::<Motions>).it().arriving.clone();
        match motion.at(now - since) {
            Some(t) if from != h && !Live::reduced_motion() => {
                late.set(Some(Grows {
                    from,
                    since: Some(since),
                }));
                clocks().now.it();
                from + (h - from) * t
            }
            _ => {
                late.set(None);
                h
            }
        }
    }
    fn settled_h(self: &Rc<Self>) -> f32 {
        self.natural(Y, false, || {
            self.pad_y()
                + match self.kind {
                    Kind::V => self.total(El::nat_h),
                    Kind::Grid if let Some((list, _)) = self.tiled() => list.down().map_or(0.0, |d| d.end),
                    Kind::Grid => ends(&self.arranged(Y, Room::Most, self.inner_w())),
                    Kind::H if !self.wraps() => self.flow().iter().map(El::nat_h).fold(0.0, f32::max),
                    Kind::H => {
                        let lines = self.line_heights();
                        self.gaps(lines.len()) + lines.iter().sum::<f32>()
                    }
                    Kind::Text | Kind::Input => self.lines().height,
                    Kind::Icon => self.icon_size(),
                    Kind::Img => self.aspect().map_or(0.0, |a| {
                        let w = if let Fit::Tiled(w) = self.fits() {
                            w
                        } else {
                            self.inner_w()
                        };
                        w / a
                    }),
                    Kind::Fill | Kind::Stroke | Kind::Layer | Kind::Mask | Kind::Part => 0.0,
                }
        })
    }
    /// What children come to along this element, gaps and rows that aren't built included.
    fn total(self: &Rc<Self>, size: impl Fn(&Rc<El>) -> f32) -> f32 {
        let (kids, gap) = (self.children(), self.gap() as f64);
        let sum = kids
            .0
            .iter()
            .filter(|k| k.in_flow())
            .map(|k| size(k) as f64 + gap)
            .sum::<f64>()
            + kids.skipped();
        (sum - gap).max(0.0) as f32
    }
    /// Whether some of what's inside may be rows that aren't built. Doesn't ask which.
    fn lists(self: &Rc<Self>) -> bool {
        fn any(c: &Child) -> bool {
            match c {
                Child::Rows(r) => r.window().is_some(),
                Child::Slot(s) => s.it().iter().any(any),
                _ => false,
            }
        }
        matches!(self.content(), Content::Live(c) if c.iter().any(any))
    }
    fn compute_line_heights(self: &Rc<Self>) -> Vec<f32> {
        let kids = self.flow();
        let main = self.main();
        let mut out = Vec::new();
        for k in kids {
            let line = main.line[k.index.get()];
            if line >= out.len() {
                out.resize(line + 1, 0.0)
            }
            out[line] = f32::max(out[line], k.nat_h());
        }
        out
    }

    fn compute_h(self: &Rc<Self>) -> f32 {
        let p = self
            .parent
            .upgrade()
            .expect("only the stage asks about what nothing is around");
        if p.kind == Kind::V {
            if let Len::Pct(f) = self.len(Y) {
                return self.limit(Y, f * p.inner_h());
            }
            p.children();
            return p.main().sizes[self.index.get()];
        }
        let full = || {
            if p.kind == Kind::Grid {
                p.children();
                p.cells_y()[self.index.get()].size
            } else if p.wraps() {
                p.line_heights()[p.main().line[self.index.get()]]
            } else if p.scrolls(Y) {
                p.inner_h().max(self.nat_h())
            } else {
                p.inner_h()
            }
        };
        match self.len(Y) {
            Len::Pct(f) => self.limit(Y, f * full()),
            Len::Fill(_) | Len::Fit if self.stretches(Y, &p) => self.limit(Y, full()),
            _ => self.nat_h(),
        }
    }

    /// Shares out the main axis. Solved directly, with no repeated clamping.
    fn compute_main(self: &Rc<Self>) -> Main {
        let all = self.children();
        let kids = all.0.clone();
        let mut out = Main {
            sizes: alloc::vec![0.0; kids.len()],
            line: alloc::vec![0; kids.len()],
        };
        let a = if self.kind == Kind::H { X } else { Y };
        let natural = |k: &Rc<El>| if a == X { k.max_w() } else { k.nat_h() };
        let full = if a == X { self.inner_w() } else { self.inner_h() };
        if self.wraps() {
            // Fills break onto lines at their least width, then share what's left of their line.
            let (gap, mut x, mut line) = (self.gap(), 0.0, 0);
            let mut grow: Vec<(usize, f32, f32, f32)> = Vec::new();
            let settle = |grow: &mut Vec<_>, x: f32, sizes: &mut [f32]| {
                let fixed = x - gap - grow.iter().map(|g: &(usize, f32, f32, f32)| g.2).sum::<f32>();
                let level = fill_level(grow, full - fixed);
                for (i, weight, lo, hi) in grow.drain(..) {
                    sizes[i] = (weight * level).min(hi).max(lo)
                }
            };
            for (i, k) in kids.iter().enumerate().filter(|k| k.1.in_flow()) {
                let share = if let Len::Fill(weight) = k.len(a) {
                    Some((weight, k.limits(a)))
                } else {
                    None
                };
                let size = match k.len(a) {
                    Len::Pct(f) => k.limit(a, f * full),
                    _ if let Some((_, (lo, _))) = share => lo,
                    _ => natural(k).min(full.max(k.min_w())),
                };
                if x > 0.0 && x + size > full + 0.0025 {
                    settle(&mut grow, x, &mut out.sizes);
                    x = 0.0;
                    line += 1
                }
                if let Some((weight, (lo, hi))) = share {
                    grow.push((i, weight, lo, hi))
                }
                x += size + gap;
                (out.sizes[i], out.line[i]) = (size, line);
            }
            settle(&mut grow, x, &mut out.sizes);
            return out;
        }
        // In a scrolling column everything is its natural size, and a fill also takes what's left of the view.
        let shares = !self.scrolls(a);
        let (mut used, mut grow, mut shrink) = (
            self.gaps(self.flow().len()) + all.skipped() as f32,
            Vec::new(),
            Vec::new(),
        );
        for (i, k) in kids.iter().enumerate().filter(|k| k.1.in_flow()) {
            match k.len(a) {
                Len::Fill(weight) => {
                    let (lo, hi) = k.limits(a);
                    grow.push((i, weight, if shares { lo } else { natural(k) }, hi));
                    continue;
                }
                Len::Pct(f) => out.sizes[i] = k.limit(a, f * full),
                Len::U(_) | Len::Hairline => out.sizes[i] = natural(k),
                _ => {
                    out.sizes[i] = natural(k);
                    let least = if a == X {
                        k.min_w()
                    } else if k.scrolls(Y) {
                        k.limits(Y).0
                    } else {
                        out.sizes[i]
                    };
                    shrink.push((i, out.sizes[i] - least));
                }
            }
            used += out.sizes[i];
        }
        let slack: f32 = shrink.iter().map(|s| s.1).sum();
        // Long sums don't come out the same twice.
        let over = if used - full <= full * 1e-6 {
            0.0
        } else {
            (used - full).clamp(0.0, slack)
        };
        if shares && over > 0.0 {
            for (i, give) in shrink {
                out.sizes[i] -= over * give / slack
            }
        }
        let level = fill_level(&grow, full - used);
        for (i, weight, lo, hi) in grow {
            out.sizes[i] = (weight * level).min(hi).max(lo)
        }
        out
    }

    /// What places the children of a grid.
    pub(crate) fn arranger(&self) -> Rc<dyn Arrange> {
        if let Some(l) = self.style.by() {
            return l.get().0;
        }
        Rc::new(Grid {
            cols: val(self.style.cols(), Tracks::from(Len::Fill(1.0))),
            rows: val(self.style.rows(), Tracks::from(Len::Fit)),
        })
    }
    /// A cell for each child. Those out of the flow have an empty one.
    fn arranged(self: &Rc<Self>, axis: Axis, room: Room, width: f32) -> Vec<Tile> {
        let all = self.children().0;
        let kids: Vec<_> = all.iter().filter(|k| k.in_flow()).map(|k| Kid::new(k, axis)).collect();
        let mut placed = self
            .arranger()
            .place(&Ask {
                axis,
                room,
                width,
                gap: self.gap(),
                kids: &kids,
            })
            .into_iter();
        all.iter()
            .map(|k| {
                if k.in_flow() {
                    placed.next().map_or(Tile::default(), |c| Tile {
                        size: c.size.max(0.0),
                        ..c
                    })
                } else {
                    Tile::default()
                }
            })
            .collect()
    }
    /// The same, from what a loop has of all its rows.
    fn picked(self: &Rc<Self>, list: &Rows, of: &[Tile]) -> Vec<Tile> {
        self.children()
            .0
            .iter()
            .map(|k| list.row(k).map_or(Tile::default(), |i| of[i]))
            .collect()
    }
    fn compute_cells_x(self: &Rc<Self>) -> Vec<Tile> {
        if let Some((l, across)) = self.tiled() {
            return self.picked(&l, &across.xs);
        }
        let w = self.inner_w();
        self.arranged(X, Room::Of(w), w)
    }
    fn compute_cells_y(self: &Rc<Self>) -> Vec<Tile> {
        if let Some((l, _)) = self.tiled()
            && let Some(d) = l.down()
        {
            return self.picked(&l, &d.cells);
        }
        self.arranged(
            Y,
            if self.scrolls(Y) {
                Room::Most
            } else {
                Room::Of(self.inner_h())
            },
            self.inner_w(),
        )
    }
    fn compute_cell_positions(self: &Rc<Self>) -> Placed {
        let ([left, top, ..], xs, ys, kids) = (self.pad(), self.cells_x(), self.cells_y(), self.children().0);
        let within = |k: &Rc<El>, a: Axis, cell: Tile| {
            cell.at
                + match k.cell_align(a, self) {
                    Align::Center => (cell.size - k.size(a)) / 2.0,
                    Align::End => cell.size - k.size(a),
                    _ => 0.0,
                }
        };
        let at = kids
            .iter()
            .enumerate()
            .map(|(i, k)| {
                if k.in_flow() {
                    (
                        (left
                            + within(
                                k,
                                X,
                                Tile {
                                    at: ys[i].x.unwrap_or(xs[i].at),
                                    ..xs[i]
                                },
                            )) as f64,
                        (top + within(k, Y, ys[i])) as f64,
                    )
                } else {
                    (0.0, 0.0)
                }
            })
            .collect();
        let end = self
            .tiled()
            .and_then(|t| t.0.down())
            .map_or_else(|| ends(&ys), |d| d.end);
        Placed {
            at,
            end: (top + end) as f64,
        }
    }

    fn compute_positions(self: &Rc<Self>) -> Placed {
        let mut out = if self.kind == Kind::Grid {
            self.compute_cell_positions()
        } else {
            self.compute_flow_positions()
        };
        for (k, at) in self.children().0.iter().zip(&mut out.at).filter(|k| k.0.pinned()) {
            let on = |a| match k.pin_on(a) {
                Align::Start | Align::Stretch => 0.0,
                Align::End => (self.size(a) - k.size(a)) as f64,
                _ => ((self.size(a) - k.size(a)) / 2.0) as f64,
            };
            *at = (on(X), on(Y));
        }
        out
    }
    fn compute_flow_positions(self: &Rc<Self>) -> Placed {
        if self.kind == Kind::Text {
            return Placed {
                at: self
                    .children()
                    .0
                    .iter()
                    .map(|k| {
                        let r = k.part_box();
                        (r.x as f64, r.y as f64)
                    })
                    .collect(),
                end: 0.0,
            };
        }
        let all = self.children();
        let (kids, mut skips) = (&all.0, all.skips().iter().peekable());
        let [left, top, ..] = self.pad();
        let (gap, row, justify) = (
            self.gap(),
            self.kind == Kind::H,
            val(self.style.justify(), Align::Start),
        );
        let flow: Vec<_> = kids.iter().filter(|k| k.in_flow()).collect();
        let wrapped = self.wraps().then(|| (self.main(), self.line_heights()));
        let line_of = |k: &El| wrapped.as_ref().map_or(0, |w| w.0.line[k.index.get()]);
        let size = |k: &Rc<El>| if row { k.w() } else { k.h() };
        let mut out = Placed {
            at: alloc::vec![(0.0, 0.0); kids.len()],
            end: 0.0,
        };
        let mut cross_at = 0.0;
        for on in flow.chunk_by(|a, b| line_of(a) == line_of(b)) {
            // Only reads the full size when something has to be placed against it.
            let spare = || {
                (if row { self.inner_w() } else { self.inner_h() })
                    - on.iter().map(|k| size(k)).sum::<f32>()
                    - self.gaps(on.len())
            };
            let (at, step) = match justify {
                Align::Center => (spare().max(0.0) / 2.0, gap),
                Align::End => (spare().max(0.0), gap),
                Align::Between if on.len() > 1 => (0.0, gap + spare().max(0.0) / (on.len() - 1) as f32),
                _ => (0.0, gap),
            };
            let height = if let Some((_, lines)) = &wrapped {
                lines[line_of(on[0])]
            } else if row {
                self.inner_h()
            } else {
                0.0
            };
            let (mut at, step) = (at as f64 + if row { left } else { top } as f64, step as f64);
            for &k in on {
                while let Some(s) = skips.next_if(|s| s.before <= k.index.get()) {
                    at += s.size
                }
                let room = || if row { height - k.h() } else { self.inner_w() - k.w() };
                let cross = match k.cross_align(self) {
                    Align::Center => room() / 2.0,
                    Align::End => room(),
                    _ => 0.0,
                };
                out.at[k.index.get()] = if row {
                    (at, (top + cross_at + cross) as f64)
                } else {
                    ((left + cross) as f64, at)
                };
                at += size(k) as f64 + step;
                out.end = out.end.max(at - step);
            }
            cross_at += height + gap;
        }
        // Rows left to come after all that's built.
        if skips.peek().is_some() {
            if flow.is_empty() {
                out.end = (if row { left } else { top } - gap) as f64
            }
            out.end += skips.map(|s| s.size).sum::<f64>()
        }
        out
    }

    /// How far what's inside reaches along `a`, which for a scroller can exceed its own size.
    pub fn reach(self: &Rc<Self>, a: Axis) -> f64 {
        let (kids, placed) = (self.children().0, self.positions());
        let ends = kids
            .iter()
            .zip(&placed.at)
            .filter(|k| k.0.in_flow())
            .map(|(k, p)| a.of(*p) + k.size(a) as f64);
        ends.fold(if a == self.along() { placed.end } else { 0.0 }, f64::max)
            + self.pad()[if a == X { 2 } else { 3 }] as f64
    }

    /// Text style: this element's, or the nearest container's, with every `size` and `weight` on the way applied. Where no
    /// container says, it's the `body` of the `Type` around the text itself.
    pub(crate) fn text_style(&self) -> crate::theme::TextStyle {
        let above = |e: &El| {
            if e.style.style().is_none() {
                e.parent.upgrade()
            } else {
                None
            }
        };
        let way: smallvec::SmallVec<[Rc<El>; 16]> = core::iter::successors(above(self), |e| above(e)).collect();
        let said = way.last().map_or(&self.style, |e| &e.style).style();
        let mut style = said.map_or_else(
            || self.scope.run(crate::reactive::ctx::<crate::theme::Type>).it().body,
            Val::get,
        );
        for e in way
            .iter()
            .rev()
            .map(|e| &**e)
            .chain([self])
            .filter(|e| e.kind != Kind::Icon)
        {
            e.style.restyle(&mut style)
        }
        style
    }
    /// Whether this is a field that breaks its text into lines, rather than scrolling along them.
    pub(crate) fn wraps_text(&self) -> bool {
        self.multiline() && !val(self.style.nowrap(), false)
    }
    pub(crate) fn multiline(&self) -> bool {
        self.edit.is_some() && val(self.style.multiline(), false)
    }
    /// Nothing if it's still `old`.
    fn compute_shaped(self: &Rc<Self>, old: Option<&Shaped>) -> Option<Shaped> {
        match &self.edit {
            Some(e) => Some(e.shape(
                self.style.value().map(|v| v.get()).unwrap_or_default(),
                self.text_style(),
            )),
            None => {
                let (text, base) = (val(self.style.label(), "".into()), self.text_style());
                let Some(parts) = self.style.spans().map(Val::get) else {
                    return shape_unless(old, text, base);
                };
                let mut end = 0;
                let parts: Vec<_> = parts
                    .iter()
                    .map(|p| {
                        end += p.text.get().len();
                        let mut s = p.style.style().map_or(base, Val::get);
                        p.style.restyle(&mut s);
                        (end, s)
                    })
                    .collect();
                Some(spans(&text, base, &parts))
            }
        }
    }
    fn compute_hint(self: &Rc<Self>) -> Shaped {
        shape(&val(self.style.placeholder(), "".into()), self.text_style())
    }
    /// What text stands on.
    fn track(&self) -> Track {
        Track::new(
            &val(self.style.path(), "".into()),
            val(self.style.from(), Num(0.0)).0,
            val(self.style.align(), Align::Start),
        )
    }
    fn compute_lines(self: &Rc<Self>) -> Shaped {
        let s = self.shaped();
        if self.wraps_text() {
            return s.set(
                self.inner_w(),
                Set {
                    anywhere: true,
                    ..Set::default()
                },
            );
        }
        if self.kind == Kind::Text {
            let style = &self.style;
            if style.path().is_some() {
                return (*s).clone().along(Rc::new(self.track()));
            }
            if style.wrap().is_some() || style.align().is_some() || style.lines().is_some() || style.trim().is_some() {
                let how = Set {
                    wrap: if val(style.nowrap(), false) {
                        Wrap::Off
                    } else {
                        val(style.wrap(), Wrap::On)
                    },
                    align: val(style.align(), Align::Start),
                    lines: val(style.lines(), Num(0.0)).0.max(0.0) as usize,
                    anywhere: false,
                };
                let s = if how.lines > 0 {
                    (*s).clone().with_dots(self.text_style())
                } else {
                    (*s).clone()
                }
                .set(self.inner_w(), how);
                return if val(style.trim(), false) { s.trimmed() } else { s };
            }
        }
        // The width came from this text unless a parent decided it; one line stays one line either way.
        if self.kind == Kind::Input || val(self.style.nowrap(), false) || s.min >= s.max || s.max <= self.inner_w() {
            if s.rtl() && self.kind == Kind::Text {
                s.broken(self.inner_w().max(s.max))
            } else {
                (*s).clone()
            }
        } else {
            s.broken(self.inner_w())
        }
    }
}

impl crate::element::Style {
    /// Applies whatever is said about text on its own.
    fn restyle(&self, s: &mut crate::theme::TextStyle) {
        if let Some(v) = self.size() {
            let size = v.get().0;
            // Nothing can be told from text of no size, so what's in it starts from the usual proportions.
            let from = if s.size > 0.0 {
                *s
            } else {
                crate::theme::TextStyle::DEFAULT
            };
            (s.line, s.tracking, s.size) = (from.line / from.size * size, from.tracking / from.size * size, size);
        }
        if let Some(v) = self.weight() {
            s.weight = v.get().0
        }
        if let Some(v) = self.leading() {
            s.line = v.get().0
        }
        if let Some(v) = self.tracking() {
            s.tracking = v.get().0
        }
        if let Some(v) = self.width() {
            s.width = v.get().0
        }
        if let Some(v) = self.slant() {
            s.slant = v.get().0
        }
        if let Some(v) = self.font() {
            s.font = crate::text::keep(&v.get())
        }
        if let Some(v) = self.features() {
            s.features = crate::text::keep(&v.get())
        }
    }
}

/// Where the last of some cells ends.
pub(crate) fn ends(cells: &[Tile]) -> f32 {
    cells.iter().map(|c| c.at + c.size).fold(0.0, f32::max)
}

/// The level `l` where every `clamp(weight * l, lo, hi)` adds up to `space`. The sum only grows with `l`,
/// and in straight lines between the corners where an item meets a limit, so find the two around it and interpolate.
fn fill_level(items: &[(usize, f32, f32, f32)], space: f32) -> f32 {
    let total = |l: f32| items.iter().map(|&(_, w, lo, hi)| (w * l).min(hi).max(lo)).sum::<f32>();
    let mut corners: Vec<f32> = items
        .iter()
        .flat_map(|&(_, w, lo, hi)| [lo / w, hi / w])
        .filter(|c| c.is_finite())
        .collect();
    corners.sort_by(f32::total_cmp);
    let next = corners.partition_point(|c| total(*c) < space);
    let from = if next > 0 { corners[next - 1] } else { 0.0 };
    if let Some(&to) = corners.get(next) {
        let (least, most) = (total(from), total(to));
        return if most > least {
            from + (to - from) * ((space - least) / (most - least)).max(0.0)
        } else {
            from
        };
    }
    let weight: f32 = items.iter().filter(|i| from * i.1 < i.3).map(|i| i.1).sum();
    if weight > 0.0 {
        from + (space - total(from)).max(0.0) / weight
    } else {
        from
    }
}
