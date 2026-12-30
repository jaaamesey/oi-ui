//! Reactivity: races, order, disposal. Much of it was found by comparing with a plain way of doing the same.
#![cfg(feature = "headless")]
use oi_ui::{List, font, headless::Harness, prelude::*, reactive::*, storage::storage, task, window::Window};
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    task::{Poll, Waker},
};

fn show(app: impl FnOnce() + 'static) -> Harness {
    Harness::slow(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        font::ENGLISH,
        |_| app(),
    )
}
fn full(app: impl FnOnce() + 'static) -> Harness {
    Harness::new(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        |_| app(),
    )
}
fn sig<T: 'static>(v: T) -> Signal<T> {
    root(|| Signal::new(v))
}
type Knobs = (Signal<i32>, Signal<bool>, Signal<bool>, Signal<bool>, Signal<f32>);
type Log<T> = Rc<RefCell<Vec<T>>>;

struct Net(Vec<task::Want>);
impl Net {
    fn asked(&mut self) -> Vec<String> {
        self.0.extend(task::wanted());
        self.0.iter().map(|w| w.from.to_string()).collect()
    }
    fn say(&mut self, h: &mut Harness, from: &str, with: Option<&str>) {
        self.asked();
        let i = self
            .0
            .iter()
            .position(|w| *w.from == *from)
            .unwrap_or_else(|| panic!("nobody asked for {from}: {:?}", self.asked()));
        self.0.remove(i).answer(with.map(Into::into));
        h.wait(40.0);
    }
}

/// A future to be finished by hand.
#[derive(Clone, Default)]
struct Gate(Rc<RefCell<(bool, Option<Waker>)>>);
impl Gate {
    fn open(&self) {
        let w = {
            let mut g = self.0.borrow_mut();
            g.0 = true;
            g.1.take()
        };
        if let Some(w) = w {
            w.wake()
        }
    }
    fn wait(&self) -> impl Future<Output = ()> + 'static {
        let g = self.0.clone();
        poll_fn(move |cx| {
            let mut g = g.borrow_mut();
            if g.0 {
                Poll::Ready(())
            } else {
                g.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
    }
}

// ---- Async ----

/// Work that writes what it depends on starts over, but the one that was stopped goes on to answer, over the new one.
#[test]
fn superseded_work_that_is_running_does_not_answer() {
    let (version, first) = (sig(1), Gate::default());
    let out: Rc<Cell<Option<Signal<Option<i32>>>>> = Rc::default();
    let mut h = show({
        let (out, first) = (out.clone(), first.clone());
        move || {
            out.set(Some(task::start(
                || task::Is::Here,
                move || {
                    let (v, first) = (version.get(), first.clone());
                    async move {
                        if v == 1 {
                            first.wait().await;
                            version.set(2)
                        }
                        v * 10
                    }
                },
            )));
        }
    });
    let out = out.get().unwrap();
    first.open();
    h.wait(40.0);
    assert_eq!(
        *out.peek(),
        Some(20),
        "the newest version's answer is the one that counts"
    );
}

/// The same when the new one still waits: `loading` says it's done.
#[test]
fn superseded_work_leaves_loading_on() {
    ui! {
        Save(mut id: i32, gate: Gate) =
            name := await {
                let (gate, me) = (gate.clone(), id);
                async move {
                    gate.wait().await;
                    if me == 1 {
                        id = 2
                    } else {
                        fetch_text("two").await;
                    }
                    me
                }
            }
            <text>{name} {if loading(name) { "..." } else { "." }}</>
    }
    let (id, gate) = (sig(1), Gate::default());
    let mut h = show({
        let gate = gate.clone();
        move || oi_ui::element::component(Save::props().id(Mut(id)).gate(gate))
    });
    gate.open();
    h.wait(40.0);
    assert!(
        !labels(&h).contains(&"1.".into()),
        "the second is on its way, so it isn't done loading"
    );
}

/// An effect in a branch runs before the branch is taken away.
#[test]
fn work_in_a_branch_that_no_longer_holds_does_not_run() {
    ui! {
        Person(id: i32) =
            name := await fetch_text("name/{id}")
            <text>{name.unwrap_or_default()}</>
        Maybe(who: Option<i32>) = <v>if who.is_some() { <Person id={who.unwrap()} /> } else { <text>"Nobody"</> }</>
    }
    let who = sig(Some(1));
    let mut h = show(move || oi_ui::element::component(Maybe::props().who(who)));
    who.set(None);
    h.wait(40.0);
    h.get("Nobody");
}
/// The same without a panic: it asks for something that isn't wanted.
#[test]
fn a_branch_that_goes_asks_for_nothing() {
    ui! {
        Person(id: i32) =
            name := await fetch_text("name/{id}")
            <text>{name.unwrap_or_default()}</>
        Maybe(who: i32) = <v>if who > 0 { <Person id={who} /> }</>
    }
    let who = sig(1);
    let mut h = show(move || oi_ui::element::component(Maybe::props().who(who)));
    who.set(0);
    h.wait(40.0);
    assert_eq!(Net(Vec::new()).asked(), ["name/1"]);
}
#[test]
fn work_in_a_row_that_goes_does_not_run() {
    ui! {
        Person(id: i32) =
            name := await fetch_text("name/{id}")
            <text>{name.unwrap_or_default()}</>
        All(ids: Vec<i32>) =
            <v>
                for i in 0..ids.len() { <Person id={ids[i]} /> }
                <text>"end"</>
            </>
    }
    let ids = sig(vec![1, 2, 3]);
    let mut h = show(move || oi_ui::element::component(All::props().ids(ids)));
    ids.set(vec![1, 2]);
    h.wait(40.0);
    h.get("end");
}

/// Wakers going off on other threads: before the task waits, while it's polled, many at once, and after it's done.
#[test]
fn wakers_from_other_threads() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
    };
    for round in 0..200u32 {
        let (count, out) = (Arc::new(AtomicU32::new(0)), Rc::new(Cell::new(None)));
        let threads: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>> = Default::default();
        let mut h = show({
            let (count, out, threads) = (count.clone(), out.clone(), threads.clone());
            move || {
                out.set(Some(task::start(
                    || task::Is::Here,
                    move || {
                        let (count, threads, mut begun) = (count.clone(), threads.clone(), false);
                        poll_fn(move |cx| {
                            if !core::mem::replace(&mut begun, true) {
                                for i in 0..4 {
                                    let (w, count) = (cx.waker().clone(), count.clone());
                                    threads.lock().unwrap().push(std::thread::spawn(move || {
                                        for _ in 0..(round * i) % 50 {
                                            std::hint::spin_loop()
                                        }
                                        count.fetch_add(1, SeqCst);
                                        w.wake_by_ref();
                                        w.wake()
                                    }))
                                }
                            }
                            if count.load(SeqCst) == 4 {
                                Poll::Ready(round)
                            } else {
                                Poll::Pending
                            }
                        })
                    },
                )))
            }
        });
        for t in threads.lock().unwrap().drain(..) {
            t.join().unwrap()
        }
        h.wait(20.0);
        assert_eq!(*out.get().unwrap().peek(), Some(round));
    }
}

