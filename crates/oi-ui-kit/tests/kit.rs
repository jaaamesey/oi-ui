//! What each component does with a mouse, a finger, keys and a screen reader.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, semantics::semantics, stage::Event};
use oi_ui_kit::prelude::*;
use std::{cell::RefCell, rc::Rc};

ui! {
    Buttons(mut n: i32) =
        <v pad=4 align=start gap=2>
            <btn look=outline onClick={|| n += 1}>"More"</>
            <btn look={if n > 0 { danger } else { soft }} disabled onClick={|| n += 10}>"No"</>
        </>
    Switches(mut on: bool, mut n: i32) =
        <v pad=10 align=start>
            <switch value={mut on} label="Wi-Fi" onChange={|| n += 1} />
        </>
    Slides(mut v: f32) =
        <v pad=10 w=100 scroll h=80>
            <slider value={mut v} label="Volume" step=5 />
            <v h=200 />
        </>
    Picks(mut v: Str) =
        <v pad=4 gap=4>
            <segments names={["Day", "Week", "Month"]} value={mut v} label="Span" />
            <radios options={["Day", "Week"]} value={mut v} />
            <chip label="Weekend" on=false />
        </>
    Fields(mut v: Str) =
        <v pad=4 gap=4>
            <field value={mut v} label="Name" error={if v.len() > 3 { "Too long" } else { "" }} onEnter={|| v = ""} />
            <select options={["One", "Two", "Three"]} value={mut v} label="Number" />
        </>
    Dialogs(mut open: bool) =
        <v h=fill>
            <btn onClick={|| open = true}>"Delete"</>
            <dialog open={mut open} title="Sure?">
                <btn onClick={|| open = false}>"Yes"</>
            </>
        </>
    Toasts(mut open: bool, mut n: i32) =
        <v h=fill>
            <btn onClick={|| n += 1}>"Under"</>
            <toast open={mut open} text="Saved" ms=1000>
                <btn look=plain onClick={|| n += 10}>"Undo"</>
            </>
        </>
    Span3(mut v: Str) = <v pad=4><segments names={["Day", "Week", "Month"]} value={mut v} label="Span" /></>
    Tips() =
        <v pad=20 align=start>
            <tip text="Keeps it"><btn>"Save"</></>
        </>
    Shown(v: f32, mut open: bool) =
        <v pad=4 gap=4>
            <progress value={v} />
            <dial value={v} label="Round" />
            <spinner />
            <expand title="More" open={mut open}>
                <text>"Hidden until then"</>
            </>
            <v h=2 role=list label="end" />
        </>
}

/// An app with one signal to look at.
fn with<T: Clone + PartialEq + 'static>(first: T, app: impl FnOnce(Signal<T>) + 'static) -> (Harness, Signal<T>) {
    let out = Rc::new(RefCell::new(None));
    let give = out.clone();
    let h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| {
            let s = Signal::new(first);
            *give.borrow_mut() = Some(s);
            app(s)
        },
    );
    let s = out.borrow().unwrap();
    (h, s)
}
macro_rules! app {
    ($first:expr, mut $c:ident.$prop:ident $(.$more:ident($v:expr))*) => {
        with($first, |s| oi_ui::__component($c::props().$prop(Mut(s))$(.$more($v))*))
    };
    ($first:expr, $c:ident.$prop:ident $(.$more:ident($v:expr))*) => {
        with($first, |s| oi_ui::__component($c::props().$prop(s)$(.$more($v))*))
    };
}
fn drag(h: &mut Harness, from: (f32, f32), dx: f32, touch: bool) {
    h.send(Event::Down {
        id: 1,
        x: from.0,
        y: from.1,
        touch,
        shift: false,
    });
    // Slowly, and stopping before it lets go, so that only where it is counts.
    for i in 1..=10 {
        h.wait(32.0);
        h.send(Event::Move {
            id: 1,
            x: from.0 + dx * i as f32 / 10.0,
            y: from.1,
            touch,
        })
    }
    h.wait(200.0);
    h.send(Event::Up {
        id: 1,
        x: from.0 + dx,
        y: from.1,
        touch,
    });
    h.wait(800.0);
}
fn focused(h: &Harness) -> Str {
    semantics(&h.stage)
        .into_iter()
        .find(|n| n.focused)
        .map_or("".into(), |n| n.label)
}

