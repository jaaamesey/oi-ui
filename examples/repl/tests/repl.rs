#![cfg(feature = "headless")]
#![expect(clippy::unwrap_used, reason = "a test that stops is one that fails")]
use oi_ui::{headless::Harness, prelude::*, stage::Event};

fn open(w: f32, h: f32, route: &str) -> Harness {
    Harness::new(
        Window {
            w,
            h,
            route: route.into(),
            ..Default::default()
        },
        |window| oi_ui::element::component(repl::App::props().window(Mut(window))),
    )
}
fn code(h: &Harness) -> Str {
    h.get("Code editor").value.unwrap()
}

#[test]
fn links_carry_code_there_and_back() {
    for text in ["", "a", "fn main() {}\n", repl::EXAMPLES[1].1, "日本語 🎉"] {
        assert_eq!(
            repl::share::read(repl::share::write(text.into())).as_deref(),
            Some(text)
        )
    }
    assert_eq!(
        &*repl::updated("use oi_ui::prelude::*;\noi".into()),
        "use oi_ui_kit::prelude::*;\noi",
        "from before the kit was a crate"
    );
    for bad in ["", "code=", "code=!!!!", "code=AAAA", "/active", "code=é"] {
        let _ = repl::share::read(bad.into());
    }
    let bomb = repl::share::write("a".repeat(2 << 20).into());
    assert_eq!(repl::share::read(bomb), None, "a short link can't unpack to megabytes");
}

#[test]
fn a_link_opens_in_its_own_tab_and_edits_to_it_stay() {
    let route = repl::share::write("hello".into());
    let mut h = open(300.0, 200.0, &route);
    assert_eq!(&*code(&h), "hello");
    assert_eq!(h.get("Radio:Shared").checked, Some(true));
    h.click("Code editor");
    h.key("Ctrl+End");
    h.text("!");
    assert_eq!(&*code(&h), "hello!");
    let mut h = open(300.0, 200.0, &route);
    assert_eq!(&*code(&h), "hello!", "opening the same link again is a reload");
    h.click("Todos");
    assert_eq!(&*code(&h), repl::EXAMPLES[1].1);
    h.click("Shared");
    assert_eq!(&*code(&h), "hello!");
}

#[test]
fn edits_stay_with_their_tab_until_undone() {
    let mut h = open(300.0, 200.0, "");
    h.click("Code editor");
    h.key("Ctrl+a");
    h.text("mine");
    h.click("Motion");
    h.click("Counter");
    assert_eq!(&*code(&h), "mine");
    h.click("Reset");
    assert_eq!(&*code(&h), repl::EXAMPLES[0].1);
    assert!(h.find("Reset").is_none());
}

#[test]
fn sharing_copies_a_link_to_what_is_there() {
    let mut h = open(300.0, 200.0, "");
    h.click("Copy link");
    let link = h.clipboard.clone().unwrap();
    assert_eq!(
        repl::share::read(link.split_once('#').unwrap().1.into()).as_deref(),
        Some(repl::EXAMPLES[0].1)
    );
    assert!(h.find("Link copied").is_some());
    assert_eq!(h.get("Radio:Counter").checked, Some(true), "it stays where it is");
}

#[test]
fn problems_lead_to_where_they_are() {
    let mut h = open(97.5, 195.0, "");
    h.stage.window.update(|w| w.touch = true);
    h.tap("Code editor");
    h.key("Ctrl+a");
    h.text("ui! {\n    App() = (\n");
    h.tap("Run");
    assert_eq!(
        h.get("Radio:Code").checked,
        Some(true),
        "back to the code, which is what needs work"
    );
    h.tap("Line 2");
    assert_eq!(h.get("Code editor").selection, (18, 18));
    h.tap("Button:)");
    assert_eq!(
        &*code(&h),
        "ui! {\n    App() = )(\n",
        "a key on the screen types where the caret is"
    );
}

#[test]
fn a_phone_has_room_for_one_side_at_a_time() {
    let mut h = open(97.5, 195.0, "");
    assert!(h.find("Code editor").is_some() && h.stage.foreign().is_empty());
    h.tap("Radio:Preview");
    assert!(h.find("Code editor").is_none() && h.stage.foreign()[0].name == *"preview");
    h.resize(300.0, 195.0);
    assert!(h.find("Code editor").is_some() && !h.stage.foreign().is_empty());
}

