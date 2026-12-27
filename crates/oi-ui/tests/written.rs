//! `mut`: what's written to says so where it's declared, and where it's lent to something else that writes to it.
//! What doesn't compile without one is in the docs of `Mut`.
#![cfg(feature = "headless")]
use oi_ui::headless::Harness;
use oi_ui::prelude::*;
use oi_ui::reactive::Mut;

#[derive(Clone, PartialEq)]
struct Todo {
    title: Str,
    done: bool,
}
fn todo(title: &str) -> Todo {
    Todo {
        title: title.into(),
        done: false,
    }
}
fn use_pair() -> (Signal<i32>, Signal<i32>) {
    (Signal::new(1), Signal::new(2))
}

ui! {
    Check(mut value: bool, label: Str) = <v w=9 h=9 role=button label={label} onClick={|| value = !value} />
    Steps(label: Str, mut at: i32 = 5) =
        <v w=9 h=9 role=button label={label} onClick={|| at += 1} />
        <text>"at {at}"</>
    Forwards(mut value: bool) = <Check mut value label="forwards" />

    Lent() =
        mut on := false
        <Check value={mut on} label="direct" />
        <Forwards value={mut on} />
        <text>"on {on}"</>

    Fixed() =
        <Steps label="first" />
        <Steps label="second" at=8 />

    Todos() =
        mut todos: List<Todo> := vec![todo("a"), todo("b")].into()
        left := todos.filter(|t| !t.done).len()
        for mut t in todos { <Check value={mut t.done} label={t.title} /> }
        <v w=9 h=9 role=button label="add" onClick={|| todos.push(todo("c"))} />
        <text>"left {left}"</>

    Overrides() =
        mut base := 1
        mut twice := base * 2
        <v w=9 h=9 role=button label="over" onClick={|| twice = 99} />
        <v w=9 h=9 role=button label="base" onClick={|| base += 1} />
        <text>"twice {twice}"</>

    Patterns() =
        (mut a, b) := use_pair()
        mut some := Some(1)
        if let Some(mut n) = some {
            <v w=9 h=9 role=button label="n" onClick={|| n = 7} />
            <text>"n {n}"</>
        }
        <v w=9 h=9 role=button label="a" onClick={|| a = b + 10} />
        <v w=9 h=9 role=button label="some" onClick={|| some = Some(3)} />
        <text>"a {a}"</>

    Field() =
        mut draft := "x"
        mut over := false
        <input value={mut draft} label="field" w=50 hover={mut over} />
        <text>"draft {draft}"</>

    // From before there was a `mut`.
    Unmarked(value: bool) =
        n := 0
        <v
            w=9
            h=9
            role=button
            label="old"
            onClick={|| {
                n += 1;
                value = !value
            }}
        />
        <text>"n {n} {value}"</>
    Old() =
        on := false
        <Unmarked value={on} />
        <text>"on {on}"</>
}

macro_rules! app {
    ($name:ident) => {
        Harness::new(
            Window {
                w: 100.0,
                h: 200.0,
                ..Window::default()
            },
            |_| oi_ui::__component($name::props()),
        )
    };
}
#[track_caller]
fn says(h: &Harness, text: &str) {
    assert!(h.find(&format!("Text:{text}")).is_some(), "it doesn't say {text:?}")
}

#[test]
fn what_is_lent_is_written_to_however_far_down() {
    let mut h = app!(Lent);
    says(&h, "on false");
    h.click("direct");
    says(&h, "on true");
    h.click("forwards");
    says(&h, "on false");
}

#[test]
fn a_fixed_value_or_a_default_is_the_component_s_own() {
    let mut h = app!(Fixed);
    says(&h, "at 5");
    says(&h, "at 8");
    h.click("first");
    says(&h, "at 6");
    says(&h, "at 8");
}

#[test]
fn rows_and_lists_can_be_written_to() {
    let mut h = app!(Todos);
    says(&h, "left 2");
    h.click("a");
    says(&h, "left 1");
    h.click("add");
    says(&h, "left 2");
}

#[test]
fn what_is_derived_is_overridden_until_what_it_reads_changes() {
    let mut h = app!(Overrides);
    says(&h, "twice 2");
    h.click("over");
    says(&h, "twice 99");
    h.click("base");
    says(&h, "twice 4");
}

#[test]
fn names_in_patterns_can_be_mut() {
    let mut h = app!(Patterns);
    h.click("n");
    says(&h, "n 7");
    h.click("some");
    says(&h, "n 3");
    h.click("a");
    says(&h, "a 12");
}

#[test]
fn what_the_library_writes_to_is_lent_too() {
    let mut h = app!(Field);
    h.click("field");
    h.text("y");
    says(&h, "draft xy");
}

#[test]
fn a_component_without_any_mut_is_as_it_was() {
    let mut h = app!(Old);
    h.click("old");
    says(&h, "n 1 true");
    says(&h, "on true");
}

#[test]
fn from_rust_it_is_lent_with_mut() {
    let on = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = on.clone();
    let mut h = Harness::new(Window::default(), move |_| {
        let on = Signal::new(false);
        to.set(Some(on));
        oi_ui::__component(Check::props().value(Mut(on)).label("it"))
    });
    h.click("it");
    assert!(*on.get().unwrap().peek());
}