#[test]
fn buttons_press_unless_disabled() {
    let (mut h, n) = app!(0, mut Buttons.n);
    h.click("More");
    h.tap("More");
    h.click("No");
    assert_eq!(*n.peek(), 2);
}

#[test]
fn a_switch_taps_drags_and_flicks() {
    let n = Rc::new(RefCell::new(None));
    let give = n.clone();
    let (mut h, on) = with(false, move |s| {
        let n = Signal::new(0);
        *give.borrow_mut() = Some(n);
        oi_ui::__component(Switches::props().on(Mut(s)).n(Mut(n)))
    });
    let n = n.borrow().unwrap();
    let state = |h: &Harness| (*on.peek(), *n.peek(), h.get("Switch:Wi-Fi").checked);
    h.tap("Wi-Fi");
    assert_eq!(state(&h), (true, 1, Some(true)));
    let r = h.get("Wi-Fi").rect;
    for touch in [true, false] {
        drag(&mut h, (r.x + 9.0, r.y + 4.0), -7.5, touch);
        assert!(!state(&h).0, "dragged over, by finger {touch}");
        drag(&mut h, (r.x + 4.0, r.y + 4.0), 7.5, touch);
        assert!(state(&h).0);
    }
    assert_eq!(state(&h).1, 5);
    drag(&mut h, (r.x + 9.0, r.y + 4.0), -3.5, true);
    assert_eq!((state(&h).0, state(&h).1), (true, 5), "not far enough, so it goes back");
    h.swipe(r.x + 9.0, r.y + 4.0, -5.0, 0.0);
    assert!(!state(&h).0, "but a flick will do");
    h.key("Tab");
    h.key(" ");
    assert!(state(&h).0);
}

#[test]
fn a_slider_goes_where_its_put() {
    let (mut h, v) = app!(50.0, mut Slides.v);
    assert_eq!(
        h.get("Slider:Volume").range.map(|r| (r.at, r.from, r.to)),
        Some((50.0, 0.0, 100.0))
    );
    let r = h.get("Volume").rect;
    let at = |part: f32| r.x + 2.0 + (r.w - 4.0) * part;
    h.click_at(at(0.21), r.y + 5.0);
    assert_eq!(*v.peek(), 20.0, "in steps");
    drag(&mut h, (at(0.2), r.y + 5.0), at(0.8) - at(0.2), true);
    assert_eq!(*v.peek(), 80.0);
    h.swipe(at(0.5), r.y + 5.0, 1.0, -10.0);
    assert_eq!(*v.peek(), 80.0, "that was scrolling");
    h.key("Tab");
    for (k, to) in [
        ("ArrowRight", 85.0),
        ("ArrowDown", 80.0),
        ("Home", 0.0),
        ("ArrowLeft", 0.0),
        ("PageUp", 25.0),
        ("End", 100.0),
    ] {
        h.key(k);
        assert_eq!(*v.peek(), to, "{k}")
    }
}

#[test]
fn one_of_several() {
    let (mut h, v) = app!(Str::from("Day"), mut Picks.v);
    h.click("Month");
    h.wait(800.0);
    assert_eq!((&**v.peek(), h.get("Month").checked), ("Month", Some(true)));
    h.key("ArrowRight");
    assert_eq!((&**v.peek(), &*focused(&h)), ("Day", "Day"));
    h.key("Tab");
    h.key("ArrowDown");
    assert_eq!(&**v.peek(), "Week");
    h.click("Weekend");
    assert_eq!(h.get("Weekend").checked, Some(true));
}

