//! Elements and how they get built. Structure is lazy too: branches and loops are nodes in the graph.
use crate::{
    Str,
    animate::Motion,
    fail::Boundary,
    grid::{Layout, Tracks},
    image::{Fit, Src},
    layout::{Axis, Grows, Kids, Skip, Slots},
    morph::{Acts, Flight, Is, Pose, Way},
    paint::{Inks, Marks},
    reactive::*,
    rows::Rows,
    scroll::Scroller,
    slow::Slow,
    task,
    text::Wrap,
    theme::{Color, Paint, TextStyle},
};
use alloc::{
    boxed::Box,
    rc::{Rc, Weak},
    vec::Vec,
};
use core::cell::{Cell, OnceCell, RefCell};

/// A prop: fixed, or read from the graph whenever its element needs it.
#[derive(Clone)]
pub enum Val<T: 'static> {
    Is(T),
    Of(Rc<Written<dyn Fn() -> T>>),
}
/// Something an app wrote, and what it wrote it in. Whatever needs it runs it, and that's hardly ever in the same place.
pub struct Written<F: ?Sized> {
    home: Option<Scope>,
    f: F,
}

impl<T: Clone> Val<T> {
    pub fn of(f: impl Fn() -> T + 'static) -> Self {
        let home = Scope::current();
        Val::Of(Rc::new(Written { home, f }))
    }
    pub fn get(&self) -> T {
        match self {
            Val::Is(v) => v.clone(),
            Val::Of(of) => written_in(of.home, &of.f),
        }
    }
}

/// A length. Bare numbers are units of a quarter rem.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Len {
    #[default]
    Fit,
    U(f32),
    Pct(f32),
    Fill(f32),
    Hairline,
}
impl From<Num> for Len {
    fn from(v: Num) -> Self {
        Len::U(v.0)
    }
}

/// A plain number, written as an integer or a float.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct Num(pub f32);
impl core::fmt::Display for Num {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        self.0.fmt(f)
    }
}
/// A bare prop: all the way.
impl From<bool> for Num {
    fn from(v: bool) -> Self {
        Num(v as u8 as f32)
    }
}
macro_rules! numbers {
    ($($t:ident)*) => { $(
        impl From<$t> for Len { fn from(v: $t) -> Self { Len::U(v as f32) } }
        impl From<$t> for Num { fn from(v: $t) -> Self { Num(v as f32) } }
        impl PartialEq<$t> for Num { fn eq(&self, o: &$t) -> bool { self.0 == *o as f32 } }
        impl PartialOrd<$t> for Num { fn partial_cmp(&self, o: &$t) -> Option<core::cmp::Ordering> { self.0.partial_cmp(&(*o as f32)) } }
    )* };
}
/// Which `1 - t` needs. Only the types that a bare number can be, or `(1 - t).max(0)` would leave Rust with several to choose from.
macro_rules! left { ($($t:ident)*: $ops:tt) => { $(left! { @ $t $ops })* }; (@ $t:ident ($($op:ident $f:ident),*)) => { $(impl core::ops::$op<Num> for $t { type Output = Num; fn $f(self, o: Num) -> Num { Num::from(self).$f(o) } })* } }
/// One for whatever is a number, rather than one for each. Then Rust knows that `t - 1` is a `Num` before it knows what 1 is, so `(t - 1).max(0)` works.
macro_rules! arithmetic {
    ($($op:ident $f:ident $sign:tt $set:ident $g:ident),*) => { $(
        impl<T: Into<Num>> core::ops::$op<T> for Num { type Output = Num; fn $f(self, o: T) -> Num { Num(self.0 $sign o.into().0) } }
        impl<T: Into<Num>> core::ops::$set<T> for Num { fn $g(&mut self, o: T) { self.0 = self.0 $sign o.into().0 } }
    )* };
}
numbers! { f32 f64 i32 u32 usize }
left! { f64 i32: (Add add, Sub sub, Mul mul, Div div, Rem rem) }
impl core::iter::Sum for Num {
    fn sum<I: Iterator<Item = Num>>(all: I) -> Num {
        Num(all.map(|n| n.0).sum())
    }
}
impl Num {
    pub fn max(self, o: impl Into<Num>) -> Num {
        Num(self.0.max(o.into().0))
    }
    pub fn min(self, o: impl Into<Num>) -> Num {
        Num(self.0.min(o.into().0))
    }
    pub fn clamp(self, from: impl Into<Num>, to: impl Into<Num>) -> Num {
        self.max(from).min(to)
    }
    pub fn abs(self) -> Num {
        Num(self.0.abs())
    }
}
impl From<Num> for f32 {
    fn from(n: Num) -> f32 {
        n.0
    }
}
impl core::ops::Neg for Num {
    type Output = Num;
    fn neg(self) -> Num {
        Num(-self.0)
    }
}
arithmetic! { Add add + AddAssign add_assign, Sub sub - SubAssign sub_assign, Mul mul * MulAssign mul_assign, Div div / DivAssign div_assign, Rem rem % RemAssign rem_assign }

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Between,
}
/// Where something that takes up no room lies in what it's in: from left to right, and from top to bottom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pin {
    pub x: Align,
    pub y: Align,
}
impl Pin {
    pub(crate) fn on(self, a: Axis) -> Align {
        if a == Axis::X { self.x } else { self.y }
    }
}
impl From<Align> for Pin {
    fn from(a: Align) -> Self {
        Pin { x: a, y: a }
    }
}
impl From<(Align, Align)> for Pin {
    fn from((x, y): (Align, Align)) -> Self {
        Pin { x, y }
    }
}
/// Whether what's inside can move: the way the container grows, one way, or any.
#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub enum Scroll {
    Off,
    Along,
    Only(Axis),
    Both,
}
impl From<Axis> for Scroll {
    fn from(a: Axis) -> Self {
        Scroll::Only(a)
    }
}
impl From<bool> for Scroll {
    fn from(on: bool) -> Self {
        if on { Scroll::Along } else { Scroll::Off }
    }
}
/// Which side of the edge a stroke sits on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge {
    Inside,
    Center,
    Outside,
}
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Role {
    None,
    Text,
    Button,
    Checkbox,
    Radio,
    Switch,
    Slider,
    TextField,
    Heading,
    List,
    ListItem,
    Image,
    Tab,
    Menu,
    MenuItem,
    Dialog,
    Tooltip,
    Progress,
    Link,
    /** Says itself when it appears or changes. */
    Status,
}
impl Role {
    /// Speaks for everything inside.
    pub(crate) fn is_whole(self) -> bool {
        !matches!(
            self,
            Role::None | Role::TextField | Role::List | Role::ListItem | Role::Menu | Role::Dialog
        )
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor {
    Default,
    Pointer,
    Text,
    /** For something between two columns that moves sideways. */
    Columns,
}

/// Which side of its container a `<layer>` opens on. It goes to the other if there's no room.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Above,
    Below,
    Before,
    After,
}

/// How far along something is: `range={(value, 0, 100)}`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Range {
    pub at: f32,
    pub from: f32,
    pub to: f32,
}
impl<A: Into<Num>, B: Into<Num>, C: Into<Num>> From<(A, B, C)> for Range {
    fn from((at, from, to): (A, B, C)) -> Self {
        Range {
            at: at.into().0,
            from: from.into().0,
            to: to.into().0,
        }
    }
}

