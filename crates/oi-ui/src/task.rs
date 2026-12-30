//! Async values: `user := await load(id)`.
//!
//! Work starts as soon as the component that wants it is built, and starts over when a signal it read
//! changes. What needs the value is built once it's there, and a `fallback` around it covers for it, as it
//! does for fonts and pictures. All of a fallback's contents are asked for at once, so they load together.
use crate::{
    Signal, Str,
    element::{Child, On, bind, place, push},
    reactive::{Id, Scope, batch, effect, on_end, warn},
};
use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, string::String, sync::Arc, task::Wake, vec::Vec};
use core::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    task::{Context, Poll, Waker},
};

/// Set by whatever a task is waiting for, from any thread.
struct Bell(AtomicBool);
impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Relaxed);
        #[cfg(target_family = "wasm")]
        crate::web::schedule();
        #[cfg(native)]
        crate::native::wake();
    }
}

struct Task {
    work: Option<Pin<Box<dyn Future<Output = ()>>>>,
    bell: Arc<Bell>,
    home: Scope,
}
#[derive(Default)]
struct Tasks {
    all: BTreeMap<u32, Task>,
    made: u32,
}
local!(static TASKS: RefCell<Tasks> = RefCell::new(Tasks::default()));
fn tasks<R>(f: impl FnOnce(&mut Tasks) -> R) -> R {
    TASKS.with(|t| f(&mut t.borrow_mut()))
}

/// Goes on with a task for as long as it can. It may end others, or itself, along the way.
fn step(id: u32) {
    let Some((mut work, bell)) = tasks(|t| t.all.get_mut(&id).and_then(|t| Some((t.work.take()?, t.bell.clone()))))
    else {
        return;
    };
    bell.0.store(false, Relaxed);
    let done = work
        .as_mut()
        .poll(&mut Context::from_waker(&Waker::from(bell)))
        .is_ready();
    let rest = tasks(|t| {
        if done {
            t.all.remove(&id);
            Some(work)
        } else if let Some(t) = t.all.get_mut(&id) {
            t.work = Some(work);
            None
        } else {
            Some(work)
        }
    });
    drop(rest);
}

/// Whether anything has what it was waiting for.
pub(crate) fn woken() -> bool {
    tasks(|t| t.all.values().any(|t| t.bell.0.load(Relaxed)))
}
pub(crate) fn run() {
    let ready: Vec<u32> = tasks(|t| {
        t.all
            .iter()
            .filter(|(_, t)| t.bell.0.load(Relaxed))
            .map(|(id, _)| *id)
            .collect()
    });
    for id in ready {
        if let Some(home) = tasks(|t| t.all.get(&id).map(|t| t.home)) {
            batch(|| home.run(|| step(id)))
        }
    }
}

/// What `await ..?` takes the value out of. Whatever else it is goes to the nearest `failed`.
pub trait Outcome {
    type Good;
    fn good(self) -> Result<Self::Good, Str>;
}
impl<T, E: core::fmt::Display> Outcome for Result<T, E> {
    type Good = T;
    fn good(self) -> Result<T, Str> {
        self.map_err(|e| format_args!("{e}").into())
    }
}
impl<T> Outcome for Option<T> {
    type Good = T;
    fn good(self) -> Result<T, Str> {
        self.ok_or_else(|| "Nothing came back".into())
    }
}