#[test]
fn fields_and_selects() {
    let (mut h, v) = app!(Str::from(""), mut Fields.v);
    h.key("Tab");
    h.text("Anna");
    assert_eq!(&**v.peek(), "Anna");
    assert!(h.find("Status:Too long").is_some());
    h.key("Enter");
    assert_eq!((&**v.peek(), h.find("Too long")), ("", None));
    // Beside the text, but still in the box.
    h.click("Number");
    h.wait(300.0);
    let list = h.get("Menu:Number").rect;
    assert_eq!(list.w, 100.0 - 8.0, "as wide as what it's for");
    h.click("Two");
    h.wait(500.0);
    assert_eq!((&**v.peek(), h.find("Menu:Number")), ("Two", None));
    assert!(h.get("Number").focused && h.get("Number").expanded == Some(false));
    h.key("Enter");
    h.key("ArrowDown");
    h.key("Escape");
    h.wait(500.0);
    assert_eq!((&**v.peek(), h.find("Menu:Number")), ("Two", None));
}

#[test]
fn a_dialog_closes_every_way() {
    let (mut h, open) = app!(false, mut Dialogs.open);
    for how in 0..3 {
        h.click("Delete");
        h.wait(600.0);
        assert!(*open.peek() && h.find("Dialog:Sure?").is_some() && h.find("Delete").is_none());
        match how {
            0 => h.click("Yes"),
            1 => h.key("Escape"),
            _ => h.click_at(0.75, 0.75),
        }
        assert!(!*open.peek());
        assert!(h.find("Delete").is_some(), "what's behind can be used while it goes");
        h.wait(800.0);
        assert!(h.find("Sure?").is_none());
    }
}

#[test]
fn a_toast_goes_by_itself_and_is_in_nobodys_way() {
    let n = Rc::new(RefCell::new(None));
    let give = n.clone();
    let (mut h, open) = with(false, move |s| {
        let n = Signal::new(0);
        *give.borrow_mut() = Some(n);
        oi_ui::__component(Toasts::props().open(Mut(s)).n(Mut(n)))
    });
    let n = n.borrow().unwrap();
    open.set(true);
    h.wait(500.0);
    assert!(h.find("Status:Saved").is_some());
    h.click("Under");
    h.click("Undo");
    assert_eq!(*n.peek(), 11);
    h.wait(400.0);
    assert!(*open.peek());
    h.wait(1200.0);
    assert!(!*open.peek() && h.find("Saved").is_none());
}

#[test]
fn a_tip_waits_for_a_moment() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::__component(Tips::props()));
    h.hover("Save");
    let dark = |h: &mut Harness| {
        let r = h.get("Save").rect;
        let (w, _, px) = h.pixels();
        let at = (((r.y - 3.5) * 4.0) as usize * w as usize + ((r.x + r.w / 2.0) * 4.0) as usize) * 4;
        px[at]
    };
    let before = dark(&mut h);
    h.wait(300.0);
    assert_eq!(dark(&mut h), before, "not yet");
    h.wait(400.0);
    assert!(dark(&mut h) != before);
    h.send(Event::Leave);
    h.wait(300.0);
    assert!(h.find("Tooltip:").is_none());
}

#[test]
fn what_shows_how_things_are() {
    let (mut h, v) = app!(0.25, Shown.v.open(false));
    assert_eq!(h.get("Progress:Progress").range.map(|r| r.at), Some(0.25));
    v.set(0.5);
    h.wait(600.0);
    assert_eq!(h.get("Round").range.map(|r| r.at), Some(0.5));
    let (shut, end) = (h.find("Hidden until then"), h.get("end").rect.y);
    assert!(shut.is_none());
    h.click("Button:More");
    h.wait(100.0);
    let half = h.get("end").rect.y;
    h.wait(1000.0);
    let whole = h.get("end").rect.y;
    assert!(end < half && half < whole, "{end} {half} {whole}");
}

