//! Where one thing goes or shrinks while another still points at it, and sizes that are nothing at all.
#![cfg(feature = "headless")]
use oi_ui::{List, font, headless::Harness, prelude::*, reactive::root, stage::Event, task, window::Window};
use std::{cell::Cell, rc::Rc};

fn show(app: impl FnOnce() + 'static) -> Harness {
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

ui! {
    Entry(mut value: Str, narrow = 40.0) = <input value={mut value} label="Entry" w={narrow} onEnter={|| value = ""} />
    Code(mut value: Str) = <textarea value={mut value} label="Code" indent="    " w=60 h=30 />
    Group(off = false) =
        <h arrows>
            <h role=radio label="one" w=10 h=8 disabled={off} onClick={|| {}} />
            <h role=radio label="two" w=10 h=8 disabled={off} onClick={|| {}} />
        </>
    Hovers(shown: bool, mut over: bool, mut held: bool) =
        <v>if shown { <h label="thing" role=button w=20 h=10 hover={mut over} focus={mut held} onClick={|| {}} /> }</>
    Nothing = <v size=0><v size=5><text>"hi"</></></>
    /// `first` is only mentioned with a format to it.
    Formats =
        first := await fetch_text("one")
        second := await fetch_text("two/{first:?}")
        <text>{second.unwrap_or_default()}</>
    Plain =
        first := await fetch_text("one")
        second := await fetch_text("two/{first.clone().unwrap_or_default()}")
        <text>{second.unwrap_or_default()}</>
}

// ---- the caret is past the end of a text the app shortened ----
fn cleared_then(key: &'static str) {
    let value = sig(Str::from(""));
    let mut h = show(move || oi_ui::element::component(Entry::props().value(Mut(value))));
    h.click("Entry");
    h.text("hello world");
    h.key("Enter");
    assert_eq!(*value.peek(), "");
    h.key(key);
}
#[test]
fn cleared_then_ctrl_backspace() {
    cleared_then("Ctrl+Backspace")
}
#[test]
fn cleared_then_ctrl_left() {
    cleared_then("Ctrl+ArrowLeft")
}
#[test]
fn cleared_then_left() {
    cleared_then("ArrowLeft")
}
#[test]
fn cleared_then_backspace() {
    cleared_then("Backspace")
}
#[test]
fn code_shortened_then_enter() {
    shortened("Enter")
}
#[test]
fn code_shortened_then_tab() {
    shortened("Tab")
}
#[test]
fn code_shortened_then_backspace() {
    shortened("Backspace")
}
fn shortened(key: &str) {
    let value = sig(Str::from(""));
    let mut h = show(move || oi_ui::element::component(Code::props().value(Mut(value))));
    h.click("Code");
    h.text("hello world");
    value.set("".into());
    h.wait(40.0);
    h.key(key);
}
#[test]
fn undo_after_an_outside_change() {
    let value = sig(Str::from(""));
    let mut h = show(move || oi_ui::element::component(Entry::props().value(Mut(value))));
    h.click("Entry");
    h.text("hello");
    value.set("é".into());
    h.wait(40.0);
    h.key("Ctrl+z");
    h.text("x");
}

// ---- a field with no room ----
#[test]
fn a_field_without_room() {
    let (value, w) = (sig(Str::from("hello")), sig(40.0f32));
    let mut h = show(move || oi_ui::element::component(Entry::props().value(Mut(value)).narrow(w)));
    h.click("Entry");
    w.set(0.0);
    h.wait(40.0);
    h.key("End");
    h.key("ArrowLeft");
}

// ---- arrows in a group where nothing can have focus any more ----
fn group(key: &str) {
    let off = sig(false);
    let mut h = show(move || oi_ui::element::component(Group::props().off(off)));
    h.click("one");
    off.set(true);
    h.wait(40.0);
    h.key(key);
}
#[test]
fn arrows_in_a_disabled_group() {
    group("ArrowRight")
}
#[test]
fn end_in_a_disabled_group() {
    group("End")
}

// ---- a filtered list that removes ----
#[test]
fn removing_from_a_filtered_list() {
    let all = root(|| List::from(vec![1, 2, 3, 4]));
    let mut even = root(|| all.filter(|n| n % 2 == 0));
    even.retain(|n| *n != 2);
    // Items go when the graph is next brought up to date.
    sig(0).set(1);
    oi_ui::reactive::batch(|| ());
    let mut h = show(|| ());
    h.wait(40.0);
    assert_eq!(all.snapshot(), [1, 2, 3, 4]);
}

// ---- signals of what's gone ----
#[test]
fn hover_ends_when_the_element_goes() {
    let (shown, over, held) = (sig(true), sig(false), sig(false));
    let mut h = show(move || oi_ui::element::component(Hovers::props().shown(shown).over(Mut(over)).held(Mut(held))));
    h.click("thing");
    assert!(*over.peek() && *held.peek());
    shown.set(false);
    h.wait(40.0);
    assert_eq!((*over.peek(), *held.peek()), (false, false), "hover and focus");
}

// ---- text sizes inside a container of size 0 ----
#[test]
fn a_size_inside_size_zero() {
    let h = show(|| oi_ui::element::component(Nothing::props()));
    let r = h.get("hi").rect;
    assert!(r.w.is_finite() && r.h.is_finite() && r.h > 0.0, "{r:?}");
}

// ---- undo after composing ----
#[test]
fn undo_reaches_past_a_composition() {
    let value = sig(Str::from(""));
    let mut h = show(move || oi_ui::element::component(Entry::props().value(Mut(value))));
    h.click("Entry");
    h.text("abc");
    h.send(Event::Compose {
        text: "n".into(),
        at: 1,
    });
    h.send(Event::Compose {
        text: "ni".into(),
        at: 2,
    });
    h.send(Event::Compose { text: "".into(), at: 0 });
    h.send(Event::Text("你".into()));
    assert_eq!(*value.peek(), "abc你");
    h.key("Ctrl+z");
    assert_eq!(*value.peek(), "abc");
    h.key("Ctrl+z");
    assert_eq!(*value.peek(), "");
}

// ---- a cleanup that writes, with no stage ----
#[test]
fn effects_after_a_cleanup_writes() {
    let (s, seen) = (sig(0), Rc::new(Cell::new(-1)));
    let scope = root(|| {
        let seen = seen.clone();
        effect(move || seen.set(s.get()));
        oi_ui::reactive::Scope::new()
    });
    scope.run(|| oi_ui::reactive::on_cleanup(move || s.set(7)));
    scope.dispose();
    assert_eq!(seen.get(), 7);
}

// ---- macro: an awaited value that's only used with a format ----
fn waits(app: fn()) {
    let mut h = Harness::slow(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        font::ENGLISH,
        move |_| app(),
    );
    let asked: Vec<String> = task::wanted().iter().map(|w| w.from.to_string()).collect();
    h.wait(40.0);
    assert_eq!(asked, ["one"]);
}
#[test]
fn plain_mention_waits() {
    waits(|| oi_ui::element::component(Plain::props()))
}
#[test]
fn formatted_mention_waits() {
    waits(|| oi_ui::element::component(Formats::props()))
}

ui! {
    Many(items: List<i32>, mut to: Option<i32>) =
        <v scroll h=fill>
            for i in items key=i h=5 reveal={mut to} { <v h=5><text>"row {i}"</></> }
        </>
    Pick(of: List<i32>, mut went: i32) =
        mut even := of.filter(|n| n % 2 == 0)
        <v>
            <v
                label="drop"
                role=button
                w=20
                h=10
                onClick={|| {
                    even.retain(|n| *n != 2);
                    went += 1
                }}
            />
            <text>"went {went}"</>
            for i in of { <text>"n{i}"</> }
        </>
}
#[test]
fn a_filtered_list_that_removes_on_a_click() {
    let (all, went) = (root(|| List::from(vec![1, 2, 3, 4])), sig(0));
    let mut h = show(move || oi_ui::element::component(Pick::props().of(all).went(Mut(went))));
    h.click("drop");
    h.wait(40.0);
    assert_eq!(*went.peek(), 1);
    let still: Vec<_> = [1, 2, 3, 4]
        .into_iter()
        .filter(|n| h.find(&format!("n{n}")).is_some())
        .collect();
    assert_eq!(still, [1, 2, 3, 4]);
    all.snapshot();
}
#[test]
fn reveal_that_is_there_from_the_start() {
    let (items, to) = (root(|| List::from((0..500).collect::<Vec<i32>>())), sig(Some(300)));
    let mut h = show(move || oi_ui::element::component(Many::props().items(items).to(Mut(to))));
    h.wait(200.0);
    assert!(h.find("row 300").is_some_and(|n| n.rect.y >= 0.0 && n.rect.y < 75.0));
}
#[test]
fn focus_is_not_taken_back_by_what_returns() {
    let (shown, over, held) = (sig(true), sig(false), sig(false));
    let mut h = show(move || oi_ui::element::component(Hovers::props().shown(shown).over(Mut(over)).held(Mut(held))));
    h.click("thing");
    shown.set(false);
    h.wait(40.0);
    shown.set(true);
    h.wait(40.0);
    assert!(!h.get("thing").focused, "nobody asked for focus");
}
#[test]
fn undo_after_composing_is_kept_by_leaving() {
    let value = sig(Str::from(""));
    let mut h = show(move || oi_ui::element::component(Entry::props().value(Mut(value))));
    h.click("Entry");
    h.text("abc");
    h.send(Event::Compose {
        text: "ni".into(),
        at: 2,
    });
    h.key("Tab");
    h.click("Entry");
    h.key("Ctrl+z");
    h.key("Ctrl+z");
    assert_eq!(*value.peek(), "");
}

/// A macro on its own line reads signals like any other code.
#[test]
fn a_macro_on_its_own_line_reads_signals() {
    ui! {
        Says(items: List<i32>, mut n: i32) =
            <v
                label="add"
                role=button
                w=20
                h=10
                onClick={|| {
                    assert_eq!(items.len(), 2);
                    assert!(n > 0, "it's {}", n);
                    n += 1
                }}
            />
    }
    let n = sig(1);
    let mut h = show(move || oi_ui::element::component(Says::props().items(root(|| List::from(vec![1, 2]))).n(Mut(n))));
    h.click("add");
    assert_eq!(*n.peek(), 2);
}
/// An item that's taken out of a list goes, though not from the list it was filtered from.
#[test]
fn items_go_with_the_list_that_made_them() {
    let mut all = root(|| List::from(vec![1, 2]));
    let mut some = root(|| all.filter(|n| *n == 1));
    some.push(3);
    let [one, three] = some.signals()[..] else { panic!() };
    some.retain(|_| false);
    all.remove(all.signals()[1]);
    show(|| ()).wait(40.0);
    assert_eq!((all.snapshot(), *one.peek(), some.len()), (vec![1], 1, 0));
    assert!(std::panic::catch_unwind(|| three.peek()).is_err());
}