/// What's made after a wait has no owner.
#[test]
fn context_is_the_same_after_a_wait() {
    #[derive(Clone, PartialEq, Default, Debug)]
    struct Lang(i32);
    let (seen, gate) = (Rc::new(Cell::new((0, 0))), Gate::default());
    let mut h = show({
        let (seen, gate) = (seen.clone(), gate.clone());
        move || {
            provide(Signal::new(Lang(7)));
            task::start(
                || task::Is::Here,
                move || {
                    let (seen, gate) = (seen.clone(), gate.clone());
                    let before = ctx::<Lang>().peek().0;
                    async move {
                        gate.wait().await;
                        seen.set((before, ctx::<Lang>().peek().0));
                        1
                    }
                },
            );
        }
    });
    gate.open();
    h.wait(40.0);
    assert_eq!(seen.get(), (7, 7));
}
#[test]
fn after_works_after_a_wait() {
    let gate = Gate::default();
    let mut h = show({
        let gate = gate.clone();
        move || {
            task::start(
                || task::Is::Here,
                move || {
                    let gate = gate.clone();
                    async move {
                        gate.wait().await;
                        after(10, || ());
                        1
                    }
                },
            );
        }
    });
    gate.open();
    h.wait(40.0);
}
#[test]
fn an_effect_made_after_a_wait_ends_with_the_component() {
    let (gate, on, a, runs) = (Gate::default(), sig(true), sig(0), Rc::new(Cell::new(0)));
    let r = runs.clone();
    let scope = Scope::new();
    let mut h = show({
        let gate = gate.clone();
        move || {
            scope.run(|| {
                task::start(
                    || task::Is::Here,
                    move || {
                        let (gate, r) = (gate.clone(), r.clone());
                        async move {
                            gate.wait().await;
                            effect(move || {
                                a.get();
                                r.set(r.get() + 1)
                            });
                            1
                        }
                    },
                );
            })
        }
    });
    gate.open();
    h.wait(40.0);
    let _ = on;
    assert_eq!(runs.get(), 1);
    scope.dispose();
    a.set(1);
    assert_eq!(runs.get(), 1, "its component is gone");
}

/// A timer set in a click belongs to the whole app rather than to what was clicked.
#[test]
fn a_timer_from_a_click_ends_with_its_component() {
    ui! {
        Copy() =
            mut copied := false
            <v
                role=button
                label={if copied { "Copied" } else { "Copy" }}
                w=20
                h=10
                onClick={|| {
                    copied = true;
                    after(1000, || copied = false)
                }}
            />
        Maybe(on: bool) =
            <v>
                if on { <Copy /> }
                <text>"end"</>
            </>
    }
    let on = sig(true);
    let mut h = full(move || oi_ui::element::component(Maybe::props().on(on)));
    h.click("Copy");
    h.get("Copied");
    on.set(false);
    h.wait(1500.0);
    h.get("end");
}
/// README: a retry that waits a little first.
#[test]
fn a_late_retry_of_something_gone_does_nothing() {
    ui! {
        Part(of: i32) =
            body := await fetch_text("part/{of}")?
            <text>{body}</>
        Again(retry: On) =
            effect(|| after(500, || retry()))
            <text>"Trying again soon"</>
        Parts(on: bool) =
            <v>
                <v failed={|why, retry| <Again retry />}>if on { <Part of=1 /> }</>
                <text>"end"</>
            </>
    }
    let on = sig(true);
    let mut h = show(move || oi_ui::element::component(Parts::props().on(on)));
    let mut net = Net(Vec::new());
    net.say(&mut h, "part/1", None);
    h.get("Trying again soon");
    on.set(false);
    h.wait(1500.0);
    on.set(true);
    h.wait(40.0);
    assert_eq!(net.asked(), ["part/1"]);
}
#[test]
fn timers_go_off_in_order() {
    let log: Log<i32> = Rc::default();
    let mut h = show({
        let l = log.clone();
        move || {
            let (a, b) = (l.clone(), l.clone());
            after(12, move || a.borrow_mut().push(12));
            after(4, move || b.borrow_mut().push(4));
        }
    });
    h.wait(100.0);
    assert_eq!(*log.borrow(), [4, 12]);
}
/// Two writes in a handler are one change, but after a wait they're two, and so are the requests.
#[test]
fn writes_after_a_wait_go_together() {
    let (a, b, gate, seen) = (sig(0), sig(0), Gate::default(), Log::<(i32, i32)>::default());
    let mut h = show({
        let (gate, seen) = (gate.clone(), seen.clone());
        move || {
            effect(move || seen.borrow_mut().push((a.get(), b.get())));
            task::start(
                || task::Is::Here,
                move || {
                    let gate = gate.clone();
                    async move {
                        gate.wait().await;
                        a.set(1);
                        b.set(1);
                        1
                    }
                },
            );
        }
    });
    gate.open();
    h.wait(40.0);
    assert_eq!(*seen.borrow(), [(0, 0), (1, 1)]);
}