ui! {
    Themed(square: bool) =
        <v>
            <btn>"Plain"</>
            <provide
                {Radii::default().scaled(if square { 0.0 } else { 1.0 })}
                {Sizes {
                    control: 15.0,
                    ..Sizes::default()
                }}
                {Palette::light().around("#0a7d55")}
                {Type::default().font("mono")}
            >
                <btn>"iiiii"</>
                <h>
                    <text>"lili"</>
                    <text>"mwmw"</>
                    <v w=fill />
                </>
                <btn>"wwwww"</>
                <iconBtn path="M4 4 L9 9" label="Big" />
            </>
        </>
}
#[test]
fn tokens_come_from_whatevers_around() {
    let (mut h, square) = app!(false, Themed.square);
    assert_eq!(
        (h.get("Plain").rect.h, h.get("iiiii").rect.h, h.get("Big").rect.w),
        (9.0, 15.0, 16.0)
    );
    let texts = |h: &Harness| ["lili", "mwmw"].map(|t| h.get(t).rect.w);
    assert_eq!(texts(&h)[0], texts(&h)[1], "in the font whose letters are all as wide");
    let px = |h: &mut Harness, y: f32| {
        let (w, _, px) = h.pixels();
        let at = ((y * 4.0) as usize * w as usize + 1) * 4;
        [px[at], px[at + 1], px[at + 2]]
    };
    let top = h.get("iiiii").rect.y;
    let (corner, face) = (px(&mut h, top + 0.25), px(&mut h, top + 7.5));
    let green = |c: [u8; 3]| c[1] > c[0].saturating_add(30) && c[1] > c[2];
    assert!(!green(corner) && green(face), "round and green: {corner:?} {face:?}");
    square.set(true);
    h.wait(900.0);
    let corner = px(&mut h, top + 0.25);
    assert!(green(corner), "square: {corner:?}");
}

ui! {
    Sheets(mut open: bool, mut n: i32) =
        <v h=fill>
            <btn onClick={|| open = true}>"Open"</>
            <sheet open={mut open} title="Places">
                for i in 0..40 { <btn onClick={|| n += 1}>"Row {i}"</> }
            </>
        </>
    Trips(mut at: usize) =
        <v pad=4 w=80>
            <carousel of=4 at={mut at} label="Trips">
                for i in 0..4 { <slide><card><text>"Trip {i}"</></></> }
            </>
        </>
    TwoTips(mut n: i32) =
        <h pad=20 gap=2 align=start>
            <tip text="Keeps it"><btn onClick={|| n += 1}>"Save"</></>
            <tip text="Drops it"><btn>"Bin"</></>
        </>
    Contexts(mut n: i32) =
        <v h=fill pad=10 align=start>
            <context menu={<menuItem onClick={|| n += 1}>"Copy"</> <menuItem onClick={|| n += 10}>"Paste"</>}>
                <btn onClick={|| n += 100}>"Target"</>
            </>
        </>
    Folding(mut at: Str) =
        <v pad=4>
            <accordion at={mut at}>
                <expand title="One"><text>"First"</></>
                <expand title="Two"><text>"Second"</></>
            </>
        </>
    Months(mut v: f32) =
        <v pad=10 h=80 scroll align=start>
            <knob value={mut v} label="Months" min=1 max=12 step=1>
                <text>"{v}"</>
            </>
            <v h=100 />
        </>
}
fn swipe(h: &mut Harness, x: f32, y: f32, dy: f32, ms: f32) {
    h.send(Event::Down {
        id: 1,
        x,
        y,
        touch: true,
        shift: false,
    });
    let n = (ms / 16.0) as i32;
    for i in 1..=n {
        h.wait(16.0);
        h.send(Event::Move {
            id: 1,
            x,
            y: y + dy * i as f32 / n as f32,
            touch: true,
        })
    }
    h.send(Event::Up {
        id: 1,
        x,
        y: y + dy,
        touch: true,
    });
    h.wait(1200.0);
}

