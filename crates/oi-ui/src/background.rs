//! Work that no frame waits for: `found := await background(|| slow(notes, query))`.
//!
//! On the web it's done by a worker with this same program in it, and elsewhere by another thread. Neither has any of the app's memory. So
//! what it's given is copied, and it goes by nothing else: it's a plain function, which Rust sees to. `ui!` hands over whatever signals one
//! in there mentions.
use crate::sent::Sent;
#[cfg(bare)]
use core::task::{Context, Poll};
use core::{future::Future, pin::Pin};

/// Does `f` on the side, given `with`, and is what comes of it. If that panics, so does whoever waits for it. When nobody does any more it's
/// stopped, or if it can't be, nothing comes of it.
///
/// A machine with a single thread, like a Game Boy, does it right away.
#[cfg(bare)]
pub fn background<A: Sent + 'static, R: Sent + 'static>(f: fn(A) -> R, with: A) -> Background<R> {
    Background(Some(f(with)))
}
/// What `background` is doing, to `await`.
#[cfg(bare)]
pub struct Background<R>(Option<R>);
#[cfg(bare)]
impl<R> Background<R> {
    /// There's nothing else to do it with here.
    pub fn alone(self) -> Self {
        self
    }
}
#[cfg(bare)]
impl<R: Unpin> Future for Background<R> {
    type Output = R;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context) -> Poll<R> {
        Poll::Ready(self.0.take().expect("it's asked for once"))
    }
}
#[cfg(not(bare))]
pub use elsewhere::{Background, background};
#[cfg(not(bare))]
pub(crate) use elsewhere::{Call, Work, perform, wanted};

#[cfg(not(bare))]
mod elsewhere {
    use super::*;
    use crate::{Str, reactive::Scope, sent::bytes};
    use alloc::{
        rc::{Rc, Weak},
        sync::Arc,
        vec::Vec,
    };
    use core::{
        cell::RefCell,
        marker::PhantomData,
        sync::atomic::{AtomicBool, Ordering::Relaxed},
        task::{Context, Poll, Waker},
    };

