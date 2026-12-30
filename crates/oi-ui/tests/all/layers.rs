//! What lies over the rest, what's dragged, and where keys go.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, stage::Event};
use std::{cell::RefCell, rc::Rc};

ui! {
    Item(name: Str, on_click: On = || {}) =
        <h role=menuitem label={name} h=8 w=30 onClick={on_click}>
            <text>{name}</>
        </>

    /// A button near the bottom of a small window, and a menu it opens.
    Menus(mut picked: Str) =
        mut open := false
        <v h=fill justify=end pad=2 gap=2>
            <h role=button label="under" h=8 onClick={|| picked = "under"} />
            <h role=button label="more" h=8 w=20 place=start expanded={open} onClick={|| open = true}>
                if open {
                    <layer at=below role=menu label="menu" arrows onDismiss={|| open = false}>
                        for name in ["one", "two", "three"] {
                            <Item
                                name={name}
                                onClick={|| {
                                    picked = name;
                                    open = false
                                }}
                            />
                        }
                    </>
                }
            </>
        </>

    Asks() =
        mut open := false
        mut name := ""
        <v h=fill scroll>
            <h role=button label="ask" h=8 onClick={|| open = true} />
            <h role=button label="behind" h=8 onClick={|| {}} />
            <v h=500 />
            if open {
                <layer align=center justify=center onDismiss={|| open = false}>
                    <v role=dialog label="name" w=60 gap=2 pad=2>
                        <input value={mut name} label="your name" h=8 />
                        <h role=button label="done" h=8 onClick={|| open = false} />
                    </>
                </>
            }
        </>

    /// A menu in a dialog.
    Nested() =
        mut asks := true
        mut open := false
        <v h=fill>
            <h role=button label="behind" h=8 onClick={|| {}} />
            if asks {
                <layer role=dialog label="dialog" w=60 onDismiss={|| asks = false}>
                    <h role=button label="more" h=8 w=20 onClick={|| open = true}>
                        if open {
                            <layer at=below role=menu label="menu" onDismiss={|| open = false}>
                                <Item name="one" onClick={|| open = false} />
                                <Item name="all" onClick={|| asks = false} />
                            </>
                        }
                    </>
                </>
            }
        </>

    /// A field that isn't right in the `if`.
    Finds() =
        mut open := false
        mut focused := false
        mut text := ""
        <v h=fill>
            <h
                role=button
                label="find"
                h=8
                onClick={|| {
                    open = true;
                    focused = true
                }}
            />
            if open {
                <v pad=2><h><input value={mut text} focus={mut focused} label="what" h=8 w=40 /></></>
            }
        </>

    Tip() =
        mut over := false
        <v pad=20>
            <h role=button label="save" w=20 h=8 hover={mut over} onClick={|| {}}>
                if over {
                    <layer at=above align=center inert>
                        <text role=tooltip>"Saves it"</>
                    </>
                }
            </>
        </>

    Slide(log: On<Drag>, clicks: On) =
        <v scroll h=fill>
            <v h=20 />
            <h role=button label="thing" w=50 h=10 axis=x onDrag={|d| log(d)} onClick={clicks} />
            <v h=500 />
        </>

    Choices(mut on: Str) =
        <v pad=2>
            <h role=button label="first" h=8 onClick={|| {}} />
            <h arrows>
                for n in ["a", "b", "c"] { <h role=radio label={n} checked={n == on} w=10 h=8 onClick={|| on = n} /> }
            </>
            <h role=button label="last" h=8 onClick={|| {}} />
        </>
}

fn small() -> Window {
    Window {
        w: 75.0,
        h: 50.0,
        ..Default::default()
    }
}
fn focus(h: &Harness) -> String {
    oi_ui::semantics::semantics(&h.stage)
        .into_iter()
        .find(|n| n.focused)
        .map_or("nothing".into(), |n| n.label.to_string())
}
/// The component, and a signal it writes to.
fn with<T: Clone + PartialEq + 'static>(first: T, app: impl FnOnce(Signal<T>) + 'static) -> (Harness, Signal<T>) {
    let out = Rc::new(RefCell::new(None));
    let give = out.clone();
    let h = Harness::new(small(), move |_| {
        let s = Signal::new(first);
        *give.borrow_mut() = Some(s);
        app(s)
    });
    let s = out.borrow().unwrap();
    (h, s)
}

