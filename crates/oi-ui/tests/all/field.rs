//! Text fields of many lines: carets, keys, colours, and room for what isn't ours.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, reactive::Scope, stage::Event};

ui! {
    /// Everything that can be asked of a field.
    Code(mut value: Str, mut selection: (usize, usize), on_enter: On) =
        pal := ctx(Palette)
        <v scroll h=fill>
            <textarea
                value={mut value}
                selection={mut selection}
                label="Code"
                style=code
                nowrap
                indent="    "
                inks={[(0, pal.danger), (2, pal.primary)]}
                marks={[(0..2, pal.danger)]}
                onEnter={on_enter}
            />
        </>
    Prose(mut value: Str) = <textarea value={mut value} label="Prose" w=40 />
    Framed(open = true) =
        <v scroll h=fill pad=5>
            <v h=50 />
            if open { <v foreign="preview" h=100 r=lg /> }
            <v h=200 />
        </>
}

ui! {
    Pointed(shown: bool = true, mut value: Str, mut on: Option<Word>) =
        <v pad=5>if shown { <textarea mut value pointed={mut on} label="Code" style=code nowrap w=60 h=20 /> }</>
}

type Opened = (Harness, Signal<Str>, Signal<(usize, usize)>, Signal<u32>);
fn code(text: &str) -> Opened {
    let (value, sel, ran) = (Signal::new(Str::from(text)), Signal::new((0, 0)), Signal::new(0));
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 50.0,
            ..Default::default()
        },
        move |_| {
            oi_ui::element::component(
                Code::props()
                    .value(Mut(value))
                    .selection(Mut(sel))
                    .on_enter(On::new(move || ran.set(*ran.peek() + 1))),
            )
        },
    );
    h.send(Event::Key {
        key: "Tab".into(),
        shift: false,
        word: false,
    });
    (h, value, sel, ran)
}

#[test]
fn enter_keeps_the_indent_and_deepens_it() {
    let (mut h, value, sel, ran) = code("");
    h.text("fn a() {}");
    h.key("ArrowLeft");
    h.key("Enter");
    h.text("b();");
    h.key("Enter");
    h.text("c();");
    assert_eq!(*value.peek(), "fn a() {\n    b();\n    c();\n}");
    h.key("Enter");
    h.key("Backspace");
    h.text("}");
    assert_eq!(*value.peek(), "fn a() {\n    b();\n    c();\n}\n}");
    h.key("Ctrl+Enter");
    assert_eq!(*ran.peek(), 1);
    for _ in 0..12 {
        h.key("Ctrl+z")
    }
    assert_eq!(*value.peek(), "");
    for _ in 0..12 {
        h.key("Ctrl+Shift+z")
    }
    assert_eq!(*value.peek(), "fn a() {\n    b();\n    c();\n}\n}");
    assert_eq!(sel.peek().0, sel.peek().1);
}

#[test]
fn tab_indents_lines() {
    let (mut h, value, sel, _) = code("a\nb\n\nc");
    sel.set((0, 3));
    h.key("Tab");
    assert_eq!(*value.peek(), "    a\n    b\n\nc");
    h.key("Tab");
    h.key("Shift+Tab");
    assert_eq!(*value.peek(), "    a\n    b\n\nc");
    h.key("Shift+Tab");
    assert_eq!((&**value.peek(), *sel.peek()), ("a\nb\n\nc", (0, 3)));
    // The way out.
    h.key("Escape");
    assert!(!h.get("Code").focused);
}

#[test]
fn the_caret_goes_up_and_down() {
    let (mut h, _, sel, _) = code("long line\n\n  x\nlong line");
    let at = |s: Signal<(usize, usize)>| s.peek().1;
    sel.set((7, 7));
    h.key("ArrowDown");
    assert_eq!(at(sel), 10);
    h.key("ArrowDown");
    assert_eq!(at(sel), 14, "the end of a shorter line");
    h.key("ArrowDown");
    assert_eq!(at(sel), 22, "as far along as it started");
    h.key("Home");
    assert_eq!(at(sel), 15);
    h.key("ArrowUp");
    h.key("End");
    h.key("Home");
    assert_eq!(at(sel), 13, "the first letter");
    h.key("Home");
    assert_eq!(at(sel), 11);
    h.key("ArrowLeft");
    assert_eq!(at(sel), 10);
    h.key("Ctrl+End");
    h.key("Shift+ArrowUp");
    assert_eq!(*sel.peek(), (24, 14));
}