/// A pointer dragging an element, in units. A mouse says so as soon as it's down. A finger waits until it's clear that
/// it isn't scrolling, or until it lifts.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct Drag {
    /// Where it is in the element, and how big that is.
    pub x: Num,
    pub y: Num,
    pub w: Num,
    pub h: Num,
    /// How far it has come since it started moving, and how far it'd go in a second.
    pub dx: Num,
    pub dy: Num,
    pub vx: Num,
    pub vy: Num,
    /// Whether it has moved at all. If not, it may be a click.
    pub moved: bool,
    /// Whether this is the last of it.
    pub done: bool,
    /// Whether that's because something took it away, such as a call coming in, rather than by letting go.
    pub lost: bool,
    /// Where in the element it went down.
    pub down: (Num, Num),
}

/// A finger pulling at what's inside an element, before anything in there scrolls. Whatever part of it isn't taken goes on to that.
/// So a sheet can be pulled down once the list in it is at its top, and then back up before the list moves again.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Pull {
    /// How far it has come since the last time, down or to the right, and how far it'd go in a second. In units.
    pub by: Num,
    pub speed: Num,
    /// How much further what's under the finger can scroll that way.
    pub room: Num,
    /// Whether the finger has lifted. Taking anything then keeps the list from gliding on.
    pub done: bool,
    pub(crate) taken: Rc<Cell<f32>>,
}
impl Pull {
    pub fn take(&self, by: impl Into<Num>) {
        self.taken.set(self.taken.get() + by.into().0)
    }
}

/// Where in an element something happened, and how big that is, in units.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct Spot {
    pub x: Num,
    pub y: Num,
    pub w: Num,
    pub h: Num,
    pub touch: bool,
}

/// A word of a field's: from which byte to which it goes, and where in the field it is, in units.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct Word {
    pub from: usize,
    pub to: usize,
    pub x: Num,
    pub y: Num,
    pub w: Num,
    pub h: Num,
}

/// A key someone pressed, by its DOM name. It goes to what has focus and then to what's around that, until one takes it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Key {
    pub key: Str,
    pub shift: bool,
    /** Ctrl, Alt or Cmd. */
    pub word: bool,
    taken: Rc<Cell<bool>>,
}
impl Key {
    pub(crate) fn new(key: &str, shift: bool, word: bool) -> Self {
        Key {
            key: key.into(),
            shift,
            word,
            taken: Rc::default(),
        }
    }
    /// Keeps it from doing what it otherwise would.
    pub fn take(&self) {
        self.taken.set(true)
    }
    pub(crate) fn taken(&self) -> bool {
        self.taken.get()
    }
}

/// Bare words in props: `w=fill`, `align=center`.
#[expect(non_upper_case_globals, reason = "they're written as words in markup")]
pub mod kw {
    use super::*;
    pub const fit: Len = Len::Fit;
    pub const fill: Len = Len::Fill(1.0);
    pub const hairline: Len = Len::Hairline;
    pub const start: Align = Align::Start;
    pub const center: Align = Align::Center;
    pub const end: Align = Align::End;
    pub const stretch: Align = Align::Stretch;
    pub const between: Align = Align::Between;
    pub const both: Scroll = Scroll::Both;
    pub const pointer: Cursor = Cursor::Pointer;
    pub const columns: Cursor = Cursor::Columns;
    pub const balance: Wrap = Wrap::Balance;
    pub const pretty: Wrap = Wrap::Pretty;
    pub const cover: Fit = Fit::Cover;
    pub const contain: Fit = Fit::Contain;
    pub const tile_x: Fit = Fit::TileX;
    pub const tile_y: Fit = Fit::TileY;
    pub const inside: Edge = Edge::Inside;
    pub const middle: Edge = Edge::Center;
    pub const outside: Edge = Edge::Outside;
    pub const regular: Num = Num(400.0);
    pub const medium: Num = Num(500.0);
    pub const bold: Num = Num(700.0);
    pub const button: Role = Role::Button;
    pub const checkbox: Role = Role::Checkbox;
    pub const radio: Role = Role::Radio;
    pub const heading: Role = Role::Heading;
    pub const list: Role = Role::List;
    pub const listitem: Role = Role::ListItem;
    pub const switch: Role = Role::Switch;
    pub const slider: Role = Role::Slider;
    pub const tab: Role = Role::Tab;
    pub const menu: Role = Role::Menu;
    pub const menuitem: Role = Role::MenuItem;
    pub const link: Role = Role::Link;
    pub const dialog: Role = Role::Dialog;
    pub const tooltip: Role = Role::Tooltip;
    pub const progress: Role = Role::Progress;
    pub const status: Role = Role::Status;
    pub const above: Side = Side::Above;
    pub const below: Side = Side::Below;
    pub const before: Side = Side::Before;
    pub const after: Side = Side::After;
    pub const x: Axis = Axis::X;
    pub const y: Axis = Axis::Y;
    /// Nothing a screen reader should mention.
    pub const decoration: Role = Role::None;
}