/// Looking at the screen between a write and the frame builds what's new, but then nothing says there's work to start.
#[test]
fn looking_before_the_frame_does_not_lose_effects() {
    ui! {
        Person(id: i32) =
            name := await fetch_text("name/{id}")
            <text>{name.unwrap_or_default()}</>
        Maybe(on: bool) =
            <v fallback={<text>"Wait"</>}>
                <text>"x"</>
                <Person id=1 />
                if on { <Person id=2 /> }
            </>
    }
    let on = sig(false);
    let mut h = show(move || oi_ui::element::component(Maybe::props().on(on)));
    on.set(true);
    h.find("anything");
    h.wait(500.0);
    assert_eq!(Net(Vec::new()).asked(), ["name/1", "name/2"]);
}

// ---- Effects and memos ----

#[test]
fn an_inner_effect_never_sees_what_its_outer_one_guards_against() {
    root(|| {
        let who = Signal::new(Some(1));
        effect(move || {
            if who.get().is_some() {
                effect(move || {
                    who.get().unwrap();
                })
            }
        });
        who.set(None);
    });
}
#[test]
fn effects_keep_their_order() {
    root(|| {
        let (a, log) = (Signal::new(0), Log::<i32>::default());
        for i in 0..3 {
            let l = log.clone();
            effect(move || {
                a.get();
                l.borrow_mut().push(i)
            })
        }
        for v in 1..4 {
            a.set(v)
        }
        assert_eq!(*log.borrow(), [0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2]);
    });
}
#[test]
fn a_nested_effect_runs_once_for_each_change() {
    root(|| {
        let (a, log) = (Signal::new(0), Log::<(i32, i32)>::default());
        let l = log.clone();
        effect(move || {
            let (outer, l) = (a.get(), l.clone());
            effect(move || l.borrow_mut().push((outer, a.get())))
        });
        a.set(1);
        assert_eq!(*log.borrow(), [(0, 0), (1, 1)]);
    });
}
#[test]
fn deep_chains() {
    for n in [500, 1_000, 2_000, 4_000, 8_000] {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                root(|| {
                    let a = Signal::new(0);
                    let mut s = a;
                    for _ in 0..n {
                        let p = s;
                        s = Signal::derive(move || p.get() + 1);
                        s.get();
                    }
                    a.set(1);
                    assert_eq!(s.get(), n + 1);
                    eprintln!("{n} deep is fine");
                })
            })
            .unwrap()
            .join()
            .unwrap();
    }
}

// ---- Layout ----

ui! {
    /// Writes as it goes away.
    Leaves(mut n: i32) =
        effect(|| on_cleanup(|| n = 5555))
        <v />
    /// Writes as it's built.
    Comes(mut n: i32) =
        n = 5555
        <v />
    Count(mut n: i32, on: bool, leaves: bool) =
        <v align=start>
            <v><text>"{n}"</></>
            <v>if on && leaves { <Leaves mut n /> } else if on { <Comes mut n /> }</>
        </>
}
/// How wide the number is as it was drawn. `find` would work out what's out of date, and so hide that.
fn width(h: &Harness) -> f32 {
    h.stage
        .shown()
        .laid
        .hits()
        .iter()
        .find(|h| h.el.kind == oi_ui::element::Kind::Text)
        .unwrap()
        .rect()
        .w
}
#[test]
fn what_a_cleanup_writes_is_drawn() {
    let (n, on) = (sig(0), sig(true));
    let mut h = full(move || oi_ui::element::component(Count::props().n(Mut(n)).on(on).leaves(true)));
    let one = width(&h);
    on.set(false);
    h.wait(1000.0);
    assert_eq!(
        (*n.peek(), width(&h) > one * 3.0),
        (5555, true),
        "it's still drawn as 0, and dirty is {}",
        h.stage.is_dirty()
    );
}
#[test]
fn what_a_component_writes_as_it_is_built_is_drawn() {
    let (n, on) = (sig(0), sig(false));
    let mut h = full(move || oi_ui::element::component(Count::props().n(Mut(n)).on(on).leaves(false)));
    let one = width(&h);
    on.set(true);
    h.wait(1000.0);
    assert_eq!(
        (*n.peek(), width(&h) > one * 3.0),
        (5555, true),
        "it's still drawn as 0, and dirty is {}",
        h.stage.is_dirty()
    );
}

/// A cleanup that saves the component's own state, as one would write in React or Solid.
#[test]
fn a_cleanup_can_read_what_the_component_has() {
    ui! {
        Draft(mut saved: i32) =
            text := 3
            on_cleanup(|| saved = text)
            <text>"open"</>
        App(mut saved: i32, on: bool) = <v>if on { <Draft mut saved /> }</>
    }
    let (saved, on) = (sig(0), sig(true));
    let mut h = full(move || oi_ui::element::component(App::props().saved(Mut(saved)).on(on)));
    on.set(false);
    h.wait(100.0);
    assert_eq!(*saved.peek(), 3);
}
#[test]
fn a_cleanup_in_an_effect_can_read_what_the_component_has() {
    ui! {
        Draft(mut saved: i32) =
            text := 3
            effect(|| on_cleanup(|| saved = text))
            <text>"open"</>
        App(mut saved: i32, on: bool) = <v>if on { <Draft mut saved /> }</>
    }
    let (saved, on) = (sig(0), sig(true));
    let mut h = full(move || oi_ui::element::component(App::props().saved(Mut(saved)).on(on)));
    on.set(false);
    h.wait(100.0);
    assert_eq!(*saved.peek(), 3);
}

