//! Nothing is kept for what isn't there.
#![cfg(feature = "headless")]
use oi_ui::{
    headless::Harness,
    prelude::*,
    reactive::{census, root},
};
use std::rc::Rc;

fn w(w: f32) -> Window {
    Window {
        w,
        h: 100.0,
        ..Default::default()
    }
}

ui! {
    Leaves(n: usize) =
        <v w=fill h=fill gap=1>
            for _ in 0..n eager { <v w=4 h=4 bg="#ff0000" r=1 /> }
        </>
}

#[test]
fn what_has_nothing_in_it_keeps_no_places_for_it() {
    let _h = Harness::new(w(25.0), |_| oi_ui::__component(Leaves::props().n(20)));
    let places = census().iter().find(|c| c.0 == "positions").map_or(0, |c| c.1);
    assert!((1..20).contains(&places), "{places} for 20 empty boxes");
}

ui! {
    Icons() =
        <v w=fill h=fill align=start>
            <v w=20 align=stretch>
                <icon path="M0 0h24v24H0z" size=5 role=button label="stretched" />
            </>
            <h w=20 gap=1>
                <icon path="M0 0h24v24H0z" size=5 px=1 role=button label="beside" />
                <v w=3 h=3 role=button label="fixed" />
                <v w=fill h=3 role=button label="rest" />
            </>
        </>
}

#[test]
fn an_icon_and_a_fixed_box_need_no_nodes_to_know_their_size() {
    let h = Harness::new(w(100.0), |_| oi_ui::__component(Icons::props()));
    let wide = |h: &Harness, l: &str| h.get(l).rect.w;
    assert_eq!(
        [
            wide(&h, "stretched"),
            wide(&h, "beside"),
            wide(&h, "fixed"),
            wide(&h, "rest")
        ],
        [20.0, 7.0, 3.0, 8.0]
    );
    // They'd be asked how narrow and how wide they can be, if style didn't say.
    let nodes = |name| census().iter().find(|c| c.0 == name).map_or(0, |c| c.1);
    assert_eq!((nodes("min_w"), nodes("max_w")), (0, 0));
}

#[derive(Clone, PartialEq)]
struct Item {
    id: usize,
    name: Str,
}
ui! {
    Named(items: List<Item>) =
        <v scroll h=fill>
            for item in items key=item.id h=10 { <v h=10><Name of={item.name} /></> }
        </>
    Name(of: Str) = <text label="{of}" />
}

#[test]
fn a_long_list_keeps_nothing_of_the_rows_it_has_shown() {
    let items = List::from(
        (0..500)
            .map(|id| Item {
                id,
                name: id.to_string().into(),
            })
            .collect::<Vec<_>>(),
    );
    let first = items.signals()[0];
    let name = move || first.at("name", |i| &i.name, |i| &mut i.name);
    let other = Signal::new(None);
    let mut h = Harness::new(w(25.0), move |_| {
        oi_ui::__component(Named::props().items(items));
        other.set(Some(name()))
    });
    let parts = || census().iter().find(|c| c.0 == "name").map_or(0, |c| c.1);
    let most = parts();
    for _ in 0..60 {
        h.send(oi_ui::stage::Event::Wheel {
            x: 12.5,
            y: 12.5,
            dx: 0.0,
            dy: 75.0,
        });
        assert!(parts() <= most * 3, "{} of 500 names, and {most} at first", parts())
    }
    // What was asked for outside of any row is still there, and is the same thing.
    let outside = other.get().unwrap();
    outside.set("new".into());
    assert_eq!((&*first.get().name, &*name().get()), ("new", "new"));
    for _ in 0..60 {
        h.send(oi_ui::stage::Event::Wheel {
            x: 12.5,
            y: 12.5,
            dx: 0.0,
            dy: -75.0,
        })
    }
    first.update(|i| i.name = "again".into());
    assert_eq!(&*outside.get(), "again");
    h.wait(16.0);
    assert!(
        h.stage
            .shown()
            .cmds()
            .any(|c| c.items.iter().any(|i| matches!(i, oi_ui::paint::Item::Text { .. })))
    );
}

ui! {
    Ticked(mut items: List<Item>) =
        <v scroll h=fill>
            for mut item in items key=item.id h=10 { <v h=10 label={item.name} onClick={|| item.name = "ticked"} /> }
        </>
}
/// What's written to an item isn't something only its row knows.
#[test]
fn a_row_that_writes_to_its_item_can_go() {
    let items = List::from(
        (0..500)
            .map(|id| Item {
                id,
                name: id.to_string().into(),
            })
            .collect::<Vec<_>>(),
    );
    let mut h = Harness::new(w(25.0), move |_| oi_ui::__component(Ticked::props().items(items)));
    let parts = || census().iter().find(|c| c.0 == "name").map_or(0, |c| c.1);
    for _ in 0..60 {
        h.click_at(12.5, 6.25);
        h.send(oi_ui::stage::Event::Wheel {
            x: 12.5,
            y: 12.5,
            dx: 0.0,
            dy: 12.5,
        });
    }
    let ticked = items.signals().iter().filter(|i| &*i.get().name == "ticked").count();
    assert!(ticked > 50, "only {ticked} were clicked");
    assert!(
        parts() * 2 < ticked,
        "{} are still there of {ticked} written to",
        parts()
    )
}