/// A callback, or a function that gives something back: `Fn(f32) -> Str` in `ui!`. Copy, like everything else a component touches.
pub struct On<T: 'static = (), R: 'static = ()>(Kept<Rc<dyn Fn(T) -> R>>);
impl<T, R> Clone for On<T, R> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, R> Copy for On<T, R> {}
impl<T, R> On<T, R> {
    pub fn with(f: impl Fn(T) -> R + 'static) -> Self {
        On(Kept::new(Rc::new(f)))
    }
}
impl<T> On<T> {
    pub fn call_with(self, v: impl Into<T>) {
        self.ask(v.into())
    }
    /// It does something, which is one change, and nothing of whoever calls it.
    #[doc(hidden)]
    pub fn ask(self, v: T) {
        let f = self.0.get();
        crate::fail::call(self.0.home(), || self.0.at_home(|| batch(|| untrack(|| f(v)))))
    }
}
/// What gives something back is part of what asks: that goes by whatever this reads, and fails with it.
#[doc(hidden)]
pub trait Gives<T, R> {
    fn ask(self, v: T) -> R;
}
impl<T, R> Gives<T, R> for On<T, R> {
    // Rust prefers the one above for what gives nothing.
    fn ask(self, v: T) -> R {
        (self.0.get())(v)
    }
}
impl On {
    pub fn new(f: impl Fn() + 'static) -> Self {
        Self::with(move |()| f())
    }
    pub fn call(self) {
        self.call_with(())
    }
}

/// A piece of interface that hasn't been placed yet: children, slots, hook results.
#[derive(Clone, Copy)]
pub struct Ui(Kept<Rc<dyn Fn()>>);
impl Ui {
    pub fn new(f: impl Fn() + 'static) -> Self {
        Ui(Kept::new(Rc::new(f)))
    }
}