#[test]
fn a_menu_opens_where_theres_room() {
    let (mut h, picked) = with(Str::from(""), |s| oi_ui::__component(Menus::props().picked(Mut(s))));
    h.click("more");
    let (menu, by) = (h.get("Menu:menu").rect, 50.0 - 2.0 - 8.0);
    assert_eq!(
        (menu.x, menu.bottom(), menu.w),
        (2.0, by - 1.0, 30.0),
        "above, as there's no room below"
    );
    assert!(h.find("under").is_none(), "nothing behind it can be reached");
    h.click("two");
    assert_eq!(&**picked.peek(), "two");
    assert!(h.find("menu").is_none());

    h.click("more");
    h.click_at(62.5, 32.5);
    assert!(h.find("menu").is_none(), "a press outside closes it");
    assert_eq!(&**picked.peek(), "two", "and does nothing else");
}

#[test]
fn keys_stay_in_what_is_open_and_come_back() {
    let (mut h, picked) = with(Str::from(""), |s| oi_ui::__component(Menus::props().picked(Mut(s))));
    h.key("Tab");
    h.key("Tab");
    assert_eq!(focus(&h), "more");
    h.key("Enter");
    assert_eq!(focus(&h), "one");
    h.key("ArrowDown");
    h.key("ArrowDown");
    assert_eq!(focus(&h), "three");
    h.key("ArrowDown");
    assert_eq!(focus(&h), "one", "around");
    h.key("End");
    h.key("Enter");
    assert_eq!((&**picked.peek(), &*focus(&h)), ("three", "more"));
    h.key("Enter");
    h.key("Escape");
    assert_eq!((h.find("menu"), &*focus(&h)), (None, "more"));

    let mut h = Harness::new(small(), |_| oi_ui::__component(Asks::props()));
    h.key("Tab");
    h.key("Enter");
    assert_eq!(focus(&h), "your name");
    h.key("Tab");
    assert_eq!(focus(&h), "done");
    h.key("Tab");
    assert_eq!(focus(&h), "your name", "never behind it");
    h.key("Shift+Tab");
    h.key("Enter");
    assert_eq!((h.find("Dialog:name"), &*focus(&h)), (None, "ask"));
}

#[test]
fn a_dialog_sits_in_the_middle_however_far_its_scrolled() {
    let mut h = Harness::new(small(), |_| oi_ui::__component(Asks::props()));
    h.click("ask");
    let d = h.get("Dialog:name").rect;
    assert_eq!((d.x + d.w / 2.0, d.y + d.h / 2.0), (37.5, 25.0));
    h.send(Event::Wheel {
        x: 37.5,
        y: 25.0,
        dx: 0.0,
        dy: 15.0,
    });
    h.click_at(1.25, 1.25);
    assert!(h.get("ask").rect.y == 0.0, "what's behind doesn't scroll");
    assert!(h.find("Dialog:name").is_none());
}

#[test]
fn a_tooltip_is_in_nobodys_way() {
    let mut h = Harness::new(small(), |_| oi_ui::__component(Tip::props()));
    h.hover("save");
    let (tip, by) = (h.get("Tooltip:Saves it").rect, h.get("Button:save").rect);
    assert!(
        (tip.x + tip.w / 2.0 - (by.x + by.w / 2.0)).abs() < 0.15 && tip.bottom() == by.y - 1.0,
        "{tip:?} {by:?}"
    );
    h.send(Event::Move {
        id: 0,
        x: tip.x + 0.5,
        y: tip.y + 0.5,
        touch: false,
    });
    assert!(
        h.find("Tooltip:Saves it").is_none(),
        "pointing at it is pointing at what's under it"
    );
}

