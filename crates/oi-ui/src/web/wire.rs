//! What the page and the app say to each other. They're in two threads that share nothing, so all of it goes over as bytes, along with the
//! pictures and other things that only the browser can pass on. Both are the same build, so neither has to expect anything else.
use crate::{
    Str,
    element::{Align, Cursor, Range, Role},
    layout::Axis,
    paint::{Items, Layer, Rect},
    roll::{News, Placed},
    semantics::{Field, Node},
    stage::{Event, Foreign, ScrollBar},
    text::{Shaped, Track},
    theme::Color,
    window::Window,
};
use alloc::{boxed::Box, collections::BTreeSet, rc::Rc, string::ToString, sync::Arc, vec::Vec};
use core::cell::RefCell;
use smallvec::SmallVec;

/// What the page tells the app.
pub(super) enum Note {
    /** What happened, and when. */
    Event(Event, f64),
    /** Whatever was held down no longer is. */
    Release,
    /** A key in a text field that the app may have another use for than the field does. */
    Offer {
        key: Str,
        shift: bool,
        word: bool,
    },
    /** A key that's for the app to make sense of, whatever has the focus by the time it gets there. */
    Typed {
        key: Str,
        shift: bool,
        word: bool,
    },
    /** What someone pasted, likewise. */
    Paste(Str),
    /** Someone went into this field, and what it has in it there, as the browser has its own idea of where the caret goes. */
    Entered {
        of: u32,
        value: Str,
        at: (usize, usize),
    },
    /** What's in the field that has focus now, by its number, and what was added to it if that's all that happened. */
    Edit {
        of: u32,
        value: Str,
        at: (usize, usize),
        added: Str,
    },
    /** That has in it what the app gave it, up to this one. */
    Has(u64),
    /** Another page of the same site has kept this, or no longer does. Without a key that's everything. */
    Kept(Option<Str>, Option<Str>),
    Rolled(News),
    /** What the page knows about its surroundings, how many real pixels go in a unit, and whether it's at another address. */
    Around(Window, f32, bool),
    /** Focus went to something of the page's own. */
    StepOut,
    /** Whether a screen reader wants to know of everything. */
    Read(bool),
    /** A picture that was asked for, how large it is by itself, and whether it can be of any size. And
    how many pixels the one that was made has, which stays on the page. */
    Picture(usize, Option<((f32, f32), bool, (u32, u32))>),
    /** For `oi`. */
    Asked(u32, Str),
    /** It has drawn the last picture it was sent. */
    Took,
    /** It made no sense of one, so it needs all there is. */
    Again,
}

/// The first thing it's told.
pub(super) struct Start {
    pub window: Window,
    pub real_pixels: f32,
    /** Whether fingers land on the page's own text fields. */
    pub touches: bool,
    pub whole: bool,
    /** What's kept, by its key. */
    pub kept: Vec<(Str, Str)>,
    /** Where what it fetches is from. */
    pub base: Str,
    /** When the page's clock began. */
    pub began: f64,
}

/// What the app tells the page.
pub(super) enum Ask {
    /** It has started, and hears what it's told from now on. */
    Ready,
    Drawn(Picture),
    /** What the interface means. With `true`, what isn't among these stays as well, as it's only being worked out again. */
    Nodes(Vec<Node>, bool),
    Now(Now),
    /** What to keep under a key, if anything. */
    Keep(Str, Option<Str>),
    Copy(Str),
    /** A picture to decode, from an address or from what's in the file, and how large it's to be. */
    Decode(usize, Option<Str>, Vec<u8>, (f32, f32)),
    /** A font's number, its name, which characters it's for, and what's in it. */
    Font(usize, Str, Str, Vec<u8>),
    Answer(u32, Str),
    /** Tab has left the app, backwards or not, which it got to hear of when the page couldn't tell yet. */
    Left(bool),
    /** It can't start. */
    Failed(Str),
    /** Something went wrong that nothing caught, so it may have stopped for good. */
    Stopped(Str),
}
/// Something new to look at.
pub(super) struct Picture {
    /** How much of what it was told this shows. */
    pub heard: u64,
    /** What there is to draw, if that's any different, in something this large. */
    pub frame: Option<Told>,
    pub size: [f32; 2],
    pub real_pixels: f32,
    /** What the page scrolls by itself. */
    pub apart: Option<Placed>,
    pub foreign: Option<Vec<Foreign>>,
}
/// What the page goes by when something happens, as it can't wait to be told.
#[derive(Clone, PartialEq)]
pub(super) struct Now {
    /** How much of what it was told this has in it. */
    pub heard: u64,
    /** Whether its fields may be elsewhere by now than where it last said, as something has scrolled. And those in what's drawn apart. */
    pub scrolls: bool,
    pub rolls: bool,
    /** Whether there's a picture of that still to come. */
    pub draws: bool,
    pub focus: Option<u32>,
    /** What the field with the focus is to say, if that's not what the page has in it. */
    pub field: Option<Given>,
    pub cursor: Cursor,
    /** Whether what's under the pointer has a menu, which text field is there, and whether what was last pressed is around one. */
    pub menu: bool,
    pub under: Option<u32>,
    pub near: bool,
    /** Whether anything saves, and whether anything around the focus listens to keys. */
    pub saves: bool,
    pub listens: bool,
    /** Whether Tab indents what's in the field. */
    pub indents: bool,
    /** Whether Tab leaves the app from here, on and back. */
    pub leaves: [bool; 2],
    pub route: Str,
}
/// Text and what's selected in it, and how many times the app has said so.
#[derive(Clone, PartialEq)]
pub(super) struct Given {
    pub nth: u64,
    pub value: Str,
    pub at: (usize, usize),
}

