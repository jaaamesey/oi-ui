//! Async values: `user := await load(id)`.
//!
//! Work starts as soon as the component that wants it is built, and starts over when a signal it read
//! changes. What needs the value is built once it's there, and a `fallback` around it covers for it, as it
//! does for fonts and pictures. All of a fallback's contents are asked for at once, so they load together.
use crate::{Signal, Str, reactive::{effect, on_cleanup}};
use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, string::String, sync::Arc, task::Wake, vec::Vec};
use core::{cell::RefCell, future::{Future, poll_fn}, pin::Pin, sync::atomic::{AtomicBool, Ordering::Relaxed}, task::{Context, Poll, Waker}};

/// Set by whatever a task is waiting for, from any thread.
struct Bell(AtomicBool);
impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Relaxed);
        #[cfg(target_family = "wasm")]
        crate::web::schedule();
        #[cfg(not(any(target_family = "wasm", target_os = "none")))]
        crate::native::wake();
    }
}

struct Task { work: Option<Pin<Box<dyn Future<Output = ()>>>>, bell: Arc<Bell> }
#[derive(Default)]
struct Tasks { all: BTreeMap<u32, Task>, made: u32 }
local!(static TASKS: RefCell<Tasks> = RefCell::new(Tasks::default()));
fn tasks<R>(f: impl FnOnce(&mut Tasks) -> R) -> R { TASKS.with(|t| f(&mut t.borrow_mut())) }

/// Goes on with a task for as long as it can. It may end others, or itself, along the way.
fn step(id: u32) {
    let Some((mut work, bell)) = tasks(|t| t.all.get_mut(&id).and_then(|t| Some((t.work.take()?, t.bell.clone())))) else { return };
    bell.0.store(false, Relaxed);
    let done = work.as_mut().poll(&mut Context::from_waker(&Waker::from(bell))).is_ready();
    let rest = tasks(|t| if done { t.all.remove(&id); Some(work) } else if let Some(t) = t.all.get_mut(&id) { t.work = Some(work); None } else { Some(work) });
    drop(rest);
}

/// Whether anything has what it was waiting for.
pub(crate) fn woken() -> bool { tasks(|t| t.all.values().any(|t| t.bell.0.load(Relaxed))) }
pub(crate) fn run() {
    let ready: Vec<u32> = tasks(|t| t.all.iter().filter(|(_, t)| t.bell.0.load(Relaxed)).map(|(id, _)| *id).collect());
    ready.into_iter().for_each(step);
}

/// Starts work once `when` allows, and again when anything it read before its first wait changes. The old value stays until the new one is here.
pub fn start<T: PartialEq + 'static, F: Future<Output = T> + 'static>(when: impl Fn() -> bool + 'static, work: impl Fn() -> F + 'static) -> Signal<Option<T>> {
    let out = Signal::new(None);
    effect(move || {
        if !when() { return }
        let work = work();
        let id = tasks(|t| {
            t.made += 1;
            t.all.insert(t.made, Task { work: Some(Box::pin(async move { let v = work.await; out.sync(Some(v)) })), bell: Arc::new(Bell(AtomicBool::new(false))) });
            t.made
        });
        on_cleanup(move || drop(tasks(|t| t.all.remove(&id))));
        step(id);
    });
    out
}

type Slot = Rc<RefCell<(Option<Option<Vec<u8>>>, Option<Waker>)>>;
/// Something to fetch, for a host to `answer`. `None` means it can't be had.
pub struct Want { pub from: Str, slot: Slot }
impl Want {
    pub fn answer(self, data: Option<Vec<u8>>) {
        let waker = { let mut s = self.slot.borrow_mut(); s.0 = Some(data); s.1.take() };
        if let Some(w) = waker { w.wake() }
    }
}
local!(static QUEUE: RefCell<Vec<Want>> = RefCell::new(Vec::new()));
pub fn wanted() -> Vec<Want> { QUEUE.with(|q| core::mem::take(&mut *q.borrow_mut())) }

/// Fetches an address, or reads a file in a native app. `None` if that fails.
pub fn fetch(from: impl Into<Str>) -> impl Future<Output = Option<Vec<u8>>> + 'static {
    let slot = Slot::default();
    QUEUE.with(|q| q.borrow_mut().push(Want { from: from.into(), slot: slot.clone() }));
    poll_fn(move |cx| {
        let mut s = slot.borrow_mut();
        if let Some(data) = s.0.take() { return Poll::Ready(data) }
        s.1 = Some(cx.waker().clone());
        Poll::Pending
    })
}
/// Like `fetch`, as text.
pub fn fetch_text(from: impl Into<Str>) -> impl Future<Output = Option<Str>> + 'static {
    let data = fetch(from);
    async move { String::from_utf8(data.await?).ok().map(Into::into) }
}

/// Starts over, for a new stage.
pub(crate) fn forget() { drop(TASKS.with(|t| t.take())); wanted(); }