// ---- What's in something that may go ----

ui! {
    Notes(n: i32, seen: Log<i32>, less: i32) =
        effect(|| seen.borrow_mut().push(n - less))
        <text>"notes"</>
    Tabs(at: i32, n: i32, seen: Log<i32>) =
        <v keep>if at == 0 { <Notes n seen={seen} less=0 /> } else { <text>"other"</> }</>
    Slow(at: i32, n: i32, seen: Log<i32>) =
        <v keepOld>if at == 0 { <Notes n seen={seen} less=0 /> } else { <Page of={at} /> }</>
    Page(of: i32) =
        t := await fetch_text("page/{of}")
        <text>{t.unwrap_or_default()}</>
    Each(of: List<i32>, n: i32, seen: Log<i32>) = <v>for i in of { <Notes n seen={seen} less={i} /> }</>
    Deep(a: Option<Option<i32>>, seen: Log<i32>) =
        <v>if a.is_some() { <v>if a.unwrap().is_some() { <One a seen={seen} /> }</> }</>
    One(a: Option<Option<i32>>, seen: Log<i32>) =
        effect(|| seen.borrow_mut().push(a.unwrap().unwrap()))
        <text>"one"</>
}
/// What's kept waits while it isn't shown, and then catches up.
#[test]
fn effects_in_a_kept_arm_wait_until_it_is_shown() {
    let (at, n, seen) = (sig(0), sig(1), Log::default());
    let mut h = show({
        let seen = seen.clone();
        move || oi_ui::element::component(Tabs::props().at(at).n(n).seen(seen))
    });
    at.set(1);
    h.wait(40.0);
    n.set(2);
    n.set(3);
    h.wait(40.0);
    assert_eq!((seen.borrow().clone(), h.stage.is_dirty()), (vec![1], false));
    at.set(0);
    h.wait(40.0);
    assert_eq!(*seen.borrow(), [1, 3]);
    n.set(4);
    assert_eq!(*seen.borrow(), [1, 3, 4]);
}
/// All the same, what's written to storage is saved.
#[test]
fn storage_in_a_kept_arm_is_saved_while_it_is_not_shown() {
    ui! {
        Draft() =
            mut text := storage("races/kept", "")
            effect(|| after(5000, || text = "typed"))
            <text>{text}</>
        Maybe(at: i32) = <v keep>if at == 0 { <Draft /> } else { <text>"other"</> }</>
    }
    let at = sig(0);
    let mut h = show(move || oi_ui::element::component(Maybe::props().at(at)));
    at.set(1);
    h.wait(40.0);
    assert_eq!(oi_ui::storage::load("races/kept"), None);
    h.wait(6000.0);
    assert_eq!(oi_ui::storage::load("races/kept").as_deref(), Some("typed"));
}
/// What moves in there doesn't have the rest drawn again and again.
#[test]
fn what_moves_in_a_kept_arm_lets_the_app_rest() {
    ui! {
        Spins(seen: Log<i32>) =
            mut on := false
            turn := ease(if on { 0.0 } else { 1.0 }, Motion::new(|ms| Some(ms / 1000.0 % 1.0)))
            effect(|| on = true)
            effect(|| seen.borrow_mut().push((turn * 100.0) as i32))
            <v w=10 h=10 opacity={turn} />
        Maybe(at: i32, seen: Log<i32>) = <v keep>if at == 0 { <Spins seen={seen} /> } else { <text>"other"</> }</>
    }
    let (at, seen) = (sig(0), Log::default());
    let mut h = show({
        let seen = seen.clone();
        move || oi_ui::element::component(Maybe::props().at(at).seen(seen))
    });
    h.wait(100.0);
    assert!(h.stage.is_dirty());
    at.set(1);
    h.wait(100.0);
    let n = seen.borrow().len();
    h.wait(500.0);
    assert_eq!((seen.borrow().len(), h.stage.is_dirty()), (n, false));
    at.set(0);
    h.wait(100.0);
    assert!(seen.borrow().len() > n && h.stage.is_dirty());
}
/// Nothing in an arm that's kept runs while its condition is false, so what the condition promises holds in there.
#[test]
fn a_kept_arm_never_sees_its_condition_false() {
    ui! {
        Person(id: i32, seen: Log<i32>) =
            twice := id * 2
            effect(|| seen.borrow_mut().push(twice))
            name := await fetch_text("kept/{id}")
            <text>{name.unwrap_or_default()} {twice}</>
        Maybe(who: Option<i32>, seen: Log<i32>) =
            <v keep>
                if who.is_some() {
                    <v>
                        <Person id={who.unwrap()} seen={seen} />
                        <text w={who.unwrap()}>"{who.unwrap()}!"</>
                    </>
                } else {
                    <text>"Nobody"</>
                }
            </>
        Bound(who: Option<i32>, seen: Log<i32>) =
            <v keep>if let Some(id) = who { <Person id seen={seen} /> } else { <text>"Nobody"</> }</>
    }
    for bound in [false, true] {
        let (who, seen) = (sig(Some(1)), Log::default());
        let mut h = show({
            let seen = seen.clone();
            move || {
                if bound {
                    oi_ui::element::component(Bound::props().who(who).seen(seen))
                } else {
                    oi_ui::element::component(Maybe::props().who(who).seen(seen))
                }
            }
        });
        for to in [None, Some(2), None, None, Some(3), Some(4)] {
            who.set(to);
            h.wait(40.0);
            h.pixels();
        }
        assert_eq!(*seen.borrow(), [2, 4, 6, 8]);
    }
}