#[test]
fn dragging_is_neither_scrolling_nor_a_click() {
    type Seen = Rc<RefCell<(Vec<Drag>, u32)>>;
    let seen: Seen = Rc::default();
    let s = seen.clone();
    let mut h = Harness::new(small(), move |_| {
        let (a, b) = (s.clone(), s);
        oi_ui::__component(
            Slide::props()
                .log(On::with(move |d| a.borrow_mut().0.push(d)))
                .clicks(On::new(move || b.borrow_mut().1 += 1)),
        )
    });
    let take = || core::mem::take(&mut seen.borrow_mut().0);
    h.swipe(10.0, 25.0, 15.0, 1.25);
    let d = take();
    assert!(d.iter().all(|d| d.moved) && d.iter().filter(|d| d.done).count() == 1);
    let end = d.last().unwrap();
    assert!(
        end.done && end.x == Num(25.0) && end.vx.0 > 50.0 && end.w == Num(50.0),
        "{end:?}"
    );
    assert_eq!((seen.borrow().1, h.get("thing").rect.y), (0, 20.0));

    h.swipe(10.0, 25.0, 1.25, -15.0);
    assert!(take().is_empty(), "that's scrolling");
    assert!(h.get("thing").rect.y < 20.0);

    h.click("thing");
    let d = take();
    assert_eq!(
        (d.iter().map(|d| (d.moved, d.done)).collect::<Vec<_>>(), seen.borrow().1),
        (vec![(false, false), (false, true)], 1)
    );
    h.tap("thing");
    assert_eq!((take().len(), seen.borrow().1), (1, 2));
}

#[test]
fn tab_goes_past_a_group_and_arrows_through_it() {
    let (mut h, on) = with(Str::from("b"), |s| oi_ui::__component(Choices::props().on(Mut(s))));
    let mut seen = Vec::new();
    for k in ["Tab", "Tab", "Tab", "Shift+Tab", "ArrowRight", "ArrowRight", "Tab"] {
        h.key(k);
        seen.push(focus(&h))
    }
    assert_eq!(seen, ["first", "b", "last", "b", "c", "a", "last"]);
    assert_eq!(&**on.peek(), "a");
}

/// A phone only opens its keyboard during the tap that asked for it, so what that opens can't wait for a frame to have the focus.
#[test]
fn a_tap_has_what_it_opens_take_the_focus_at_once() {
    fn tap(h: &mut Harness, name: &str) {
        let r = h.get(name).rect;
        let (id, x, y, touch, shift) = (1, r.x + r.w / 2.0, r.y + r.h / 2.0, true, false);
        h.stage.event(Event::Down { id, x, y, touch, shift }, h.now);
        h.stage.event(Event::Up { id, x, y, touch }, h.now + 20.0)
    }
    let window = || Window {
        w: 100.0,
        h: 100.0,
        touch: true,
        ..Window::default()
    };
    let mut h = Harness::new(window(), |_| oi_ui::element::component(Finds::props()));
    tap(&mut h, "find");
    assert!(h.stage.typing(), "in what's in an `if`");
    h.wait(100.0);
    assert!(h.get("what").focused);
    let mut h = Harness::new(window(), |_| oi_ui::element::component(Asks::props()));
    tap(&mut h, "ask");
    assert!(h.stage.typing(), "in a dialog");
    h.stage.event(Event::Text("Hi".into()), h.now + 21.0);
    h.wait(100.0);
    assert_eq!(&*h.get("your name").value.clone().unwrap(), "Hi")
}

/// Hosts say what's on screen right after a press, before there's another frame. What the press closed isn't there any more.
#[test]
fn what_a_press_closes_is_gone_at_once() {
    fn press(h: &mut Harness, name: &str) -> Vec<Str> {
        let r = h.get(name).rect;
        let (id, x, y, touch, shift) = (1, r.x + r.w / 2.0, r.y + r.h / 2.0, false, false);
        h.stage.event(Event::Move { id, x, y, touch }, h.now);
        h.stage.event(Event::Down { id, x, y, touch, shift }, h.now);
        h.stage.event(Event::Up { id, x, y, touch }, h.now);
        let all = oi_ui::semantics::nearby(&h.stage);
        let all = all.into_iter().map(|n| n.label).collect();
        h.wait(100.0);
        all
    }
    let (mut h, _) = with(Str::from(""), |s| oi_ui::__component(Menus::props().picked(Mut(s))));
    press(&mut h, "more");
    assert_eq!(press(&mut h, "two"), ["under", "more"]);

    let window = Window {
        w: 100.0,
        h: 100.0,
        ..Window::default()
    };
    let mut h = Harness::new(window, |_| oi_ui::element::component(Nested::props()));
    press(&mut h, "more");
    assert_eq!(
        press(&mut h, "one"),
        ["dialog", "more"],
        "the dialog still hides what's behind it"
    );
    press(&mut h, "more");
    assert_eq!(press(&mut h, "all"), ["behind"])
}