#[test]
fn a_sheet_goes_up_before_its_list_scrolls_and_down_once_that_is_at_its_top() {
    let (mut h, open) = app!(false, mut Sheets.open.n(0));
    h.tap("Open");
    h.wait(1200.0);
    let top = |h: &Harness| h.get("Dialog:Places").rect.y;
    let row = |h: &Harness| h.get("Row 0").rect.y;
    let (low, first) = (top(&h), row(&h));
    assert!((45.0..55.0).contains(&low), "half way up: {low}");
    // Up: the sheet moves, and the list in it stays where it is in there.
    swipe(&mut h, 50.0, 82.5, -30.0, 300.0);
    let high = top(&h);
    assert!(high < 10.0, "all the way up: {high}");
    assert!(((row(&h) - high) - (first - low)).abs() < 2.0);
    // Again: now it's the list.
    swipe(&mut h, 50.0, 82.5, -50.0, 200.0);
    assert!((top(&h) - high).abs() < 0.25);
    assert!(h.find("Row 0").is_none_or(|r| r.rect.y < high), "the list scrolled");
    // A slow pull down gets the list back to its top, and then goes on to the sheet in the same motion.
    for _ in 0..6 {
        swipe(&mut h, 50.0, 25.0, 62.5, 300.0);
        if !*open.peek() || top(&h) > high + 12.5 {
            break;
        }
    }
    assert!(!*open.peek() || top(&h) > high + 12.5, "the sheet came down");
    if *open.peek() {
        swipe(&mut h, 50.0, 60.0, 37.5, 80.0)
    }
    assert!(!*open.peek(), "a flick closes it");
    assert!(h.find("Dialog:Places").is_none());
}

#[test]
fn a_carousel_steps() {
    let (mut h, at) = app!(0usize, mut Trips.at);
    h.click("Next");
    h.wait(900.0);
    assert_eq!(*at.peek(), 1);
    let x = h.get("Trip 1").rect.x;
    h.click("3 of 4");
    h.wait(900.0);
    assert_eq!(*at.peek(), 2);
    assert!((h.get("Trip 2").rect.x - x).abs() < 0.375);
    let y = h.get("Trip 2").rect.y;
    // However hard it's flicked, it goes one further.
    h.send(Event::Down {
        id: 1,
        x: 62.5,
        y,
        touch: true,
        shift: false,
    });
    for i in 1..=5 {
        h.wait(12.0);
        h.send(Event::Move {
            id: 1,
            x: 62.5 - 10.0 * i as f32,
            y,
            touch: true,
        })
    }
    h.send(Event::Up {
        id: 1,
        x: 12.5,
        y,
        touch: true,
    });
    h.wait(1500.0);
    assert_eq!(*at.peek(), 3);
    assert!((h.get("Trip 3").rect.x - x).abs() < 0.375);
}

#[test]
fn tips_wait_the_first_time_and_answer_a_finger() {
    let (mut h, n) = app!(0, mut TwoTips.n);
    let tip = |h: &Harness, t: &str| h.find(t).is_some();
    h.hover("Save");
    h.wait(200.0);
    assert!(!tip(&h, "Keeps it"));
    h.wait(600.0);
    assert!(tip(&h, "Keeps it"));
    h.hover("Bin");
    h.wait(150.0);
    assert!(tip(&h, "Drops it"), "no waiting right after another");
    h.click("Bin");
    h.wait(400.0);
    assert!(!tip(&h, "Drops it"), "pressing puts it away");
    h.send(Event::Leave);
    h.wait(1000.0);
    h.hold("Save");
    assert!(tip(&h, "Keeps it"));
    assert_eq!(*n.peek(), 0, "that wasn't a tap");
    h.wait(2500.0);
    assert!(!tip(&h, "Keeps it"));
    h.tap("Save");
    h.wait(300.0);
    assert!(!tip(&h, "Keeps it"));
    assert_eq!(*n.peek(), 1);
    h.key("Tab");
    h.wait(200.0);
    assert!(
        tip(&h, "Keeps it") || tip(&h, "Drops it"),
        "the keyboard gets them at once"
    );
    h.key("Escape");
    h.wait(300.0);
    assert!(!tip(&h, "Keeps it") && !tip(&h, "Drops it"));
}