/// What's still shown though it isn't wanted any more waits, and goes on if it's wanted again.
#[test]
fn effects_wait_while_something_else_is_on_its_way() {
    let (at, n, seen) = (sig(0), sig(1), Log::default());
    let mut h = show({
        let seen = seen.clone();
        move || oi_ui::element::component(Slow::props().at(at).n(n).seen(seen))
    });
    at.set(1);
    h.wait(40.0);
    n.set(2);
    h.wait(40.0);
    assert_eq!((seen.borrow().clone(), h.stage.is_dirty()), (vec![1], false));
    at.set(0);
    h.wait(40.0);
    assert_eq!(*seen.borrow(), [1, 2]);
    // Nothing has been drawn in between.
    batch(|| {
        at.set(1);
        n.set(3)
    });
    assert_eq!(*seen.borrow(), [1, 2]);
    at.set(0);
    h.wait(40.0);
    assert_eq!(*seen.borrow(), [1, 2, 3]);
}
#[test]
fn effects_in_rows_that_stay_run_once_the_others_are_gone() {
    let (mut of, n, seen) = (List::from(vec![10, 20, 30]), sig(1), Log::default());
    let mut h = show({
        let seen = seen.clone();
        move || oi_ui::element::component(Each::props().of(of).n(n).seen(seen))
    });
    seen.borrow_mut().clear();
    batch(|| {
        of.retain(|i| *i != 20);
        n.set(100)
    });
    h.wait(40.0);
    assert_eq!(*seen.borrow(), [90, 70]);
    n.set(200);
    assert_eq!(*seen.borrow(), [90, 70, 190, 170]);
}
#[test]
fn the_outer_condition_comes_first() {
    let (a, seen) = (sig(Some(Some(1))), Log::default());
    let mut h = show({
        let seen = seen.clone();
        move || oi_ui::element::component(Deep::props().a(a).seen(seen))
    });
    for to in [None, Some(Some(2)), Some(None), None, Some(Some(3))] {
        a.set(to);
        a.set(to);
        h.wait(40.0);
    }
    a.set(None);
    a.set(Some(Some(4)));
    h.wait(40.0);
    assert_eq!(*seen.borrow(), [1, 2, 3, 4]);
}

// ---- Storage ----

/// The effect that saves doesn't run any more, as it's gone by then.
#[test]
fn what_is_written_as_it_closes_is_kept() {
    ui! {
        Draft() =
            mut text := storage("races/draft", "")
            on_cleanup(|| text = "typed")
            <text>{text}</>
        Maybe(open: bool) = <v>if open { <Draft /> }</>
    }
    let open = sig(true);
    let mut h = show(move || oi_ui::element::component(Maybe::props().open(open)));
    open.set(false);
    h.wait(40.0);
    assert_eq!(oi_ui::storage::load("races/draft").as_deref(), Some("typed"));
}

#[test]
fn what_was_typed_is_kept_when_the_key_changes_with_it() {
    root(|| {
        let key = Signal::new(Str::from("races/a"));
        let text = oi_ui::storage::storage(key, "");
        batch(|| {
            text.set("typed".into());
            key.set("races/b".into())
        });
        assert_eq!(oi_ui::storage::load("races/a").as_deref(), Some("typed"));
    });
}
#[test]
fn a_write_after_the_key_changes_goes_to_the_new_one() {
    root(|| {
        let key = Signal::new(Str::from("races/c"));
        let text = oi_ui::storage::storage(key, "");
        batch(|| {
            key.set("races/d".into());
            text.set("typed".into())
        });
        assert_eq!(
            (&**text.peek(), oi_ui::storage::load("races/d").as_deref()),
            ("typed", Some("typed"))
        );
    });
}

// ---- Models ----

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}

