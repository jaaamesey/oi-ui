//! Drawing what changed is the same as drawing everything.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, stage::Event};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct State {
    n: Signal<i32>,
    many: Signal<i32>,
    x: Signal<f32>,
    on: Signal<bool>,
    over: Signal<bool>,
    haze: Signal<f32>,
    text: Signal<Str>,
}

ui! {
    /// Things of every kind, in scrollers and out, with others over them.
    Scene(n: i32, many: i32, x: f32, on: bool, over: bool, haze: f32, text: Str) =
        <v w=fill h=fill bg="#ffffff" gap=1>
            <h h=8 gap=1 bg="#eeeeee" r=3>
                <v w=6 h=6 r=full bg="#ff0000" dx={x} />
                <v w=6 h=6 r=2 bg="#00ff00aa" dy={x} shadow=1 />
                <text>{text}</>
                <v w=6 h=6 r=1 bg={linear(90, ["#ff0000", "#0000ff"])} />
                <v w=6 h=6 bg="#123456" opacity={if on { 0.4 } else { 1.0 }} />
            </>
            if on {
                <h
                    h=6
                    bg="#ddeeff"
                    r=2
                    enter={|t| Pose::new().fade(t).shift(0, 4 * (1 - t))}
                    leave={|t| Pose::new().fade(t)}
                >
                    <text>"between"</>
                    <v w=5 h=5 bg="#ff00ff" dx={x * 0.5} />
                </>
            }
            <v h=40 scroll r=4 bg="#dddddd">
                for i in 0..n {
                    <h
                        h=6
                        gap=1
                        bg={if i % 2 == 0 { Color::hex(0xffeeddff) } else { Color::hex(0xddffeeff) }}
                        onClick={|| ()}
                        role=button
                        label={format!("row {}", i)}
                    >
                        for j in 0..(if i == 1 { many } else { 4 }) {
                            <v w=1 h=4 bg="#444444" dx={if j == 2 { x * 0.2 } else { 0.0 }} />
                        }
                        if i % 5 == 0 {
                            <v w=9 h=4 r=1 clip bg="#ff8800">
                                <v w=20 h=2 bg="#222222" dx={x} />
                            </>
                        } else {
                            <v w=9 h=4 r=1 clip bg="#ff8800">
                                <v w=4 h=2 bg="#222222" />
                            </>
                        }
                        if i == 2 {
                            <v w=8 h=4 blur={haze}>
                                <v w=4 h=4 bg="#ff0000" />
                                <v w=4 h=4 bg="#00ff00" />
                            </>
                        }
                        if i == 4 {
                            <v w=4 h=4 bg="#00ffff" pose={Pose::new().shift(1, 0).scale(0.75)} onClick={|| ()} />
                        }
                        if on && i == 3 {
                            <v w=4 h=4 bg="#0000ff" enter={|t| Pose::new().scale(t)} leave={|t| Pose::new().fade(t)} />
                        }
                        <v w=3 h=3 bg="#880088" dy={x * 0.1}>
                            if on && i == 0 { <v w=1 h=1 bg="#ffffff" /> }
                        </>
                    </>
                }
            </>
            if over {
                <v h=0>
                    <v w=30 h=14 dx=10 dy=-30 r=3 shadow=2 bg="#ffffff" onClick={|| ()} role=button label="over it">
                        <text>"over"</>
                    </>
                </>
            }
            <v h=20 scroll>
                <v h=50 bg={linear(180, ["#ff0000", "#0000ff"])}>
                    <text>"in it"</>
                </>
            </>
        </>

    Zone(open: bool, hit: i32) =
        t := ease(open, 200)
        <v w=fill h=fill>
            <v h=0><v w=10 h=10 dx={t.between(0, 50)} onClick={|| hit += 1} label="zone" role=button /></>
        </>
    Hole(x: f32) =
        <v w=fill h=fill>
            <v h=0><v w=10 h=10 dx={x} foreign="map" /></>
        </>
}

