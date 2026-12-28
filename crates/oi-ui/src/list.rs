//! A list whose structure and items are tracked separately.
use crate::reactive::{Scope, Signal, dispose_later};
use alloc::vec::Vec;

/// A Copy handle, so a copy of it is the same list. Editing one item never wakes readers of the length, and a push wakes no items.
pub struct List<T: 'static> {
    items: Signal<Vec<Signal<T>>>,
    scope: Scope,
}

impl<T> Clone for List<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for List<T> {}
impl<T> PartialEq for List<T> {
    fn eq(&self, o: &Self) -> bool {
        self.items == o.items
    }
}

impl<T: 'static> List<T> {
    fn of(items: Vec<Signal<T>>) -> Self {
        let scope = Scope::new();
        List {
            items: scope.run(|| Signal::new(items)),
            scope,
        }
    }
    pub fn len(&self) -> usize {
        self.items.it().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The items as signals, tracking structure only.
    pub fn signals(&self) -> Vec<Signal<T>> {
        (*self.items.it()).clone()
    }
    /// A plain copy, tracking everything.
    pub fn snapshot(&self) -> Vec<T>
    where
        T: Clone,
    {
        self.signals().into_iter().map(|s| s.get()).collect()
    }

    pub fn push(&mut self, item: T) {
        let end = self.items.peek().len();
        self.insert(end, item)
    }
    pub fn insert(&mut self, at: usize, item: T) {
        let s = self.home().run(|| Signal::new(item));
        self.items.edit(|v| v.insert(at, s))
    }
    /// Adds any number at the end, in one go.
    pub fn extend(&mut self, items: impl IntoIterator<Item = T>) {
        let end = self.items.peek().len();
        self.splice(end, items)
    }
    /// The same, ahead of the item that's at `at` now.
    pub fn splice(&mut self, at: usize, items: impl IntoIterator<Item = T>) {
        let new: Vec<_> = self.home().run(|| items.into_iter().map(Signal::new).collect());
        if !new.is_empty() {
            self.items.edit(|v| {
                v.splice(at..at, new);
            })
        }
    }
    /// Removes one item, and only that one, however alike others are.
    pub fn remove(&mut self, item: Signal<T>) {
        let Some(at) = self.items.peek().iter().position(|s| *s == item) else {
            return;
        };
        self.items.edit(|v| {
            v.remove(at);
        });
        self.discard(item)
    }
    /// Keeps the items `f` accepts and removes the rest.
    pub fn retain(&mut self, f: impl Fn(&T) -> bool) {
        let (keep, gone): (Vec<_>, Vec<_>) = self.items.peek().iter().partition(|s| f(&s.peek()));
        if gone.is_empty() {
            return;
        }
        self.items.set(keep);
        gone.into_iter().for_each(|s| self.discard(s));
    }
    /// What new items are part of. If a row that's only made ready adds them, they go along with that, as they aren't in here for long.
    fn home(&self) -> Scope {
        let own = Scope::current().filter(|_| self.items.is_off_limits());
        own.unwrap_or(self.scope)
    }
    /// Items of a list that this one was filtered from live on in there.
    fn discard(&self, item: Signal<T>) {
        if self.scope.made(item) && !self.items.is_off_limits() {
            dispose_later(item.id)
        }
    }
    /// The matching items. They're the same items, so writing to one writes to this list. Removing them from what this gives leaves them in here.
    pub fn filter(&self, f: impl Fn(&T) -> bool) -> List<T> {
        Self::of(self.signals().into_iter().filter(|s| f(&s.it())).collect())
    }
    pub fn any(&self, f: impl Fn(&T) -> bool) -> bool {
        self.signals().iter().any(|s| f(&s.it()))
    }
    pub fn all(&self, f: impl Fn(&T) -> bool) -> bool {
        self.signals().iter().all(|s| f(&s.it()))
    }
    /// Edits every item in place.
    pub fn each(&mut self, f: impl Fn(&mut T))
    where
        T: Clone + PartialEq,
    {
        crate::reactive::batch(|| {
            for s in self.items.peek().iter() {
                let old = s.peek();
                let mut new = (*old).clone();
                f(&mut new);
                if new != *old {
                    s.set(new)
                }
            }
        })
    }
}

impl<T: 'static> From<Vec<T>> for List<T> {
    fn from(v: Vec<T>) -> Self {
        let list = Self::of(Vec::new());
        list.items
            .set(list.scope.run(|| v.into_iter().map(Signal::new).collect()));
        list
    }
}
impl<T: 'static, const N: usize> From<[T; N]> for List<T> {
    fn from(v: [T; N]) -> Self {
        Vec::from(v).into()
    }
}
impl<T: 'static> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(i: I) -> Self {
        i.into_iter().collect::<Vec<_>>().into()
    }
}

/// What `for` can walk. Lists hand out their own items; plain values get a signal per row.
pub trait Each {
    type Item: 'static;
    fn rows(self) -> Vec<Row<Self::Item>>;
}
#[derive(Clone)]
pub enum Row<T: 'static> {
    Item(Signal<T>),
    Value(T),
}

impl<T: 'static> Each for List<T> {
    type Item = T;
    fn rows(self) -> Vec<Row<T>> {
        self.signals().into_iter().map(Row::Item).collect()
    }
}
impl<T: 'static> Each for Vec<T> {
    type Item = T;
    fn rows(self) -> Vec<Row<T>> {
        self.into_iter().map(Row::Value).collect()
    }
}
impl<T: 'static, const N: usize> Each for [T; N] {
    type Item = T;
    fn rows(self) -> Vec<Row<T>> {
        self.into_iter().map(Row::Value).collect()
    }
}
impl<T: 'static> Each for core::ops::Range<T>
where
    Self: Iterator<Item = T>,
{
    type Item = T;
    fn rows(self) -> Vec<Row<T>> {
        self.map(Row::Value).collect()
    }
}

/// What becomes of a row that's written to: it goes back in a `Vec` or an array. A `List`'s rows are its items themselves.
#[doc(hidden)]
pub trait PutRow<T> {
    /// Whether it did.
    fn put_row(self, at: usize, row: T) -> bool;
}
impl<T> PutRow<T> for &mut Vec<T> {
    fn put_row(self, at: usize, row: T) -> bool {
        self[at] = row;
        true
    }
}
impl<T, const N: usize> PutRow<T> for &mut [T; N] {
    fn put_row(self, at: usize, row: T) -> bool {
        self[at] = row;
        true
    }
}
/// For anything else, which Rust only gets to after those.
#[doc(hidden)]
pub trait PutNoRow<T> {
    fn put_row(&mut self, _: usize, _: T) -> bool {
        false
    }
}
impl<L, T> PutNoRow<T> for &mut L {}

/// What `x.remove(item)` is given: from a list, the item itself. Rust looks for this one first.
#[doc(hidden)]
pub trait FromList {
    fn which<U>(&self, item: Signal<U>) -> Signal<U> {
        item
    }
}
impl<T> FromList for List<T> {}
/// From anything else, what's in it, such as the place in a `Vec`.
#[doc(hidden)]
pub trait FromOther {
    fn which<U: Clone>(&self, item: Signal<U>) -> U {
        item.get()
    }
}
impl<T> FromOther for &T {}