#[derive(Clone, Debug)]
enum Op {
    Sum(Vec<usize>),
    Pick(usize, usize, usize),
    Mod(usize, i64),
    Sneak(usize, usize),
}
/// From scratch, with nothing remembered.
fn naive(ops: &[Op], held: &[i64], i: usize) -> i64 {
    let at = |j: usize| naive(ops, held, j);
    if i < held.len() {
        return held[i];
    }
    match &ops[i - held.len()] {
        Op::Sum(v) => v.iter().map(|j| at(*j)).sum::<i64>() % 1000,
        Op::Pick(c, a, b) => {
            if at(*c) % 2 == 0 {
                at(*a)
            } else {
                at(*b)
            }
        }
        Op::Mod(a, m) => at(*a) % m,
        Op::Sneak(a, _) => at(*a),
    }
}
#[test]
fn the_graph_is_what_working_it_out_from_scratch_gives() {
    let mut steps = 0;
    for seed in 1..=4000u64 {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let scope = Scope::new();
        scope.run(|| {
            let n = 2 + d.roll(4);
            let held: Vec<Signal<i64>> = (0..n).map(|i| Signal::new(i as i64)).collect();
            let mut now: Vec<i64> = (0..n as i64).collect();
            let (mut all, mut ops, ran) = (held.clone(), Vec::new(), Rc::new(RefCell::new(Vec::<u32>::new())));
            for k in 0..3 + d.roll(12) {
                let j = |d: &mut Dice| d.roll(n + k);
                let op = match d.roll(4) {
                    0 => Op::Sum((0..1 + d.roll(4)).map(|_| j(&mut d)).collect()),
                    1 => Op::Pick(j(&mut d), j(&mut d), j(&mut d)),
                    2 => Op::Mod(j(&mut d), 1 + d.roll(4) as i64),
                    _ => Op::Sneak(j(&mut d), j(&mut d)),
                };
                let (a, o, r) = (all.clone(), op.clone(), ran.clone());
                r.borrow_mut().push(0);
                all.push(Signal::derive(move || {
                    r.borrow_mut()[k] += 1;
                    match &o {
                        Op::Sum(v) => v.iter().map(|j| a[*j].get()).sum::<i64>() % 1000,
                        Op::Pick(c, x, y) => {
                            if a[*c].get() % 2 == 0 {
                                a[*x].get()
                            } else {
                                a[*y].get()
                            }
                        }
                        Op::Mod(x, m) => a[*x].get() % m,
                        Op::Sneak(x, y) => {
                            a[*y].peek();
                            a[*x].get()
                        }
                    }
                }));
                ops.push(op);
            }
            // Effects that see two values each, which must always fit together.
            let seen: Log<(usize, usize, i64, i64)> = Rc::default();
            let watched: Vec<(usize, usize, Scope)> = (0..d.roll(4))
                .map(|_| {
                    let (x, y, s) = (d.roll(all.len()), d.roll(all.len()), Scope::new());
                    let (a, b, l) = (all[x], all[y], seen.clone());
                    s.run(|| effect(move || l.borrow_mut().push((x, y, a.get(), b.get()))));
                    (x, y, s)
                })
                .collect();
            let mut live = vec![true; watched.len()];
            for _ in 0..12 {
                steps += 1;
                let old: Vec<(i64, i64)> = watched
                    .iter()
                    .map(|w| (naive(&ops, &now, w.0), naive(&ops, &now, w.1)))
                    .collect();
                seen.borrow_mut().clear();
                ran.borrow_mut().iter_mut().for_each(|r| *r = 0);
                let nested = d.roll(2) == 0;
                let writes: Vec<(usize, i64)> = (0..1 + d.roll(3)).map(|_| (d.roll(n), d.roll(5) as i64)).collect();
                let peek = d.roll(all.len());
                batch(|| {
                    for (i, v) in writes {
                        now[i] = v;
                        if nested {
                            batch(|| held[i].set(v))
                        } else {
                            held[i].set(v)
                        }
                        assert_eq!(*all[peek].peek(), naive(&ops, &now, peek), "seed {seed}, in a batch")
                    }
                });
                let mut want: Vec<_> = watched
                    .iter()
                    .zip(&old)
                    .zip(&live)
                    .filter(|(_, l)| **l)
                    .filter_map(|((w, old), _)| {
                        let v = (naive(&ops, &now, w.0), naive(&ops, &now, w.1));
                        (v != *old).then_some((w.0, w.1, v.0, v.1))
                    })
                    .collect();
                let mut got = seen.borrow().clone();
                // One that reads what was written and then written back runs again for nothing, with what it had.
                for (i, (w, _)) in watched.iter().zip(&live).enumerate().filter(|(_, (_, l))| **l) {
                    let same = (w.0, w.1, old[i].0, old[i].1);
                    if naive(&ops, &now, w.0) == old[i].0 && naive(&ops, &now, w.1) == old[i].1 && got.contains(&same) {
                        want.push(same)
                    }
                }
                want.sort();
                got.sort();
                assert_eq!(got, want, "seed {seed}: effects ran {ops:?}");
                if d.roll(8) == 0 && !live.is_empty() {
                    let i = d.roll(live.len());
                    live[i] = false;
                    watched[i].2.dispose()
                }
                if d.roll(2) == 0 {
                    for (i, s) in all.iter().enumerate() {
                        assert_eq!(s.get(), naive(&ops, &now, i), "seed {seed}, node {i} of {ops:?}")
                    }
                }
            }
        });
        scope.dispose();
    }
    eprintln!("{steps} steps");
}

