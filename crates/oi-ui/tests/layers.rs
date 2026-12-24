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
    Menus(picked: Str) =
        open := false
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
        open := false
        name := ""
        <v h=fill scroll>
            <h role=button label="ask" h=8 onClick={|| open = true} />
            <h role=button label="behind" h=8 onClick={|| {}} />
            <v h=500 />
            if open {
                <layer align=center justify=center onDismiss={|| open = false}>
                    <v role=dialog label="name" w=60 gap=2 pad=2>
                        <input value={name} label="your name" h=8 />
                        <h role=button label="done" h=8 onClick={|| open = false} />
                    </>
                </>
            }
        </>

    Tip() =
        over := false
        <v pad=20>
            <h role=button label="save" w=20 h=8 hover={over} onClick={|| {}}>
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

    Choices(on: Str) =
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
        w: 300.0,
        h: 200.0,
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
    let (mut h, picked) = with(Str::from(""), |s| oi_ui::__component(Menus::props().picked(s)));
    h.click("more");
    let (menu, by) = (h.get("Menu:menu").rect, 200.0 - 8.0 - 32.0);
    assert_eq!(
        (menu.x, menu.bottom(), menu.w),
        (8.0, by - 4.0, 120.0),
        "above, as there's no room below"
    );
    assert!(h.find("under").is_none(), "nothing behind it can be reached");
    h.click("two");
    assert_eq!(&**picked.peek(), "two");
    assert!(h.find("menu").is_none());

    h.click("more");
    h.click_at(250.0, 130.0);
    assert!(h.find("menu").is_none(), "a press outside closes it");
    assert_eq!(&**picked.peek(), "two", "and does nothing else");
}

#[test]
fn keys_stay_in_what_is_open_and_come_back() {
    let (mut h, picked) = with(Str::from(""), |s| oi_ui::__component(Menus::props().picked(s)));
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
    assert_eq!((d.x + d.w / 2.0, d.y + d.h / 2.0), (150.0, 100.0));
    h.send(Event::Wheel {
        x: 150.0,
        y: 100.0,
        dx: 0.0,
        dy: 60.0,
    });
    h.click_at(5.0, 5.0);
    assert!(h.get("ask").rect.y == 0.0, "what's behind doesn't scroll");
    assert!(h.find("Dialog:name").is_none());
}

#[test]
fn a_tooltip_is_in_nobodys_way() {
    let mut h = Harness::new(small(), |_| oi_ui::__component(Tip::props()));
    h.hover("save");
    let (tip, by) = (h.get("Tooltip:Saves it").rect, h.get("Button:save").rect);
    assert!(
        (tip.x + tip.w / 2.0 - (by.x + by.w / 2.0)).abs() < 0.6 && tip.bottom() == by.y - 4.0,
        "{tip:?} {by:?}"
    );
    h.send(Event::Move {
        id: 0,
        x: tip.x + 2.0,
        y: tip.y + 2.0,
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
    h.swipe(40.0, 100.0, 60.0, 5.0);
    let d = take();
    assert!(d.iter().all(|d| d.moved) && d.iter().filter(|d| d.done).count() == 1);
    let end = d.last().unwrap();
    assert!(
        end.done && end.x == Num(25.0) && end.vx.0 > 50.0 && end.w == Num(50.0),
        "{end:?}"
    );
    assert_eq!((seen.borrow().1, h.get("thing").rect.y), (0, 80.0));

    h.swipe(40.0, 100.0, 5.0, -60.0);
    assert!(take().is_empty(), "that's scrolling");
    assert!(h.get("thing").rect.y < 80.0);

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
    let (mut h, on) = with(Str::from("b"), |s| oi_ui::__component(Choices::props().on(s)));
    let mut seen = Vec::new();
    for k in ["Tab", "Tab", "Tab", "Shift+Tab", "ArrowRight", "ArrowRight", "Tab"] {
        h.key(k);
        seen.push(focus(&h))
    }
    assert_eq!(seen, ["first", "b", "last", "b", "c", "a", "last"]);
    assert_eq!(&**on.peek(), "a");
}