/// What shows where something failed. It's told why, and how to try again.
#[derive(Clone, Copy)]
pub struct Failed(Kept<Rc<Broken>>);
type Broken = dyn Fn(Signal<Str>, On);
impl Failed {
    pub fn new(f: impl Fn(Signal<Str>, On) + 'static) -> Self {
        Failed(Kept::new(Rc::new(f)))
    }
    fn place(self, of: Weak<El>) {
        let all = move || {
            let mut all = Vec::new();
            if let Some(e) = of.upgrade() {
                e.failures(&mut all)
            }
            all
        };
        let first = all.clone();
        let why = bind(move || first().first().and_then(|f| f.0.get()));
        (self.0.get())(why, On::new(move || untrack(&all).into_iter().for_each(|f| f.1.call())))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /** A column: what's in it goes from top to bottom. */
    V,
    /** A row: what's in it goes from start to end. */
    H,
    /** Rows and columns, as `cols` and `rows` say. */
    Grid,
    /** A column drawn over everything else, in the window or next to its container. */
    Layer,
    /** Words. */
    Text,
    /** A field to type in. */
    Input,
    /** A picture drawn from a `path`, in the colour of the text around it. */
    Icon,
    /** A picture from a file or an address. */
    Img,
    /** Fills its container's shape, behind what's in there. */
    Fill,
    /** Draws a line around its container's shape. */
    Stroke,
    /** Covers its container, which then only shows where this does. */
    Mask,
    /** Lies where part of a text is, so that can be pressed. */
    Part,
}

macro_rules! props {
    ({ $($name:ident: $t:ty),* $(,)? } { $($large:ident: $l:ty),* $(,)? } { $($handler:ident: $h:ty),* $(,)? } { $($bound:ident: $b:ty),* $(,)? }) => {
        /// One prop that was set.
        #[expect(non_camel_case_types, reason = "named after the props")]
        pub enum Prop { $($name(Val<$t>),)* $($large(Box<Val<$l>>),)* $($handler($h),)* $($bound(Signal<$b>)),* }
        /// One bit for each prop.
        #[expect(non_camel_case_types, reason = "named after the props")]
        #[derive(Clone, Copy)]
        enum Bit { $($name,)* $($large,)* $($handler,)* $($bound,)* }
        // There are more props than bits. The last ones share theirs with the first, which only means that some look for one that isn't there.
        impl Bit { const fn mask(self) -> u128 { 1 << (self as u32 % u128::BITS) } }
        impl Prop { fn bit(&self) -> u128 { match self { $(Prop::$name(_) => Bit::$name.mask(),)* $(Prop::$large(_) => Bit::$large.mask(),)* $(Prop::$handler(_) => Bit::$handler.mask(),)* $(Prop::$bound(_) => Bit::$bound.mask()),* } } }
        $(impl Takes<{ hash(stringify!($handler)) }, $h> for Props { type Prop = $h; })*
        /// Collects props while an element is written.
        impl Props { $(pub fn $name(mut self, v: Val<$t>) -> Self { self.0.push(Prop::$name(v)); self })* $(pub fn $large(mut self, v: Val<$l>) -> Self { self.0.push(Prop::$large(Box::new(v))); self })* $(pub fn $handler(mut self, v: $h) -> Self { self.0.push(Prop::$handler(v)); self })* $(pub fn $bound(mut self, v: impl IntoMut<$b>) -> Self { self.0.push(Prop::$bound(v.signal())); self })* }
        impl Style {
            $(pub fn $name(&self) -> Option<&Val<$t>> { if self.1 & Bit::$name.mask() == 0 { return None } self.0.iter().rev().find_map(|p| match p { Prop::$name(v) => Some(v), _ => None }) })*
            $(pub fn $large(&self) -> Option<&Val<$l>> { if self.1 & Bit::$large.mask() == 0 { return None } self.0.iter().rev().find_map(|p| match p { Prop::$large(v) => Some(&**v), _ => None }) })*
            $(pub fn $handler(&self) -> Option<$h> { if self.1 & Bit::$handler.mask() == 0 { return None } self.0.iter().rev().find_map(|p| match p { Prop::$handler(v) => Some(*v), _ => None }) })*
            $(pub fn $bound(&self) -> Option<Signal<$b>> { if self.1 & Bit::$bound.mask() == 0 { return None } self.0.iter().rev().find_map(|p| match p { Prop::$bound(v) => Some(*v), _ => None }) })*
        }
    };
}
/// How far something is blurred: the same all over, or more at one end than the other. See `fade`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Blur {
    pub from: Len,
    pub to: Len,
    pub degrees: f32,
}
impl<T: Into<Len>> From<T> for Blur {
    fn from(v: T) -> Self {
        let v = v.into();
        Blur {
            from: v,
            to: v,
            degrees: 0.0,
        }
    }
}
/// Blur that changes on the way: `backdropBlur={fade(180, 4, 0)}` is strongest at the top, and none at the bottom.
/// Which way is as it is for `linear`.
pub fn fade(degrees: impl Into<Num>, from: impl Into<Len>, to: impl Into<Len>) -> Blur {
    Blur {
        from: from.into(),
        to: to.into(),
        degrees: degrees.into().0,
    }
}
#[derive(Default)]
pub struct Props(Vec<Prop>);
/// The props an element was given. Most have a handful out of dozens, so only those are stored.
/// The bits say which, as layout mostly asks for ones that aren't there.
pub struct Style(Box<[Prop]>, u128);
impl Style {
    /// How far its corners are from round to square, as `squircle` says.
    pub(crate) fn smooth(&self) -> f32 {
        self.squircle().map_or(0.0, |v| v.get().0.clamp(0.0, 1.0))
    }
}
props! { {
    w: Len, h: Len, min_w: Len, max_w: Len, min_h: Len, max_h: Len,
    gap: Len, pad: Len, px: Len, py: Len, pt: Len, pb: Len, pl: Len, pr: Len,
    align: Align, justify: Align, place: Align, pin: Pin, wrap: Wrap, scroll: Scroll, snap: Align, clip: bool,
    // A grid's tracks, or a layout of its own, and where in it a child goes.
    cols: Tracks, rows: Tracks, by: Layout, col: Num, row: Num, col_span: Num, row_span: Num,
    bg: Paint, ink: Color, border: Len, border_color: Color, r: Len, squircle: Num, shadow: Num, shadow_color: Color, opacity: Num, dx: Len, dy: Len,
    // A line around the outside, which takes no room. It may be 0 thick until it shows.
    outline: Len, outline_color: Color,
    // Blurs what's inside, and what's behind.
    blur: Blur, backdrop_blur: Blur,
    // Makes a lens this thick of it, that bends what's behind around its edges.
    glass: Len,
    // Glass directly inside runs together like drops of water once it's this close.
    fuse: Len,
    // On a mask: its container shows where this doesn't.
    out: bool,
    // How far round a stroke starts and how much of the way it goes, in turns.
    from: Num, sweep: Num,
    color: Paint, size: Num, weight: Num, strike: Num, underline: Num, nowrap: bool,
    // The rest of a text's style, each like the `TextStyle` field of its name.
    leading: Num, tracking: Num, font: Str, width: Num, slant: Num, features: Str,
    // The most lines it takes before an ellipsis, whether it's only as tall as its capitals, and parts of it with a style of their own.
    lines: Num, trim: bool, spans: Spans, multiline: bool, indent: Str, inks: Inks, marks: Marks, foreign: Str,
    edge: Edge, src: Src, fit: Fit, aspect: Num, pixelated: bool, path: Str, stroke: Num, placeholder: Str,
    // Whether it's measured a bit at a time, and whether what's there stays until what takes its place is ready.
    deferred: bool, keep_old: bool, deadline: Num,
    waiting: bool, role: Role, label: Str, checked: bool, expanded: bool, range: Range, disabled: bool, focusable: bool, cursor: Cursor,
    // Where a layer opens, how far from there, and whether pointers go through something as if it weren't there.
    at: Side, away: Len, inert: bool,
    // What a component that runs elsewhere has drawn, as if it were this element's own.
    drawing: crate::paint::Drawing,
    // Which part of the text it's in this is.
    part: Num,
    // Transitions, see `morph.rs`. How it comes and goes, and how long that takes; and its name, by
    // which it turns into what else has that. Then what a transition of all that's inside goes by, how far along that is if it isn't up to
    // the clock, how named things get from place to place, and whether what isn't shown is kept as it was.
    enter: Way, leave: Way, motion: Motion, shared: Str, on: Is, t: Num, flight: Flight, keep: bool,
    // Arrow keys go from one thing to the next in here, and Tab goes past all of them. Which way `on_drag` goes, if only one.
    arrows: bool, axis: Axis,
} {
    // A text's style, and how something's shown compared to how it is. They're apart as all the others would be larger with them.
    style: TextStyle, pose: Pose,
} {
    on_click: On, on_double_click: On, on_enter: On, on_escape: On, on_blur: On, on_save: On,
    // A scroller has less than a screen left, at first and whenever there's more in it than the last time.
    on_near_end: On,
    on_drag: On<Drag>, on_key: On<Key>, on_pull: On<Pull>,
    // A finger that stays where it is, which then isn't a click. And that, a right click, or the keyboard's menu key.
    on_hold: On, on_menu: On<Spot>,
    // On a layer: a press outside of it, or Escape. While there's one that has this, focus stays inside.
    on_dismiss: On,
    // Stands in for what's inside, in the same place, until that has everything it needs to show.
    fallback: Ui,
    // The same for once something in there has failed.
    failed: Failed,
} {
    // Written to as well as read, so these are signals and take a `mut`. Interaction state, rather than events that report it.
    hover: bool, press: bool, focus: bool, focus_ring: bool, value: Str, selection: (usize, usize),
    // Which child a scroller that snaps is at. Set it to go there.
    snapped: usize,
    // Whether what's in `fallback` or `failed` shows, or something that's out of date.
    busy: bool,
    // The word in a field that a mouse is on.
    pointed: Option<Word>,
    // What's written of a word up to the caret, which may be nothing yet, while a field has focus and nothing in it is selected.
    writing: Option<Word>,
} }

pub enum Child {
    El(Rc<El>),
    Slot(Signal<Rc<Vec<Child>>>),
    Rows(Rc<Rows>),
    /** Something that still waits for an async value. */
    Late,
    /** Why one didn't come, once it hasn't, and how to try again. */
    Fails(Signal<Option<Str>>, On),
}
impl Clone for Child {
    fn clone(&self) -> Self {
        match self {
            Child::El(e) => Child::El(e.clone()),
            Child::Slot(s) => Child::Slot(*s),
            Child::Rows(r) => Child::Rows(r.clone()),
            Child::Late => Child::Late,
            Child::Fails(why, retry) => Child::Fails(*why, *retry),
        }
    }
}