#[test]
fn saving_tidies_and_runs() {
    let mut h = open(97.5, 195.0, "");
    h.click("Code editor");
    h.key("Ctrl+a");
    h.text("ui!{\nA()=\n<v   pad = 2>\n\"b\"\n</>\n}");
    h.key("ArrowLeft");
    h.key("ArrowLeft");
    let messy = code(&h);
    h.key("Ctrl+s");
    let neat = "ui! {\n    A() =\n        <v pad=2>\n            \"b\"\n        </>\n}\n";
    assert_eq!(&*code(&h), neat);
    assert_eq!(
        h.get("Code editor").selection.1,
        neat.len() - 3,
        "the caret stays by what it was by"
    );
    assert_eq!(h.get("Radio:Code").checked, Some(true), "it stays with the code");
    h.key("Ctrl+z");
    assert_eq!(code(&h), messy, "one step takes it back");
    h.key("Ctrl+a");
    h.text("ui! {\nA() = (");
    h.key("Ctrl+s");
    assert_eq!(&*code(&h), "ui! {\nA() = (", "what doesn't add up is left alone");
    assert!(h.find("Line 2").is_some(), "and says why: {}", h.command("see"));
}

#[test]
fn tidy_code_stays_as_it_is() {
    let tidy = |s: &str| repl::tidy::tidy(s, 0).map(|t| t.0);
    let own = [
        include_str!("../src/lib.rs"),
        include_str!("../src/tidy.rs"),
        include_str!("../src/rust.rs"),
        include_str!("../../todomvc/src/lib.rs"),
        include_str!("../../gallery/src/lib.rs"),
        include_str!("../../../crates/oi-ui-kit/src/fields.rs"),
        include_str!("../../../crates/oi-ui-kit/src/overlays.rs"),
    ];
    for s in own {
        let once = tidy(s).expect("brackets match");
        assert_eq!(tidy(&once).unwrap(), once, "tidying twice changes nothing more")
    }
    for (name, s) in repl::EXAMPLES {
        assert_eq!(tidy(s).as_deref(), Some(s), "{name}");
        let flat = s.lines().map(|l| l.trim_start()).collect::<Vec<_>>().join("\n");
        assert_eq!(
            tidy(&flat).as_deref(),
            Some(s.trim_end()).map(|s| [s, "\n"].concat()).as_deref(),
            "{name}, from no indents at all"
        );
    }
}

#[test]
fn tidying_knows_rust() {
    for (from, to) in [
        (
            "fn  a( x:u32 ,y : &str )->u32{\nlet b=x+1 ;\n\n\n\nb\n}",
            "fn a( x: u32, y: &str ) -> u32 {\n    let b = x+1;\n\n    b\n}\n",
        ),
        ("let a = b\n.c()\n.d();\ne", "let a = b\n    .c()\n    .d();\ne\n"),
        ("let a = b\n&& c\n&& d;", "let a = b\n    && c\n    && d;\n"),
        (
            "let s = r#\"a  \"  {\"#;\nlet t=\"x\n  y\";",
            "let s = r#\"a  \"  {\"#;\nlet t = \"x\n  y\";\n",
        ),
        (
            "a <= b; a >= b; a..=b; a += 1; a<b; x::<Y>()",
            "a <= b; a >= b; a..=b; a += 1; a<b; x::<Y>()\n",
        ),
        (
            "match a {\nB=>c,\n_ => d // e  f\n}",
            "match a {\n    B => c,\n    _ => d // e  f\n}\n",
        ),
        (
            "ui! {\nA(n: u32) =\nif n < 3 && n > 1 { <v/> }\n/// B's.\nB() = <v />\n}",
            "ui! {\n    A(n: u32) =\n        if n < 3 && n > 1 { <v /> }\n    /// B's.\n    B() = <v />\n}\n",
        ),
        (
            "ui! {\nenum A {\nB,\n}\npub struct C(i32);\nD() =\n<v />\nstruct E;\n}",
            "ui! {\n    enum A {\n        B,\n    }\n    pub struct C(i32);\n    D() =\n        <v />\n    struct E;\n}\n",
        ),
        ("", ""),
    ] {
        assert_eq!(repl::tidy::tidy(from, 0).map(|t| t.0).as_deref(), Some(to))
    }
    for bad in ["(", ")", "(]", "ui! { A() = <v> }", "ui! { A() = </> }"] {
        assert_eq!(repl::tidy::tidy(bad, 0), None, "{bad}")
    }
}

