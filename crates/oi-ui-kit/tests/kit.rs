//! What each component does with a mouse, a finger, keys and a screen reader.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, semantics::semantics, stage::Event};
use oi_ui_kit::prelude::*;
use std::{cell::RefCell, rc::Rc};

ui! {
    Buttons(n: i32) = <v pad=4 align=start gap=2><btn look=outline onClick={|| n += 1}>"More"</><btn look={if n > 0 { danger } else { soft }} disabled onClick={|| n += 10}>"No"</></>
    Switches(on: bool, n: i32) = <v pad=10 align=start><switch value={on} label="Wi-Fi" onChange={|| n += 1} /></>
    Slides(v: f32) = <v pad=10 w=100 scroll h=80><slider value={v} label="Volume" step=5 /><v h=200 /></>
    Picks(v: Str) =
        <v pad=4 gap=4>
            <segments names={["Day", "Week", "Month"]} value={v} label="Span" />
            <radios options={["Day", "Week"]} value={v} />
            <chip label="Weekend" on=false />
        </>
    Fields(v: Str) =
        <v pad=4 gap=4>
            <field value={v} label="Name" error={if v.len() > 3 { "Too long" } else { "" }} onEnter={|| v = ""} />
            <select options={["One", "Two", "Three"]} value={v} label="Number" />
        </>
    Dialogs(open: bool) = <v h=fill><btn onClick={|| open = true}>"Delete"</><dialog open={open} title="Sure?"><btn onClick={|| open = false}>"Yes"</></></>
    Toasts(open: bool, n: i32) = <v h=fill><btn onClick={|| n += 1}>"Under"</><toast open={open} text="Saved" ms=1000><btn look=plain onClick={|| n += 10}>"Undo"</></></>
    Tips() = <v pad=20 align=start><tip text="Keeps it"><btn>"Save"</></></>
    Shown(v: f32, open: bool) = <v pad=4 gap=4><progress value={v} /><dial value={v} label="Round" /><spinner /><expand title="More" open={open}><text>"Hidden until then"</></><v h=2 role=list label="end" /></>
}

/// An app with one signal to look at.
fn with<T: Clone + PartialEq + 'static>(first: T, app: impl FnOnce(Signal<T>) + 'static) -> (Harness, Signal<T>) {
    let out = Rc::new(RefCell::new(None));
    let give = out.clone();
    let h = Harness::new(Window { w: 400.0, h: 400.0, ..Default::default() }, move |_| { let s = Signal::new(first); *give.borrow_mut() = Some(s); app(s) });
    let s = out.borrow().unwrap();
    (h, s)
}
macro_rules! app { ($first:expr, $c:ident.$prop:ident $(.$more:ident($v:expr))*) => { with($first, |s| oi_ui::__component($c::props().$prop(s)$(.$more($v))*)) }; }
fn drag(h: &mut Harness, from: (f32, f32), dx: f32, touch: bool) {
    h.send(Event::Down { id: 1, x: from.0, y: from.1, touch, shift: false });
    // Slowly, and stopping before it lets go, so that only where it is counts.
    for i in 1..=10 { h.wait(32.0); h.send(Event::Move { id: 1, x: from.0 + dx * i as f32 / 10.0, y: from.1, touch }) }
    h.wait(200.0);
    h.send(Event::Up { id: 1, x: from.0 + dx, y: from.1, touch });
    h.wait(800.0);
}
fn focused(h: &Harness) -> Str { semantics(&h.stage).into_iter().find(|n| n.focused).map_or("".into(), |n| n.label) }

#[test]
fn buttons_press_unless_disabled() {
    let (mut h, n) = app!(0, Buttons.n);
    h.click("More"); h.tap("More"); h.click("No");
    assert_eq!(*n.peek(), 2);
}

#[test]
fn a_switch_taps_drags_and_flicks() {
    let n = Rc::new(RefCell::new(None));
    let give = n.clone();
    let (mut h, on) = with(false, move |s| { let n = Signal::new(0); *give.borrow_mut() = Some(n); oi_ui::__component(Switches::props().on(s).n(n)) });
    let n = n.borrow().unwrap();
    let state = |h: &Harness| (*on.peek(), *n.peek(), h.get("Switch:Wi-Fi").checked);
    h.tap("Wi-Fi");
    assert_eq!(state(&h), (true, 1, Some(true)));
    let r = h.get("Wi-Fi").rect;
    for touch in [true, false] {
        drag(&mut h, (r.x + 36.0, r.y + 16.0), -30.0, touch);
        assert_eq!(state(&h).0, false, "dragged over, by finger {touch}");
        drag(&mut h, (r.x + 16.0, r.y + 16.0), 30.0, touch);
        assert_eq!(state(&h).0, true);
    }
    assert_eq!(state(&h).1, 5);
    drag(&mut h, (r.x + 36.0, r.y + 16.0), -14.0, true);
    assert_eq!((state(&h).0, state(&h).1), (true, 5), "not far enough, so it goes back");
    h.swipe(r.x + 36.0, r.y + 16.0, -20.0, 0.0);
    assert_eq!(state(&h).0, false, "but a flick will do");
    h.key("Tab"); h.key(" ");
    assert_eq!(state(&h).0, true);
}

