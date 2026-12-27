#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, stage::Event, window::Window};
ui! {
    Asks(names: List<Str>, atomic: bool) =
        asked := false
        <v h=fill scroll>
            for name in names atomic={atomic} {
                <h role=button label="{name}" h=8 w=fill onClick={|| asked = true}>
                    <text>{name}</>
                </>
            }
            if asked {
                <layer align=center justify=center onDismiss={|| asked = false}>
                    <v role=dialog label="sure" w=60 h=20>
                        <h role=button label="done" h=8 onClick={|| asked = false} />
                    </>
                </>
            }
        </>
    Tall(names: List<Str>, atomic: bool) =
        <v h=fill scroll>
            for name in names atomic={atomic} {
                <v h={6 + name.len() % 3 * 4} w=fill bg="#224466">
                    <text>{name}</>
                </>
            }
        </>
}
fn names(n: usize) -> List<Str> {
    List::from((0..n).map(|i| Str::from(format!("line {i}"))).collect::<Vec<_>>())
}
fn win() -> Window {
    Window {
        w: 100.0,
        h: 80.0,
        ..Default::default()
    }
}
fn back(atomic: bool, ms: f64) -> Option<String> {
    let mut h = Harness::new(win(), move |_| {
        let n = names(40);
        oi_ui::__component(Asks::props().names(n).atomic(atomic))
    });
    for _ in 0..3 {
        h.key("Tab")
    }
    h.key("Enter");
    h.wait(ms);
    h.wait(ms);
    h.wait(ms);
    h.key("Escape");
    h.wait(50.0);
    let f = h.stage.focused().map(|f| f.id);
    f.and_then(|id| h.find(&format!("#{id}"))).map(|n| n.label.to_string())
}
#[test]
fn focus_comes_back_at_once() {
    assert_eq!(back(true, 16.0), back(false, 16.0))
}
#[test]
fn focus_comes_back_after_a_while() {
    let plain = back(false, 500.0);
    assert!(plain.is_some());
    assert_eq!(back(true, 500.0), plain)
}
#[test]
fn idle_ends() {
    let mut h = Harness::new(win(), move |_| {
        let n = names(40);
        oi_ui::__component(Tall::props().names(n).atomic(true))
    });
    h.wait(1000.0);
    h.wait(1000.0);
    assert_eq!(h.stage.next_wake(), None);
    let id = h.get("line 3").id;
    for _ in 0..5 {
        h.wait(500.0)
    }
    println!("by id after rest: {}", h.stage.by_id(id).is_some());
    assert_eq!(h.stage.next_wake(), None);
}
/// Prints what an ordinary list does, to be compared with the version before.
#[test]
fn ordinary() {
    for seed in 0..12u32 {
        let l = std::rc::Rc::new(std::cell::Cell::new(None));
        let to = l.clone();
        let mut h = Harness::new(win(), move |_| {
            let n = names(60);
            to.set(Some(n));
            oi_ui::__component(Tall::props().names(n).atomic(false))
        });
        let n = l.get().unwrap();
        let mut r = seed.wrapping_mul(2654435761).wrapping_add(12345);
        for step in 0..60 {
            r = r.wrapping_mul(1103515245).wrapping_add(12345);
            let v = r >> 16;
            let len = n.signals().len();
            match v % 7 {
                0 => h.send(Event::Wheel {
                    x: 50.0,
                    y: 40.0,
                    dx: 0.0,
                    dy: 5000.0,
                }),
                1 => h.send(Event::Wheel {
                    x: 50.0,
                    y: 40.0,
                    dx: 0.0,
                    dy: (v / 7 % 200) as f32 - 100.0,
                }),
                2 if len > 12 => n.remove(n.signals()[(v / 7) as usize % len]),
                3 => n.insert((v / 7) as usize % (len + 1), Str::from(format!("new {step}"))),
                4 => {
                    let at = n.signals().len();
                    n.insert(at, Str::from(format!("tail {step}")))
                }
                5 => h.resize(100.0, 50.0 + (v / 7 % 60) as f32),
                _ if len > 25 => (0..10).for_each(|_| n.remove(n.signals()[n.signals().len() - 1])),
                _ => (),
            }
            h.wait(16.0);
            h.wait(600.0);
            let c: Vec<_> = h.stage.shown().cmds().map(|c| (c.y, c.bounds.h)).collect();
            println!("ORD {seed} {step} {} {c:?}", v % 7);
        }
    }
}
/// What a screen reader does: it reads, the person listens for a while, and then presses what was read.
fn read_then_press(atomic: bool) -> bool {
    let mut h = Harness::new(win(), move |_| {
        let n = names(40);
        oi_ui::__component(Asks::props().names(n).atomic(atomic))
    });
    h.wait(16.0);
    let id = oi_ui::semantics::nearby(&h.stage)
        .into_iter()
        .find(|n| &*n.label == "line 3")
        .unwrap()
        .id;
    for _ in 0..4 {
        h.wait(500.0)
    }
    h.send(Event::Activate(id));
    h.find("sure").is_some()
}
#[test]
fn a_screen_reader_presses() {
    assert!(read_then_press(false));
    assert!(read_then_press(true))
}
/// Focus leaves, and Tab goes on from there.
fn tab_goes_on(atomic: bool) -> Option<String> {
    let mut h = Harness::new(win(), move |_| {
        let n = names(40);
        oi_ui::__component(Asks::props().names(n).atomic(atomic))
    });
    for _ in 0..4 {
        h.key("Tab")
    }
    h.send(Event::Blur);
    for _ in 0..4 {
        h.wait(500.0)
    }
    h.key("Tab");
    let id = h.stage.focused()?.id;
    h.find(&format!("#{id}")).map(|n| n.label.to_string())
}
#[test]
fn tab_goes_on_from_where_it_was() {
    assert_eq!(tab_goes_on(true), tab_goes_on(false))
}
