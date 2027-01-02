//! Things as bytes, for what shares no memory with the app. Both sides are the same build, so neither has to expect anything else.
use crate::{List, Str, theme::Color};
use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, string::String, sync::Arc, vec::Vec};
use core::ops::Range;
use smallvec::SmallVec;

/// What can go to work in the [`background`](crate::background::background) and come back: numbers, text, lists and the like, and types of
/// yours with `#[derive(Sent)]`. It's copied, so changing it there changes nothing here.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't go to the background and back",
    note = "put `#[derive(Sent)]` on a type of yours; signals and callbacks stay where they are"
)]
pub trait Sent: Sized {
    fn put(&self, to: &mut Vec<u8>);
    /// Nothing if it makes no sense.
    fn get(from: &mut &[u8]) -> Option<Self>;
}
pub(crate) fn bytes(it: &impl Sent) -> Vec<u8> {
    let mut to = Vec::new();
    it.put(&mut to);
    to
}

macro_rules! numbers {
    ($($t:ty),*) => { $(impl Sent for $t {
        fn put(&self, to: &mut Vec<u8>) { to.extend_from_slice(&self.to_le_bytes()) }
        fn get(from: &mut &[u8]) -> Option<Self> {
            let (it, rest) = from.split_first_chunk()?;
            *from = rest;
            Some(<$t>::from_le_bytes(*it))
        }
    })* };
}
numbers!(u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize, f32, f64);
impl Sent for bool {
    fn put(&self, to: &mut Vec<u8>) {
        to.push(*self as u8)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(u8::get(from)? != 0)
    }
}
impl Sent for char {
    fn put(&self, to: &mut Vec<u8>) {
        (*self as u32).put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        char::from_u32(u32::get(from)?)
    }
}
fn text<'a>(from: &mut &'a [u8]) -> Option<&'a str> {
    let n = usize::get(from)?;
    let (it, rest) = from.split_at_checked(n)?;
    *from = rest;
    core::str::from_utf8(it).ok()
}
macro_rules! texts {
    ($($t:ty),*) => { $(impl Sent for $t {
        fn put(&self, to: &mut Vec<u8>) {
            self.len().put(to);
            to.extend_from_slice(self.as_bytes())
        }
        fn get(from: &mut &[u8]) -> Option<Self> { Some(text(from)?.into()) }
    })* };
}
texts!(Str, String);
impl<T: Sent> Sent for Vec<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        (0..usize::get(from)?).map(|_| T::get(from)).collect()
    }
}
impl<T: Sent> Sent for Rc<[T]> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(Vec::get(from)?.into())
    }
}
impl<T: Sent> Sent for SmallVec<[T; 1]> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        (0..usize::get(from)?).map(|_| T::get(from)).collect()
    }
}
impl<T: Sent> Sent for Range<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.start.put(to);
        self.end.put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(T::get(from)?..T::get(from)?)
    }
}
impl<T: Sent + Clone + 'static> Sent for List<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.snapshot().put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(Vec::get(from)?.into())
    }
}
impl<K: Sent + Ord, V: Sent> Sent for BTreeMap<K, V> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        for (k, v) in self {
            k.put(to);
            v.put(to)
        }
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        (0..usize::get(from)?)
            .map(|_| Some((K::get(from)?, V::get(from)?)))
            .collect()
    }
}
/// What's shared is made again on the other side.
macro_rules! held {
    ($($t:ident),*) => { $(impl<T: Sent> Sent for $t<T> {
        fn put(&self, to: &mut Vec<u8>) { (**self).put(to) }
        fn get(from: &mut &[u8]) -> Option<Self> { Some($t::new(T::get(from)?)) }
    })* };
}
held!(Box, Rc, Arc);
impl<T: Sent> Sent for Option<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.is_some().put(to);
        if let Some(it) = self {
            it.put(to)
        }
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(from)? { Some(T::get(from)?) } else { None })
    }
}
impl<T: Sent, E: Sent> Sent for Result<T, E> {
    fn put(&self, to: &mut Vec<u8>) {
        self.is_ok().put(to);
        match self {
            Ok(it) => it.put(to),
            Err(e) => e.put(to),
        }
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(from)? {
            Ok(T::get(from)?)
        } else {
            Err(E::get(from)?)
        })
    }
}
impl<T: Sent, const N: usize> Sent for [T; N] {
    fn put(&self, to: &mut Vec<u8>) {
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let all: Option<Vec<T>> = (0..N).map(|_| T::get(from)).collect();
        all?.try_into().ok()
    }
}
macro_rules! tuples {
    ($($($t:ident $n:tt)*;)*) => { $(impl<$($t: Sent),*> Sent for ($($t,)*) {
        fn put(&self, _to: &mut Vec<u8>) { $(self.$n.put(_to);)* }
        fn get(_from: &mut &[u8]) -> Option<Self> { Some(($($t::get(_from)?,)*)) }
    })* };
}
tuples! {
    ;
    A 0;
    A 0 B 1;
    A 0 B 1 C 2;
    A 0 B 1 C 2 D 3;
    A 0 B 1 C 2 D 3 E 4;
    A 0 B 1 C 2 D 3 E 4 F 5;
    A 0 B 1 C 2 D 3 E 4 F 5 G 6;
    A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7;
}
impl Sent for Color {
    fn put(&self, to: &mut Vec<u8>) {
        [self.r, self.g, self.b, self.a].put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let [r, g, b, a] = Sent::get(from)?;
        Some(Color { r, g, b, a })
    }
}