#[test]
fn pointers_pick_a_line() {
    let (mut h, _, sel, _) = code("one two\nthree four\nfive");
    let r = h.get("Code").rect;
    let line = r.h / 3.0;
    h.click_at(r.x + 75.0, r.y + line * 1.5);
    assert_eq!(*sel.peek(), (18, 18));
    h.send(Event::Down {
        id: 0,
        x: r.x,
        y: r.y + line * 0.5,
        touch: false,
        shift: false,
    });
    h.send(Event::Move {
        id: 0,
        x: r.x + 75.0,
        y: r.y + line * 2.5,
        touch: false,
    });
    h.send(Event::Up {
        id: 0,
        x: r.x + 75.0,
        y: r.y + line * 2.5,
        touch: false,
    });
    assert_eq!(*sel.peek(), (0, 23));
    assert_eq!(h.stage.selected().as_deref(), Some("one two\nthree four\nfive"));
    h.wait(500.0);
    h.click_at(r.x + 3.0, r.y + line * 1.5);
    h.click_at(r.x + 3.0, r.y + line * 1.5);
    assert_eq!(*sel.peek(), (8, 13));
}

#[test]
fn the_caret_stays_in_sight() {
    let text: String = (0..60).map(|i| format!("line {i} {}\n", "wide ".repeat(i))).collect();
    let (mut h, value, sel, _) = code(&text);
    let seen = |h: &mut Harness| {
        h.wait(16.0);
        let c = h.stage.caret().unwrap();
        c.x >= 0.0 && c.right() <= 100.0 && c.y >= 0.0 && c.bottom() <= 50.0
    };
    assert!(seen(&mut h));
    h.key("Ctrl+End");
    assert!(seen(&mut h));
    h.key("ArrowLeft");
    assert!(seen(&mut h), "far along a wide line");
    sel.set((300, 300));
    assert!(seen(&mut h), "wherever the app puts it");
    // Looking elsewhere is fine until something is typed.
    h.send(Event::Wheel {
        x: 25.0,
        y: 25.0,
        dx: 0.0,
        dy: 225.0,
    });
    assert!(!seen(&mut h));
    h.text("x");
    assert!(seen(&mut h));
    // Sideways too, by wheel or finger.
    let shift = |h: &Harness| h.get("Code").field.unwrap().shift;
    let was = shift(&h);
    h.send(Event::Wheel {
        x: 25.0,
        y: 25.0,
        dx: 12.5,
        dy: 0.0,
    });
    assert_eq!(shift(&h), was + 12.5);
    let before = *sel.peek();
    h.send(Event::Down {
        id: 1,
        x: 50.0,
        y: 25.0,
        touch: true,
        shift: false,
    });
    h.send(Event::Move {
        id: 1,
        x: 37.5,
        y: 25.0,
        touch: true,
    });
    h.send(Event::Up {
        id: 1,
        x: 37.5,
        y: 25.0,
        touch: true,
    });
    assert_eq!((shift(&h), *sel.peek()), (was + 25.0, before));
    assert!(value.peek().contains('x'));
}

/// Only what changed is set again, and the result has to be the same as from scratch.
#[test]
fn edits_match_a_fresh_start() {
    let (mut h, value, sel, _) = code("a\nbb\nccc\n");
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize % n
    };
    for _ in 0..300 {
        let n = value.peek().len();
        sel.set((next(n + 1), next(n + 1)));
        h.text(["x", "\n", "", "yy\nz", "\n\n", "wide"][next(6)]);
        let (field, text) = (h.get("Code"), value.peek().clone());
        let fresh = oi_ui::text::shape(
            &text,
            TextStyle {
                font: "mono",
                ..Type::default().code
            },
        );
        assert_eq!(field.rect.h, fresh.height, "{text:?}");
        let caret = h.stage.caret().unwrap();
        let at = sel.peek().1;
        assert_eq!(
            (caret.x + field.field.unwrap().shift, caret.y - field.rect.y),
            (fresh.x_of(at), fresh.row_of(at) as f32 * fresh.line_height()),
            "{text:?} at {at}"
        );
    }
}

