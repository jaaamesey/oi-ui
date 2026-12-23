//! A list whose structure and items are tracked separately.
use crate::reactive::{Scope, Signal, dispose_later};
use alloc::vec::Vec;

/// A Copy handle. Editing one item never wakes readers of the length, and a push wakes no items.
pub struct List<T: 'static> { items: Signal<Vec<Signal<T>>>, scope: Scope }

impl<T> Clone for List<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for List<T> {}
impl<T> PartialEq for List<T> { fn eq(&self, o: &Self) -> bool { self.items == o.items } }

impl<T: 'static> List<T> {
    fn of(items: Vec<Signal<T>>) -> Self {
        let scope = Scope::new();
        List { items: scope.run(|| Signal::new(items)), scope }
    }
    pub fn len(&self) -> usize { self.items.it().len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    /// The items as signals, tracking structure only.
    pub fn signals(&self) -> Vec<Signal<T>> { (*self.items.it()).clone() }
    /// A plain copy, tracking everything.
    pub fn snapshot(&self) -> Vec<T> where T: Clone { self.signals().into_iter().map(|s| s.get()).collect() }

    pub fn push(&self, item: T) { self.insert(self.items.peek().len(), item) }
    pub fn insert(&self, at: usize, item: T) {
        let s = self.scope.run(|| Signal::new(item));
        self.items.update(|v| v.insert(at, s))
    }
    /// Adds any number at the end, in one go.
    pub fn extend(&self, items: impl IntoIterator<Item = T>) { self.splice(self.items.peek().len(), items) }
    /// The same, ahead of the item that's at `at` now.
    pub fn splice(&self, at: usize, items: impl IntoIterator<Item = T>) {
        let new: Vec<_> = self.scope.run(|| items.into_iter().map(Signal::new).collect());
        if !new.is_empty() { self.items.update(|v| { v.splice(at..at, new); }) }
    }
    /// Removes one item, and only that one, however alike others are.
    pub fn remove(&self, item: Signal<T>) {
        let mut keep = (*self.items.peek()).clone();
        let Some(at) = keep.iter().position(|s| *s == item) else { return };
        keep.remove(at);
        self.items.set(keep);
        dispose_later(item.id)
    }
    /// Keeps the items `f` accepts and removes the rest.
    pub fn retain(&self, f: impl Fn(&T) -> bool) {
        let (keep, gone): (Vec<_>, Vec<_>) = self.items.peek().iter().partition(|s| f(&s.peek()));
        if gone.is_empty() { return }
        self.items.set(keep);
        gone.into_iter().for_each(|s| dispose_later(s.id));
    }
    /// The matching items. They're the same items, so writing to one writes to this list.
    pub fn filter(&self, f: impl Fn(&T) -> bool) -> List<T> { Self::of(self.signals().into_iter().filter(|s| f(&s.it())).collect()) }
    pub fn any(&self, f: impl Fn(&T) -> bool) -> bool { self.signals().iter().any(|s| f(&s.it())) }
    pub fn all(&self, f: impl Fn(&T) -> bool) -> bool { self.signals().iter().all(|s| f(&s.it())) }
    /// Edits every item in place.
    pub fn each(&self, f: impl Fn(&mut T)) where T: Clone + PartialEq {
        crate::reactive::batch(|| for s in self.items.peek().iter() {
            let old = s.peek();
            let mut new = (*old).clone();
            f(&mut new);
            if new != *old { s.set(new) }
        })
    }
}

impl<T: 'static> From<Vec<T>> for List<T> {
    fn from(v: Vec<T>) -> Self {
        let list = Self::of(Vec::new());
        list.items.set(list.scope.run(|| v.into_iter().map(Signal::new).collect()));
        list
    }
}
impl<T: 'static, const N: usize> From<[T; N]> for List<T> { fn from(v: [T; N]) -> Self { Vec::from(v).into() } }
impl<T: 'static> FromIterator<T> for List<T> { fn from_iter<I: IntoIterator<Item = T>>(i: I) -> Self { i.into_iter().collect::<Vec<_>>().into() } }

/// What `for` can walk. Lists hand out their own items; plain values get a signal per row.
pub trait Each { type Item: 'static; fn rows(self) -> Vec<Row<Self::Item>>; }
#[derive(Clone)]
pub enum Row<T: 'static> { Item(Signal<T>), Value(T) }

impl<T: 'static> Each for List<T> { type Item = T; fn rows(self) -> Vec<Row<T>> { self.signals().into_iter().map(Row::Item).collect() } }
impl<T: 'static> Each for Vec<T> { type Item = T; fn rows(self) -> Vec<Row<T>> { self.into_iter().map(Row::Value).collect() } }
impl<T: 'static, const N: usize> Each for [T; N] { type Item = T; fn rows(self) -> Vec<Row<T>> { self.into_iter().map(Row::Value).collect() } }
impl<T: 'static> Each for core::ops::Range<T> where Self: Iterator<Item = T> { type Item = T; fn rows(self) -> Vec<Row<T>> { self.map(Row::Value).collect() } }