impl Child {
    /// The elements this comes to, in order, and the rows between them that aren't built.
    pub(crate) fn flatten(&self, out: &mut Vec<Rc<El>>, skips: &mut Vec<Skip>) {
        match self {
            Child::El(e) => out.push(e.clone()),
            Child::Slot(s) => s.it().iter().for_each(|c| c.flatten(out, skips)),
            Child::Rows(r) => r.flatten(out, skips),
            Child::Late | Child::Fails(..) => {}
        }
    }
}

/// What's inside an element. Only branches and loops can change it.
#[derive(Clone)]
pub(crate) enum Content {
    Fixed(Kids),
    Live(Rc<[Child]>),
}

/// How far what's inside an element is.
enum Inside {
    /** Builds it, the first time anyone asks. By then everything around it is in place, so it can ask for its room straight away. */
    Later(Box<dyn FnOnce()>),
    Building,
    Built(Content),
}

/// What only those have that may show something else instead of what's inside, or say when they're `busy`.
pub(crate) struct Cover {
    /// The `fallback`, once it has been needed, and whether that's over.
    fallback: OnceCell<Rc<El>>,
    pub settled: Cell<bool>,
    /// The same for `failed`.
    failed: OnceCell<Rc<El>>,
    /** Since when what's in it shows rather than its fallback. Infinite while it doesn't. */
    pub opened: Cell<f64>,
    /// Why it's `busy`.
    pub why: Cell<u8>,
    /** How many branches in it show what's out of date. */
    pub held: Cell<u32>,
}

pub struct El {
    pub kind: Kind,
    pub id: u32,
    pub style: Style,
    pub parent: Weak<El>,
    inside: RefCell<Inside>,
    /// Position among the parent's elements, kept current by `El::children`.
    pub index: Cell<usize>,
    /** Which of the last frame's commands was its, or which of the sets, if any. More than that can hold are made again. */
    pub(crate) found: Cell<u16>,
    pub(crate) scope: Scope,
    pub(crate) slots: Slots,
    /// Boxed, as few elements are fields.
    pub(crate) edit: Option<Box<crate::input::Edit>>,
    pub(crate) cover: Option<Box<Cover>>,
    /// How far measuring it is, if that may take more than one frame.
    pub(crate) slow: Option<Box<Slow>>,
    /** When it was last measured that way, and how far. */
    pub(crate) turn: Cell<u32>,
    /// Whether this is a fallback, laid over its container.
    pub(crate) covers: bool,
    /// Whether it's a `<layer>`.
    pub(crate) layer: bool,
    /// Whether what it's in only shows where this does, and whether it has one of these in it.
    pub(crate) mask: bool,
    pub(crate) masked: Cell<bool>,
    /// Where it's scrolled to, if it can be.
    pub(crate) scroll: Option<Box<Scroller>>,
    /// What's going on with it, whether it has been seen, whether that was by coming into view, and whether it's put away.
    pub(crate) acts: RefCell<Option<Box<Acts>>>,
    pub(crate) met: Cell<bool>,
    pub(crate) quiet: Cell<bool>,
    pub(crate) away: Cell<bool>,
    /// What it grows from, once it has what it waited for.
    pub(crate) late: OnceCell<Box<Cell<Option<Grows>>>>,
}

/// Where new elements go while a component builds.
#[derive(Default)]
struct Cursor_ {
    at: Place,
    out: Vec<Child>,
    next: u32,
}
/// The container elements go in, and the size a `for` around them sets.
#[derive(Default, Clone)]
pub(crate) struct Place {
    pub parent: Weak<El>,
    pub set: Option<(Axis, Val<Len>)>,
}
local!(static CURSOR: RefCell<Cursor_> = RefCell::new(Cursor_::default()));

/// Where things are being built, to go back to if that fails.
pub(crate) struct Building {
    at: Place,
    many: usize,
}
pub(crate) fn building() -> Building {
    CURSOR.with(|k| {
        let k = k.borrow();
        Building {
            at: k.at.clone(),
            many: k.out.len(),
        }
    })
}
pub(crate) fn go_back(to: Building) {
    let _gone = CURSOR.with(|k| {
        let mut k = k.borrow_mut();
        k.at = to.at;
        let many = k.out.len().min(to.many);
        k.out.split_off(many)
    });
}

pub(crate) fn place() -> Place {
    CURSOR.with(|k| k.borrow().at.clone())
}
pub(crate) fn push(c: Child) {
    CURSOR.with(|k| k.borrow_mut().out.push(c))
}

pub(crate) fn collect(at: Place, f: impl FnOnce()) -> Vec<Child> {
    // Whatever is being collected around this waits at the start of the same list.
    let (saved, from) = CURSOR.with(|k| {
        let mut k = k.borrow_mut();
        (core::mem::replace(&mut k.at, at), k.out.len())
    });
    let own = crate::animate::unclaimed();
    untrack(f);
    let kids = CURSOR.with(|k| {
        let mut k = k.borrow_mut();
        k.at = saved;
        k.out.split_off(from)
    });
    crate::animate::claim(own, &kids);
    kids
}