#[test]
fn prose_wraps() {
    let value = Signal::new(Str::from("some words that have to wrap around"));
    let mut h = Harness::new(Window::default(), move |_| {
        oi_ui::element::component(Prose::props().value(Mut(value)))
    });
    let tall = h.get("Prose").rect.h;
    assert!(tall >= 12.0);
    h.key("Tab");
    h.key("Ctrl+a");
    h.text("averyveryverylongwordwithnowheretobreakatall");
    assert!(h.get("Prose").rect.h >= 12.0, "breaks a word rather than running out");
    h.key("Ctrl+Home");
    h.key("End");
    h.key("ArrowDown");
    assert!(h.stage.caret().unwrap().y > 5.0);
    // Only that row goes, and not the one it follows on from.
    h.key("End");
    h.key("Ctrl+Shift+Backspace");
    let left = value.peek().clone();
    assert!(
        "averyveryverylongwordwithnowheretobreakatall".starts_with(&*left) && left.len() > 5 && left.len() < 40,
        "{left}"
    );
}

#[test]
fn a_place_for_something_foreign() {
    let open = Signal::new(true);
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        move |_| oi_ui::element::component(Framed::props().open(open)),
    );
    let at = h.stage.foreign();
    assert_eq!(
        (&*at[0].name, at[0].rect.y, at[0].clip.bottom()),
        ("preview", 55.0, 75.0)
    );
    h.send(Event::Wheel {
        x: 25.0,
        y: 25.0,
        dx: 0.0,
        dy: 12.5,
    });
    assert_eq!(h.stage.foreign()[0].rect.y, 42.5);
    open.set(false);
    h.wait(16.0);
    assert!(h.stage.foreign().is_empty());
}

ui! {
    /// Shows something only while there's a field to type in.
    Keyed() =
        mut name := ""
        mut on := true
        <v>
            if on { <input value={mut name} label="name" /> }
            <h role=button onClick={|| on = false}>
                <text>"away"</>
            </>
            <text>{if typing() { "keys" } else { "no keys" }}</>
        </>
}
#[test]
fn whether_a_field_has_focus_is_known() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        |_| oi_ui::__component(Keyed::props()),
    );
    assert!(h.find("no keys").is_some());
    h.click("name");
    assert!(h.find("keys").is_some());
    h.key("Tab");
    assert!(h.find("no keys").is_some());
    h.click("name");
    h.click("away");
    assert!(h.find("no keys").is_some());
}

