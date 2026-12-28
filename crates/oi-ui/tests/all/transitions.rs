//! Tree transitions: what's gone fades out, what's named moves, and a finger can be what takes them there.
#![cfg(feature = "headless")]
use oi_ui::headless::Harness;
use oi_ui::prelude::*;

ui! {
    /// A box that goes away for real, with a signal of its own in how it does.
    Leaving(mut on: bool) =
        <v w=fill h=fill bg="#000000" onClick={|| on = !on} label="toggle" role=button>
            if on { <Own /> }
        </>
    Own() =
        far := 0.0
        <v
            w=10
            h=10
            bg="#ff0000"
            motion={over(100, |t| t)}
            enter={|t| Pose::new().fade(t)}
            leave={|t| Pose::new().fade(t).shift(far, 0)}
        />

    /// Two places for the same thing.
    Hero(mut open: bool, r: Num = Num(0.0)) =
        <v w=100 h=100 bg="#000000" on={open} motion={over(100, |t| t)}>
            if open {
                <v shared="it" w=80 h=80 r={r} bg="#0000ff" onClick={|| open = false} label="big" role=button />
            } else {
                <v h=50 />
                <v shared="it" w=20 h=20 bg="#ff0000" onClick={|| open = true} label="small" role=button />
            }
        </>

    /// Pages that a finger pushes along.
    Pages(page: i32, t: Num, keep: bool) =
        <v
            w=100
            h=100
            on={page}
            t={t}
            keep={keep}
            enter={|t| Pose::new().slide(1 - t, 0)}
            leave={|t| Pose::new().slide(t - 1, 0)}
        >
            if page == 0 {
                <v w=100 h=100 bg="#ff0000">
                    <Count />
                </>
            } else {
                <v w=100 h=100 bg="#00ff00" />
            }
        </>
    Count() =
        mut n := 0
        <v onClick={|| n = n + 1} label="{n} times" role=button w=10 h=10 />

    Shown(pose: Pose) =
        <v w=fill h=fill bg="#000000">
            <v w=50 h=20 dx=25 dy=40 bg="#ffffff" pose={pose} />
        </>

    Order(items: Vec<i32>) =
        <v w=100 on={items} motion={over(100, |t| t)} bg="#000000">
            for i in items key=i {
                <v shared="row{i}" h=10 w=fill bg={if i == 1 { Color::rgb(0xff0000) } else { Color::rgb(0x0000ff) }} />
            }
        </>

    Feed(items: Vec<i32>) =
        <v w=100 h=100 scroll bg="#000000">
            for i in items key=i {
                <v
                    h=20
                    w=fill
                    bg="#ff0000"
                    motion={over(100, |t| t)}
                    enter={|t| Pose::new().fade(t)}
                    leave={|t| Pose::new().fade(t)}
                />
            }
        </>
}

/// What an app makes, for a test to write to.
fn app<T: Copy + 'static>(make: impl FnOnce() -> T + 'static) -> (Harness, T) {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let h = Harness::new(window(), move |_| to.set(Some(make())));
    (h, out.get().unwrap())
}
fn window() -> Window {
    Window {
        w: 100.0,
        h: 100.0,
        ..Default::default()
    }
}
/// The colour of one of the real pixels, of which there are 4 to a unit.
fn at(h: &mut Harness, x: u32, y: u32) -> [u8; 3] {
    let (w, _, p) = h.pixels();
    let i = ((y * w + x) * 4) as usize;
    [p[i], p[i + 1], p[i + 2]]
}
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4)
}
#[track_caller]
fn is(h: &mut Harness, x: u32, y: u32, want: [u8; 3]) {
    let got = at(h, x, y);
    assert!(near(got, want), "{got:?} rather than {want:?} at {x}, {y}")
}

#[test]
fn what_is_gone_still_fades() {
    let mut h = Harness::new(window(), |_| {
        let on = Signal::new(true);
        oi_ui::element::component(Leaving::props().on(Mut(on)))
    });
    // Nothing plays as the app opens.
    is(&mut h, 20, 20, [255, 0, 0]);
    h.click_at(75.0, 75.0);
    is(&mut h, 20, 20, [255, 0, 0]);
    h.wait(50.0);
    is(&mut h, 20, 20, [128, 0, 0]);
    h.wait(60.0);
    is(&mut h, 20, 20, [0, 0, 0]);
    // And back, from nothing.
    h.click_at(75.0, 75.0);
    is(&mut h, 20, 20, [0, 0, 0]);
    h.wait(50.0);
    is(&mut h, 20, 20, [128, 0, 0]);
    h.wait(60.0);
    is(&mut h, 20, 20, [255, 0, 0]);
}

#[test]
fn what_has_the_same_name_turns_into_the_other() {
    let mut h = Harness::new(window(), |_| {
        let open = Signal::new(false);
        oi_ui::element::component(Hero::props().open(Mut(open)))
    });
    is(&mut h, 40, 240, [255, 0, 0]);
    h.click("small");
    // It's all there already as far as pressing goes, and looks as it did.
    assert_eq!(h.get("big").rect.w, 80.0);
    is(&mut h, 40, 240, [255, 0, 0]);
    is(&mut h, 40, 100, [0, 0, 0]);
    h.wait(50.0);
    // Halfway from 0, 200 and 80 wide to 0, 0 and 320.
    is(&mut h, 100, 90, [0, 0, 0]);
    is(&mut h, 100, 110, [128, 0, 128]);
    is(&mut h, 195, 290, [128, 0, 128]);
    is(&mut h, 205, 290, [0, 0, 0]);
    // Called off midway, it goes back from there.
    h.click("big");
    is(&mut h, 195, 290, [128, 0, 128]);
    h.wait(50.0);
    // Halfway from 0, 100 and 200 wide, which was itself still on its way to 0, 0 and 320.
    is(&mut h, 190, 200, [191, 0, 64]);
    h.wait(60.0);
    is(&mut h, 40, 240, [255, 0, 0]);
    is(&mut h, 100, 240, [0, 0, 0]);
}

