//! Motion as derived state: an eased signal follows its target, and only asks for frames while moving.
use crate::{Color, element::Num, reactive::Signal, window::Live};
use alloc::rc::Rc;
use core::cell::RefCell;

/// Signals a stage shares with everything on it.
pub(crate) struct Clocks { pub now: Signal<f64>, pub blink: Signal<bool>, pub focused: Signal<Option<u32>>, /** Which scroller moved last, and when. Its bar shows, then fades. */ pub scrolled: Signal<(u32, f64)>, /** Whose scroll bar was last taken hold of or let go, when, and which. */ pub grabbed: Signal<(u32, f64, bool)>, /** Counts fonts arriving. */ pub fonts: Signal<u32>, /** And pictures. */ pub images: Signal<u32> }
local!(static CLOCKS: RefCell<Option<Rc<Clocks>>> = RefCell::new(None));
pub(crate) fn install(c: Clocks) { CLOCKS.with(|k| *k.borrow_mut() = Some(Rc::new(c))) }
pub(crate) fn clocks() -> Rc<Clocks> { CLOCKS.with(|k| k.borrow().clone()).expect("oi-ui: no stage running") }

pub trait Lerp: Clone + PartialEq + 'static { fn lerp(&self, to: &Self, t: f32) -> Self; }
impl Lerp for f32 { fn lerp(&self, to: &f32, t: f32) -> f32 { self + (to - self) * t } }
impl Lerp for f64 { fn lerp(&self, to: &f64, t: f32) -> f64 { self + (to - self) * t as f64 } }
impl Lerp for Num { fn lerp(&self, to: &Num, t: f32) -> Num { Num(self.0.lerp(&to.0, t)) } }
impl Lerp for Color { fn lerp(&self, to: &Color, t: f32) -> Color { self.mix(*to, Num(t)) } }

/// Follows `target`, taking `ms` to get there. A change midway carries on from where it is.
pub fn use_ease<T: Lerp>(target: Signal<T>, ms: impl Into<Signal<Num>>) -> Signal<T> { ease_from(None, target, ms.into()) }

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