/// Where the caret at the start of the text is drawn, which goes with it.
fn start(h: &Harness) -> f32 {
    -h.get("Code").field.as_ref().unwrap().shift
}
#[test]
fn text_goes_on_gliding_sideways_when_a_finger_lets_go() {
    let (mut h, ..) = code(&"a long line that does not fit ".repeat(40));
    h.swipe(75.0, 5.0, -30.0, 1.25);
    let lifted = start(&h);
    assert!((-37.5..-22.5).contains(&lifted), "{lifted}");
    h.wait(100.0);
    let on = start(&h);
    assert!(on < lifted - 10.0, "{on} after {lifted}");
    h.wait(3000.0);
    let rest = start(&h);
    assert!(rest < on - 10.0);
    // Past the edge it gives, and comes back.
    for _ in 0..8 {
        h.swipe(25.0, 5.0, 62.5, 0.0)
    }
    assert!(start(&h) > 0.0);
    h.wait(3000.0);
    assert_eq!(start(&h), 0.0);
}
#[test]
fn code_goes_both_ways_at_once() {
    let line = "a long line that does not fit ".repeat(10) + "\n";
    let (mut h, ..) = code(&line.repeat(60));
    let at = |h: &Harness| (start(h), h.get("Code").rect.y);
    let was = at(&h);
    h.swipe(75.0, 37.5, -22.5, -27.5);
    let lifted = at(&h);
    assert!(lifted.0 < was.0 - 17.5 && lifted.1 < was.1 - 22.5, "{lifted:?}");
    h.wait(3000.0);
    let rest = at(&h);
    assert!(
        rest.0 < lifted.0 - 10.0 && rest.1 < lifted.1 - 10.0,
        "{rest:?} after {lifted:?}"
    );
    // One that lands while it glides stops both.
    h.swipe(75.0, 37.5, -22.5, -27.5);
    h.wait(32.0);
    h.send(Event::Down {
        id: 1,
        x: 50.0,
        y: 25.0,
        touch: true,
        shift: false,
    });
    let held = at(&h);
    h.wait(300.0);
    assert_eq!(at(&h), held);
    h.send(Event::Up {
        id: 1,
        x: 50.0,
        y: 25.0,
        touch: true,
    });
    // And so does a wheel or a trackpad.
    h.send(Event::Wheel {
        x: 50.0,
        y: 25.0,
        dx: 5.0,
        dy: 7.5,
    });
    assert_eq!(at(&h), (held.0 - 5.0, held.1 - 7.5));
}
/// A field that can't go further leaves the rest to what it's in.
#[test]
fn past_the_end_of_a_field_what_it_is_in_scrolls() {
    ui! {
        In(mut text: Str) =
            <h scroll w=fill h=60>
                <v w=60 />
                <textarea value={mut text} nowrap w=60 h=40 label="Code" />
                <v w=200 />
            </>
    }
    for pad in [false, true] {
        let mut h = Harness::new(
            Window {
                w: 100.0,
                h: 75.0,
                ..Default::default()
            },
            |_| oi_ui::element::component(In::props().text(Str::from("a line that doesn't fit in there at all"))),
        );
        let was = h.get("Code").rect.x;
        for _ in 0..40 {
            h.send(if pad {
                Event::Pad {
                    x: 75.0,
                    y: 12.5,
                    dx: 7.5,
                    dy: 1.0,
                }
            } else {
                Event::Wheel {
                    x: 75.0,
                    y: 12.5,
                    dx: 7.5,
                    dy: 1.0,
                }
            });
            h.wait(17.0);
            if pad {
                h.send(Event::PadUp)
            }
        }
        assert!(
            h.get("Code").rect.x < was - 25.0,
            "pad {pad}: {} from {was}",
            h.get("Code").rect.x
        );
    }
}
#[test]
fn a_finger_that_goes_somewhere_is_not_after_the_field() {
    let (mut h, ..) = code(&"a long line that does not fit ".repeat(10));
    h.stage.window.update(|w| w.touch = true);
    // Mostly down, where there's nowhere to go, so it goes sideways as far as the finger did.
    let was = start(&h);
    h.swipe(75.0, 5.0, -15.0, 22.5);
    assert!(start(&h) < was - 10.0);
    let (mut h, ..) = code("short");
    h.key("Escape");
    let before = h.stage.focused().map(|f| f.id);
    h.swipe(50.0, 5.0, 1.25, 22.5);
    assert_eq!(h.stage.focused().map(|f| f.id), before);
}
/// What's pulled sideways doesn't scroll as well, however quick it is.
#[test]
fn a_pull_has_the_finger_to_itself() {
    ui! {
        Page(mut gone: f32 = 0.0) =
            <v
                h=fill
                axis=x
                onPull={|p| {
                    gone += p.by.0;
                    p.take(p.by)
                }}
            >
                <v scroll h=fill>
                    for i in 0..60 { <text>"Row {i}"</> }
                </>
            </>
    }
    let gone = oi_ui::reactive::root(|| Signal::new(0.0));
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        move |_| oi_ui::element::component(Page::props().gone(Mut(gone))),
    );
    let y = h.get("Row 1").rect.y;
    h.send(Event::Down {
        id: 1,
        x: 12.5,
        y: 50.0,
        touch: true,
        shift: false,
    });
    h.wait(16.0);
    h.send(Event::Move {
        id: 1,
        x: 62.5,
        y: 32.5,
        touch: true,
    });
    h.wait(16.0);
    assert_eq!((*gone.peek() > 10.0, h.get("Row 1").rect.y), (true, y));
}