ui! {
    Pressed(on_press: On) = <v w=10 h=10 onClick={|| on_press()} />
    Unpressed() = <v w=10 h=10 />
    Presses(mut called: i32, some: bool) =
        <v>if some { <Pressed on_press={|| called += 1} /> } else { <Unpressed /> }</>
}
/// A callback can't change, so nothing waits for it, and it isn't part of the graph. It's still gone when what made it is.
#[test]
fn callbacks_take_no_nodes() {
    let ((called, some), held) = root(|| ((Signal::new(0), Signal::new(false)), Rc::new(())));
    let mut h = Harness::new(w(25.0), move |_| {
        oi_ui::__component(Presses::props().called(Mut(called)).some(some))
    });
    let signals = || census().iter().find(|c| c.0 == "signal").map_or(0, |c| c.1);
    let without = signals();
    some.set(true);
    h.wait(0.0);
    assert_eq!(signals(), without);
    h.click_at(1.25, 1.25);
    assert_eq!(called.get(), 1);

    let scope = oi_ui::reactive::Scope::new();
    let mine = held.clone();
    let on = scope.run(|| On::new(move || drop(mine.clone())));
    on.call();
    assert_eq!(Rc::strong_count(&held), 2);
    scope.dispose();
    assert_eq!(Rc::strong_count(&held), 1);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on.call())).is_err())
}

/// Whoever still has a callback from the last time something ran is told so, and never gets the one made since instead.
#[test]
fn a_callback_goes_when_what_made_it_runs_again() {
    let (turn, held) = (root(|| Signal::new(0)), Rc::new(()));
    let (all, called) = (
        Rc::new(std::cell::RefCell::new(Vec::new())),
        Rc::new(std::cell::Cell::new(-1)),
    );
    let (keep, call, mine) = (all.clone(), called.clone(), held.clone());
    root(|| {
        oi_ui::reactive::effect(move || {
            let (n, call, mine) = (turn.get(), call.clone(), mine.clone());
            keep.borrow_mut().push(On::new(move || {
                let _ = &mine;
                call.set(n)
            }))
        })
    });
    let before = Rc::strong_count(&held);
    for n in 1..100 {
        turn.set(n)
    }
    assert_eq!(Rc::strong_count(&held), before);
    let (first, last) = (all.borrow()[0], *all.borrow().last().unwrap());
    let used = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first.call())).unwrap_err();
    assert!(
        used.downcast_ref::<String>()
            .map_or(*used.downcast_ref::<&str>().unwrap_or(&""), |s| s)
            .contains("callback after")
    );
    assert_eq!(called.get(), -1);
    last.call();
    assert_eq!(called.get(), 99)
}

ui! {
    Picks(x: bool, mut out: i32) = <v><Pressed on_press={|| if x { out = 1 } else { out = 2 }} /></>
}
/// The callback stays the same one, and goes by what's true when it's called.
#[test]
fn a_callback_goes_by_what_is_true_now() {
    let (x, out) = root(|| (Signal::new(true), Signal::new(0)));
    let mut h = Harness::new(w(25.0), move |_| oi_ui::__component(Picks::props().x(x).out(Mut(out))));
    h.click_at(1.25, 1.25);
    assert_eq!(out.get(), 1);
    x.set(false);
    h.click_at(1.25, 1.25);
    assert_eq!(out.get(), 2)
}

ui! {
    Knob(size: f32 = 5, name: Str = "knob", mut turned: i32 = 0) =
        <v w={size} h={size} role=button label={name} onClick={|| turned += 1} />
        <text>"{turned}"</>
    Knobs(n: usize) = for _ in 0..n eager { <Knob /> }
    Given(n: usize) = for _ in 0..n eager { <Knob name="given" size=6 /> }
    Labelled(n: usize) = for i in 0..n eager { <Knob name="knob {i}" size=6 /> }
}

#[test]
fn what_a_prop_is_unless_it_is_given_is_there_once() {
    let signals = || census().iter().find(|c| c.0 == "signal").map_or(0, |c| c.1);
    // The first of them all makes what they share.
    let _first = Harness::new(w(100.0), |_| oi_ui::__component(Knobs::props().n(1)));
    let before = signals();
    let _left = Harness::new(w(100.0), |_| oi_ui::__component(Knobs::props().n(10)));
    let left = signals() - before;
    let _given = Harness::new(w(100.0), |_| oi_ui::__component(Given::props().n(10)));
    let given = signals() - before - left;
    // Both `size` and `name`, ten times.
    assert_eq!(given - left, 20);
}

#[test]
fn what_is_written_to_is_never_shared() {
    let mut h = Harness::new(w(100.0), |_| oi_ui::__component(Labelled::props().n(2)));
    h.click("knob 1");
    h.click("knob 1");
    assert!(h.find("Text:0").is_some() && h.find("Text:2").is_some());
}
