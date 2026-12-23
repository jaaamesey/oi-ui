//! Elements and how they get built. Structure is lazy too: branches and loops are nodes in the graph.
use crate::{Str, image::{Fit, Src}, layout::{Kids, Slots}, list::{Each, Row}, reactive::*, paint::{Inks, Marks}, theme::{Color, TextStyle}, window::Window};
use alloc::{boxed::Box, collections::BTreeMap, rc::{Rc, Weak}, vec::Vec};
use core::cell::{Cell, OnceCell, RefCell};

/// A prop: fixed, or read from the graph whenever its element needs it.
#[derive(Clone)]
pub enum Val<T: 'static> { Is(T), Of(Rc<dyn Fn() -> T>) }

impl<T: Clone> Val<T> {
    pub fn of(f: impl Fn() -> T + 'static) -> Self { Val::Of(Rc::new(f)) }
    pub fn get(&self) -> T { match self { Val::Is(v) => v.clone(), Val::Of(f) => f() } }
}

/// A length. Bare numbers are units of a quarter rem.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Len { #[default] Fit, U(f32), Pct(f32), Fill(f32), Hairline }
impl From<i32> for Len { fn from(v: i32) -> Self { Len::U(v as f32) } }
impl From<f32> for Len { fn from(v: f32) -> Self { Len::U(v) } }
impl From<f64> for Len { fn from(v: f64) -> Self { Len::U(v as f32) } }

impl From<Num> for Len { fn from(v: Num) -> Self { Len::U(v.0) } }

/// A plain number, written as an integer or a float.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct Num(pub f32);
impl core::fmt::Display for Num { fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result { self.0.fmt(f) } }
impl From<i32> for Num { fn from(v: i32) -> Self { Num(v as f32) } }
impl From<f32> for Num { fn from(v: f32) -> Self { Num(v) } }
impl From<f64> for Num { fn from(v: f64) -> Self { Num(v as f32) } }
impl PartialEq<i32> for Num { fn eq(&self, o: &i32) -> bool { self.0 == *o as f32 } }
impl PartialEq<f64> for Num { fn eq(&self, o: &f64) -> bool { self.0 == *o as f32 } }
impl PartialOrd<i32> for Num { fn partial_cmp(&self, o: &i32) -> Option<core::cmp::Ordering> { self.0.partial_cmp(&(*o as f32)) } }
impl PartialOrd<f64> for Num { fn partial_cmp(&self, o: &f64) -> Option<core::cmp::Ordering> { self.0.partial_cmp(&(*o as f32)) } }
macro_rules! arithmetic {
    ($($op:ident $f:ident $sign:tt),*) => { $(
        impl core::ops::$op<f64> for Num { type Output = Num; fn $f(self, o: f64) -> Num { Num(self.0 $sign o as f32) } }
        impl core::ops::$op<i32> for Num { type Output = Num; fn $f(self, o: i32) -> Num { Num(self.0 $sign o as f32) } }
        impl core::ops::$op for Num { type Output = Num; fn $f(self, o: Num) -> Num { Num(self.0 $sign o.0) } }
    )* };
}
arithmetic! { Add add +, Sub sub -, Mul mul *, Div div / }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align { Start, Center, End, Stretch, Between }
/// Which side of the edge a stroke sits on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge { Inside, Center, Outside }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role { None, Text, Button, Checkbox, Radio, TextField, Heading, List, ListItem, Image }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor { Default, Pointer, Text }

/// Bare words in props: `w=fill`, `align=center`.
#[allow(non_upper_case_globals)]
pub mod kw {
    use super::*;
    use crate::kit::Look;
    pub const fit: Len = Len::Fit;
    pub const fill: Len = Len::Fill(1.0);
    pub const hairline: Len = Len::Hairline;
    pub const start: Align = Align::Start;
    pub const center: Align = Align::Center;
    pub const end: Align = Align::End;
    pub const stretch: Align = Align::Stretch;
    pub const between: Align = Align::Between;
    pub const cover: Fit = Fit::Cover;
    pub const contain: Fit = Fit::Contain;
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
    /// Nothing a screen reader should mention.
    pub const decoration: Role = Role::None;
    pub const filled: Look = Look::Filled;
    pub const soft: Look = Look::Soft;
    pub const plain: Look = Look::Plain;
    pub const danger: Look = Look::Danger;
}

/// A callback prop. Copy, like everything else a component touches.
pub struct On<T: 'static = ()>(Signal<Rc<dyn Fn(T)>>);
impl<T> Clone for On<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for On<T> {}
impl<T> On<T> {
    pub fn with(f: impl Fn(T) + 'static) -> Self { On(Signal::new(Rc::new(f))) }
    pub fn call_with(self, v: impl Into<T>) { let (f, v) = (self.0.peek(), v.into()); batch(|| untrack(|| f(v))) }
}
impl On {
    pub fn new(f: impl Fn() + 'static) -> Self { Self::with(move |()| f()) }
    pub fn call(self) { self.call_with(()) }
}

/// A piece of interface that hasn't been placed yet: children, slots, hook results.
#[derive(Clone, Copy)]
pub struct Ui(Signal<Rc<dyn Fn()>>);
impl Ui { pub fn new(f: impl Fn() + 'static) -> Self { Ui(Signal::new(Rc::new(f))) } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { V, H, Text, Input, Icon, Img, Fill, Stroke }

macro_rules! props {
    ({ $($name:ident: $t:ty),* $(,)? } { $($handler:ident: $h:ty),* $(,)? }) => {
        /// One prop that was set.
        #[allow(non_camel_case_types)]
        pub enum Prop { $($name(Val<$t>),)* $($handler($h)),* }
        /// Collects props while an element is written.
        impl Props { $(pub fn $name(mut self, v: Val<$t>) -> Self { self.0.push(Prop::$name(v)); self })* $(pub fn $handler(mut self, v: $h) -> Self { self.0.push(Prop::$handler(v)); self })* }
        impl Style {
            $(pub fn $name(&self) -> Option<&Val<$t>> { self.0.iter().rev().find_map(|p| match p { Prop::$name(v) => Some(v), _ => None }) })*
            $(pub fn $handler(&self) -> Option<$h> { self.0.iter().rev().find_map(|p| match p { Prop::$handler(v) => Some(*v), _ => None }) })*
        }
    };
}
#[derive(Default)]
pub struct Props(Vec<Prop>);
/// The props an element was given. Most have a handful out of dozens, so only those are stored.
pub struct Style(Box<[Prop]>);
props! { {
    w: Len, h: Len, min_w: Len, max_w: Len, min_h: Len, max_h: Len,
    gap: Len, pad: Len, px: Len, py: Len, pt: Len, pb: Len, pl: Len, pr: Len,
    align: Align, justify: Align, place: Align, wrap: bool, scroll: bool, clip: bool,
    bg: Color, ink: Color, border: Len, border_color: Color, r: Len, squircle: bool, shadow: Num, opacity: Num, dx: Len, dy: Len,
    color: Color, style: TextStyle, size: Num, weight: Num, strike: Num, nowrap: bool, multiline: bool, indent: Str, inks: Inks, marks: Marks, foreign: Str,
    edge: Edge, src: Src, fit: Fit, path: Str, stroke: Num, placeholder: Str,
    waiting: bool, role: Role, label: Str, checked: bool, disabled: bool, focusable: bool, cursor: Cursor,
} {
    on_click: On, on_double_click: On, on_enter: On, on_escape: On, on_blur: On, on_save: On,
    // Interaction state, bound to a signal rather than reported through events.
    hover: Signal<bool>, press: Signal<bool>, focus: Signal<bool>, focus_ring: Signal<bool>, value: Signal<Str>, selection: Signal<(usize, usize)>,
    // Stands in for what's inside, in the same place, until that has everything it needs to show.
    fallback: Ui,
} }

pub enum Child { El(Rc<El>), Slot(Signal<Rc<Vec<Child>>>), /** Something that still waits for an async value. */ Late }
impl Clone for Child {
    fn clone(&self) -> Self { match self { Child::El(e) => Child::El(e.clone()), Child::Slot(s) => Child::Slot(*s), Child::Late => Child::Late } }
}

/// What's inside an element. Only branches and loops can change it.
pub(crate) enum Content { Fixed(Kids), Live(Box<[Child]>) }

pub struct El {
    pub kind: Kind,
    pub id: u32,
    pub style: Style,
    pub parent: Weak<El>,
    pub(crate) content: OnceCell<Content>,
    /// Builds what's inside, the first time anyone asks. By then everything around it is in place, so
    /// it can ask for its room straight away.
    build: Cell<Option<Box<dyn FnOnce()>>>,
    /// Position among the parent's elements, kept current by `El::children`.
    pub index: Cell<usize>,
    pub(crate) scope: Scope,
    pub(crate) slots: Slots,
    pub(crate) edit: Option<crate::input::Edit>,
    /// The `fallback`, once it has been needed, and whether that's over.
    cover: OnceCell<Rc<El>>,
    pub(crate) settled: Cell<bool>,
    /// Whether this is a fallback, laid over its container.
    pub(crate) covers: bool,
    /// Scroll offset, as a signal like any other.
    pub scroll: Option<Signal<f32>>,
}

/// Where new elements go while a component builds.
#[derive(Default)]
struct Cursor_ { parent: Weak<El>, out: Vec<Child>, next: u32 }
local!(static CURSOR: RefCell<Cursor_> = RefCell::new(Cursor_::default()));

fn push(c: Child) { CURSOR.with(|k| k.borrow_mut().out.push(c)) }

pub(crate) fn collect(parent: Weak<El>, f: impl FnOnce()) -> Vec<Child> {
    let saved = CURSOR.with(|k| { let mut k = k.borrow_mut(); (core::mem::replace(&mut k.parent, parent), core::mem::take(&mut k.out)) });
    untrack(f);
    CURSOR.with(|k| { let mut k = k.borrow_mut(); k.parent = saved.0; core::mem::replace(&mut k.out, saved.1) })
}

pub(crate) fn make(kind: Kind, covers: bool, props: Props, parent: Weak<El>, kids: impl FnOnce() + 'static) -> Rc<El> {
    let id = CURSOR.with(|k| { let mut k = k.borrow_mut(); k.next += 1; k.next });
    let scope = Scope::current().expect("oi-ui: elements need a component around them");
    let style = Style(props.0.into_boxed_slice());
    let edit = (kind == Kind::Input).then(|| crate::input::Edit::new(style.selection()));
    let scroll = style.scroll().is_some().then(|| Signal::new(0.0));
    let el = Rc::new(El {
        kind, id, style, parent, content: OnceCell::new(), build: Cell::new(Some(Box::new(kids))), index: Cell::new(0), scope, slots: Slots::default(), edit, scroll, cover: OnceCell::new(), settled: Cell::new(false), covers,
    });
    if let Some(focus) = el.style.focus() {
        let el = Rc::downgrade(&el);
        effect(move || if focus.get() { crate::input::request_focus(&el) });
    }
    el
}

impl El {
    pub(crate) fn content(self: &Rc<Self>) -> &Content {
        if let Some(build) = self.build.take() {
            let kids = collect(Rc::downgrade(self), || self.scope.run(build));
            let fixed = kids.iter().map(|c| match c { Child::El(e) => Some(e.clone()), _ => None }).collect::<Option<Vec<_>>>();
            let _ = self.content.set(match fixed { Some(k) => Content::Fixed(Kids::new(k)), None => Content::Live(kids.into()) });
        }
        self.content.get().expect("oi-ui: content asked what's in its own container while being built")
    }
}

impl El {
    /// The fallback, while it's what shows.
    pub(crate) fn cover(self: &Rc<Self>) -> Option<Rc<El>> {
        let f = self.style.fallback()?;
        (self.suspended() > 0.0).then(|| self.cover.get_or_init(|| {
            let props = Props::default().align(Val::Is(Align::Center)).justify(Val::Is(Align::Center));
            self.scope.run(|| make(Kind::V, true, props, Rc::downgrade(self), move || f.place()))
        }).clone())
    }
    /// What there is to see inside: the children, or what stands in for them.
    pub(crate) fn shown(self: &Rc<Self>) -> Kids { self.cover().map_or_else(|| self.children(), |c| Kids(Rc::new(alloc::vec![c]))) }
}

/// Adds an element where the current component is building.
pub fn el(kind: Kind, props: Props, kids: impl FnOnce() + 'static) {
    let parent = CURSOR.with(|k| k.borrow().parent.clone());
    push(Child::El(make(kind, false, props, parent, kids)));
}

pub trait Component { fn build(self); }
/// Lets an app that has no use for the window leave it out. One that has it as a prop uses that instead.
pub trait NoWindow: Sized { fn window(self, _: Signal<crate::prelude::Window>) -> Self { self } }
impl<T: Component> NoWindow for T {}
pub fn component(c: impl Component) { Scope::new().run(|| c.build()) }

pub fn text(f: Val<Str>) { el(Kind::Text, Props::default().label(f), || ()) }

/// Anything that can stand in braces between tags.
pub trait IntoChild { fn place(self); }
impl IntoChild for Ui { fn place(self) { (self.0.peek())() } }
impl IntoChild for Option<Ui> { fn place(self) { if let Some(u) = self { u.place() } } }
impl<T: core::fmt::Display> IntoChild for Signal<T> { fn place(self) { text(Val::of(move || format_args!("{}", self.it()).into())) } }

/// Runs `kids` with `T` provided to everything inside.
pub fn provide_to<T: 'static>(value: Signal<T>, kids: impl FnOnce()) { Scope::new().run(|| { provide(value); kids() }) }

/// `if` and `match`: rebuilt only when `key` picks a different arm.
pub fn branch(key: impl Fn() -> usize + 'static, build: impl Fn(usize) + 'static) {
    let (home, parent) = (Scope::current().unwrap(), CURSOR.with(|k| k.borrow().parent.clone()));
    let shown: Cell<Option<(usize, Scope)>> = Cell::new(None);
    push(Child::Slot(Signal::memo("branch", move |_| {
        let k = key();
        if shown.get().is_some_and(|s| s.0 == k) { return None }
        if let Some((_, old)) = shown.take() { old.dispose() }
        let scope = home.run(Scope::new);
        shown.set(Some((k, scope)));
        Some(Rc::new(collect(parent.clone(), || scope.run(|| build(k)))))
    })))
}

/// The rest of a component, once what it awaits is there.
pub fn ready(is: impl Fn() -> bool + 'static, build: impl FnOnce() + 'static) {
    let (home, parent, build) = (Scope::current().unwrap(), CURSOR.with(|k| k.borrow().parent.clone()), Cell::new(Some(build)));
    push(Child::Slot(Signal::memo("await", move |was| {
        let b = build.take()?;
        if !is() { build.set(Some(b)); return was.is_none().then(|| Rc::new(alloc::vec![Child::Late])) }
        let scope = home.run(Scope::new);
        Some(Rc::new(collect(parent.clone(), || scope.run(b))))
    })))
}

/// A pattern's binding inside a `match` or `if let` arm. It holds its last value while the arm is on its way out.
pub fn bind<T: PartialEq + Clone + 'static>(f: impl Fn() -> Option<T> + 'static) -> Signal<T> {
    Signal::memo("binding", move |prev: Option<&T>| {
        let new = f().or_else(|| prev.cloned());
        if new.as_ref() == prev { None } else { new }
    })
}

/// Which row of a `for` this is when it has no `key`: a list's own item, wherever it moves, or a plain value by its place.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nth { Item(Id), At(usize) }

struct Kept<T: 'static> { scope: Scope, kids: Vec<Child>, item: Signal<T>, owned: bool }

/// `for`: rows are kept by key, so they move instead of being rebuilt.
pub fn each<S: Each, K: Ord + Clone + 'static>(list: impl Fn() -> S + 'static, key: impl Fn(Signal<S::Item>, Nth) -> K + 'static, build: impl Fn(Signal<S::Item>) + 'static)
where S::Item: Clone + PartialEq {
    let (home, parent) = (Scope::current().unwrap(), CURSOR.with(|k| k.borrow().parent.clone()));
    let kept: RefCell<BTreeMap<K, Kept<S::Item>>> = RefCell::default();
    push(Child::Slot(Signal::memo("each", move |_| {
        let mut old = kept.take();
        let mut new = BTreeMap::new();
        let mut out = Vec::new();
        for (i, row) in list().rows().into_iter().enumerate() {
            let (scope, item, owned) = match row {
                Row::Item(s) => (None, s, false),
                Row::Value(v) => { let s = home.run(Scope::new); (Some(s), s.run(|| Signal::new(v)), true) }
            };
            let k = key(item, if owned { Nth::At(i) } else { Nth::Item(item.id) });
            if new.contains_key(&k) { warn("two rows of a `for` share a key, so only the first is shown".into()); continue }
            let row = match old.remove(&k) {
                Some(r) if r.owned && owned => {
                    let v = item.peek();
                    if *r.item.peek() != *v { r.item.set((*v).clone()) }
                    if let Some(s) = scope { s.dispose() }
                    r
                }
                Some(r) if !owned && r.item == item => r,
                stale => {
                    if let Some(r) = stale { r.scope.dispose() }
                    let scope = scope.unwrap_or_else(|| home.run(Scope::new));
                    let kids = collect(parent.clone(), || scope.run(|| build(item)));
                    Kept { scope, kids, item, owned }
                }
            };
            out.extend(row.kids.iter().cloned());
            new.insert(k, row);
        }
        old.into_values().for_each(|r| r.scope.dispose());
        kept.replace(new);
        Some(Rc::new(out))
    })))
}

/// The room the container offers here: all of it, whatever else is inside. Never this content's own
/// size, so asking can't feed back into itself. See `layout.rs`.
#[derive(Clone, Copy)]
pub struct Space { w: Signal<f32>, h: Signal<f32> }
impl Space {
    pub fn w(self) -> Num { Num(self.w.get()) }
    pub fn h(self) -> Num { Num(self.h.get()) }
}
pub fn space() -> Space {
    let at = CURSOR.with(|k| k.borrow().parent.clone());
    let ask = |name, f: fn(&Rc<El>) -> f32| {
        let at = at.clone();
        Signal::scaled(name, move || at.upgrade().map_or(0.0, |p| f(&p) / Window::unit()))
    };
    Space { w: ask("space.w", |p| p.offer_w()), h: ask("space.h", |p| p.offer_h()) }
}
