#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*};

fn open(w: f32, h: f32, route: &str) -> Harness {
    Harness::new(Window { w, h, route: route.into(), ..Default::default() }, |window| oi_ui::element::component(repl::App::props().window(window)))
}
fn code(h: &Harness) -> Str { h.get("Your code").value.unwrap() }

#[test]
fn links_carry_code_there_and_back() {
    for text in ["", "a", "fn main() {}\n", repl::EXAMPLES[1].1, "日本語 🎉"] { assert_eq!(repl::share::read(repl::share::write(text.into())).as_deref(), Some(text)) }
    for bad in ["", "code=", "code=!!!!", "code=AAAA", "/active", "code=é"] { let _ = repl::share::read(bad.into()); }
    let bomb = repl::share::write("a".repeat(2 << 20).into());
    assert_eq!(repl::share::read(bomb), None, "a short link can't unpack to megabytes");
}

#[test]
fn a_link_opens_in_its_own_tab_and_edits_to_it_stay() {
    let route = repl::share::write("hello".into());
    let mut h = open(1200.0, 800.0, &route);
    assert_eq!(&*code(&h), "hello");
    assert_eq!(h.get("Radio:Shared").checked, Some(true));
    h.click("Your code"); h.key("Ctrl+End"); h.text("!");
    assert_eq!(&*code(&h), "hello!");
    let mut h = open(1200.0, 800.0, &route);
    assert_eq!(&*code(&h), "hello!", "opening the same link again is a reload");
    h.click("Todos");
    assert_eq!(&*code(&h), repl::EXAMPLES[1].1);
    h.click("Shared");
    assert_eq!(&*code(&h), "hello!");
}

#[test]
fn edits_stay_with_their_tab_until_undone() {
    let mut h = open(1200.0, 800.0, "");
    h.click("Your code"); h.key("Ctrl+a"); h.text("mine");
    h.click("Motion"); h.click("Counter");
    assert_eq!(&*code(&h), "mine");
    h.click("Undo all changes");
    assert_eq!(&*code(&h), repl::EXAMPLES[0].1);
    assert!(h.find("Undo all changes").is_none());
}

#[test]
fn sharing_copies_a_link_to_what_is_there() {
    let mut h = open(1200.0, 800.0, "");
    h.click("Copy a link");
    let link = h.clipboard.clone().unwrap();
    assert_eq!(repl::share::read(link.split_once('#').unwrap().1.into()).as_deref(), Some(repl::EXAMPLES[0].1));
    assert!(h.find("Link copied").is_some());
    assert_eq!(h.get("Radio:Counter").checked, Some(true), "it stays where it is");
}

#[test]
fn problems_lead_to_where_they_are() {
    let mut h = open(390.0, 780.0, "");
    h.stage.window.update(|w| w.touch = true);
    h.tap("Your code"); h.key("Ctrl+a"); h.text("ui! {\n    App() = (\n");
    h.tap("Run");
    assert_eq!(h.get("Radio:Code").checked, Some(true), "back to the code, which is what needs work");
    h.tap("Line 2");
    assert_eq!(h.get("Your code").selection, (18, 18));
    h.tap("Button:)");
    assert_eq!(&*code(&h), "ui! {\n    App() = )(\n", "a key on the screen types where the caret is");
}

#[test]
fn a_phone_has_room_for_one_side_at_a_time() {
    let mut h = open(390.0, 780.0, "");
    assert!(h.find("Your code").is_some() && h.stage.foreign().is_empty());
    h.tap("Radio:Preview");
    assert!(h.find("Your code").is_none() && h.stage.foreign()[0].name == *"preview");
    h.resize(1200.0, 780.0);
    assert!(h.find("Your code").is_some() && !h.stage.foreign().is_empty());
}

/// The same files the REPL offers, built the ordinary way.
mod examples {
    macro_rules! all { ($($name:ident $title:literal $shows:literal),*) => {
        $(mod $name { include!(concat!("../src/examples/", stringify!($name), ".rs")); })*
        #[test]
        fn every_example_runs() {
            assert_eq!([$($title),*].as_slice(), repl::EXAMPLES.map(|e| e.0));
            $(
                let mut h = oi_ui::headless::Harness::new(oi_ui::prelude::Window { w: 500.0, h: 700.0, ..Default::default() }, |_| oi_ui::element::component($name::App::props()));
                assert!(h.find($shows).is_some(), "{}: {}", $title, h.command("see"));
                h.shot(concat!("../../shots/example-", stringify!($name), ".png"));
                assert!(oi_ui::reactive::warnings().is_empty(), "{:?}", oi_ui::reactive::warnings());
            )*
        }
    } }
    all!(counter "Counter" "More", todos "Todos" "Press Run", layout "Layout" "Mon", motion "Motion" "Away", words "Words" "Longest");
}