pub(crate) trait Wire: Sized {
    fn put(&self, to: &mut Vec<u8>);
    /// Nothing if there's less than there should be.
    fn get(from: &mut &[u8]) -> Option<Self>;
}
pub(super) fn bytes(it: &impl Wire) -> Vec<u8> {
    let mut to = Vec::new();
    it.put(&mut to);
    to
}

macro_rules! numbers {
    ($($t:ty),*) => { $(impl Wire for $t {
        fn put(&self, to: &mut Vec<u8>) { to.extend(self.to_le_bytes()) }
        fn get(from: &mut &[u8]) -> Option<Self> {
            let (it, rest) = from.split_first_chunk()?;
            *from = rest;
            Some(<$t>::from_le_bytes(*it))
        }
    })* };
}
numbers!(u8, u16, i16, i32, u32, u64, usize, f32, f64);
impl Wire for bool {
    fn put(&self, to: &mut Vec<u8>) {
        to.push(*self as u8)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(u8::get(from)? != 0)
    }
}
impl Wire for Str {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        to.extend(self.as_bytes())
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let n = usize::get(from)?;
        let (it, rest) = from.split_at_checked(n)?;
        *from = rest;
        Some(core::str::from_utf8(it).ok()?.into())
    }
}
crate::local!(static NAMES: RefCell<BTreeSet<&'static str>> = RefCell::new(BTreeSet::new()));
/// Names in the app's own code, of which there are few. So each is kept, once.
impl Wire for &'static str {
    fn put(&self, to: &mut Vec<u8>) {
        Str::from(*self).put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let name = Str::get(from)?;
        Some(NAMES.with(|n| {
            let mut n = n.borrow_mut();
            n.get(&*name).copied().unwrap_or_else(|| {
                let name: &'static str = name.to_string().leak();
                n.insert(name);
                name
            })
        }))
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        (0..usize::get(from)?).map(|_| T::get(from)).collect()
    }
}
impl<T: Wire> Wire for Arc<[T]> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(Vec::get(from)?.into())
    }
}
impl<T: Wire> Wire for Rc<[T]> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some(Vec::get(from)?.into())
    }
}
impl<T: Wire> Wire for SmallVec<[T; 1]> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        (0..usize::get(from)?).map(|_| T::get(from)).collect()
    }
}
/// What's shared is made again on the other side.
macro_rules! held {
    ($($t:ty: $of:ty),*) => { $(impl Wire for $t {
        fn put(&self, to: &mut Vec<u8>) { (**self).put(to) }
        fn get(from: &mut &[u8]) -> Option<Self> { Some(<$of>::get(from)?.into()) }
    })* };
}
held!(Rc<Shaped>: Shaped, Rc<Items>: Items, Rc<Track>: Track, Box<Layer>: Layer);
impl Wire for core::ops::Range<usize> {
    fn put(&self, to: &mut Vec<u8>) {
        (self.start, self.end).put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let (start, end) = Wire::get(from)?;
        Some(start..end)
    }
}
/// A frame, as `Teller` writes it.
pub(super) struct Told(pub Vec<u8>);
impl Wire for Told {
    fn put(&self, to: &mut Vec<u8>) {
        self.0.len().put(to);
        to.extend_from_slice(&self.0)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let n = usize::get(from)?;
        let (it, rest) = from.split_at_checked(n)?;
        *from = rest;
        Some(Told(it.to_vec()))
    }
}
impl<T: Wire> Wire for Option<T> {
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
impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, to: &mut Vec<u8>) {
        self.0.put(to);
        self.1.put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some((A::get(from)?, B::get(from)?))
    }
}
impl<A: Wire, B: Wire, C: Wire> Wire for (A, B, C) {
    fn put(&self, to: &mut Vec<u8>) {
        self.0.put(to);
        self.1.put(to);
        self.2.put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        Some((A::get(from)?, B::get(from)?, C::get(from)?))
    }
}
impl<T: Wire, const N: usize> Wire for [T; N] {
    fn put(&self, to: &mut Vec<u8>) {
        self.iter().for_each(|i| i.put(to))
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let all: Option<Vec<T>> = (0..N).map(|_| T::get(from)).collect();
        all?.try_into().ok()
    }
}
macro_rules! fields {
    ($($t:ident { $($f:ident),* })*) => { $(impl Wire for $t {
        fn put(&self, to: &mut Vec<u8>) { $(self.$f.put(to);)* }
        fn get(from: &mut &[u8]) -> Option<Self> { Some($t { $($f: Wire::get(from)?),* }) }
    })* };
}
pub(crate) use fields;
/// Each way something can be goes by a number, and then has what's in it.
macro_rules! ways {
    ($($t:ident { $($n:literal $v:ident $(($($p:ident),*))? $({ $($f:ident),* })?),* $(,)? })*) => { $(impl Wire for $t {
        fn put(&self, to: &mut Vec<u8>) {
            match self {
                $($t::$v $(($($p),*))? $({ $($f),* })? => { to.push($n); $($($p.put(to);)*)? $($($f.put(to);)*)? })*
            }
        }
        fn get(from: &mut &[u8]) -> Option<Self> {
            Some(match u8::get(from)? {
                $($n => $t::$v $(($({ let $p = Wire::get(from)?; $p }),*))? $({ $($f: Wire::get(from)?),* })?,)*
                _ => return None,
            })
        }
    })* };
}
pub(crate) use ways;
fields! {
    Rect { x, y, w, h }
    Color { r, g, b, a }
    Range { at, from, to }
    Window { w, h, text_scale, safe, dark, reduced_motion, touch, ahead, async_scroll, show_changes, route, address }
    Node { id, role, label, value, checked, expanded, range, stop, disabled, focused, rect, selection, field }
    Field { size, weight, tracking, font, height, pad, multiline, wraps, code, shift }
    Foreign { name, rect, clip, r }
    ScrollBar { axis, color, rect, run }
    Placed { id, view, travel, ends, corner, front, taken, from, bars, heard }
    Start { window, real_pixels, touches, whole, kept, base, began }
    Picture { heard, frame, size, real_pixels, apart, foreign }
    Now { heard, scrolls, rolls, draws, focus, field, cursor, menu, under, near, saves, listens, indents, leaves, route }
    Given { nth, value, at }
}
ways! {
    Axis { 0 X, 1 Y }
    Align { 0 Start, 1 Center, 2 End, 3 Stretch, 4 Between }
    Cursor { 0 Default, 1 Pointer, 2 Text, 3 Columns }
    Role {
        0 None, 1 Text, 2 Button, 3 Checkbox, 4 Radio, 5 Switch, 6 Slider, 7 TextField, 8 Heading, 9 List, 10 ListItem, 11 Image, 12 Tab, 13 Menu,
        14 MenuItem, 15 Dialog, 16 Tooltip, 17 Progress, 18 Link, 19 Status,
    }
    News { 0 Scrolled { of, nth, by }, 1 Bar { of, axis, on }, 2 Cancel(id) }
    Event {
        0 Down { id, x, y, touch, shift }, 1 Move { id, x, y, touch }, 2 Up { id, x, y, touch }, 3 Cancel { id }, 4 Leave,
        5 Wheel { x, y, dx, dy }, 6 Pad { x, y, dx, dy }, 7 PadUp, 8 Scrolled { dx, dy }, 9 Bar { axis, on }, 10 Menu { x, y },
        11 Key { key, shift, word }, 12 Offer { key, shift, word }, 13 Text(text), 14 Compose { text, at }, 15 Edit { value, anchor, focus },
        16 Focus(id), 17 Activate(id), 18 Blur,
    }
    Note {
        0 Event(e, at), 1 Release, 2 Offer { key, shift, word }, 3 Edit { of, value, at, added }, 4 Rolled(news), 5 Around(window, real_pixels, elsewhere),
        6 StepOut, 7 Read(on), 8 Picture(ix, got), 9 Asked(nth, what), 11 Has(nth), 12 Kept(key, value),
        13 Took, 14 Typed { key, shift, word }, 15 Paste(text), 16 Entered { of, value, at },
        17 Again,
    }
    Ask {
        0 Ready, 1 Drawn(picture), 2 Nodes(nodes, keeps), 3 Now(now), 4 Keep(key, value), 5 Copy(text), 6 Decode(ix, from, data, room),
        7 Font(ix, name, covers, data), 8 Answer(nth, text), 9 Failed(why), 10 Stopped(why), 11 Left(back),
    }
}