/// The same files the REPL offers, built the ordinary way.
mod examples {
    macro_rules! all { ($($name:ident $title:literal $shows:literal),*) => {
        $(mod $name { include!(concat!("../src/examples/", stringify!($name), ".rs")); })*
        #[test]
        fn every_example_runs() {
            std::fs::create_dir_all("../../shots").unwrap();
            assert_eq!([$($title),*].as_slice(), repl::EXAMPLES.map(|e| e.0));
            $(
                let mut h = oi_ui::headless::Harness::new(oi_ui::prelude::Window { w: 125.0, h: 175.0, ..Default::default() }, |_| oi_ui::element::component($name::App::props()));
                assert!(h.find($shows).is_some(), "{}: {}", $title, h.command("see"));
                h.shot(concat!("../../shots/example-", stringify!($name), ".png"));
                assert!(oi_ui::reactive::warnings().is_empty(), "{:?}", oi_ui::reactive::warnings());
            )*
        }
    } }
    all!(counter "Counter" "Double", todos "Todos" "Buy milk", functions "Functions" "10% makes $30.80", orders "Orders" "3 s left", layout "Layout" "Mon", motion "Motion" "Animate", words "Words" "Longest", deferred "Deferred" "Expensive layout");
}

#[test]
fn the_middle_can_be_moved() {
    let mut h = open(300.0, 200.0, "");
    let r = h.get("Resize the code").rect;
    assert!((r.x + r.w / 2.0 - 150.0).abs() < 0.25);
    let (x, y) = (r.x + r.w / 2.0, 100.0);
    let to = |h: &mut Harness, by: f32| {
        h.send(oi_ui::stage::Event::Down {
            id: 0,
            x,
            y,
            touch: false,
            shift: false,
        });
        for i in 1..=10 {
            h.wait(16.0);
            h.send(oi_ui::stage::Event::Move {
                id: 0,
                x: x + by * i as f32 / 10.0,
                y,
                touch: false,
            })
        }
        h.send(oi_ui::stage::Event::Up {
            id: 0,
            x: x + by,
            y,
            touch: false,
        });
        h.wait(300.0);
    };
    to(&mut h, 50.0);
    let now = h.get("Resize the code").rect;
    assert!((now.x - r.x - 50.0).abs() < 0.25, "{} from {}", now.x, r.x);
    assert!(h.get("Code editor").rect.right() < now.x + 0.125);
    let h = open(300.0, 200.0, "");
    assert!((h.get("Resize the code").rect.x - now.x).abs() < 0.25, "it's kept");
}

/// Without running anything: what's wrong, as soon as nobody types any more, and what a name is, once a mouse stays on it.
#[test]
fn it_says_whats_what_while_typing() {
    let mut h = open(300.0, 200.0, "");
    h.click("Code editor");
    h.key("Ctrl+a");
    h.text("many := 3\n(");
    h.wait(200.0);
    assert!(h.find("Line 2").is_none(), "someone may still be typing");
    h.wait(400.0);
    assert!(h.find("Line 2").is_some(), "{}", h.command("see"));
    h.text(")");
    assert!(h.find("Line 2").is_none(), "it's about what isn't there any more");
    h.wait(600.0);
    assert!(h.find("Line 2").is_none());

    let r = h.get("Code editor").rect;
    let on = Event::Move {
        id: 0,
        x: r.x + 3.0,
        y: r.y + 2.0,
        touch: false,
    };
    h.send(on.clone());
    h.wait(200.0);
    assert!(h.find("Tooltip:many := 3").is_none(), "it's only on the way");
    h.wait(300.0);
    assert!(h.find("Tooltip:many := 3").is_some(), "{}", h.command("see"));
    h.text(" ");
    h.wait(600.0);
    assert!(
        h.find("Tooltip:many").is_none(),
        "what's under the mouse may be something else"
    );
}

/// An editor with this typed in it. A window only knows of names there's a `:=` after.
fn typing(text: &str) -> Harness {
    let mut h = open(300.0, 200.0, "");
    h.click("Code editor");
    h.key("Ctrl+a");
    for c in text.chars() {
        if c == '\n' {
            h.key("Enter")
        } else {
            h.text(&c.to_string())
        }
    }
    h
}
fn offered(h: &Harness) -> bool {
    h.find("Suggestions").is_some()
}

