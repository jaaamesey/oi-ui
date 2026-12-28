#![cfg(feature = "headless")]
//! What's pinned lies where it's told to in its container, which is as large as if it weren't there.
use oi_ui::{headless::Harness, prelude::*};

ui! {
    Scene(mut n: i32) =
        <v w=60 pad=5 gap=2 label="box" role=list>
            <v pin=stretch label="all" role=button onClick={|| ()} />
            <v h=10 label="a" role=button onClick={|| ()} />
            <v pin=start w=4 h=4 label="start" role=button onClick={|| n += 1} />
            <v pin={(end, start)} w=4 h=6 label="corner" role=button onClick={|| ()} />
            <v pin=center w=10 h=2 dx=1 label="middle" role=button onClick={|| ()} />
            <v pin={(stretch, end)} h=3 label="bar" role=button onClick={|| ()} />
            <v pin={(center, end)} label="fits" role=button onClick={|| ()}>
                <v w=7 h=8 />
            </>
            <v h=10 label="b" role=button onClick={|| ()} />
        </>
}

#[test]
fn it_lies_where_it_is_pinned() {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| {
            let n = Signal::new(0);
            to.set(Some(n));
            oi_ui::element::component(Scene::props().n(Mut(n)))
        },
    );
    let all = h.get("box").rect;
    assert_eq!((all.w, all.h), (60.0, 32.0));
    let at = |h: &Harness, name: &str| {
        let r = h.get(name).rect;
        [r.x - all.x, r.y - all.y, r.w, r.h]
    };
    for (name, want) in [
        ("all", [0.0, 0.0, 60.0, 32.0]),
        ("a", [5.0, 5.0, 50.0, 10.0]),
        ("b", [5.0, 17.0, 50.0, 10.0]),
        ("start", [0.0, 0.0, 4.0, 4.0]),
        ("corner", [56.0, 0.0, 4.0, 6.0]),
        ("middle", [26.0, 15.0, 10.0, 2.0]),
        ("bar", [0.0, 29.0, 60.0, 3.0]),
        ("fits", [26.5, 24.0, 7.0, 8.0]),
    ] {
        assert_eq!(at(&h, name), want, "{name}")
    }
    h.click("start");
    assert_eq!(*out.get().unwrap().peek(), 1);
}