#[test]
fn a_context_menu_opens_by_mouse_finger_and_key() {
    let (mut h, n) = app!(0, mut Contexts.n);
    h.menu("Target");
    h.wait(500.0);
    h.click("Copy");
    h.wait(500.0);
    assert_eq!(*n.peek(), 1);
    assert!(h.find("Copy").is_none());
    h.hold("Target");
    h.wait(500.0);
    assert_eq!(*n.peek(), 1, "no click");
    h.tap("Paste");
    h.wait(500.0);
    assert_eq!(*n.peek(), 11);
    // Held, slid onto an item, and lifted there.
    let r = h.get("Target").rect;
    h.send(Event::Down {
        id: 1,
        x: r.x + 2.5,
        y: r.y + 2.5,
        touch: true,
        shift: false,
    });
    h.wait(900.0);
    let to = h.get("Paste").rect;
    for i in 0..5 {
        h.wait(16.0);
        h.send(Event::Move {
            id: 1,
            x: to.x + 2.5,
            y: r.y + 2.5 + (to.y + 2.5 - r.y - 2.5) * (i + 1) as f32 / 5.0,
            touch: true,
        })
    }
    h.send(Event::Up {
        id: 1,
        x: to.x + 2.5,
        y: to.y + 2.5,
        touch: true,
    });
    h.wait(500.0);
    assert_eq!(*n.peek(), 21);
    h.key("Tab");
    h.key("ContextMenu");
    h.wait(500.0);
    assert!(h.find("Copy").is_some());
    h.key("Escape");
    h.wait(500.0);
    assert!(h.find("Copy").is_none());
}

#[test]
fn an_accordion_has_one_open() {
    let (mut h, at) = app!(Str::from("One"), mut Folding.at);
    h.wait(600.0);
    assert!(h.find("First").is_some() && h.find("Second").is_none());
    h.click("Two");
    h.wait(900.0);
    assert_eq!(&**at.peek(), "Two");
    assert!(h.find("First").is_none() && h.find("Second").is_some());
    h.click("Two");
    h.wait(900.0);
    assert_eq!(&**at.peek(), "");
    at.set("One".into());
    h.wait(900.0);
    assert!(h.find("First").is_some());
}

#[test]
fn a_knob_goes_round_and_stops_at_its_ends() {
    let (mut h, v) = app!(3.0f32, mut Months.v);
    let r = h.get("Slider:Months").rect;
    let at = |hours: f32| {
        let a = (hours / 12.0 - 0.25) * core::f32::consts::TAU;
        (
            r.x + r.w / 2.0 + r.w * 0.4 * a.cos(),
            r.y + r.h / 2.0 + r.w * 0.4 * a.sin(),
        )
    };
    let mut round = |from: i32, to: i32, touch: bool| {
        let (x, y) = at(from as f32);
        h.send(Event::Down {
            id: 1,
            x,
            y,
            touch,
            shift: false,
        });
        let n = (to - from).abs() * 4;
        for i in 1..=n {
            h.wait(16.0);
            let (x, y) = at(from as f32 + (to - from) as f32 * i as f32 / n as f32);
            h.send(Event::Move { id: 1, x, y, touch })
        }
        let (x, y) = at(to as f32);
        h.send(Event::Up { id: 1, x, y, touch });
        h.wait(900.0);
        *v.peek()
    };
    assert_eq!(round(3, 7, true), 7.0);
    assert_eq!(round(7, 15, true), 12.0, "past the top it stays at its end");
    assert_eq!(round(12, 5, false), 5.0);
    assert_eq!(round(5, -2, false), 1.0);
    h.key("Tab");
    h.key("ArrowRight");
    assert_eq!(*v.peek(), 2.0);
    // A press goes straight to where it is, whichever way round is shorter.
    let mut press = |from: f32, to: f32, touch: bool| {
        v.set(from);
        h.wait(900.0);
        let (x, y) = at(to);
        h.send(Event::Down {
            id: 1,
            x,
            y,
            touch,
            shift: false,
        });
        h.wait(30.0);
        h.send(Event::Up { id: 1, x, y, touch });
        h.wait(900.0);
        *v.peek()
    };
    for touch in [false, true] {
        for (from, to) in [
            (2.0, 10.0),
            (1.0, 11.0),
            (11.0, 1.0),
            (2.0, 12.0),
            (12.0, 12.2),
            (12.0, 11.8),
            (5.0, 12.2),
            (6.0, 7.0),
        ] {
            assert_eq!(
                press(from, to, touch),
                to.min(12.0).round(),
                "from {from} to {to}, touch: {touch}"
            );
        }
    }
}