pub(crate) fn make(kind: Kind, covers: bool, props: Props, parent: Weak<El>, kids: Box<dyn FnOnce()>) -> Rc<El> {
    let id = CURSOR.with(|k| {
        let mut k = k.borrow_mut();
        k.next += 1;
        k.next
    });
    let scope = Scope::current().expect("oi-ui: elements must be created inside a component");
    let style = props.done();
    let edit = (kind == Kind::Input).then(|| Box::new(crate::input::Edit::new(style.selection())));
    let scroll = style.scroll().is_some().then(Box::default);
    let slow = style
        .deferred()
        .is_some_and(|g| untrack(|| g.get()))
        .then(|| Box::new(Slow::new()));
    // `is_covered` counts on there being one for the first three.
    let covered = slow.is_some() || style.fallback().is_some() || style.failed().is_some() || style.busy().is_some();
    let cover = covered.then(|| {
        Box::new(Cover {
            fallback: OnceCell::new(),
            settled: Cell::new(false),
            failed: OnceCell::new(),
            opened: Cell::new(f64::INFINITY),
            why: Cell::new(0),
            held: Cell::new(0),
        })
    });
    let (layer, mask) = (kind == Kind::Layer, kind == Kind::Mask);
    let kind = if layer || mask { Kind::V } else { kind };
    if mask && let Some(p) = parent.upgrade() {
        p.masked.set(true)
    }
    let el = Rc::new(El {
        kind,
        id,
        style,
        parent,
        inside: RefCell::new(Inside::Later(kids)),
        index: Cell::new(0),
        found: Cell::new(0),
        scope,
        slots: Slots::default(),
        edit,
        scroll,
        cover,
        slow,
        turn: Cell::new(0),
        covers: covers || mask,
        layer,
        mask,
        masked: Cell::new(false),
        acts: RefCell::default(),
        met: Cell::new(false),
        quiet: Cell::new(false),
        late: OnceCell::new(),
        away: Cell::new(false),
    });
    if el.slow.is_some() {
        crate::slow::enlist(&el)
    }
    if let Some(says) = el.style.snapped().filter(|_| el.scroll.is_some()) {
        let el = Rc::downgrade(&el);
        effect(move || {
            says.get();
            crate::scroll::ask(&el)
        });
    }
    if let Some(focus) = el.style.focus() {
        let el = Rc::downgrade(&el);
        effect(move || {
            if focus.get() {
                crate::input::request_focus(&el)
            }
        });
    }
    el
}