const W: f32 = 60.0;
const H: f32 = 82.5;
fn scene(scale: f32, moves: bool) -> (Harness, State) {
    let (to, from) = {
        let c = Rc::new(Cell::new(None));
        (c.clone(), c)
    };
    let h = Harness::new(
        Window {
            w: W,
            h: H,
            ..Default::default()
        },
        move |_| {
            let s = State {
                n: Signal::new(6),
                many: Signal::new(4),
                x: Signal::new(0.0),
                on: Signal::new(false),
                over: Signal::new(false),
                haze: Signal::new(0.0),
                text: Signal::new("hello".into()),
            };
            to.set(Some(s));
            oi_ui::__component(
                Scene::props()
                    .n(s.n)
                    .many(s.many)
                    .x(s.x)
                    .on(s.on)
                    .over(s.over)
                    .haze(s.haze)
                    .text(s.text),
            )
        },
    )
    .real_pixels(scale);
    let h = if moves { h.move_pixels() } else { h };
    (h, from.get().unwrap())
}

/// Hundreds of changes, one or a few frames apart. After each, what's shown has to be as if it was found from the start, and the
/// pixels have to be those of drawing all of it.
#[test]
fn whatever_changes_it_is_as_if_drawn_from_scratch() {
    for (scale, mut seed, moves) in [(4.0f32, 7u32, false), (4.0, 99, true), (6.0, 3, false), (5.0, 12, true)] {
        let (mut h, s) = scene(scale, moves);
        h.pixels();
        for step in 0..100 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let (what, r) = ((seed >> 16) % 10, seed >> 20);
            if step > 0 {
                match what {
                    0 => s.n.set((r % 12) as i32),
                    1 => s.x.set((r % 90) as f32 * 0.7 - 20.0),
                    2 => s.on.set(!*s.on.peek()),
                    3 => s.text.set(format!("hello {}", r % 100).into()),
                    4 => s
                        .many
                        .set([0, 1, 2, 3, 40, 41, 42, 43, 44, 45, 46, 47, 48, 60][r as usize % 14]),
                    5 => s.over.set(!*s.over.peek()),
                    6 => s.haze.set((r % 3) as f32),
                    _ => h.stage.event(
                        Event::Wheel {
                            x: 5.0,
                            y: 25.0,
                            dx: 0.0,
                            dy: (r % 60) as f32 * 0.1875 - 5.0,
                        },
                        h.now,
                    ),
                }
            }
            h.wait(16.0 * (1 + r % 3) as f64);
            let is = h.pixels().2;
            h.stage.redraw();
            h.wait(1e-6);
            let (w, _, should) = h.pixels();
            // What fades is rounded twice, which may come out one apart.
            let off = if is == should {
                None
            } else {
                (0..is.len()).find(|i| is[*i].abs_diff(should[*i]) > 1)
            };
            if let Some(i) = off {
                panic!(
                    "scale {scale}, step {step}, change {what}: {}, {} is {} instead of {}",
                    i / 4 % w as usize,
                    i / 4 / w as usize,
                    is[i],
                    should[i]
                )
            }
        }
    }
}

/// Nothing draws it, so the walk is what has to notice.
#[test]
fn what_is_not_drawn_moves_too() {
    let (open, hit, x) = (Signal::new(false), Signal::new(0), Signal::new(0.0f32));
    let mut h = Harness::new(Window::default(), move |_| {
        oi_ui::__component(Zone::props().open(open).hit(hit))
    });
    let tap = |h: &mut Harness, x: f32| {
        h.send(Event::Down {
            id: 1,
            x,
            y: 1.25,
            touch: true,
            shift: false,
        });
        h.send(Event::Up {
            id: 1,
            x,
            y: 1.25,
            touch: true,
        })
    };
    tap(&mut h, 75.0);
    h.wait(500.0);
    open.set(true);
    h.wait(1000.0);
    tap(&mut h, 51.25);
    assert_eq!(*hit.peek(), 1, "it went there a second ago");

    let mut h = Harness::new(Window::default(), move |_| oi_ui::__component(Hole::props().x(x)));
    h.wait(100.0);
    let before = h.stage.foreign()[0].rect;
    assert!(!h.stage.is_dirty());
    x.set(10.0);
    assert!(h.stage.is_dirty(), "nothing tells the host to place it again");
    h.wait(16.0);
    assert_ne!(h.stage.foreign()[0].rect, before);
}