    /// Does `f` on the side, given `with`, and is what comes of it. If that panics, so does whoever waits for it. When nobody does any more
    /// it's stopped, or if it can't be, nothing comes of it.
    ///
    /// There are as many at a time as there are cores. The rest wait for those.
    pub fn background<A: Sent + 'static, R: Sent + 'static>(f: fn(A) -> R, with: A) -> Background<R> {
        let is_over = Wanted::default();
        Background {
            call: Some(Call {
                run: run::<A, R>,
                f: f as usize,
                with: bytes(&with),
                is_alone: false,
                is_over: is_over.0.clone(),
            }),
            slot: Rc::default(),
            _wanted: is_over,
            gives: PhantomData,
        }
    }
    /// What `background` is doing, to `await`.
    pub struct Background<R> {
        /** Until it's first waited for. */
        call: Option<Call>,
        slot: Rc<RefCell<Slot>>,
        _wanted: Wanted,
        gives: PhantomData<fn() -> R>,
    }
    impl<R> Background<R> {
        /// Has it done by a thread of its own, which waits for no other and that no other waits for. Each takes memory, so it's for the few
        /// that go on for long.
        pub fn alone(mut self) -> Self {
            if let Some(c) = &mut self.call {
                c.is_alone = true
            }
            self
        }
    }
    impl<R: Sent> Future for Background<R> {
        type Output = R;
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<R> {
            if let Some(call) = self.call.take() {
                QUEUE.with(|q| q.borrow_mut().push((call, Work(Rc::downgrade(&self.slot)))))
            }
            let mut s = self.slot.borrow_mut();
            match s.done.take() {
                Some(Ok(out)) => Poll::Ready(R::get(&mut &*out).expect("both sides are the same program")),
                Some(Err(why)) => {
                    drop(s);
                    crate::fail::throw(why, true)
                }
                None => {
                    s.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }
    }

    #[derive(Default)]
    struct Wanted(Arc<AtomicBool>);
    impl Drop for Wanted {
        fn drop(&mut self) {
            self.0.store(true, Relaxed)
        }
    }
    #[derive(Default)]
    struct Slot {
        done: Option<Result<Vec<u8>, Str>>,
        waker: Option<Waker>,
    }

    /// What there is to do. All of it means the same on the other side.
    pub(crate) struct Call {
        pub run: fn(usize, &[u8]) -> Vec<u8>,
        pub f: usize,
        pub with: Vec<u8>,
        /** It's to have a thread of its own. */
        pub is_alone: bool,
        is_over: Arc<AtomicBool>,
    }
    impl Call {
        /// Whether nobody waits for it any more.
        pub fn is_over(&self) -> bool {
            self.is_over.load(Relaxed)
        }
    }
    /// Who waits for it, for a host to `answer`.
    pub(crate) struct Work(Weak<RefCell<Slot>>);
    impl Work {
        pub fn answer(self, done: Result<Vec<u8>, Str>) {
            let waker = self.0.upgrade().and_then(|s| {
                let mut s = s.borrow_mut();
                s.done = Some(done);
                s.waker.take()
            });
            if let Some(w) = waker {
                w.wake()
            }
        }
    }
    crate::local!(static QUEUE: RefCell<Vec<(Call, Work)>> = RefCell::new(Vec::new()));
    pub(crate) fn wanted() -> Vec<(Call, Work)> {
        QUEUE.with(|q| core::mem::take(&mut *q.borrow_mut()))
    }

    /// Does it, wherever this runs, and says why if it panics. What was made for it goes with it, such as a `List`: the next one may be done
    /// right here.
    pub(crate) fn perform(run: fn(usize, &[u8]) -> Vec<u8>, f: usize, with: &[u8]) -> Result<Vec<u8>, Str> {
        let made = Scope::new();
        let done = crate::fail::guard(|| made.run(|| run(f, with)));
        made.dispose();
        done.map_err(|e| e.why())
    }
    fn run<A: Sent, R: Sent>(f: usize, with: &[u8]) -> Vec<u8> {
        #[expect(unsafe_code, reason = "only a number can go to a worker")]
        // SAFETY: `background` is all that makes one of these, and it pairs this with an `f` of just that type. In a worker the same number
        // is the same function, as it has the same program.
        let f = unsafe { core::mem::transmute::<*const (), fn(A) -> R>(core::ptr::with_exposed_provenance(f)) };
        bytes(&f(A::get(&mut &*with).expect("both sides are the same program")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{List, reactive::live_nodes, sent::bytes};
    use alloc::vec::Vec;

    #[test]
    fn nothing_is_left_of_what_it_was_given() {
        fn run(_: usize, with: &[u8]) -> Vec<u8> {
            let list = List::<u32>::get(&mut &*with).expect("it's a list");
            assert!(list.len() < 3, "too many");
            bytes(&list)
        }
        let before = live_nodes();
        for many in [2, 3, 2] {
            let with = bytes(&(0..many).collect::<Vec<u32>>());
            assert_eq!(perform(run, 0, &with).is_ok(), many < 3);
            assert_eq!(live_nodes(), before)
        }
    }
}

/// What can't go there doesn't compile, rather than go wrong.
///
/// ```compile_fail,E0277
/// # use oi_ui::prelude::*;
/// struct Mine(u32);
/// ui! {
///     One() =
///         n := await background(|| Mine(1))
///         <text>"{n.0}"</>
/// }
/// ```
/// Signals it mentions are handed over as what's in them, so there's nothing to write to.
/// ```compile_fail
/// # use oi_ui::prelude::*;
/// ui! {
///     One() =
///         mut n := 1
///         done := await background(|| { n += 1; true })
///         <text>"{n} {done}"</>
/// }
/// ```
/// ```compile_fail
/// # use oi_ui::prelude::*;
/// ui! {
///     One(onDone: On) =
///         done := await background(|| { onDone(); true })
///         <text>"{done}"</>
/// }
/// ```
/// And without `ui!` to hand it over, a closure can't mention anything around it.
/// ```compile_fail,E0308
/// # use oi_ui::prelude::*;
/// let n = 1;
/// let _ = background(|()| n + 1, ());
/// ```
/// ```
/// # use oi_ui::prelude::*;
/// let n = 1;
/// let _ = background(|n: i32| n + 1, n);
/// ```
#[cfg(doctest)]
struct Kept;
