//! What `ui!` does to plain-looking expressions.
#![cfg(feature = "headless")]
use oi_ui::headless::Harness;
use oi_ui_kit::prelude::*;

const PLACE: &str = "there";
fn plain(on: bool) -> &'static str {
    if on { "plain" } else { "" }
}
fn echo(s: impl AsRef<str>) -> Str {
    s.as_ref().into()
}

ui! {
    Braces(text: Str) =
        <text>{text.contains("{")} " " {text.contains("{}")} " " {text.contains("{{")}</>
        <text>{text.find("}").unwrap_or(99)}</>
        <text>{text.split("{}").count()}</>
        <text>{echo("name {text.len()} {1.0 / 3.0:.2}")}</>
        <text>{echo(r#"{"a":1}"#)}</>
        <text>{echo("{")}</>

    Words(on: bool, plain: bool) =
        soft := false
        text := "here"
        maybe: Option<Str> := None
        <v
            label="box"
            role=button
            w={if on { fill } else { fit }}
            r={if on { full } else { none }}
            bg={if on { primary } else { surface }}
        >
            <text>{text}</>
        </>
        <btn
            look={match on {
                true => danger,
                false => filled,
            }}
            onClick={|| {
                text = PLACE;
                maybe = None
            }}
        >
            "const"
        </>
        <btn
            look={if on {
                filled
            } else if plain {
                soft_look()
            } else {
                danger
            }}
            onClick={|| text = crate::plain(on)}
        >
            "call"
        </>
        <check value={if on { soft } else { plain }} label="mine" />
        <text>{maybe.unwrap_or("nothing".into())}</>

    Pairs(items: Vec<(Str, i32)>) =
        <v>
            for (name, n) in items key=name {
                <h>
                    <text>"{name} {n} {n}"</>
                    for (i, _) in [(n, 0), (n + 1, 0)] { <text>"{name}{i}"</> }
                </>
            }
            for (_, n) in items h={n} { <v label="{n} high" role=button /> }
        </>
}
fn soft_look() -> Look {
    Look::Soft
}

fn texts(h: &mut Harness) -> Vec<String> {
    h.command("see")
        .lines()
        .filter_map(|l| l.split_once("Text \""))
        .map(|l| l.1.rsplit_once("\" at").unwrap().0.into())
        .collect()
}

#[test]
fn braces_in_arguments_are_only_values_when_they_hold_one() {
    let mut h = Harness::new(Window::default(), |_| {
        oi_ui::element::component(Braces::props().text("a{}b{{c"))
    });
    assert_eq!(
        texts(&mut h),
        ["true true true", "2", "2", "name 7 0.33", "{\\\"a\\\":1}", "{"]
    );
}

#[test]
fn bare_words_work_inside_an_if_and_names_win() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        |_| oi_ui::element::component(Words::props().on(true).plain(true)),
    );
    assert_eq!(h.get("box").rect.w, 100.0);
    assert_eq!(
        h.get("mine").checked,
        Some(false),
        "`soft` is a variable here, not a look"
    );
    h.click("const");
    assert!(texts(&mut h).contains(&"nothing".into()));
    assert_eq!(h.get("box").label, *"box");
}

#[test]
fn a_for_takes_its_items_apart() {
    let items = Signal::new(vec![(Str::from("a"), 1), (Str::from("b"), 5)]);
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        move |_| oi_ui::element::component(Pairs::props().items(items)),
    );
    assert_eq!(texts(&mut h), ["a 1 1", "a1", "a2", "b 5 5", "b5", "b6"]);
    let row = h.get("a 1 1").id;
    assert_eq!((h.get("1 high").rect.h, h.get("5 high").rect.h), (1.0, 5.0));
    items.set(vec![("b".into(), 6), ("a".into(), 1)]);
    h.wait(16.0);
    assert_eq!(texts(&mut h), ["b 6 6", "b6", "b7", "a 1 1", "a1", "a2"]);
    assert_eq!(h.get("a 1 1").id, row, "rows are kept by the key");
}

ui! {
    Fractions(n: i32, k: f32) =
        <v w=1/2 h=3/4 pad={1 / 8} gap={8 / 2}>
            <v w={1 / 3} h=1/4 />
            <Part share=3/8 />
            <v w={k * (1 / 4)} h={k.max(5 / 2)} />
            <text>"{n / 2}"</>
        </>

    Part(share: f32) = <v w={share} h=1 />
}
#[test]
fn a_fraction_is_what_it_says() {
    let h = oi_ui::headless::Harness::new(Window::default(), |_| {
        oi_ui::element::component(Fractions::props().n(7).k(2.0))
    });
    let see = oi_ui::debug::tree(&h.stage);
    for size in ["0.5x0.75", "0.33x0.25", "0.38x1", "0.5x2.5", "\"3\""] {
        assert!(see.contains(size), "{size} in\n{see}")
    }
}