ui! {
    Leaf(id: i32, log: Log<i32>) =
        name := await fetch_text("name/{id}")?
        shout := name.to_uppercase()
        more := await fetch_text("more/{shout}")?
        <text>"<{name}|{more}" {if loading(name) { "~" } else { "" }} {if loading(more) { "~" } else { "" }} ">"</>
    Mixed(ids: Vec<i32>, page: i32, cur: i32, keep: bool, log: Log<i32>) =
        <v
            failed={|why, retry|
                <v
                    role=button
                    label="Retry"
                    w=20
                    h=10
                    onClick={|| {
                        retry();
                        retry()
                    }}
                />
            }
            fallback={<text>"Wait"</>}
        >
            <v keepOld={keep}>
                match page {
                    0 => <text>"Home"</>,
                    1 => <Leaf id=100 log />,
                    2 => <Leaf id=200 log />,
                    _ => <text>"Other"</>,
                }
            </>
            for i in ids key=i { <Leaf id={i} log /> }
            <Leaf id={cur} log />
        </>
}
fn labels(h: &Harness) -> Vec<String> {
    let mut v: Vec<String> = oi_ui::semantics::semantics(&h.stage)
        .into_iter()
        .map(|n| n.label.to_string())
        .filter(|l| !l.is_empty())
        .collect();
    v.dedup();
    v
}
#[derive(Clone, Debug)]
enum Do {
    Ids(Vec<i32>),
    Page(i32),
    Cur(i32),
    Retry,
    Answer(usize, bool),
    Wait,
}
/// Plays it on a thread of its own, answers whatever is left, and says what's wrong with where that ends, if anything is.
fn play(all: Vec<Do>, keep: bool, trace: bool) -> Option<String> {
    let ran = std::thread::spawn(move || {
        let (ids, page, cur) = (sig(vec![1, 2]), sig(0), sig(50));
        let mut h = show(move || {
            oi_ui::element::component(
                Mixed::props()
                    .ids(ids)
                    .page(page)
                    .cur(cur)
                    .keep(keep)
                    .log(Rc::default()),
            )
        });
        let mut net = Net(Vec::new());
        let reply = |from: &str| {
            from.rsplit('/')
                .next()
                .map(|n| {
                    if from.starts_with("name") {
                        format!("n{n}")
                    } else {
                        format!("m{n}")
                    }
                })
                .unwrap()
        };
        for op in all {
            match &op {
                Do::Ids(v) => ids.set(v.clone()),
                Do::Page(p) => page.set(*p),
                Do::Cur(p) => cur.set(*p),
                Do::Retry => {
                    h.wait(17.0);
                    if h.find("Retry").is_some() {
                        h.click("Retry")
                    }
                }
                Do::Answer(i, good) => {
                    let asked = net.asked();
                    if !asked.is_empty() {
                        let from = asked[i % asked.len()].clone();
                        let r = reply(&from);
                        net.say(&mut h, &from, good.then_some(&*r))
                    }
                }
                Do::Wait => h.wait(17.0),
            }
            if trace {
                eprintln!(
                    "{op:?}: asked {:?} shows {:?} dirty {}",
                    net.asked(),
                    labels(&h),
                    h.stage.is_dirty()
                )
            }
        }
        for _ in 0..200 {
            h.wait(17.0);
            if h.find("Retry").is_some() {
                h.click("Retry")
            }
            let asked = net.asked();
            let Some(from) = asked.first() else { break };
            let r = reply(from);
            net.say(&mut h, from, Some(&r))
        }
        h.wait(500.0);
        let leaf = |i: i32| format!("<n{i}|mN{i}>");
        let mut want = vec![match *page.peek() {
            0 => "Home".into(),
            1 => leaf(100),
            2 => leaf(200),
            _ => "Other".into(),
        }];
        want.extend(ids.peek().iter().map(|i| leaf(*i)));
        want.push(leaf(*cur.peek()));
        let got = labels(&h);
        (got != want)
            .then(|| format!("shows {got:?} rather than {want:?}"))
            .or(h.stage.is_dirty().then(|| "never comes to rest".into()))
    })
    .join();
    ran.unwrap_or_else(|e| {
        Some(format!(
            "panicked: {:?}",
            e.downcast_ref::<String>()
                .cloned()
                .or(e.downcast_ref::<&str>().map(|s| s.to_string()))
        ))
    })
}
/// Answers come in any order, some fail and are tried again, and pages and rows come and go. It ends as if nothing had happened on the way.
#[test]
fn answers_in_any_order_come_to_the_same() {
    let cases = std::env::var("CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(300u64);
    let (mut answers, mut wrong) = (0, Vec::new());
    for seed in 1..=cases {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let keep = d.roll(2) == 0;
        let mut all = Vec::new();
        for _ in 0..25 {
            all.push(match d.roll(8) {
                6 | 7 => Do::Cur(50 + d.roll(3) as i32),
                0 => Do::Ids((0..d.roll(4)).map(|i| i as i32 * 10 + d.roll(3) as i32).collect()),
                1 => Do::Page(d.roll(4) as i32),
                2 => Do::Retry,
                _ => {
                    answers += 1;
                    Do::Answer(d.roll(9), d.roll(4) != 0)
                }
            });
            if d.roll(3) != 0 {
                all.push(Do::Wait)
            }
        }
        if play(all.clone(), keep, false).is_none() {
            continue;
        }
        // The least of it that still goes wrong.
        let mut i = 0;
        while i < all.len() {
            let mut less = all.clone();
            less.remove(i);
            if play(less.clone(), keep, false).is_some() {
                all = less;
                i = 0
            } else {
                i += 1
            }
        }
        let what = play(all.clone(), keep, wrong.is_empty()).unwrap();
        wrong.push(format!("seed {seed}, keep {keep}: {all:?}: {what}"));
        if wrong.len() == 8 {
            break;
        }
    }
    eprintln!("{cases} cases, {answers} answers");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

ui! {
    Tree(a: i32, b: i32, on: bool, list: List<i32>, all: Vec<i32>) =
        sum := a + b
        big := sum > 4
        <v gap={if on { 2 } else { 1 }} pad={(a % 3) as f32}>
            <text>"sum {sum}"</>
            if big {
                <h gap=1>
                    <text>"big {a}"</>
                    if on { <text>"both {b}"</> }
                </>
            } else if on {
                <text>"small"</>
            }
            for i in list {
                <h w=fill>
                    <text>"item {i}"</>
                    if i > b { <text>"above"</> }
                </>
            }
            for v in all key=v { <text size={v + 10}>"value {v} {sum}"</> }
            match b {
                0 => <text>"none"</>,
                1 => <v w={a as f32 + 3.0} h=4 label="box" />,
                n => <text>"n {n}"</>,
            }
        </>
}
/// What layout remembers against a stage that was never anything else.
#[test]
fn the_screen_is_what_a_fresh_one_would_be() {
    let (cases, steps) = (60, 12);
    for seed in 1..=cases as u64 {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut script: Vec<(usize, i32, i32)> = Vec::new();
        for _ in 0..steps {
            script.push((d.roll(8), d.roll(5) as i32, d.roll(5) as i32))
        }
        let run = |script: &[(usize, i32, i32)], late: bool| {
            let (a, b, on, all) = (sig(1), sig(1), sig(false), sig(vec![1, 2]));
            let mut list = root(|| List::from([1, 2, 3]));
            let start = move |h: &mut Option<Harness>| {
                *h = Some(full(move || {
                    oi_ui::element::component(Tree::props().a(a).b(b).on(on).list(list).all(all))
                }))
            };
            let mut h = None;
            if !late {
                start(&mut h)
            }
            for (op, x, y) in script {
                match op {
                    0 => a.set(*x),
                    1 => b.set(*x),
                    2 => on.set(x % 2 == 0),
                    3 => list.push(*x),
                    4 => {
                        let s = list.signals();
                        if !s.is_empty() {
                            list.remove(s[*x as usize % s.len()])
                        }
                    }
                    5 => list.each(|v| *v += x),
                    6 => batch(|| {
                        a.set(*x);
                        b.set(*y);
                        on.set(x > y)
                    }),
                    _ => all.set((0..*x).map(|i| (i * 7 + y) % 11).collect()),
                }
                if let Some(h) = &mut h
                    && x != y
                {
                    h.wait(17.0)
                }
            }
            if late {
                start(&mut h)
            }
            let mut h = h.unwrap();
            h.wait(1000.0);
            oi_ui::semantics::semantics(&h.stage)
                .into_iter()
                .map(|n| format!("{} {:?}", n.label, n.rect))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(&script, false), run(&script, true), "seed {seed}: {script:?}");
    }
    eprintln!("{cases} scripts of {steps} steps");
}

fn drawn(h: &Harness) -> Vec<String> {
    h.stage
        .shown()
        .laid
        .hits()
        .iter()
        .filter(|n| n.el.kind == oi_ui::element::Kind::Text)
        .map(|n| format!("{:?}", n.rect()))
        .collect()
}
fn use_leave(n: Signal<i32>, by: Signal<i32>) {
    let by = *by.peek();
    on_cleanup(move || n.set((*n.peek() * 7 + by) % 100_003))
}
ui! {
    Quiet(n: i32, by: i32) =
        use_leave(n, by)
        <v />
    Told(n: i32, a: bool, b: bool, c: bool, w: f32) =
        <v align=start>
            <h>
                <text>"n is {n}"</>
                <v>if a { <Quiet n by=11 /> }</>
                <text>"after"</>
            </>
            <h>
                <v w={w}>if b { <Quiet n by=12345 /> } else { <text>"none"</> }</>
                <v><h><text>"{n}"</></></>
                <text>"last"</>
            </>
            <v>
                <v pad=1><text>"n {n}"</></>
                <v w=9 h=2>
                    if c { <Quiet n by=999 /> }
                </>
            </>
            if n % 2 == 0 { <text>"even"</> }
            <v>
                <v>if n % 3 == 0 { <text>"more"</> }</>
                <v>if a { <Quiet n by=77 /> }</>
            </>
            <text>"end"</>
        </>
}
/// What goes away writes, while everything's being laid out. It ends up as if it had always been so.
#[test]
fn cleanups_that_write_leave_nothing_out_of_date() {
    let (cases, mut wrong) = (400u64, Vec::new());
    for seed in 1..=cases {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (n, a, b, c, w) = (sig(0), sig(true), sig(true), sig(true), sig(5.0f32));
        let start = move |(n, a, b, c, w): Knobs| {
            full(move || oi_ui::element::component(Told::props().n(n).a(a).b(b).c(c).w(w)))
        };
        // What was drawn, as asking for anything else would work out what's out of date.
        let see = drawn;
        let mut h = start((n, a, b, c, w));
        for step in 0..8 {
            for _ in 0..1 + d.roll(2) {
                match d.roll(5) {
                    0 => a.set(!*a.peek()),
                    1 => b.set(!*b.peek()),
                    2 => c.set(!*c.peek()),
                    3 => w.set(d.roll(9) as f32),
                    _ => n.set(d.roll(100) as i32),
                }
            }
            h.wait(100.0);
            let is = (*n.peek(), *a.peek(), *b.peek(), *c.peek(), *w.peek());
            // On a thread of its own, as there's only one stage on each.
            let fresh = std::thread::spawn(move || {
                let mut h = start((sig(is.0), sig(is.1), sig(is.2), sig(is.3), sig(is.4)));
                h.wait(100.0);
                see(&h)
            })
            .join()
            .unwrap();
            if see(&h) != fresh {
                wrong.push(format!("seed {seed} step {step}:\n  {:?}\n  {:?}", see(&h), fresh));
                break;
            }
        }
    }
    eprintln!("{cases} cases of 8 steps");
    assert!(wrong.is_empty(), "{} wrong, such as {}", wrong.len(), wrong[0]);
}

#[test]
fn a_write_inside_a_memo_is_not_lost_on_what_was_checked_before_it() {
    root(|| {
        let (s, t) = (Signal::new(0), Signal::new(0));
        let a = Signal::derive(move || s.get());
        let b = Signal::derive(move || {
            s.set(t.get());
            0
        });
        let m = Signal::derive(move || a.get() + b.get());
        m.get();
        m.get();
        t.set(5);
        m.get();
        assert_eq!((m.get(), a.get()), (5, 5));
    });
}
ui! {
    Above(n: i32, a: bool) =
        <v align=start>
            <v>
                <v>if n > 0 { <text>"more"</> }</>
                <v>if a { <Quiet n by=11 /> }</>
            </>
            <text>"end"</>
        </>
}
#[test]
fn what_a_cleanup_writes_moves_what_is_below() {
    let (n, a) = (sig(0), sig(true));
    let mut h = full(move || oi_ui::element::component(Above::props().n(n).a(a)));
    a.set(false);
    h.wait(500.0);
    assert_eq!(*n.peek(), 11);
    let before = drawn(&h);
    assert!(!h.stage.is_dirty());
    let fresh = std::thread::spawn(|| {
        let (n, a) = (sig(11), sig(false));
        let mut h = full(move || oi_ui::element::component(Above::props().n(n).a(a)));
        h.wait(500.0);
        drawn(&h)
    })
    .join()
    .unwrap();
    assert_eq!(before, fresh);
}
