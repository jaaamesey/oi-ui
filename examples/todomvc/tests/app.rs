//! TodoMVC, used the way a person would, without a window.
#![cfg(feature = "headless")]
use oi_ui::{element::Role, headless::Harness, reactive::{warnings, watch_repeats}, semantics::semantics, storage, window::Window};

fn open(w: f32, saved: &str) -> Harness {
    storage::save("todos", saved);
    Harness::new(Window { w, h: 700.0, ..Default::default() }, |window| oi_ui::element::component(todomvc::App::props().window(window)))
}
fn rows(h: &Harness) -> Vec<String> { semantics(&h.stage).into_iter().filter(|n| n.role == Role::Checkbox).map(|n| n.label.to_string()).collect() }
fn says(h: &Harness, text: &str) -> bool { semantics(&h.stage).iter().any(|n| *n.label == *text) }

#[test]
fn adding_trims_and_ignores_blanks() {
    let mut h = open(800.0, "");
    assert!(!says(&h, "All"), "an empty list shows no footer");
    for t in ["  Buy milk ", "   ", "Ring Åsa"] { h.text(t); h.key("Enter"); if t.trim().is_empty() { h.key("Ctrl+a"); h.key("Backspace") } }
    assert_eq!(rows(&h), ["Buy milk", "Ring Åsa"]);
    assert!(says(&h, "2 items left"));
    assert_eq!(storage::load("todos").as_deref(), Some("-Buy milk\n-Ring Åsa"));
}

#[test]
fn toggling_filtering_and_clearing() {
    let mut h = open(800.0, "-a\nxb\n-c");
    h.click("Button:Completed");
    assert_eq!((rows(&h), &*h.stage.window.peek().route), (vec!["b".into()], "/completed"));
    h.click("Checkbox:b");
    assert!(rows(&h).is_empty() && says(&h, "Nothing completed yet"));
    h.click("Button:All");
    h.click("Mark all as complete");
    assert!(says(&h, "0 items left"));
    h.click("Mark all as complete");
    assert!(says(&h, "3 items left"));
    h.click("Checkbox:a");
    assert!(says(&h, "2 items left"));
    h.click("Clear completed");
    assert_eq!(rows(&h), ["b", "c"]);
    h.click("Delete b");
    assert!(says(&h, "1 item left"));
}

#[test]
fn editing_commits_cancels_and_deletes() {
    let mut h = open(800.0, "-a\n-b");
    let edit = |h: &mut Harness, row: &str, to: &str, end: &str| { h.double_click(&format!("Text:{row}")); h.key("Ctrl+a"); if to.is_empty() { h.key("Backspace") } else { h.text(to) } h.key(end) };
    edit(&mut h, "a", "  apple ", "Enter");
    edit(&mut h, "b", "banana", "Escape");
    assert_eq!(rows(&h), ["apple", "b"]);
    h.double_click("Text:b");
    h.text("lueberry");
    h.click("What needs to be done?");
    assert_eq!(rows(&h), ["apple", "blueberry"], "leaving the field keeps the edit");
    edit(&mut h, "apple", "", "Enter");
    assert_eq!(rows(&h), ["blueberry"]);
}

