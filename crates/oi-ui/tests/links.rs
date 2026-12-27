#![cfg(feature = "headless")]
//! Parts of a text that can be pressed.
use oi_ui::{element::Role, headless::Harness, prelude::*, semantics::semantics};

ui! {
    Terms(mut n: i32, w: Num = 200, mut over: bool, role: Role = Role::Text) =
        <v pad=4 w={w}>
            <text role={role}>
                "Read our " <text onClick={|| n += 1} hover={mut over} underline>"terms and conditions of use"</>
                " and the " <text onClick={|| n += 10} color=primary>"rest"</> "."
            </>
        </>
}
fn terms(w: f32, role: Role) -> (Harness, Signal<i32>, Signal<bool>) {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let h = Harness::new(
        Window {
            w: 250.0,
            h: 100.0,
            ..Window::default()
        },
        move |_| {
            let (n, over) = (Signal::new(0), Signal::new(false));
            to.set(Some((n, over)));
            oi_ui::__component(
                Terms::props()
                    .n(Mut(n))
                    .w(Signal::new(Num(w)))
                    .over(Mut(over))
                    .role(Signal::new(role)),
            );
        },
    );
    let (n, over) = out.get().unwrap();
    (h, n, over)
}

#[test]
fn they_press_and_the_rest_does_not() {
    let (mut h, n, over) = terms(200.0, Role::Text);
    let said: Vec<_> = semantics(&h.stage)
        .into_iter()
        .map(|n| (n.role, n.label.to_string()))
        .collect();
    let want = [
        (Role::Text, "Read our "),
        (Role::Link, "terms and conditions of use"),
        (Role::Text, " and the "),
        (Role::Link, "rest"),
        (Role::Text, "."),
    ];
    assert_eq!(said, want.map(|w| (w.0, w.1.into())));
    h.click("Link:rest");
    assert_eq!(*n.peek(), 10);
    h.click("Link:terms");
    assert_eq!((*n.peek(), *over.peek()), (11, true));
    let r = h.get("Text:Read our").rect;
    h.click_at(r.x + 1.0, r.y + 1.0);
    assert_eq!((*n.peek(), *over.peek()), (11, false));
}

#[test]
fn one_that_breaks_is_only_where_its_words_are() {
    let (mut h, n, _) = terms(50.0, Role::Text);
    let r = h.get("Link:terms").rect;
    let line = h.get("Link:rest").rect.h;
    assert!(r.h > line * 1.5, "it's on several lines");
    // Left of where it starts is the text before it, though that's within the box around both of its lines.
    h.click_at(r.x + 1.0, r.y + line / 2.0);
    assert_eq!(*n.peek(), 0);
    h.click_at(r.x + 1.0, r.y + line * 1.5);
    assert_eq!(*n.peek(), 1);
}

#[test]
fn the_keyboard_gets_to_them_and_shows() {
    let (mut h, n, _) = terms(200.0, Role::Text);
    let before = h.pixels();
    h.key("Tab");
    assert!(h.get("Link:terms").focused && h.pixels() != before);
    h.key("Enter");
    h.key("Tab");
    h.key("Enter");
    assert_eq!(*n.peek(), 11);
}

#[test]
fn a_heading_stays_whole() {
    let (h, ..) = terms(200.0, Role::Heading);
    let said: Vec<_> = semantics(&h.stage).into_iter().map(|n| n.role).collect();
    assert_eq!(said, [Role::Heading, Role::Link, Role::Link]);
}