/// Starts work once `when` allows, and again when anything it read before its first wait changes. Until that's done there's only the old
/// value, which nothing may go by: see `is_here`.
pub fn start<T: PartialEq + 'static, F: Future<Output = T> + 'static>(
    when: impl Fn() -> bool + 'static,
    work: impl Fn() -> F + 'static,
) -> Signal<Option<T>> {
    begin(when, work, Ok, None)
}
/// The same for work that can fail.
pub fn attempt<T: PartialEq + 'static, R: Outcome<Good = T> + 'static, F: Future<Output = R> + 'static>(
    when: impl Fn() -> bool + 'static,
    work: impl Fn() -> F + 'static,
) -> Signal<Option<T>> {
    let (why, tries) = (Signal::new(None), Signal::new(0u32));
    push(Child::Fails(why, On::new(move || tries.update(|t| *t += 1))));
    begin(
        move || {
            tries.it();
            when()
        },
        work,
        R::good,
        Some(why),
    )
}
fn begin<T: PartialEq + 'static, R: 'static, F: Future<Output = R> + 'static>(
    when: impl Fn() -> bool + 'static,
    work: impl Fn() -> F + 'static,
    good: fn(R) -> Result<T, Str>,
    why: Option<Signal<Option<Str>>>,
) -> Signal<Option<T>> {
    let (out, busy, at) = (Signal::new(None), Signal::new(true), place().parent);
    know(out.id, busy);
    let done = move |v| {
        batch(|| {
            busy.sync(false);
            match good(v) {
                Ok(v) => out.sync(Some(v)),
                Err(e) => {
                    // What was there before isn't an answer to this.
                    out.sync(None);
                    if !core::iter::successors(at.upgrade(), |e| e.parent.upgrade()).any(|e| e.style.failed().is_some())
                    {
                        warn(alloc::format!(
                            "nothing deals with this, so what needs it never shows: {e}. Put `failed={{|why, retry| ..}}` on something around it"
                        ))
                    }
                    if let Some(why) = why {
                        why.sync(Some(e))
                    }
                }
            }
        })
    };
    let done = Rc::new(done);
    effect(move || {
        // Also while it can't begin yet, as something it goes by is itself on its way.
        busy.sync(true);
        if !when() {
            return;
        }
        let (work, done) = (work(), done.clone());
        if let Some(why) = why {
            why.sync(None)
        }
        let id = tasks(|t| {
            t.made += 1;
            let me = t.made;
            t.all.insert(
                t.made,
                Task {
                    work: Some(Box::pin(async move {
                        let v = work.await;
                        if tasks(|t| t.all.contains_key(&me)) {
                            done(v)
                        }
                    })),
                    bell: Arc::new(Bell(AtomicBool::new(false))),
                    home: Scope::current().expect("tasks are only started inside a component"),
                },
            );
            t.made
        });
        on_end(move || drop(tasks(|t| t.all.remove(&id))));
        step(id);
    });
    out
}

// Which values come from work, and whether that's going on.
local!(static BUSY: RefCell<BTreeMap<Id, Signal<bool>>> = RefCell::default());
fn know(id: Id, busy: Signal<bool>) {
    BUSY.with(|b| b.borrow_mut().insert(id, busy));
    on_end(move || {
        BUSY.with(|b| {
            b.borrow_mut().remove(&id);
        })
    })
}
fn busy(id: Id) -> Option<Signal<bool>> {
    BUSY.with(|b| b.borrow().get(&id).copied())
}
/// Whether an `await` has come to something, and nothing newer is on its way.
pub fn is_here<T>(of: Signal<Option<T>>) -> bool {
    of.it().is_some() && !loading(of)
}
/// What an `await` came to, once it's there.
pub fn value<T: PartialEq + Clone + 'static>(of: Signal<Option<T>>) -> Signal<T> {
    let v = bind(move || of.get());
    if let Some(b) = busy(of.id) {
        know(v.id, b)
    }
    v
}
/// Whether a newer one is on its way: `loading(user)`, for the name an `await` was given.
pub fn loading<T>(of: Signal<T>) -> bool {
    busy(of.id).is_some_and(|b| b.get())
}

type Slot = Rc<RefCell<(Option<Option<Vec<u8>>>, Option<Waker>)>>;
/// Something to fetch, for a host to `answer`. `None` means it can't be had.
pub struct Want {
    pub from: Str,
    slot: Slot,
}
impl Want {
    pub fn answer(self, data: Option<Vec<u8>>) {
        let waker = {
            let mut s = self.slot.borrow_mut();
            s.0 = Some(data);
            s.1.take()
        };
        if let Some(w) = waker {
            w.wake()
        }
    }
}
local!(static QUEUE: RefCell<Vec<Want>> = RefCell::new(Vec::new()));
pub fn wanted() -> Vec<Want> {
    QUEUE.with(|q| core::mem::take(&mut *q.borrow_mut()))
}

/// Fetches an address, or reads a file in a native app. `None` if that fails.
pub fn fetch(from: impl Into<Str>) -> impl Future<Output = Option<Vec<u8>>> + 'static {
    let slot = Slot::default();
    QUEUE.with(|q| {
        q.borrow_mut().push(Want {
            from: from.into(),
            slot: slot.clone(),
        })
    });
    poll_fn(move |cx| {
        let mut s = slot.borrow_mut();
        if let Some(data) = s.0.take() {
            return Poll::Ready(data);
        }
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
pub(crate) fn forget() {
    drop(TASKS.with(|t| t.take()));
    wanted();
}