#[test]
fn a_slider_goes_where_its_put() {
    let (mut h, v) = app!(50.0, Slides.v);
    assert_eq!(h.get("Slider:Volume").range.map(|r| (r.at, r.from, r.to)), Some((50.0, 0.0, 100.0)));
    let r = h.get("Volume").rect;
    let at = |part: f32| r.x + 8.0 + (r.w - 16.0) * part;
    h.click_at(at(0.21), r.y + 20.0);
    assert_eq!(*v.peek(), 20.0, "in steps");
    drag(&mut h, (at(0.2), r.y + 20.0), at(0.8) - at(0.2), true);
    assert_eq!(*v.peek(), 80.0);
    h.swipe(at(0.5), r.y + 20.0, 4.0, -40.0);
    assert_eq!(*v.peek(), 80.0, "that was scrolling");
    h.key("Tab");
    for (k, to) in [("ArrowRight", 85.0), ("ArrowDown", 80.0), ("Home", 0.0), ("ArrowLeft", 0.0), ("PageUp", 25.0), ("End", 100.0)] { h.key(k); assert_eq!(*v.peek(), to, "{k}") }
}

#[test]
fn one_of_several() {
    let (mut h, v) = app!(Str::from("Day"), Picks.v);
    h.click("Month");
    h.wait(800.0);
    assert_eq!((&**v.peek(), h.get("Month").checked), ("Month", Some(true)));
    h.key("ArrowRight");
    assert_eq!((&**v.peek(), &*focused(&h)), ("Day", "Day"));
    h.key("Tab"); h.key("ArrowDown");
    assert_eq!(&**v.peek(), "Week");
    h.click("Weekend");
    assert_eq!(h.get("Weekend").checked, Some(true));
}

#[test]
fn fields_and_selects() {
    let (mut h, v) = app!(Str::from(""), Fields.v);
    h.key("Tab"); h.text("Anna");
    assert_eq!(&**v.peek(), "Anna");
    assert!(h.find("Status:Too long").is_some());
    h.key("Enter");
    assert_eq!((&**v.peek(), h.find("Too long")), ("", None));
    // Beside the text, but still in the box.
    h.click("Number");
    h.wait(300.0);
    let list = h.get("Menu:Number").rect;
    assert_eq!(list.w, 400.0 - 32.0, "as wide as what it's for");
    h.click("Two");
    h.wait(500.0);
    assert_eq!((&**v.peek(), h.find("Menu:Number")), ("Two", None));
    assert!(h.get("Number").focused && h.get("Number").expanded == Some(false));
    h.key("Enter"); h.key("ArrowDown"); h.key("Escape");
    h.wait(500.0);
    assert_eq!((&**v.peek(), h.find("Menu:Number")), ("Two", None));
}

#[test]
fn a_dialog_closes_every_way() {
    let (mut h, open) = app!(false, Dialogs.open);
    for how in 0..3 {
        h.click("Delete");
        h.wait(600.0);
        assert!(*open.peek() && h.find("Dialog:Sure?").is_some() && h.find("Delete").is_none());
        match how { 0 => h.click("Yes"), 1 => h.key("Escape"), _ => h.click_at(3.0, 3.0) }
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
    let (mut h, open) = with(false, move |s| { let n = Signal::new(0); *give.borrow_mut() = Some(n); oi_ui::__component(Toasts::props().open(s).n(n)) });
    let n = n.borrow().unwrap();
    open.set(true);
    h.wait(500.0);
    assert!(h.find("Status:Saved").is_some());
    h.click("Under"); h.click("Undo");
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
    let dark = |h: &mut Harness| { let r = h.get("Save").rect; let (w, _, px) = h.pixels(); let at = ((r.y as usize - 14) * w as usize + (r.x + r.w / 2.0) as usize) * 4; px[at] };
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
            <provide {Radii::default().scaled(if square { 0.0 } else { 1.0 })} {Sizes { control: 15.0, ..Sizes::default() }} {Palette::light().around("#0a7d55")} {Type::default().font("mono")}>
                <btn>"iiiii"</><h><text>"lili"</><text>"mwmw"</><v w=fill /></><btn>"wwwww"</><iconBtn path="M4 4 L9 9" label="Big" />
            </>
        </>
}
#[test]
fn tokens_come_from_whatevers_around() {
    let (mut h, square) = app!(false, Themed.square);
    assert_eq!((h.get("Plain").rect.h, h.get("iiiii").rect.h, h.get("Big").rect.w), (36.0, 60.0, 64.0));
    let texts = |h: &Harness| ["Text:iiiii", "Text:wwwww"].map(|t| h.get(t).rect.w);
    assert_eq!(texts(&h)[0], texts(&h)[1], "in the font whose letters are all as wide");
    assert_eq!(h.get("lili").rect.w, h.get("mwmw").rect.w, "plain text too");
    let px = |h: &mut Harness, y: f32| { let (w, _, px) = h.pixels(); let at = (y as usize * w as usize + 1) * 4; [px[at], px[at + 1], px[at + 2]] };
    let top = h.get("iiiii").rect.y;
    let (corner, face) = (px(&mut h, top + 1.0), px(&mut h, top + 30.0));
    assert!(corner != face && face[1] > face[0] && face[1] > face[2], "round and green: {corner:?} {face:?}");
    square.set(true);
    h.wait(900.0);
    assert_eq!(px(&mut h, top + 1.0), face);
}
