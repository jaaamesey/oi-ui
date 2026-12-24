//! What shows while something isn't there yet, whether that's data, an answer that never comes, or its size.
#![cfg(feature = "headless")]
use oi_ui::{font, headless::Harness, prelude::*, task, window::Window};
use std::{cell::RefCell, rc::Rc};

fn show(app: impl FnOnce() + 'static) -> Harness { Harness::slow(Window { w: 400.0, h: 300.0, ..Default::default() }, font::ENGLISH, |_| app()) }
/// With its fonts.
fn full(app: impl FnOnce() + 'static) -> Harness { Harness::new(Window { w: 400.0, h: 300.0, ..Default::default() }, |_| app()) }
fn has(h: &Harness, what: &[&str]) -> Vec<bool> { what.iter().map(|w| h.find(w).is_some()).collect() }

struct Net(Vec<task::Want>);
impl Net {
    fn asked(&mut self) -> Vec<String> { self.0.extend(task::wanted()); let mut a: Vec<_> = self.0.iter().map(|w| w.from.to_string()).collect(); a.sort(); a }
    fn say(&mut self, h: &mut Harness, from: &str, with: Option<&str>) {
        self.asked();
        let i = self.0.iter().position(|w| *w.from == *from).unwrap_or_else(|| panic!("nobody asked for {from}"));
        self.0.remove(i).answer(with.map(Into::into));
        h.wait(40.0);
    }
    fn answer(&mut self, h: &mut Harness, from: &str, with: &str) { self.say(h, from, Some(with)) }
}

ui! {
    Page(of: i32) =
        body := await fetch_text("page/{of}")
        <text>{body.unwrap_or_default()}</>

    Pages(at: i32, keep: bool, busy: bool) =
        <v keepOld={keep} busy={busy} fallback={<text>"One moment"</>}>
            match at { 0 => <text>"Home"</>, 1 => <Page of=1 />, _ => <Page of=2 /> }
        </>
}

#[test]
fn another_page_brings_the_fallback_back() {
    let (at, busy) = oi_ui::reactive::root(|| (Signal::new(0), Signal::new(false)));
    let mut h = show(move || oi_ui::element::component(Pages::props().at(at).keep(false).busy(busy)));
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
    let mut h = show(move || oi_ui::element::component(Pages::props().at(at).keep(true).busy(busy)));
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
        Form(at: i32, name: Str = "") =
            <v fallback={<text>"One moment"</>}><input value={name} label="Name" />if at > 0 { <Page of=1 /> }</>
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
    ui! { Who(id: i32) =
        name := await fetch_text("name/{id}")
        <text opacity={if loading(name) { 0.5 } else { 1.0 }}>{name.unwrap_or_default()}{if loading(name) { "..." } else { "." }}</>
    }
    let id = oi_ui::reactive::root(|| Signal::new(1));
    let mut h = show(move || oi_ui::element::component(Who::props().id(id)));
    let mut net = Net(Vec::new());
    net.answer(&mut h, "name/1", "Ada");
    h.get("Ada.");
    id.set(2);
    h.wait(40.0);
    h.get("Ada...");
    net.answer(&mut h, "name/2", "Joan");
    h.get("Joan.");
}

ui! {
    Part(of: i32) =
        body := await fetch_text("part/{of}")?
        <text>{body}</>
    Parts(shown = true) =
        <v failed={|why, retry| <h><text>"{why}!"</><v role=button label="Again" onClick={retry} w=20 h=10 /></>} fallback={<text>"One moment"</>}>
            <text>"Heading"</>
            <Part of=1 />
            <v fallback={<text>"Inner"</>}>if shown { <Part of=2 /> }</>
        </>
}

#[test]
fn failures_go_to_the_nearest_that_deals_with_them() {
    let shown = oi_ui::reactive::root(|| Signal::new(true));
    let mut h = show(move || oi_ui::element::component(Parts::props().shown(shown)));
    let mut net = Net(Vec::new());
    let look = ["Nothing came back!", "One moment", "Heading", "one", "two"];
    net.say(&mut h, "part/2", None);
    assert_eq!(has(&h, &look), [true, false, false, false, false], "one that failed says so even while others load");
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
    assert!(oi_ui::reactive::warnings().is_empty(), "{:?}", oi_ui::reactive::warnings());
}

#[test]
fn a_reload_that_fails_says_so_too() {
    ui! { One(id: i32) = <v failed={|why| <text>"{why}!"</>}><Part of={id} /></> }
    let id = oi_ui::reactive::root(|| Signal::new(1));
    let mut h = show(move || oi_ui::element::component(One::props().id(id)));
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
    let mut h = show(|| oi_ui::element::component(Part::props().of(1)));
    Net(Vec::new()).say(&mut h, "part/1", None);
    assert!(oi_ui::reactive::warnings()[0].contains("Nothing came back"));
}

ui! {
    // Every element takes as long here, and there's time for 160 of them in a frame.
    Report(of: usize, tail: Str = "end", busy: bool, keep = false) =
        <v gradual keepOld={keep} busy={busy} fallback={<text>"One moment"</>}>
            for i in 0..of eager { <h><text>"line {i}"</></> }
            <text>{tail}</>
        </>
    Below(of: usize, tail: Str, busy: bool, keep: bool) = <v><Report of tail busy keep /><text>"after"</></>
}
fn report(of: Signal<usize>, tail: Signal<Str>, busy: Signal<bool>, keep: bool) -> Harness { full(move || oi_ui::element::component(Below::props().of(of).tail(tail).busy(busy).keep(keep))) }
fn state(of: usize) -> (Signal<usize>, Signal<Str>, Signal<bool>) { oi_ui::reactive::root(|| (Signal::new(of), Signal::new("end".into()), Signal::new(false))) }
/// How many frames it takes until something is there.
fn frames(h: &mut Harness, until: &str) -> usize { (0..200).find(|_| { let there = h.find(until).is_some(); if !there { h.wait(16.0) } there }).expect("it's done at some point") }

#[test]
fn little_shows_at_once() {
    let (of, tail, busy) = state(10);
    let told = Rc::new(RefCell::new(0));
    let t = told.clone();
    oi_ui::reactive::root(|| effect(move || if busy.get() { *t.borrow_mut() += 1 }));
    let h = report(of, tail, busy, false);
    assert_eq!((has(&h, &["line 9", "One moment"]), *told.borrow()), (vec![true, false], 0));
}

#[test]
fn much_takes_a_few_frames_and_is_as_it_would_have_been() {
    let (of, tail, busy) = state(400);
    let mut h = report(of, tail, busy, false);
    // It was given some while the fonts came.
    of.set(900);
    h.wait(16.0);
    assert_eq!((has(&h, &["line 1", "One moment", "after"]), *busy.peek()), (vec![false, true, true], true));
    let took = frames(&mut h, "line 1");
    assert!(took > 3, "{took}");
    assert!(!*busy.peek() && h.find("One moment").is_none());
    let line = h.get("line 1").rect.h;
    ui! { Plain() = <v>for i in 0..900 eager { <h><text>"line {i}"</></> }<text>"end"</><text>"after"</></> }
    let plain = full(|| oi_ui::element::component(Plain::props()));
    assert_eq!((h.get("after").rect, line), (plain.get("after").rect, plain.get("line 1").rect.h));
}

#[test]
fn one_change_does_not_measure_everything_again() {
    let (of, tail, busy) = state(900);
    let mut h = report(of, tail, busy, false);
    frames(&mut h, "line 1");
    tail.set("fin".into());
    h.wait(16.0);
    assert_eq!((has(&h, &["line 1", "One moment"]), *busy.peek()), (vec![true, false], false));
}

#[test]
fn what_it_was_can_stay_meanwhile() {
    let (of, tail, busy) = state(900);
    let mut h = report(of, tail, busy, true);
    frames(&mut h, "line 1");
    let before = h.pixels().2;
    h.resize(390.0, 300.0);
    of.set(901);
    h.wait(16.0);
    assert!(*busy.peek());
    let (w, _, now) = h.pixels();
    let line = |p: &[u8], w: usize| p[w * 4 * 5..w * 4 * 6 - 200].to_vec();
    assert_eq!(line(&before, 400)[..800], line(&now, w as usize)[..800], "it looks as it did");
    for _ in 0..200 { if *busy.peek() { h.wait(16.0) } }
    assert!(!*busy.peek() && h.find("line 1").is_some());
}

#[test]
fn without_a_fallback_the_one_around_it_waits() {
    ui! { Around(on: bool) = <v fallback={<text>"Outer"</>}><text>"Heading"</>if on { <v gradual>for i in 0..900 eager { <text>"line {i}"</> }</> }</> }
    let on = oi_ui::reactive::root(|| Signal::new(false));
    let mut h = full(move || oi_ui::element::component(Around::props().on(on)));
    on.set(true);
    h.wait(16.0);
    assert_eq!(has(&h, &["Outer", "Heading"]), [true, false]);
    frames(&mut h, "Heading");
    assert_eq!(has(&h, &["Outer", "line 1"]), [false, true]);
}

/// What changes all the time gets there too, and doesn't come and go.
#[test]
fn it_shows_even_if_it_never_stops_changing() {
    ui! {
        Moving(w: f32, busy: bool) = <v w={w}><v gradual busy={busy} fallback={<text>"One moment"</>}>for i in 0..900 eager { <text>"line {i} has some words in it that may wrap"</> }</></>
        // One that's different while it waits, and so has to be measured again whenever it's done.
        Odd(tail: Str, busy: bool) = <v gradual busy={busy} w={if busy { 50.0f32 } else { 60.0 }} fallback={<text>"One moment"</>}>for i in 0..900 eager { <text>"line {i}{tail} has some words in it that may wrap"</> }</>
    }
    let (w, busy) = oi_ui::reactive::root(|| (Signal::new(60.0f32), Signal::new(false)));
    let mut h = full(move || oi_ui::element::component(Moving::props().w(w).busy(busy)));
    let seen: Vec<bool> = (0..60).map(|i| { w.set(60.0 + (i % 20) as f32); h.wait(16.0); h.find("line 1").is_some() }).collect();
    let first = seen.iter().position(|s| !s).and_then(|gone| Some(gone + seen[gone..].iter().position(|s| *s)?)).expect("it's gone for a while, and comes back");
    assert!(first < 20 && seen[first + 1..].iter().all(|s| *s), "{seen:?}");
    let (tail, busy) = oi_ui::reactive::root(|| (Signal::new(Str::from("")), Signal::new(false)));
    let mut h = full(move || oi_ui::element::component(Odd::props().tail(tail).busy(busy)));
    h.wait(500.0);
    tail.set("!".into());
    h.wait(1000.0);
    let seen: Vec<bool> = (0..30).map(|_| { h.wait(16.0); h.find("line 1").is_some() }).collect();
    assert!(seen.iter().all(|s| *s), "{seen:?}");
}