/// A field says which word a mouse is on, and where that is in it, but not the nearest one when it's on none.
#[test]
fn a_field_knows_the_word_under_a_mouse() {
    let (value, on) = (Signal::new(Str::from("let größe = a_b;\nx")), Signal::new(None::<Word>));
    let shown = Signal::new(true);
    let mut h = Harness::new(Window::default(), move |_| {
        oi_ui::element::component(Pointed::props().shown(shown).value(Mut(value)).on(Mut(on)))
    });
    let at = |h: &mut Harness, x: f32, y: f32| {
        h.send(Event::Move {
            id: 0,
            x: 5.0 + x,
            y: 5.0 + y,
            touch: false,
        });
        on.get().map(|w| value.get()[w.from..w.to].to_string())
    };
    // Each letter of this style is as wide as any other.
    at(&mut h, 0.5, 1.0);
    let word = on.get().expect("it's on the first letter");
    let (letter, line) = (word.w.0 / 3.0, word.h.0);
    assert_eq!((word.from, word.to, word.x.0, word.y.0), (0, 3, 0.0, 0.0));
    for (nth, row, want) in [
        (2.9, 0.5, Some("let")),
        (3.5, 0.5, None),
        (4.1, 0.5, Some("größe")),
        (8.9, 0.5, Some("größe")),
        (10.5, 0.5, None),
        (13.5, 0.5, Some("a_b")),
        (15.5, 0.5, None),
        (20.0, 0.5, None),
        (0.5, 1.5, Some("x")),
        (1.5, 1.5, None),
        (0.5, 3.0, None),
    ] {
        assert_eq!(at(&mut h, nth * letter, row * line).as_deref(), want, "{nth}, {row}")
    }
    at(&mut h, 0.5, 1.0);
    h.send(Event::Leave);
    assert_eq!(on.get(), None, "it's gone");
    // Nor does it stay once the word isn't there any more, though the mouse still is.
    at(&mut h, 4.1 * letter, 1.0);
    value.set("let größer = 1".into());
    h.wait(20.0);
    assert_eq!(on.get(), None, "it's another word");
    at(&mut h, 4.1 * letter, 1.0);
    value.set("a".into());
    h.wait(20.0);
    assert_eq!(on.get(), None, "there's nothing there");
    at(&mut h, 0.5, 1.0);
    assert!(on.get().is_some());
    shown.set(false);
    h.wait(20.0);
    assert_eq!(on.get(), None, "the field is gone");
}

#[test]
fn a_word_that_scrolls_away_is_not_pointed_at() {
    ui! {
        Long(mut value: Str, mut on: Option<Word>) =
            <v scroll h=20>
                <textarea mut value pointed={mut on} label="Code" style=code nowrap w=60 />
            </>
    }
    let (value, on) = (Signal::new(Str::from("word\n".repeat(60))), Signal::new(None::<Word>));
    let mut h = Harness::new(Window::default(), move |_| {
        oi_ui::element::component(Long::props().value(Mut(value)).on(Mut(on)))
    });
    let (x, y) = (6.0, 7.0);
    let touch = false;
    h.send(Event::Move { id: 0, x, y, touch });
    assert!(on.get().is_some());
    h.send(Event::Wheel {
        x,
        y,
        dx: 0.0,
        dy: 30.0,
    });
    h.wait(300.0);
    assert_eq!(on.get(), None);
}

/// The signal is the app's, which may let go of it before the field.
#[test]
fn a_word_nobody_keeps_any_more_breaks_nothing() {
    let (value, scope) = (Signal::new(Str::from("word")), Scope::new());
    let on = scope.run(|| Signal::new(None::<Word>));
    let mut h = Harness::new(Window::default(), move |_| {
        oi_ui::element::component(Pointed::props().value(Mut(value)).on(Mut(on)))
    });
    h.send(Event::Move {
        id: 0,
        x: 6.0,
        y: 7.0,
        touch: false,
    });
    assert!(on.get().is_some());
    scope.dispose();
    value.set("words".into());
    h.wait(20.0);
    assert!(h.find("Something went wrong").is_none() && h.find("Code").is_some());
}