#[test]
fn a_finger_can_take_it_there_and_back() {
    let (mut h, (page, t)) = app(|| {
        let (p, t) = (Signal::new(0), Signal::new(Num(1.0)));
        oi_ui::element::component(Pages::props().page(p).t(t).keep(true));
        (p, t)
    });
    h.click_at(2.5, 2.5);
    assert!(h.find("1 times").is_some());
    oi_ui::reactive::batch(|| {
        page.set(1);
        t.set(Num(0.0))
    });
    h.wait(0.01);
    is(&mut h, 200, 200, [255, 0, 0]);
    t.set(Num(0.25));
    h.wait(5000.0);
    is(&mut h, 290, 200, [255, 0, 0]);
    is(&mut h, 310, 200, [0, 255, 0]);
    t.set(Num(0.1));
    h.wait(0.01);
    is(&mut h, 350, 200, [255, 0, 0]);
    is(&mut h, 370, 200, [0, 255, 0]);
    // Let go of, it's as it was, and still knows what it knew.
    oi_ui::reactive::batch(|| {
        page.set(0);
        t.set(Num(1.0))
    });
    h.wait(0.01);
    is(&mut h, 370, 200, [255, 0, 0]);
    assert!(h.find("1 times").is_some());
    oi_ui::reactive::batch(|| {
        page.set(1);
        t.set(Num(0.0))
    });
    h.wait(0.01);
    t.set(Num(1.0));
    h.wait(0.01);
    is(&mut h, 10, 200, [0, 255, 0]);
    assert!(!h.stage.is_dirty());
}

#[test]
fn poses_turn_and_scale() {
    let (mut h, pose) = app(|| {
        let p = Signal::new(Pose::new());
        oi_ui::element::component(Shown::props().pose(p));
        p
    });
    // 200 by 80 in the middle of the window.
    for (x, y, on) in [(105, 200, true), (200, 130, false)] {
        is(&mut h, x, y, if on { [255; 3] } else { [0; 3] })
    }
    pose.set(Pose::new().turn(0.25));
    h.wait(0.01);
    for (x, y, on) in [(105, 200, false), (200, 130, true), (155, 200, false), (165, 200, true)] {
        is(&mut h, x, y, if on { [255; 3] } else { [0; 3] })
    }
    pose.set(Pose::new().scale(0.5));
    h.wait(0.01);
    for (x, y, on) in [(140, 200, false), (160, 200, true), (200, 175, false), (200, 185, true)] {
        is(&mut h, x, y, if on { [255; 3] } else { [0; 3] })
    }
    // On its side, it's a line. Halfway there it's narrower, and its far end is lower.
    pose.set(Pose::new().tilt(0.125, 0));
    h.wait(0.01);
    for (x, y, on) in [(110, 200, false), (290, 200, false), (200, 165, true)] {
        is(&mut h, x, y, if on { [255; 3] } else { [0; 3] })
    }
    let edge = |h: &mut Harness, x| (100..200).find(|y| at(h, x, *y)[0] > 128).unwrap();
    assert!(edge(&mut h, 145).abs_diff(edge(&mut h, 255)) >= 6);
    pose.set(Pose::new().fade(0.5).shift(10, 0));
    h.wait(0.01);
    is(&mut h, 330, 200, [128; 3]);
}

#[test]
fn rows_go_to_their_new_places() {
    let (mut h, items) = app(|| {
        let i = Signal::new(vec![1, 2, 3]);
        oi_ui::element::component(Order::props().items(i));
        i
    });
    is(&mut h, 200, 20, [255, 0, 0]);
    items.set(vec![2, 3, 1]);
    h.wait(0.01);
    is(&mut h, 200, 20, [255, 0, 0]);
    h.wait(50.0);
    is(&mut h, 200, 45, [255, 0, 0]);
    is(&mut h, 200, 75, [255, 0, 0]);
    h.wait(60.0);
    is(&mut h, 200, 100, [255, 0, 0]);
    is(&mut h, 200, 20, [0, 0, 255]);
}

#[test]
fn rows_only_arrive_when_they_are_new() {
    let (mut h, items) = app(|| {
        let i = Signal::new((0..500).collect::<Vec<_>>());
        oi_ui::element::component(Feed::props().items(i));
        i
    });
    h.send(oi_ui::stage::Event::Wheel {
        x: 50.0,
        y: 50.0,
        dx: 0.0,
        dy: 1250.0,
    });
    h.wait(17.0);
    is(&mut h, 200, 200, [255, 0, 0]);
    assert!(!h.stage.is_dirty() || at(&mut h, 200, 200) == [255, 0, 0]);
    items.set((-1..500).collect());
    h.send(oi_ui::stage::Event::Wheel {
        x: 50.0,
        y: 50.0,
        dx: 0.0,
        dy: -12500.0,
    });
    h.wait(17.0);
    is(&mut h, 200, 200, [255, 0, 0]);
    items.set((-2..500).collect());
    h.send(oi_ui::stage::Event::Wheel {
        x: 50.0,
        y: 50.0,
        dx: 0.0,
        dy: -12500.0,
    });
    h.wait(50.0);
    assert!((60..200).contains(&at(&mut h, 200, 40)[0]));
    is(&mut h, 200, 200, [255, 0, 0]);
    // One that goes fades over what takes its place.
    h.wait(200.0);
    items.set((-1..500).collect());
    h.wait(300.0);
    is(&mut h, 200, 40, [255, 0, 0]);
    assert!(!h.stage.is_dirty());
}