#[test]
fn a_row_scrolled_away_keeps_its_place_and_state() {
    let mut h = open(800.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    h.click("Checkbox:1");
    h.swipe(400.0, 600.0, -400.0);
    h.wait(3000.0);
    assert!(h.get("Checkbox:1").rect.y < 0.0);
    assert_eq!(h.get("Checkbox:1").checked, Some(true));
}

/// A finger landing on a moving list holds it exactly there, however unsteady the finger, and presses nothing.
#[test]
fn a_finger_stops_a_moving_list_dead() {
    use oi_ui::stage::Event::*;
    let mut h = open(400.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &oi_ui::headless::Harness| h.get("todos").rect.y;
    // Once in the middle, and once while bouncing off the top edge.
    for (by, ms) in [(-400.0, 200.0), (500.0, 60.0)] {
        h.send(Wheel { x: 200.0, y: 300.0, dy: -1e6 });
        h.swipe(200.0, 300.0, by);
        h.wait(ms);
        let at = top(&h);
        h.send(Down { id: 1, x: 40.0, y: 300.0, touch: true, shift: false });
        assert_eq!(top(&h), at, "landing moved it");
        for (dy, ms) in [(3.0, 1.0), (6.0, 1.0), (4.0, 120.0)] { h.now += ms; h.send(Move { id: 1, x: 40.0, y: 300.0 + dy, touch: true }) }
        h.wait(200.0);
        assert_eq!(top(&h), at, "it crept while held");
        if by < 0.0 {
            h.send(Up { id: 1, x: 40.0, y: 304.0, touch: true });
            h.wait(500.0);
            assert_eq!(top(&h), at, "letting go moved it");
            assert!(h.get("300 left").rect.y > 0.0, "the tap ticked something");
        } else {
            assert!(at > 48.0, "it wasn't past the edge: {at}");
            h.send(Up { id: 1, x: 40.0, y: 304.0, touch: true });
            h.wait(2000.0);
            assert_eq!(top(&h), 48.0, "it should settle at the edge");
        }
    }
    // One uneven event mustn't throw the list.
    let at = top(&h);
    h.send(Down { id: 1, x: 40.0, y: 300.0, touch: true, shift: false });
    h.now += 1.0;
    h.send(Move { id: 1, x: 40.0, y: 290.0, touch: true });
    h.send(Up { id: 1, x: 40.0, y: 290.0, touch: true });
    h.wait(1000.0);
    assert!((top(&h) - at).abs() <= 10.0, "thrown from {at} to {}", top(&h));
}

/// The scroll bar can be dragged while it shows: straight away with a mouse, after a moment's rest with a finger.
#[test]
fn the_scroll_bar_can_be_dragged() {
    use oi_ui::stage::Event::*;
    let mut h = open(400.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &oi_ui::headless::Harness| h.get("todos").rect.y;
    let height = h.stage.window.peek().h;
    for (touch, rest) in [(false, 0.0), (true, 200.0)] {
        h.send(Wheel { x: 200.0, y: 300.0, dy: 40.0 });
        let at = top(&h);
        h.send(Down { id: 1, x: 394.0, y: 12.0, touch, shift: false });
        h.wait(rest);
        assert_eq!(top(&h), at);
        h.send(Move { id: 1, x: 300.0, y: 12.0 + height / 2.0, touch });
        assert!(top(&h) < -5000.0, "halfway down the bar is halfway down the list, not {}", top(&h));
        h.wait(2000.0);
        h.send(Move { id: 1, x: 300.0, y: 5000.0, touch });
        assert!(h.get("300 left").rect.y < height, "the end of the bar is the end of the list");
        h.send(Up { id: 1, x: 300.0, y: 5000.0, touch });
        h.send(Wheel { x: 200.0, y: 300.0, dy: -1e6 });
    }
    // Letting go of the bar mid-flick keeps the list going for a while. With a mouse it stays put.
    for (touch, rest) in [(true, 200.0), (false, 0.0)] {
        h.send(Wheel { x: 200.0, y: 300.0, dy: 40.0 });
        h.send(Down { id: 1, x: 394.0, y: 12.0, touch, shift: false });
        h.wait(rest);
        for i in 1..=6 { h.wait(16.0); h.send(Move { id: 1, x: 394.0, y: 12.0 + i as f32 * 10.0, touch }) }
        h.send(Up { id: 1, x: 394.0, y: 72.0, touch });
        let at = top(&h);
        h.wait(1500.0);
        // The glide a finger at that speed (10px every 16ms) gets anywhere: speed / -ln(0.998).
        if touch { assert!((at - top(&h) - 312.0).abs() < 25.0, "{}", at - top(&h)) } else { assert_eq!(top(&h), at) }
        h.send(Wheel { x: 200.0, y: 300.0, dy: -1e6 });
    }
    // A finger that moves straight away scrolls the usual way.
    h.send(Wheel { x: 200.0, y: 300.0, dy: 40.0 });
    let at = top(&h);
    h.swipe(394.0, 60.0, -50.0);
    assert!(top(&h) < at && top(&h) > at - 200.0);
}

/// The promise the layout rests on, held to a whole app: whatever happens, no value is worked out twice for one frame.
#[test]
fn nothing_is_solved_twice_in_a_frame() {
    let mut h = open(900.0, &(0..40).map(|i| format!("{}todo {i} with enough words to wrap when the window gets narrow", if i % 2 == 0 { 'x' } else { '-' })).collect::<Vec<_>>().join("\n"));
    watch_repeats();
    for w in [900.0, 640.0, 520.0, 470.0, 380.0, 320.0, 700.0] { h.resize(w, 700.0); assert!(watch_repeats().0 <= 1, "at {w}") }
    h.click("Mark all as complete");
    watch_repeats();
    for _ in 0..20 { h.wait(16.0); let r = watch_repeats(); assert!(r.0 <= 1, "{r:?}") }
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn a_double_tap_edits_and_a_keyboard_opening_does_not_cover_it() {
    let mut h = open(390.0, &(0..9).map(|i| format!("-todo {i}")).collect::<Vec<_>>().join("\n"));
    h.stage.window.update(|w| w.touch = true);
    for _ in 0..2 { h.tap("Text:todo 8"); }
    let edit = h.get("Edit todo");
    assert!(edit.focused);
    h.resize(390.0, 400.0);
    let r = h.get("Edit todo").rect;
    assert!(r.y >= 0.0 && r.bottom() <= 400.0, "{r:?}");
    h.text("!");
    h.key("Enter");
    assert!(rows(&h).contains(&"todo 8!".to_string()));
}

#[test]
#[should_panic(expected = "could be any of these")]
fn a_name_shared_by_several_things_is_refused() { open(800.0, "-a").click("a") }

/// Fingers on a trackpad stretch the list past its edges and hold it there. Letting go brings it back, as
/// fast as macOS does. A mouse wheel stops at the edges.
#[test]
fn a_trackpad_stretches_past_the_edges() {
    use oi_ui::{headless::Harness, stage::Event::*};
    let mut h = open(400.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &Harness| h.get("todos").rect.y;
    let rest = top(&h);
    let (x, y) = (200.0, 300.0);
    let push = |h: &mut Harness, dy: f32, coasting: bool| { h.wait(16.0); h.send(Pad { x, y, dy, coasting }) };
    for _ in 0..5 { h.wait(16.0); h.send(Wheel { x, y, dy: -20.0 }) }
    assert_eq!(top(&h), rest);

    for _ in 0..10 { push(&mut h, -20.0, false) }
    let held = top(&h) - rest;
    assert!((70.0..110.0).contains(&held), "like a finger on glass: {held}");
    h.wait(2000.0);
    assert_eq!(top(&h) - rest, held, "it stays for as long as the fingers do");
    h.send(PadUp { glide: false });
    h.wait(96.0);
    let left = (top(&h) - rest) / held;
    assert!((0.25..0.38).contains(&left), "macOS has e^(-12.5 * 0.096) = 0.30 left, not {left}");
    h.wait(500.0);
    assert_eq!(top(&h), rest);

    // Coasting into the edge bounces once, and what's left of it changes nothing.
    h.send(Wheel { x, y, dy: 200.0 });
    let (mut most, mut back) = (0.0f32, 0);
    for i in 0..60 { push(&mut h, -60.0 * 0.95f32.powi(i), true); most = most.max(top(&h) - rest); if back == 0 && most > 0.0 && top(&h) == rest { back = i } }
    assert!((5.0..60.0).contains(&most), "a bit: {most}");
    assert!((10..45).contains(&back) && top(&h) == rest, "back after {back}");

    // Turning round mid-stretch scrolls again.
    for _ in 0..4 { push(&mut h, -20.0, false) }
    assert!(top(&h) > rest);
    for _ in 0..12 { push(&mut h, 20.0, false) }
    assert!(top(&h) < rest - 60.0);
    h.send(PadUp { glide: false });
    let last = |h: &Harness| h.get("300 left").rect.y;
    h.send(Wheel { x, y, dy: 1e6 });
    let end = last(&h);
    for _ in 0..10 { push(&mut h, 20.0, false) }
    assert!(last(&h) < end - 10.0);
    h.send(PadUp { glide: false });
    h.wait(700.0);
    assert_eq!(last(&h), end);
}

/// Scroll bars are there whenever a mouse or trackpad is, and only while scrolling when it's fingers.
#[test]
fn scroll_bars_stay_for_pointers() {
    use oi_ui::stage::Event::*;
    let mut h = open(400.0, &(0..100).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let bar = |h: &mut oi_ui::headless::Harness| { h.wait(1500.0); let (w, _, p) = h.pixels(); (0..200).any(|y| { let i = ((y * w + w - 6) * 4) as usize; p[i].abs_diff(p[((y * w + w - 14) * 4) as usize]) > 30 }) };
    assert!(bar(&mut h));
    h.send(Down { id: 1, x: 5.0, y: 300.0, touch: true, shift: false });
    h.send(Up { id: 1, x: 5.0, y: 300.0, touch: true });
    assert!(!bar(&mut h));
    h.send(Move { id: 0, x: 5.0, y: 300.0, touch: false });
    assert!(bar(&mut h));
}
