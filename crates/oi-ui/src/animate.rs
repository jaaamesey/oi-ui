//! Motion as derived state: an eased signal follows its target, and only asks for frames while moving.
use crate::{Color, element::{El, Num}, layout::Axis, reactive::Signal, window::Live};
use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;

/// Signals a stage shares with everything on it.
pub(crate) struct Clocks { pub now: Signal<f64>, pub blink: Signal<bool>, pub focused: Signal<Option<u32>>, /** Which scroller moved last, and when. Its bar shows, then fades. */ pub scrolled: Signal<(u32, f64)>, /** The scroll bar last taken hold of. */ pub grabbed: Signal<Grabbed>, /** What has focus, is pressed or is pointed at. The rows those are in stay. */ pub held: RefCell<Vec<Rc<El>>>, /** Counts fonts arriving. */ pub fonts: Signal<u32>, /** And pictures. */ pub images: Signal<u32> }
/// Whose scroll bar it was, when that was taken hold of or let go, and which. While it's held it stays where the pointer put it, however much turns out to be in the list.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Grabbed { pub id: u32, pub since: f64, pub on: bool, pub axis: Axis, pub at: f64 }
local!(static CLOCKS: RefCell<Option<Rc<Clocks>>> = RefCell::new(None));
pub(crate) fn install(c: Clocks) { CLOCKS.with(|k| *k.borrow_mut() = Some(Rc::new(c))) }
pub(crate) fn clocks() -> Rc<Clocks> { CLOCKS.with(|k| k.borrow().clone()).expect("oi-ui: no stage running") }

pub trait Lerp: Clone + PartialEq + 'static { fn lerp(&self, to: &Self, t: f32) -> Self; }
impl Lerp for f32 { fn lerp(&self, to: &f32, t: f32) -> f32 { self + (to - self) * t } }
impl Lerp for f64 { fn lerp(&self, to: &f64, t: f32) -> f64 { self + (to - self) * t as f64 } }
impl Lerp for Num { fn lerp(&self, to: &Num, t: f32) -> Num { Num(self.0.lerp(&to.0, t)) } }
impl Lerp for Color { fn lerp(&self, to: &Color, t: f32) -> Color { self.mix(*to, Num(t)) } }

/// What can be followed: anything with an in-between, and `bool`, which goes from 0 to 1.
pub trait Ease: PartialEq + 'static { type To: Lerp; fn aim(target: Signal<Self>) -> Signal<Self::To> where Self: Sized; }
impl<T: Lerp> Ease for T { type To = T; fn aim(target: Signal<T>) -> Signal<T> { target } }
impl Ease for bool { type To = f32; fn aim(on: Signal<bool>) -> Signal<f32> { Signal::derive(move || on.get() as u8 as f32) } }

/// Follows `target`, taking `ms` to get there. A change midway carries on from where it is.
pub fn use_ease<T: Ease>(target: Signal<T>, ms: impl Into<Signal<Num>>) -> Signal<T::To> { ease_from(None, T::aim(target), ms.into()) }

/// Like `use_ease`, but starts at `from`, for things that animate in as they appear.
pub fn use_enter<T: Lerp>(from: impl Into<Signal<T>>, target: Signal<T>, ms: impl Into<Signal<Num>>) -> Signal<T> {
    ease_from(Some((*from.into().peek()).clone()), target, ms.into())
}

fn ease_from<T: Lerp>(from: Option<T>, target: Signal<T>, ms: Signal<Num>) -> Signal<T> {
    // (from, to, started, latest)
    let state: RefCell<Option<(T, T, f64, T)>> = RefCell::new(None);
    Signal::named("ease", move || {
        let (to, clock) = (target.get(), clocks());
        let now = *clock.now.peek();
        let mut state = state.borrow_mut();
        let s = state.get_or_insert_with(|| {
            let from = from.clone().unwrap_or_else(|| to.clone());
            (from.clone(), to.clone(), now, from)
        });
        if s.1 != to { *s = (s.3.clone(), to.clone(), now, s.3.clone()) }
        let duration = if Live::reduced_motion() { 0.0 } else { ms.it().0 };
        let t = if duration > 0.0 { ((now - s.2) as f32 / duration).min(1.0) } else { 1.0 };
        if s.0 == s.1 || t >= 1.0 { s.0 = to.clone(); s.3 = to; return s.3.clone() }
        clock.now.it();
        let out = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
        s.3 = s.0.lerp(&s.1, out);
        s.3.clone()
    })
}