ui! {
    Deep(mut at: usize) =
        <v w=fill h=80>
            <pages at={mut at}>if at == 0 { <Counter /> } else { <v h=fill><text>"Page {at}"</></> }</>
        </>
    Counter() =
        mut n := 0
        <btn onClick={|| n = n + 1}>"Pressed {n}"</>
}
#[test]
fn a_page_is_swiped_back_or_left_where_it_is() {
    let (mut h, at) = app!(0usize, mut Deep.at);
    h.click("Pressed 0");
    at.set(1);
    h.wait(900.0);
    assert!(h.find("Page 1").is_some());
    let mut swipe = |x: f32, dx: f32| {
        drag(&mut h, (x, 50.0), dx, true);
        h.wait(900.0);
        let v = *at.peek();
        (v, h.find("Pressed 1").is_some())
    };
    assert_eq!(swipe(37.5, 50.0), (1, false), "only from the edge");
    assert_eq!(swipe(2.5, 15.0), (1, false), "not far enough");
    assert_eq!(swipe(2.5, 75.0), (0, true), "and it's as it was left");
}

#[test]
fn segments_can_be_dragged_along() {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| {
            let v = Signal::new(Str::from("Day"));
            to.set(Some(v));
            oi_ui::element::component(Span3::props().v(Mut(v)))
        },
    );
    let v = out.get().unwrap();
    let (a, b) = (h.get("Day").rect, h.get("Month").rect);
    let (y, from, end) = (a.y + a.h / 2.0, a.x + a.w / 2.0, b.x + b.w / 2.0);
    h.send(Event::Down {
        id: 1,
        x: from,
        y,
        touch: true,
        shift: false,
    });
    for i in 1..=10 {
        h.wait(16.0);
        h.send(Event::Move {
            id: 1,
            x: from + (end - from) * i as f32 / 10.0,
            y,
            touch: true,
        })
    }
    assert_eq!(*v.peek(), "Day");
    h.send(Event::Up {
        id: 1,
        x: end,
        y,
        touch: true,
    });
    assert_eq!(*v.peek(), "Month");
    // A tap still picks one.
    h.tap("Week");
    assert_eq!(*v.peek(), "Week");
}

ui! {
    Shares(mut at: f32, min: f32) =
        <h w=fill h=40>
            <split at={mut at} min={min} aside={<text>"Right"</>} label="Share">
                <text>"Left"</>
            </>
        </>
}
#[test]
fn a_split_keeps_both_sides_whatever_it_is_given() {
    for (at, min) in [(2.0, 0.2), (f32::NAN, 0.2), (0.3, 0.6), (-1.0, f32::NAN)] {
        let mut h = Harness::new(
            Window {
                w: 100.0,
                h: 100.0,
                ..Default::default()
            },
            move |_| oi_ui::element::component(Shares::props().at(at).min(min)),
        );
        let r = h.get("Share").rect;
        assert!(r.x >= 0.0 && r.x + r.w <= 100.125, "{at} {min}: {r:?}");
        h.click("Share");
        for k in ["ArrowLeft", "ArrowRight", "Home", "End"] {
            h.key(k);
        }
        let r = h.get("Share").rect;
        assert!(r.x >= 0.0 && r.x + r.w <= 100.125, "{at} {min}: {r:?}");
    }
}
/// A call that comes in isn't a choice.
#[test]
fn a_drag_that_is_taken_away_chooses_nothing() {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| {
            let v = Signal::new(Str::from("Day"));
            to.set(Some(v));
            oi_ui::element::component(Span3::props().v(Mut(v)))
        },
    );
    let (a, b) = (h.get("Day").rect, h.get("Month").rect);
    h.send(Event::Down {
        id: 1,
        x: a.x + 1.25,
        y: a.y + 1.25,
        touch: true,
        shift: false,
    });
    for i in 1..=10 {
        h.wait(16.0);
        h.send(Event::Move {
            id: 1,
            x: a.x + (b.x - a.x) * i as f32 / 10.0,
            y: a.y + 1.25,
            touch: true,
        })
    }
    h.send(Event::Cancel { id: 1 });
    assert_eq!(*out.get().unwrap().peek(), "Day");
}
