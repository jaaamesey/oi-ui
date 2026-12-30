//! What shows while something isn't there yet, whether that's data, an answer that never comes, or its size.
#![cfg(feature = "headless")]
use oi_ui::{font, headless::Harness, prelude::*, stage::Event, task, window::Window};
use std::{cell::RefCell, rc::Rc};

fn show_slowly(app: impl FnOnce() + 'static) -> Harness {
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
/// With its fonts.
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
fn has(h: &Harness, what: &[&str]) -> Vec<bool> {
    what.iter().map(|w| h.find(w).is_some()).collect()
}

struct Net(Vec<task::Want>);
impl Net {
    fn asked(&mut self) -> Vec<String> {
        self.0.extend(task::wanted());
        let mut a: Vec<_> = self.0.iter().map(|w| w.from.to_string()).collect();
        a.sort();
        a
    }
    fn say(&mut self, h: &mut Harness, from: &str, with: Option<&str>) {
        self.asked();
        let i = self
            .0
            .iter()
            .position(|w| *w.from == *from)
            .unwrap_or_else(|| panic!("nobody asked for {from}"));
        self.0.remove(i).answer(with.map(Into::into));
        h.wait(40.0);
    }
    fn answer(&mut self, h: &mut Harness, from: &str, with: &str) {
        self.say(h, from, Some(with))
    }
}

ui! {
    Page(of: i32) =
        body := await fetch_text("page/{of}")
        <text>{body.unwrap_or_default()}</>

    Pages(at: i32, keep: bool, mut busy: bool) =
        <v keepOld={keep} busy={mut busy} fallback={<text>"One moment"</>}>
            match at {
                0 => <text>"Home"</>,
                1 => <Page of=1 />,
                _ => <Page of=2 />,
            }
        </>
}

#[test]
fn another_page_brings_the_fallback_back() {
    let (at, busy) = oi_ui::reactive::root(|| (Signal::new(0), Signal::new(false)));
    let mut h = show_slowly(move || oi_ui::element::component(Pages::props().at(at).keep(false).busy(Mut(busy))));
    let mut net = Net(Vec::new());
    let look = ["Home", "One moment", "First"];
    assert_eq!(has(&h, &look), [true, false, false]);
    at.set(1);
    h.wait(40.0);
    assert_eq!((has(&h, &look), *busy.peek()), (vec![false, true, false], true));
    net.answer(&mut h, "page/1", "First");
    assert_eq!((has(&h, &look), *busy.peek()), (vec![false, false, true], false));
}

#[test]
fn or_the_old_one_stays_until_it_is_ready() {
    let (at, busy) = oi_ui::reactive::root(|| (Signal::new(0), Signal::new(false)));
    let mut h = show_slowly(move || oi_ui::element::component(Pages::props().at(at).keep(true).busy(Mut(busy))));
    let mut net = Net(Vec::new());
    let look = ["Home", "One moment", "First", "Second"];
    at.set(1);
    h.wait(40.0);
    assert_eq!((has(&h, &look), *busy.peek()), (vec![true, false, false, false], true));
    // Someone who changes their mind doesn't get the first one in between.
    at.set(2);
    h.wait(40.0);
    assert_eq!(net.asked(), ["page/1", "page/2"]);
    net.answer(&mut h, "page/1", "First");
    assert_eq!((has(&h, &look), *busy.peek()), (vec![true, false, false, false], true));
    net.answer(&mut h, "page/2", "Second");
    assert_eq!((has(&h, &look), *busy.peek()), (vec![false, false, false, true], false));
    // Going back to what's still there is nothing to wait for.
    at.set(1);
    h.wait(40.0);
    at.set(2);
    h.wait(40.0);
    assert_eq!((has(&h, &look), *busy.peek()), (vec![false, false, false, true], false));
}

#[test]
fn a_field_that_is_covered_loses_focus() {
    ui! {
        Form(at: i32, mut name: Str = "") =
            <v fallback={<text>"One moment"</>}>
                <input value={mut name} label="Name" />
                if at > 0 { <Page of=1 /> }
            </>
    }
    let at = oi_ui::reactive::root(|| Signal::new(0));
    let mut h = full(move || oi_ui::element::component(Form::props().at(at)));
    h.click("Name");
    assert!(h.stage.focused().is_some());
    h.slow = true;
    at.set(1);
    h.wait(40.0);
    assert!(h.find("One moment").is_some() && h.stage.focused().is_none());
}

#[test]
fn what_is_out_of_date_can_say_so() {
    ui! {
        Who(id: i32) =
            name := await fetch_text("name/{id}")
            <text opacity={if loading(name) { 0.5 } else { 1.0 }}>
                {name.unwrap_or_default()} {if loading(name) { "..." } else { "." }}
            </>
        Anyone(id: i32, mut busy: bool) =
            <v keepOld busy={mut busy}>
                <Who id />
            </>
    }
    let (id, busy) = oi_ui::reactive::root(|| (Signal::new(1), Signal::new(false)));
    let mut h = show_slowly(move || oi_ui::element::component(Anyone::props().id(id).busy(Mut(busy))));
    let mut net = Net(Vec::new());
    net.answer(&mut h, "name/1", "Ada");
    h.get("Ada.");
    id.set(2);
    h.wait(40.0);
    h.get("Ada...");
    assert!(*busy.peek());
    net.answer(&mut h, "name/2", "Joan");
    h.get("Joan.");
    assert!(!*busy.peek());
}

ui! {
    Part(of: i32) =
        body := await fetch_text("part/{of}")?
        <text>{body}</>
    Parts(shown = true) =
        <v
            failed={|why, retry|
                <h>
                    <text>"{why}!"</>
                    <v role=button label="Again" onClick={retry} w=20 h=10 />
                </>
            }
            fallback={<text>"One moment"</>}
        >
            <text>"Heading"</>
            <Part of=1 />
            <v fallback={<text>"Inner"</>}>if shown { <Part of=2 /> }</>
        </>
}

#[test]
fn failures_go_to_the_nearest_that_deals_with_them() {
    let shown = oi_ui::reactive::root(|| Signal::new(true));
    let mut h = show_slowly(move || oi_ui::element::component(Parts::props().shown(shown)));
    let mut net = Net(Vec::new());
    let look = ["Nothing came back!", "One moment", "Heading", "one", "two"];
    net.say(&mut h, "part/2", None);
    assert_eq!(
        has(&h, &look),
        [true, false, false, false, false],
        "one that failed says so even while others load"
    );
    net.answer(&mut h, "part/1", "one");
    assert_eq!(has(&h, &look), [true, false, false, false, false]);
    h.click("Again");
    h.wait(40.0);
    assert_eq!(net.asked(), ["part/2"], "only what failed is tried again");
    assert_eq!(has(&h, &look), [false, false, true, true, false]);
    net.say(&mut h, "part/2", None);
    assert_eq!(has(&h, &look), [true, false, false, false, false]);
    // What failed is gone, and that with it.
    shown.set(false);
    h.wait(40.0);
    assert_eq!(has(&h, &look), [false, false, true, true, false]);
    assert!(
        oi_ui::reactive::warnings().is_empty(),
        "{:?}",
        oi_ui::reactive::warnings()
    );
}

#[test]
fn a_reload_that_fails_says_so_too() {
    ui! { One(id: i32) = <v failed={|why| <text>"{why}!"</>}><Part of={id} /></> }
    let id = oi_ui::reactive::root(|| Signal::new(1));
    let mut h = show_slowly(move || oi_ui::element::component(One::props().id(id)));
    let mut net = Net(Vec::new());
    net.answer(&mut h, "part/1", "one");
    id.set(2);
    h.wait(40.0);
    net.say(&mut h, "part/2", None);
    assert_eq!(has(&h, &["Nothing came back!", "one"]), [true, false]);
    id.set(3);
    h.wait(40.0);
    net.answer(&mut h, "part/3", "three");
    assert_eq!(has(&h, &["Nothing came back!", "three"]), [false, true]);
}

#[test]
fn a_failure_nobody_deals_with_is_reported() {
    let mut h = show_slowly(|| oi_ui::element::component(Part::props().of(1)));
    Net(Vec::new()).say(&mut h, "part/1", None);
    assert!(oi_ui::reactive::warnings()[0].contains("Nothing came back"));
}

ui! {
    // Every element takes as long here, and there's time for 160 of them in a frame.
    Report(of: usize, tail: Str = "end", mut busy: bool, keep = false) =
        <v deferred keepOld={keep} busy={mut busy} fallback={<text>"One moment"</>}>
            for i in 0..of eager { <h><text>"line {i}"</></> }
            <text>{tail}</>
        </>
    Below(of: usize, tail: Str, mut busy: bool, keep: bool) =
        <v>
            <Report of tail mut busy keep />
            <text>"after"</>
        </>
}
fn report(of: Signal<usize>, tail: Signal<Str>, busy: Signal<bool>, keep: bool) -> Harness {
    full(move || oi_ui::element::component(Below::props().of(of).tail(tail).busy(Mut(busy)).keep(keep)))
}
fn state(of: usize) -> (Signal<usize>, Signal<Str>, Signal<bool>) {
    oi_ui::reactive::root(|| (Signal::new(of), Signal::new("end".into()), Signal::new(false)))
}
/// How many frames it takes until something is there.
fn frames(h: &mut Harness, until: &str) -> usize {
    (0..200)
        .find(|_| {
            let there = h.find(until).is_some();
            if !there {
                h.wait(16.0)
            }
            there
        })
        .expect("it's done at some point")
}

#[test]
fn little_shows_at_once() {
    let (of, tail, busy) = state(10);
    let told = Rc::new(RefCell::new(0));
    let t = told.clone();
    oi_ui::reactive::root(|| {
        effect(move || {
            if busy.get() {
                *t.borrow_mut() += 1
            }
        })
    });
    let h = report(of, tail, busy, false);
    assert_eq!(
        (has(&h, &["line 9", "One moment"]), *told.borrow()),
        (vec![true, false], 0)
    );
}

#[test]
fn much_takes_a_few_frames_and_is_as_it_would_have_been() {
    let (of, tail, busy) = state(900);
    let on = oi_ui::reactive::root(|| Signal::new(false));
    ui! {
        Later(on: bool, of: usize, tail: Str, mut busy: bool) = <v>if on { <Below of tail mut busy keep=false /> }</>
    }
    let mut h = full(move || oi_ui::element::component(Later::props().on(on).of(of).tail(tail).busy(Mut(busy))));
    on.set(true);
    h.wait(16.0);
    assert_eq!(
        (has(&h, &["line 1", "One moment", "after"]), *busy.peek()),
        (vec![false, true, true], true)
    );
    let took = frames(&mut h, "line 1");
    assert!(took > 3, "{took}");
    assert!(!*busy.peek() && h.find("One moment").is_none());
    // It grows to its height, as it came late.
    h.wait(500.0);
    let line = h.get("line 1").rect.h;
    ui! {
        Plain() =
            <v>
                for i in 0..900 eager { <h><text>"line {i}"</></> }
                <text>"end"</>
                <text>"after"</>
            </>
    }
    let plain = full(|| oi_ui::element::component(Plain::props()));
    assert_eq!(
        (h.get("after").rect, line),
        (plain.get("after").rect, plain.get("line 1").rect.h)
    );
}

#[test]
fn one_change_does_not_measure_everything_again() {
    let (of, tail, busy) = state(900);
    let mut h = report(of, tail, busy, false);
    frames(&mut h, "line 1");
    tail.set("fin".into());
    h.wait(16.0);
    assert_eq!(
        (has(&h, &["line 1", "One moment"]), *busy.peek()),
        (vec![true, false], false)
    );
}

#[test]
fn what_it_was_can_stay_meanwhile() {
    let (of, tail, busy) = state(900);
    let mut h = report(of, tail, busy, true);
    frames(&mut h, "line 1");
    let before = h.pixels().2;
    h.resize(97.5, 75.0);
    of.set(6000);
    h.wait(16.0);
    assert!(!*busy.peek(), "nothing flickers for what's done soon");
    h.wait(300.0);
    assert!(*busy.peek());
    let (w, _, now) = h.pixels();
    let line = |p: &[u8], w: usize| p[w * 4 * 5..w * 4 * 6 - 200].to_vec();
    assert_eq!(
        line(&before, 400)[..800],
        line(&now, w as usize)[..800],
        "it looks as it did"
    );
    for _ in 0..200 {
        if *busy.peek() {
            h.wait(16.0)
        }
    }
    assert!(!*busy.peek() && h.find("line 1").is_some());
}

#[test]
fn without_a_fallback_the_one_around_it_waits() {
    ui! {
        Around(on: bool) =
            <v fallback={<text>"Outer"</>}>
                <text>"Heading"</>
                if on { <v deferred>for i in 0..900 eager { <text>"line {i}"</> }</> }
            </>
    }
    let on = oi_ui::reactive::root(|| Signal::new(false));
    let mut h = full(move || oi_ui::element::component(Around::props().on(on)));
    on.set(true);
    h.wait(16.0);
    assert_eq!(has(&h, &["Outer", "Heading"]), [true, false]);
    frames(&mut h, "Heading");
    assert_eq!(has(&h, &["Outer", "line 1"]), [false, true]);
}

ui! {
    Moving(w: f32, mut busy: bool, keep: bool) =
        <v w={w}>
            <v deferred keepOld={keep} busy={mut busy} fallback={<text>"One moment"</>}>
                for i in 0..900 eager { <text>"line {i} has some words in it that may wrap"</> }
            </>
        </>
}
/// The room it's in changing all the time doesn't have it start over. Every one it finishes shows, if it may be out of date.
#[test]
fn it_keeps_up_with_a_width_that_never_stops_changing() {
    let (w, busy) = oi_ui::reactive::root(|| (Signal::new(60.0f32), Signal::new(false)));
    let mut h = full(move || oi_ui::element::component(Moving::props().w(w).busy(Mut(busy)).keep(true)));
    frames(&mut h, "line 1");
    let mut seen = Vec::new();
    for i in 0..60 {
        w.set(60.0 + (i % 20) as f32);
        h.wait(16.0);
        assert!(h.find("One moment").is_none());
        if h.find("line 1").is_some() {
            seen.push(h.get("line 1").rect.w)
        }
    }
    assert!(seen.len() >= 5, "{seen:?}");
    assert!(!oi_ui::reactive::warnings().iter().any(|w| w.contains("deferred")));
    // And it ends up as wide as there's room for.
    h.wait(1000.0);
    assert!(!*busy.peek() && !h.stage.is_dirty());
    assert_eq!(h.get("line 1").rect.w, h.get("line 2").rect.w);
}

/// Nothing out of date shows unless that was asked for, and nothing flickers: it's the fallback until it's as wide as it should be.
#[test]
fn without_being_told_to_it_keeps_nothing_old() {
    let (w, busy) = oi_ui::reactive::root(|| (Signal::new(60.0f32), Signal::new(false)));
    let mut h = full(move || oi_ui::element::component(Moving::props().w(w).busy(Mut(busy)).keep(false)));
    frames(&mut h, "line 1");
    for i in 0..90 {
        w.set(61.0 + (i % 20) as f32);
        h.wait(16.0);
        assert_eq!(has(&h, &["One moment", "line 1"]), [true, false], "frame {i}")
    }
    assert!(*busy.peek());
    // Changing for long is no reason to hold up a frame for all of it.
    assert!(!oi_ui::reactive::warnings().iter().any(|w| w.contains("deferred")));
    let took = frames(&mut h, "line 1");
    assert!((2..30).contains(&took), "{took}");
    let whole = h.get("line 1").rect;
    h.wait(500.0);
    assert_eq!((h.get("line 1").rect, *busy.peek()), (whole, false));
}

ui! {
    Listed(tail: Str) =
        <v deferred h=75 fallback={<text>"One moment"</>}>
            <v scroll h=75>
                for i in 0..4000 {
                    <v h=10>for j in 0..40 eager { <text>"row {i} {j}{tail}"</> }</>
                }
            </>
            for i in 0..900 eager { <text>"line {i}{tail}"</> }
        </>
}
/// What scrolls into view isn't out of date. What has changed since is.
#[test]
fn scrolling_in_there_brings_no_fallback() {
    let tail = oi_ui::reactive::root(|| Signal::new(Str::from("")));
    let mut h = full(move || oi_ui::element::component(Listed::props().tail(tail)));
    frames(&mut h, "row 0 1");
    for dy in [20.0, 60.0, 300.0, 5000.0, -40.0] {
        for _ in 0..8 {
            h.next(Some(Event::Wheel {
                x: 50.0,
                y: 40.0,
                dx: 0.0,
                dy,
            }));
            assert!(h.find("One moment").is_none(), "by {dy}")
        }
    }
    // Neither does scrolling along with a change have all of that done in one frame.
    for (i, dy) in [None, Some(20.0)].into_iter().enumerate() {
        if let Some(dy) = dy {
            h.stage.event(
                Event::Wheel {
                    x: 50.0,
                    y: 40.0,
                    dx: 0.0,
                    dy,
                },
                h.now,
            )
        }
        tail.set(format!(" {i}").into());
        h.next(None);
        assert!(h.find("One moment").is_some(), "scrolled by {dy:?}");
        h.wait(3000.0);
        assert!(h.find("One moment").is_none())
    }
}

ui! {
    Words(tail: Str, deadline: f32 = 500) =
        <v deferred deadline={deadline} fallback={<text>"One moment"</>}>
            for i in 0..900 eager { <text>"line {i}{tail} has some words in it that may wrap"</> }
        </>
    // None of it's what it was before.
    Others(of: Vec<usize>) =
        <v deferred keepOld deadline=500 fallback={<text>"One moment"</>}>
            for i in of key=i eager { <text>"line {i} has some words"</> }
        </>
}
/// What it says changing in every frame does, so at some point that's done in one go.
#[test]
fn what_undoes_it_in_every_frame_meets_a_deadline() {
    let after = |deadline: f32| {
        let tail = oi_ui::reactive::root(|| Signal::new(Str::from("")));
        let mut h = full(move || oi_ui::element::component(Words::props().tail(tail).deadline(deadline)));
        (0..60).position(|i| {
            tail.set(i.to_string().into());
            h.wait(16.0);
            h.find("One moment").is_none()
                && h.find(&format!("line 1{i} has some words in it that may wrap"))
                    .is_some()
        })
    };
    let (soon, usual) = (after(100.0).unwrap(), after(500.0).unwrap());
    assert!((5..12).contains(&soon) && (28..40).contains(&usual), "{soon} {usual}");
    assert_eq!(after(f32::INFINITY), None);
    assert!(oi_ui::reactive::warnings().iter().any(|w| w.contains("`deferred`")));
}

/// Dragging a slider holds nothing up: what it was stays, for up to five seconds.
#[test]
fn what_shows_already_is_given_longer() {
    let tail = oi_ui::reactive::root(|| Signal::new(Str::from("")));
    ui! {
        Usual(tail: Str) =
            <v deferred keepOld fallback={<text>"One moment"</>}>
                for i in 0..900 eager { <text>"line {i}{tail} has some words in it that may wrap"</> }
            </>
    }
    let mut h = full(move || oi_ui::element::component(Usual::props().tail(tail)));
    frames(&mut h, "line 1 has");
    let took = (0..400)
        .position(|i| {
            tail.set(i.to_string().into());
            h.wait(16.0);
            assert!(h.find("One moment").is_none());
            h.find(&format!("line 1{i} has")).is_some()
        })
        .unwrap();
    assert!((300..330).contains(&took), "{took}");
}

/// So does its rows being other ones each time, which nothing remembers having measured.
#[test]
fn what_is_made_anew_in_every_frame_meets_it_too() {
    let of = oi_ui::reactive::root(|| Signal::new(Vec::new()));
    let mut h = full(move || oi_ui::element::component(Others::props().of(of)));
    assert!((1..80).any(|i| {
        of.set((i * 1000..i * 1000 + 900).collect());
        h.wait(16.0);
        h.find(&format!("line {} has some words", i * 1000 + 1)).is_some()
    }));
}

/// Two at once both get there, even if the first is never done for long.
#[test]
fn one_does_not_keep_another_from_its_turn() {
    ui! {
        Both(tail: Str) =
            <v>
                <Words tail />
                <v deferred fallback={<text>"Second"</>}>
                    for i in 0..400 eager { <text>"other {i}"</> }
                </>
            </>
    }
    let tail = oi_ui::reactive::root(|| Signal::new(Str::from("")));
    let mut h = full(move || oi_ui::element::component(Both::props().tail(tail)));
    assert!((0..120).any(|i| {
        tail.set(i.to_string().into());
        h.wait(16.0);
        h.find("other 1").is_some()
    }));
}

/// Something else inside, which what was there before says nothing about.
#[test]
fn another_thing_inside_brings_the_fallback_back() {
    ui! {
        Tabs(at: i32, keep: bool, mut busy: bool) =
            <v deferred keepOld={keep} busy={mut busy} fallback={<text>"One moment"</>}>
                match at {
                    0 => <text>"Home"</>,
                    _ => <v>for i in 0..900 eager { <text>"line {i}"</> }</>,
                }
            </>
    }
    for keep in [false, true] {
        let (at, busy) = oi_ui::reactive::root(|| (Signal::new(0), Signal::new(false)));
        let mut h = full(move || oi_ui::element::component(Tabs::props().at(at).keep(keep).busy(Mut(busy))));
        h.get("Home");
        at.set(1);
        h.wait(16.0);
        // Straight away if it's gone, but only once that takes a while if the old one's there.
        assert_eq!((h.find("One moment").is_some(), *busy.peek()), (!keep, !keep));
        frames(&mut h, "line 1");
        assert!(!*busy.peek());
    }
}

/// More rows than fit in a frame, in every frame.
#[test]
fn what_grows_faster_than_it_is_measured_shows_too() {
    let of = oi_ui::reactive::root(|| Signal::new(vec![0]));
    let mut h = full(move || oi_ui::element::component(Others::props().of(of)));
    assert!((1..200).any(|i| {
        of.set((0..i * 100).collect());
        h.wait(16.0);
        i > 20 && h.find("line 1 has some words").is_some()
    }));
}

/// The old page doesn't wait for the size of the next one, as nothing's measured before it's in.
#[test]
fn a_page_with_something_deferred_in_it_takes_over() {
    ui! {
        Go(at: i32) =
            <v keepOld>
                match at {
                    0 => <text>"Home"</>,
                    _ => <v><v deferred>for i in 0..900 eager { <text>"line {i}"</> }</></>,
                }
            </>
    }
    let at = oi_ui::reactive::root(|| Signal::new(0));
    let mut h = full(move || oi_ui::element::component(Go::props().at(at)));
    at.set(1);
    h.wait(16.0);
    frames(&mut h, "line 1");
    h.wait(16.0);
    assert!(h.find("Home").is_none() && !h.stage.is_dirty());
}

/// Presses that come between two frames all count, even if each changes what's inside.
#[test]
fn presses_between_frames_land() {
    ui! {
        Count(mut n: i32) =
            <v deferred fallback={<text>"One moment"</>}>
                <v role=button label="More" w=20 h=10 onClick={|| n += 1} />
                <text>"{n} so far"</>
            </>
    }
    let n = oi_ui::reactive::root(|| Signal::new(0));
    let mut h = full(move || oi_ui::element::component(Count::props().n(Mut(n))));
    // A frame that takes all the time there is.
    h.wait(1000.0);
    let r = h.get("More").rect;
    let (x, y) = (r.x + 1.25, r.y + 1.25);
    for _ in 0..3 {
        h.send(Event::Down {
            id: 1,
            x,
            y,
            touch: false,
            shift: false,
        });
        h.send(Event::Up {
            id: 1,
            x,
            y,
            touch: false,
        });
    }
    assert_eq!(*n.peek(), 3);
}

/// A list that was emptied has nothing to keep showing, so what was in it before doesn't come back.
#[test]
fn what_was_emptied_stays_gone() {
    let of = oi_ui::reactive::root(|| Signal::new((0..900).collect::<Vec<usize>>()));
    let mut h = full(move || oi_ui::element::component(Others::props().of(of)));
    frames(&mut h, "line 1 has");
    let first = h.pixels().2;
    of.set(vec![]);
    h.wait(200.0);
    of.set((5000..5900).collect());
    h.wait(16.0);
    assert!(h.find("One moment").is_some() && h.pixels().2 != first);
}

/// More of it shows than did when the picture was taken: that's drawn too.
#[test]
fn a_picture_that_is_cut_off_less_shows_more() {
    ui! {
        Cut(tall: f32, n: i32) =
            <v>
                <v h={tall} clip>
                    <v deferred keepOld>
                        <v h=100 bg="#ff0000" />
                        for i in 0..900 eager { <text>"line {i} {n}"</> }
                    </>
                </>
            </>
    }
    let (tall, n) = oi_ui::reactive::root(|| (Signal::new(10.0f32), Signal::new(0)));
    let mut h = full(move || oi_ui::element::component(Cut::props().tall(tall).n(n)));
    h.wait(1000.0);
    h.pixels();
    n.set(1);
    h.wait(16.0);
    tall.set(50.0);
    h.wait(16.0);
    let (w, _, p) = h.pixels();
    let at = |y: usize| p[(y * w as usize + 20) * 4 + 1];
    assert_eq!((at(20), at(150)), (0, 0));
}

ui! {
    Shown(show: bool, mut busy: bool) = <v>if show { <Report of=900 mut busy /> }</>
    Kept(at: i32, mut busy: bool) = <v keep>if at == 0 { <Report of=900 mut busy /> } else { <text>"other tab"</> }</>
    Asks(show: bool, mut busy: bool) =
        <v>
            if show {
                <v busy={mut busy} fallback={<text>"One moment"</>}>
                    <Page of=1 />
                </>
            }
        </>
    Two(a: i32, b: i32, mut busy: bool) =
        <v keepOld busy={mut busy}>
            if a > 0 { <Page of={a} /> } else { <text>"a"</> }
            if b > 0 { <Page of={b} /> } else { <text>"b"</> }
        </>
}
/// Nothing's busy once it's gone.
#[test]
fn what_is_gone_or_put_away_is_not_busy() {
    let on = || oi_ui::reactive::root(|| (Signal::new(false), Signal::new(1), Signal::new(false)));
    let (show, _, busy) = on();
    let mut h = full(move || oi_ui::element::component(Shown::props().show(show).busy(Mut(busy))));
    show.set(true);
    h.wait(32.0);
    assert!(*busy.peek());
    show.set(false);
    h.wait(32.0);
    assert!(!*busy.peek());
    let (_, at, busy) = on();
    let mut h = full(move || oi_ui::element::component(Kept::props().at(at).busy(Mut(busy))));
    at.set(0);
    h.wait(32.0);
    assert!(*busy.peek());
    at.set(1);
    h.wait(32.0);
    assert!(!*busy.peek());
    at.set(0);
    h.wait(32.0);
    assert!(*busy.peek());
    h.wait(1000.0);
    assert!(!*busy.peek());
    let (show, _, busy) = on();
    let mut h = show_slowly(move || oi_ui::element::component(Asks::props().show(show).busy(Mut(busy))));
    show.set(true);
    h.wait(32.0);
    assert!(*busy.peek());
    show.set(false);
    h.wait(32.0);
    assert!(!*busy.peek());
}

#[test]
fn it_is_busy_until_the_last_of_them_is_ready() {
    let (a, b, busy) = oi_ui::reactive::root(|| (Signal::new(0), Signal::new(0), Signal::new(false)));
    let mut h = show_slowly(move || oi_ui::element::component(Two::props().a(a).b(b).busy(Mut(busy))));
    let mut net = Net(Vec::new());
    a.set(1);
    b.set(2);
    h.wait(40.0);
    net.answer(&mut h, "page/1", "First");
    assert_eq!(
        (has(&h, &["First", "Second", "b"]), *busy.peek()),
        (vec![true, false, true], true)
    );
    net.answer(&mut h, "page/2", "Second");
    assert_eq!((has(&h, &["First", "Second"]), *busy.peek()), (vec![true, true], false));
}

/// With `keep`, one that wasn't ready yet is still there for when it's asked for again.
#[test]
fn a_change_of_mind_loses_nothing() {
    ui! {
        Mind(at: i32) =
            <v keep keepOld>
                match at {
                    0 => <text>"Home"</>,
                    1 => <v>
                        <Once />
                        if true { <Page of=1 /> }
                    </>,
                    _ => <text>"Else"</>,
                }
            </>
        Once() =
            effect(|| MADE.with(|m| m.set(m.get() + 1)))
            <text>"once"</>
    }
    thread_local!(static MADE: std::cell::Cell<i32> = const { std::cell::Cell::new(0) });
    let at = oi_ui::reactive::root(|| Signal::new(0));
    let mut h = show_slowly(move || oi_ui::element::component(Mind::props().at(at)));
    for to in [1, 0, 1, 2, 1] {
        at.set(to);
        h.wait(40.0);
    }
    assert_eq!(MADE.with(|m| m.get()), 1);
}

/// A colour changes without anything having to go anywhere, which the picture that stays has to know of too.
#[test]
fn the_picture_that_stays_is_what_showed_last() {
    ui! {
        Lit(on: bool, tail: Str) =
            <v deferred keepOld>
                <v w=20 h=20 bg={if on { Color::hex(0xff0000ff) } else { Color::hex(0x0000ffff) }} />
                for i in 0..900 eager { <text>"line {i}{tail}"</> }
            </>
    }
    let (on, tail) = oi_ui::reactive::root(|| (Signal::new(false), Signal::new(Str::from(""))));
    let mut h = full(move || oi_ui::element::component(Lit::props().on(on).tail(tail)));
    frames(&mut h, "line 1");
    let red = |h: &mut Harness| {
        let (w, _, px) = h.pixels();
        let i = (20 * w as usize + 20) * 4;
        (px[i], px[i + 2])
    };
    assert_eq!(red(&mut h), (0, 255));
    on.set(true);
    h.wait(16.0);
    assert_eq!(red(&mut h), (255, 0));
    tail.set("!".into());
    h.wait(16.0);
    assert!(h.find("line 1!").is_none(), "it's still being measured");
    assert_eq!(red(&mut h), (255, 0));
}

/// What's out of view is asked how far it reaches, which mustn't have it measured all at once.
#[test]
fn out_of_view_it_takes_its_time_too() {
    ui! {
        Below(tail: Str) =
            <v h=20 clip>
                <v h=100 />
                <v><v deferred>for i in 0..900 eager { <text>"line {i}{tail}"</> }</></>
            </>
    }
    let tail = oi_ui::reactive::root(|| Signal::new(Str::from("")));
    let mut h = full(move || oi_ui::element::component(Below::props().tail(tail)));
    tail.set("!".into());
    let all: Vec<_> = (0..200)
        .map(|_| {
            let from = oi_ui::reactive::computed();
            h.wait(16.0);
            oi_ui::reactive::computed() - from
        })
        .collect();
    assert!(
        all.iter().sum::<u64>() > 900 && *all.iter().max().unwrap() * 3 < all.iter().sum(),
        "{:?}",
        &all[..12]
    );
}