impl El {
    pub(crate) fn content(self: &Rc<Self>) -> Content {
        if let Inside::Built(c) = &*self.inside.borrow() {
            return c.clone();
        }
        let Inside::Later(build) = self.inside.replace(Inside::Building) else {
            panic!("oi-ui: content read its own container while being built")
        };
        let place = Place {
            parent: Rc::downgrade(self),
            set: None,
        };
        let kids = self.scope.run(|| collect(place, build));
        let fixed = kids
            .iter()
            .map(|c| match c {
                Child::El(e) => Some(e.clone()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>();
        let content = match fixed {
            Some(k) => Content::Fixed(Kids::new(k, Vec::new())),
            None => Content::Live(kids.into()),
        };
        self.inside.replace(Inside::Built(content.clone()));
        content
    }
    /// Whether it's known what's in it, or that's still to be built.
    pub(crate) fn is_built(&self) -> bool {
        matches!(*self.inside.borrow(), Inside::Built(_))
    }
    /// Lets go of all that's in it, now that it's gone. The last frame may still point at some of it, which would keep the rest.
    pub(crate) fn empty(&self) {
        let nothing = Content::Fixed(Kids::new(Vec::new(), Vec::new()));
        match self.inside.replace(Inside::Built(nothing)) {
            Inside::Built(Content::Fixed(k)) => k.0.iter().for_each(|e| e.empty()),
            Inside::Built(Content::Live(c)) => c.iter().for_each(|c| {
                if let Child::El(e) = c {
                    e.empty()
                }
            }),
            Inside::Later(_) | Inside::Building => {}
        }
    }
}

impl El {
    /// What it's in, as far as pointers, keys and scrolling go. A layer isn't in anything.
    pub(crate) fn around(self: &Rc<Self>) -> Option<Rc<El>> {
        self.parent.upgrade().filter(|_| !self.layer)
    }
    /// The layer it's on, if it's on one.
    pub(crate) fn top(self: &Rc<Self>) -> Option<Rc<El>> {
        core::iter::successors(Some(self.clone()), El::around).find(|e| e.layer)
    }
    /// Whether something else, or nothing, shows instead of what's inside.
    pub(crate) fn is_covered(self: &Rc<Self>) -> bool {
        (self.slow.is_some() || self.style.fallback().is_some() || self.style.failed().is_some())
            && self.suspended() > 0.0
    }
    /// Whether that's because it's gone for now. What's only being measured keeps focus.
    pub(crate) fn is_hidden(self: &Rc<Self>) -> bool {
        self.is_covered() && self.is_ready()
    }
    /// The fallback, while it's what shows, or what says that something failed.
    pub(crate) fn cover(self: &Rc<Self>) -> Option<Rc<El>> {
        if !self.is_covered() || self.keeps() {
            return None;
        }
        let cover = self.cover.as_ref()?;
        let (of, build): (_, Box<dyn FnOnce()>) = if self.suspended() > 1.0 {
            (&cover.failed, {
                let (el, f) = (Rc::downgrade(self), self.style.failed()?);
                Box::new(move || f.place(el))
            })
        } else {
            (&cover.fallback, {
                let f = self.style.fallback()?;
                Box::new(move || f.place())
            })
        };
        Some(
            of.get_or_init(|| {
                let props = Props::default()
                    .align(Val::Is(Align::Center))
                    .justify(Val::Is(Align::Center));
                self.scope
                    .run(|| make(Kind::V, true, props, Rc::downgrade(self), build))
            })
            .clone(),
        )
    }
    /// What there is to see inside: the children, or what stands in for them.
    pub(crate) fn shown(self: &Rc<Self>) -> Kids {
        if self.is_covered() {
            Kids(Rc::new(self.cover().into_iter().collect()), None)
        } else {
            self.children()
        }
    }
}

/// What's inside something with a `failed`: it's thrown away when anything in it fails, and made anew.
pub fn boundary(build: impl Fn() + 'static) {
    surround(false, build)
}
pub(crate) fn surround(is_outermost: bool, build: impl Fn() + 'static) {
    let (home, at) = (
        Scope::current().expect("elements are only made inside a component"),
        place(),
    );
    let b = Rc::new(Boundary::new(home, is_outermost));
    push(Child::Fails(b.why, {
        let b = b.clone();
        On::new(move || b.again())
    }));
    let shown: Cell<Option<Scope>> = Cell::new(None);
    if is_outermost {
        // For what isn't from anywhere in particular as well, like a curve that's only known to whatever draws.
        home.goes_to(b.clone())
    }
    push(Child::Slot(Signal::memo("boundary", move |_| {
        let is_gone = b.is_gone.get();
        release();
        if let Some(was) = shown.take() {
            was.dispose()
        }
        if is_gone {
            return Some(Rc::default());
        }
        let (scope, stays) = (home.run(Scope::new), b.is_gone);
        shown.set(Some(scope));
        scope.stays(Rc::new(move || !*stays.peek()));
        scope.goes_to(b.clone());
        Some(Rc::new(collect(at.clone(), || scope.run(&build))))
    })))
}

/// Says that something went wrong, and offers to try again. For where nothing else was asked for.
#[derive(Clone, Copy)]
pub(crate) struct Notice {
    pub what: &'static str,
}
impl Notice {
    pub fn place(self, retry: On) {
        let props = Props::default()
            .gap(Val::Is(Len::U(2.0)))
            .pad(Val::Is(Len::U(3.0)))
            .align(Val::Is(Align::Center))
            .role(Val::Is(Role::Status));
        el(Kind::V, props, move || {
            let palette = crate::reactive::ctx::<crate::theme::Palette>();
            text(Val::Is(self.what.into()));
            let props = Props::default()
                .role(Val::Is(Role::Button))
                .px(Val::Is(Len::U(3.0)))
                .py(Val::Is(Len::U(1.5)))
                .r(Val::Is(Len::U(2.0)))
                .bg(Val::of(move || palette.it().surface_high.into()))
                .ink(Val::of(move || palette.it().on_surface))
                .on_click(retry);
            el(Kind::H, props, || text(Val::Is("Try again".into())))
        })
    }
}

/// Adds an element where the current component is building.
pub fn el(kind: Kind, props: Props, kids: impl FnOnce() + 'static) {
    add(kind, props, Box::new(kids))
}
/// Not generic, or there'd be a copy of it for every tag in an app.
fn add(kind: Kind, mut props: Props, kids: Box<dyn FnOnce()>) {
    let Place { parent, set } = place();
    // Said last, so it goes ahead of what the element says itself.
    if let Some((a, len)) = set {
        props = if a == Axis::X {
            props.w(len.clone()).min_w(len.clone()).max_w(len)
        } else {
            props.h(len.clone()).min_h(len.clone()).max_h(len)
        }
    }
    push(Child::El(make(kind, false, props, parent, kids)));
}

pub trait Component {
    fn build(self);
}
/// What type a component's prop has, by a hash of the prop's name, so that `look=soft` finds `Look::Soft`.
#[doc(hidden)]
pub trait Takes<const PROP: u64, T> {
    type Prop;
}
/// FNV-1a. `ui!` has the same.
const fn hash(s: &str) -> u64 {
    let (s, mut i, mut h) = (s.as_bytes(), 0, 0xcbf29ce484222325u64);
    while i < s.len() {
        h = (h ^ s[i] as u64).wrapping_mul(0x100000001b3);
        i += 1
    }
    h
}
/// Lets an app that has no use for the window leave it out. One that has it as a prop uses that instead.
pub trait NoWindow: Sized {
    fn window(self, _: Root) -> Self {
        self
    }
}
/// The window as `launch!` gives it to an app, which may write to it or not: `App(window: Window)` or `App(mut window: Window)`.
pub struct Root(pub Signal<crate::prelude::Window>);
impl From<Root> for Signal<crate::prelude::Window> {
    fn from(r: Root) -> Self {
        r.0
    }
}
#[diagnostic::do_not_recommend]
impl IntoMut<crate::prelude::Window> for Root {
    fn signal(self) -> Signal<crate::prelude::Window> {
        self.0
    }
}
impl<T: Component> NoWindow for T {}
pub fn component(c: impl Component) {
    let (own, from) = (crate::animate::unclaimed(), CURSOR.with(|k| k.borrow().out.len()));
    Scope::new().run(|| c.build());
    CURSOR.with(|k| crate::animate::claim(own, &k.borrow().out[from..]))
}

/// Part of a text, and how it differs from the rest.
pub struct Span {
    pub text: Val<Str>,
    pub style: Style,
}
pub type Spans = Rc<[Span]>;
pub fn span(text: Val<Str>, props: Props) -> Span {
    Span {
        text,
        style: props.done(),
    }
}
impl Props {
    fn done(self) -> Style {
        let bits = self.0.iter().fold(0, |b, p| b | p.bit());
        Style(self.0.into_boxed_slice(), bits)
    }
    /// What a text says, in parts.
    pub fn parts<const N: usize>(self, parts: [Span; N]) -> Self {
        let parts: Spans = Rc::from(parts);
        let all = parts.clone();
        self.label(Val::of(move || {
            all.iter()
                .map(|p| p.text.get())
                .fold(alloc::string::String::new(), |s, t| s + &t)
                .into()
        }))
        .spans(Val::Is(parts))
    }
}

pub fn text(f: Val<Str>) {
    el(Kind::Text, Props::default().label(f), || ())
}

/// Anything that can stand in braces between tags.
pub trait IntoChild {
    fn place(self);
}
impl IntoChild for Ui {
    fn place(self) {
        (self.0.get())()
    }
}
impl IntoChild for Option<Ui> {
    fn place(self) {
        if let Some(u) = self {
            u.place()
        }
    }
}
impl<T: core::fmt::Display> IntoChild for Signal<T> {
    fn place(self) {
        text(Val::of(move || format_args!("{}", self.it()).into()))
    }
}

/// Runs `kids` with `T` provided to everything inside.
pub fn provide_to(values: impl FnOnce(), kids: impl FnOnce()) {
    Scope::new().run(|| {
        values();
        kids()
    })
}

/// `if` and `match`: rebuilt only when `key` picks a different arm.
pub fn branch(key: impl Fn() -> usize + 'static, build: impl Fn(usize) + 'static) {
    let (home, at) = (
        Scope::current().expect("elements are only made inside a component"),
        place(),
    );
    let key: Rc<dyn Fn() -> usize> = Rc::new(key);
    let shown: Cell<Option<(usize, Scope)>> = Cell::new(None);
    // Those that aren't shown, where they're kept.
    struct Arm {
        key: usize,
        scope: Scope,
        kids: Rc<Vec<Child>>,
    }
    let kept: RefCell<Vec<Arm>> = RefCell::default();
    // One that isn't ready to take over yet.
    let next: RefCell<Option<Arm>> = RefCell::default();
    let hold = holder(&at);
    push(Child::Slot(
        Signal::memo("branch", move |was: Option<&Rc<Vec<Child>>>| {
            let k = key();
            release();
            let keeps = || {
                at.parent
                    .upgrade()
                    .is_some_and(|p| p.style.keep().is_some_and(|k| untrack(|| k.get())))
            };
            let ahead = next.take().and_then(|a| {
                if a.key == k {
                    return Some(a);
                }
                hold(false);
                if keeps() {
                    put(&a.kids, true);
                    kept.borrow_mut().push(a)
                } else {
                    a.scope.dispose()
                }
                None
            });
            if shown.get().is_some_and(|s| s.0 == k) {
                return None;
            }
            let again = ahead.or_else(|| {
                {
                    let mut kept = kept.borrow_mut();
                    kept.iter().position(|a| a.key == k).map(|i| kept.swap_remove(i))
                }
                .inspect(|a| put(&a.kids, false))
            });
            let Arm { scope, kids, .. } = again.unwrap_or_else(|| {
                let scope = home.run(Scope::new);
                // One that's kept waits until it's shown again, as what the condition promises doesn't hold in there until then.
                let key = key.clone();
                scope.stays(Rc::new(move || key() == k));
                Arm {
                    key: k,
                    scope,
                    kids: Rc::new(collect(at.clone(), || scope.run(|| build(k)))),
                }
            });
            if shown.get().is_some() && keeps_old(&at.parent) {
                let mut failed = Vec::new();
                crate::slow::failures(kids.iter(), &mut failed);
                if failed.is_empty() && El::any_waits(&kids) {
                    hold(true);
                    *next.borrow_mut() = Some(Arm { key: k, scope, kids });
                    return None;
                }
                hold(false)
            }
            if let Some((of, old)) = shown.take() {
                if let Some(was) = was
                    && keeps()
                {
                    put(was, true);
                    kept.borrow_mut().push(Arm {
                        key: of,
                        scope: old,
                        kids: was.clone(),
                    })
                } else {
                    old.dispose()
                }
            }
            shown.set(Some((k, scope)));
            Some(kids)
        })
        .picks(),
    ))
}
/// Puts things away, or gets them back out.
fn put(kids: &[Child], away: bool) {
    let mut els = Vec::new();
    untrack(|| kids.iter().for_each(|c| c.flatten(&mut els, &mut Vec::new())));
    for e in els {
        e.away.set(away);
        e.met.set(false)
    }
}

/// The rest of a component, for as long as what it awaits is `Here`. While a newer value is on its way nothing of it shows, or everything
/// around it would say one thing and this another. What's in it is kept until then, and its effects wait. With `keepOld` right around it
/// all of it just goes on. If what it awaits failed, and nothing around it deals with that, it says so itself.
pub fn ready(is: impl Fn() -> task::Is + 'static, build: impl FnOnce() + 'static) {
    let (home, at, build) = (
        Scope::current().expect("elements are only made inside a component"),
        place(),
        Cell::new(Some(build)),
    );
    let is = Rc::new(is);
    let made: OnceCell<Rc<Vec<Child>>> = OnceCell::new();
    let shows = Cell::new(false);
    let hold = holder(&at);
    push(Child::Slot(
        Signal::memo("await", move |_| {
            let now = is();
            release();
            let is_here = matches!(now, task::Is::Here);
            if let Some(build) = is_here.then(|| build.take()).flatten() {
                let scope = home.run(Scope::new);
                let (is, of) = (is.clone(), at.parent.clone());
                scope.stays(Rc::new(move || matches!(is(), task::Is::Here) || keeps_old(&of)));
                shows.set(true);
                return Some(
                    made.get_or_init(|| Rc::new(collect(at.clone(), || scope.run(build))))
                        .clone(),
                );
            }
            let stays = matches!(now, task::Is::Coming) && shows.get() && keeps_old(&at.parent);
            hold(stays);
            if stays || is_here && shows.get() {
                return None;
            }
            if let Some(kids) = made.get()
                && shows.replace(is_here) != is_here
            {
                put(kids, !is_here)
            }
            Some(match (now, made.get()) {
                (task::Is::Here, Some(kids)) => kids.clone(),
                (task::Is::Failed(f), _) if !f.is_dealt_with => {
                    Rc::new(collect(at.clone(), || crate::fail::PART.place(f.retry)))
                }
                (task::Is::Failed(_), _) => Rc::default(),
                _ => Rc::new(alloc::vec![Child::Late]),
            })
        })
        .picks(),
    ))
}
/// Whether an element may show what's out of date.
fn keeps_old(of: &Weak<El>) -> bool {
    of.upgrade().is_some_and(|p| p.keeps_old())
}
/// Has what this is in say that it shows what's out of date, or no longer. That ends with whatever asked.
fn holder(at: &Place) -> impl Fn(bool) + Clone + 'static {
    let (held, of) = (Rc::new(Cell::new(false)), at.parent.clone());
    let hold = move |on: bool| {
        if held.replace(on) != on
            && let Some(p) = of.upgrade()
        {
            p.holds(on)
        }
    };
    let end = hold.clone();
    on_end(move || end(false));
    hold
}

/// A pattern's binding inside a `match` or `if let` arm. It holds its last value while the arm is on its way out.
pub fn bind<T: PartialEq + Clone + 'static>(f: impl Fn() -> Option<T> + 'static) -> Signal<T> {
    Signal::memo("binding", move |prev: Option<&T>| {
        let new = f().or_else(|| prev.cloned());
        if new.as_ref() == prev { None } else { new }
    })
    .derived()
}

/// The room the container offers here: all of it, whatever else is inside. Never this content's own
/// size, so asking can't feed back into itself. See `layout.rs`.
#[derive(Clone, Copy)]
pub struct Space {
    w: Signal<f32>,
    h: Signal<f32>,
}
impl Space {
    pub fn w(self) -> Num {
        Num(self.w.get())
    }
    pub fn h(self) -> Num {
        Num(self.h.get())
    }
}
pub fn space() -> Space {
    let at = place().parent;
    let ask = |name, f: fn(&Rc<El>) -> f32| {
        let at = at.clone();
        Signal::scaled(name, move || at.upgrade().map_or(0.0, |p| f(&p)))
    };
    Space {
        w: ask("space.w", |p| p.offer_w()),
        h: ask("space.h", |p| p.offer_h()),
    }
}
