//! What `ui!` does to plain-looking expressions.
#![cfg(feature = "headless")]
use oi_ui::headless::Harness;
use oi_ui_kit::prelude::*;

const PLACE: &str = "there";
fn plain(on: bool) -> &'static str { if on { "plain" } else { "" } }
fn echo(s: impl AsRef<str>) -> Str { s.as_ref().into() }

ui! {
    Braces(text: Str) =
        <text>{text.contains("{")}" "{text.contains("{}")}" "{text.contains("{{")}</>
        <text>{text.find("}").unwrap_or(99)}</>
        <text>{text.split("{}").count()}</>
        <text>{echo("name {text.len()} {1.0 / 3.0:.2}")}</>
        <text>{echo(r#"{"a":1}"#)}</>
        <text>{echo("{")}</>

    Words(on: bool, plain: bool) =
        soft := false
        text := "here"
        maybe: Option<Str> := None
        <v label="box" role=button w={if on { fill } else { fit }} r={if on { full } else { none }} bg={if on { primary } else { surface }}><text>{text}</></>
        <btn look={match on { true => danger, false => filled }} onClick={|| { text = PLACE; maybe = None }}>"const"</>
        <btn look={if on { filled } else if plain { soft_look() } else { danger }} onClick={|| text = crate::plain(on)}>"call"</>
        <check value={if on { soft } else { plain }} label="mine" />
        <text>{maybe.unwrap_or("nothing".into())}</>
}
fn soft_look() -> Look { Look::Soft }

fn texts(h: &mut Harness) -> Vec<String> { h.command("see").lines().filter_map(|l| l.split_once("Text \"")).map(|l| l.1.rsplit_once("\" at").unwrap().0.into()).collect() }

#[test]
fn braces_in_arguments_are_only_values_when_they_hold_one() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Braces::props().text("a{}b{{c")));
    assert_eq!(texts(&mut h), ["true true true", "2", "2", "name 7 0.33", "{\\\"a\\\":1}", "{"]);
}

#[test]
fn bare_words_work_inside_an_if_and_names_win() {
    let mut h = Harness::new(Window { w: 400.0, h: 300.0, ..Default::default() }, |_| oi_ui::element::component(Words::props().on(true).plain(true)));
    assert_eq!(h.get("box").rect.w, 400.0);
    assert_eq!(h.get("mine").checked, Some(false), "`soft` is a variable here, not a look");
    h.click("const");
    assert!(texts(&mut h).contains(&"nothing".into()));
    assert_eq!(h.get("box").label, *"box");
}