ui! {
    /// Takes the arrow that goes up, and nothing else.
    Written(mut value: Str, mut selection: (usize, usize), mut writing: Option<Word>, swap: Str) =
        <v
            pad=5
            onKey={|k| {
                if &*k.key == "ArrowUp" {
                    k.take()
                }
                if &*k.key == "F2" {
                    rewrite(swap, 1)
                }
            }}
        >
            <textarea mut value mut selection mut writing label="Code" style=code nowrap w=60 h=20 />
            <v role=button label="Elsewhere" w=5 h=5 onClick={|| {}} />
        </>
}
type Writing = (Harness, Signal<Str>, Signal<(usize, usize)>, Signal<Option<Word>>);
fn written(text: &str, swap: &str) -> Writing {
    let (value, sel) = (Signal::new(Str::from(text)), Signal::new((0, 0)));
    let (on, swap) = (Signal::new(None::<Word>), Str::from(swap));
    let h = Harness::new(Window::default(), move |_| {
        oi_ui::element::component(
            Written::props()
                .value(Mut(value))
                .selection(Mut(sel))
                .writing(Mut(on))
                .swap(swap),
        )
    });
    (h, value, sel, on)
}

#[test]
fn a_field_knows_the_word_that_is_being_written() {
    let (mut h, value, sel, on) = written("", "");
    let word = || on.get().map(|w| value.get()[w.from..w.to].to_string());
    assert_eq!(word(), None, "nobody is writing");
    h.click("Code");
    assert_eq!(word().as_deref(), Some(""));
    h.text("a größe");
    assert_eq!(word().as_deref(), Some("größe"));
    let (w, caret) = (on.get().expect("there's a word"), h.stage.caret().expect("and a caret"));
    // Both are where the field says, which is 5 from the corner.
    assert!((w.x.0 + w.w.0 + 5.0 - caret.x).abs() < 0.01 && (w.y.0 + 5.0 - caret.y).abs() < 0.01);
    assert!(
        (w.w.0 / 5.0 - w.x.0 / 2.0).abs() < 0.01,
        "each letter is as wide as any other"
    );
    h.text(".");
    assert_eq!(word().as_deref(), Some(""));
    h.key("ArrowLeft");
    h.key("ArrowLeft");
    assert_eq!(word().as_deref(), Some("größ"), "only as far as the caret");
    sel.set((0, 3));
    h.wait(20.0);
    assert_eq!(word(), None, "something is selected");
    sel.set((1, 1));
    h.wait(20.0);
    assert_eq!(word().as_deref(), Some("a"));
    h.click("Elsewhere");
    assert_eq!(word(), None);
}

/// Hosts that move the caret by themselves ask first.
#[test]
fn an_offered_key_does_nothing_unless_something_takes_it() {
    let (mut h, _, sel, _) = written("one\ntwo\nsix", "");
    h.click("Code");
    sel.set((5, 5));
    let mut offer = |key: &str| {
        h.send(Event::Offer {
            key: key.into(),
            shift: false,
            word: false,
        });
        h.stage.took()
    };
    assert!(offer("ArrowUp"));
    assert!(!offer("ArrowDown"));
    assert_eq!(sel.get(), (5, 5), "that's left to the host");
}

#[test]
fn undoing_a_rewrite_goes_back_to_where_it_was() {
    // The caret is asked to be at 1, which isn't always there.
    for (was, new, caret, undone) in [
        ("let größe = 1;", "let grüße = 1;", 1, 8),
        ("aaaa", "aa", 1, 4),
        ("ab", "", 0, 2),
        ("ab", "ü", 0, 2),
    ] {
        let (mut h, value, sel, _) = written(was, new);
        h.click("Code");
        sel.set((0, 0));
        h.key("F2");
        assert_eq!(&*value.get(), new);
        assert_eq!(sel.get(), (caret, caret));
        h.key("Ctrl+z");
        assert_eq!((&*value.get(), sel.get()), (was, (undone, undone)));
        h.key("Ctrl+Shift+z");
        assert_eq!(&*value.get(), new);
    }
}

#[test]
fn backspace_goes_as_far_as_it_is_told_to() {
    let (mut h, value, ..) = code("");
    h.text("one\n    two three");
    h.key("Ctrl+Backspace");
    assert_eq!(*value.peek(), "one\n    two ");
    h.key("Ctrl+Shift+Backspace");
    assert_eq!(*value.peek(), "one\n");
    h.key("Ctrl+Shift+Backspace");
    assert_eq!(
        *value.peek(),
        "one",
        "there's no more on that line, so it joins the one before"
    );
    h.key("Shift+ArrowLeft");
    h.key("Ctrl+Shift+Backspace");
    assert_eq!(*value.peek(), "on", "what's selected is all that goes");
}