#[test]
fn a_suggestion_is_picked_by_keys_and_undone_in_one_go() {
    let mut h = typing("count := 0\ncounted := 1\nco");
    assert!(offered(&h));
    assert!(h.find("MenuItem:count").is_some() && h.find("MenuItem:counted").is_some());
    h.key("ArrowDown");
    h.key("Enter");
    assert_eq!(&*code(&h), "count := 0\ncounted := 1\ncounted");
    assert!(!offered(&h), "it's picked");
    h.text("!");
    assert_eq!(
        &*code(&h),
        "count := 0\ncounted := 1\ncounted!",
        "the caret is after it"
    );
    h.key("Ctrl+z");
    h.key("Ctrl+z");
    assert_eq!(&*code(&h), "count := 0\ncounted := 1\nco");
    h.text("u");
    assert!(offered(&h), "the caret went back to where it was");
    h.key("ArrowUp");
    h.key("Tab");
    assert_eq!(
        &*code(&h),
        "count := 0\ncounted := 1\ncounted",
        "up from the first is the last"
    );
}

#[test]
fn a_suggestion_can_be_pressed() {
    let mut h = typing("größe := 0\ngrö");
    h.click("MenuItem:größe");
    h.text("!");
    assert_eq!(&*code(&h), "größe := 0\ngröße!", "the field has focus still");
}

#[test]
fn suggestions_are_only_there_while_they_are_of_use() {
    let mut h = typing("count := 0\nco");
    h.key("Escape");
    assert!(!offered(&h));
    h.key("Enter");
    assert_eq!(&*code(&h), "count := 0\nco\n", "keys do what they always do then");
    h.text("cx");
    assert!(!offered(&h), "nothing is called that");
    h.key("Backspace");
    h.key("Ctrl+ ");
    assert!(offered(&h), "someone asked");
    h.key("ArrowLeft");
    assert!(!offered(&h), "it's not where they are any more");
    h.key("Ctrl+ ");
    assert!(offered(&h), "with nothing written yet, asking gives all there is");
    h.click("Todos");
    assert!(!offered(&h), "another program");
    let mut h = typing("count := 0\nco");
    h.key("Ctrl+a");
    h.key("Ctrl+ ");
    assert!(!offered(&h), "there's no place to ask about");
    h.key("Enter");
    assert_eq!(&*code(&h), "\n", "what can't be seen takes no keys");
    let mut h = typing("count := 0\nx ");
    h.send(Event::Compose {
        text: "co".into(),
        at: 2,
    });
    h.key("Ctrl+ ");
    assert!(!offered(&h), "an input method is still at it");
    h.send(Event::Compose { text: "".into(), at: 0 });
    h.text("cou");
    assert!(offered(&h));
    let mut h = typing("count := 0\ncount");
    assert!(offered(&h));
    h.click("MenuItem:count");
    assert!(!offered(&h), "nothing to add, so that's that");
    h.key("Ctrl+ ");
    h.key("Enter");
    assert_eq!(&*code(&h), "count := 0\ncount\n", "it was written out already");
}

/// It opens next to the word, and what's chosen is in view however many there are.
#[test]
fn a_long_list_of_suggestions_follows_the_choice() {
    let names: String = (0..30).map(|i| format!("name{i:02} := {i}\n")).collect();
    let mut h = typing(&format!("{names}na"));
    let (caret, menu) = (h.stage.caret().unwrap(), h.get("Suggestions").rect);
    assert!((menu.x - caret.x).abs() < 15.0, "{menu:?} {caret:?}");
    for _ in 0..20 {
        h.key("ArrowDown")
    }
    h.wait(20.0);
    let (row, menu) = (h.get("MenuItem:name20").rect, h.get("Suggestions").rect);
    assert!(
        row.y >= menu.y - 0.5 && row.y + row.h <= menu.y + menu.h + 0.5,
        "{row:?} {menu:?}"
    );
    h.key("Enter");
    assert!(code(&h).ends_with("\nname20"));
}

/// A finger on a suggestion types it like Enter does, and the field goes on having focus.
#[test]
fn a_suggestion_can_be_tapped() {
    let mut h = typing("count := 0\nco");
    h.tap("MenuItem:count");
    assert_eq!(&*code(&h), "count := 0\ncount");
    assert!(h.get("Code editor").focused);
}

/// What runs next to the code is a page of its own, which nothing can be drawn over.
#[test]
fn what_opens_next_to_a_word_stays_in_the_editor() {
    let far = " ".repeat(40);
    let mut h = typing(&format!("count := 0\n{far}co"));
    let (field, menu) = (h.get("Code editor").rect, h.get("Suggestions").rect);
    assert!(
        menu.x >= field.x - 0.1 && menu.right() <= field.right() + 0.1,
        "{menu:?} {field:?}"
    );
    h.key("Tab");
    assert_eq!(&*code(&h), format!("count := 0\n{far}count"));
}
