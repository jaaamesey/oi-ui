//! Where a host has asked for what scrolls to be moved, what's on screen is what drawing all of it gives, whatever is over it.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, stage::Event};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct State {
    /** What's over the list: a bar, glass, a dialog, something see-through, something turned, something blurred. */
    over: Signal<i32>,
    x: Signal<f32>,
    rows: Signal<i32>,
    round: Signal<f32>,
}

ui! {
    Scene(over: i32, x: f32, rows: i32, round: f32) =
        <v w=fill h=fill bg={linear(120, ["#ffffff", "#88aaff"])} px=2.3 py=2.3>
            <v h=fill scroll r={round} bg="#f4f4f4">
                for i in 0..rows {
                    <h
                        h=7.1
                        gap=1.3
                        px=1
                        py=1
                        bg={if i % 3 == 0 { Color::hex(0xffeeddff) } else { Color::CLEAR }}
                        onClick={|| ()}
                    >
                        <v w=4 h=4 r=full bg="#cc3366" shadow={if i % 4 == 0 { 1.0 } else { 0.0 }} />
                        <text>"Row {i}"</>
                        <v w=6 h=3.3 r=1 clip bg="#ff8800">
                            <v w=20 h=1.7 bg="#222222" dx={x} />
                        </>
                        if i == 9 {
                            <v w=4 h=4 blur=0.6>
                                <v w=4 h=4 bg="#00aa44" />
                            </>
                        }
                        if i == 17 { <v w=4 h=4 bg="#00aaff" pose={Pose::new().turn(20)} /> }
                    </>
                    if i % 6 == 5 {
                        <v h=9 scroll bg="#ddeeff">
                            <v h=30 bg={linear(180, ["#ff0000", "#0000ff"])}>
                                <text>"in it"</>
                            </>
                        </>
                    }
                    <v h=0.01 bg="#00000040" />
                }
            </>
            if over % 7 == 1 { <v h=0><v w=70 h=9 dx={x} dy=-70 bg="#223344" /></> }
            if over % 7 == 2 { <v h=0><v w=50 h=12 dx={x} dy=-68 r=4 glass=1 /></> }
            if over % 7 == 3 {
                <v h=0>
                    <v w=40 h=24 dx={x + 10.0} dy=-50 r=3 shadow=3 bg="#ffffff">
                        <text>"A dialog"</>
                    </>
                </>
            }
            if over % 7 == 4 { <v h=0><v w=80 h=80 dx=-3 dy=-79 bg="#00000040" /></> }
            if over % 7 == 5 {
                <v h=0><v w=20 h=20 dx=20 dy=-50 opacity=0.5 pose={Pose::new().turn(30)} bg="#aa00aa" /></>
            }
            if over % 7 == 6 {
                <v h=0>
                    <v w=60 h=14 dx={x} dy=-75 blur=1>
                        <v w=30 h=10 bg="#ff0000" />
                    </>
                </>
            }
        </>
}

const W: f32 = 74.0;
const H: f32 = 82.5;
fn scene(scale: f32) -> (Harness, State) {
    let window = Window {
        w: W,
        h: H,
        ..Default::default()
    };
    let from = Rc::new(Cell::new(None));
    let to = from.clone();
    let h = Harness::new(window, move |_| {
        let s = State {
            over: Signal::new(0),
            x: Signal::new(0.0),
            rows: Signal::new(30),
            round: Signal::new(0.0),
        };
        to.set(Some(s));
        oi_ui::__component(Scene::props().over(s.over).x(s.x).rows(s.rows).round(s.round))
    })
    .real_pixels(scale);
    (h, from.get().unwrap())
}

/// Hundreds of them, with changes in between and during. Pixels have to be those of drawing all of it.
#[test]
fn what_is_moved_is_as_if_drawn_from_scratch() {
    let mut moved = [0; 7];
    for (scale, mut seed) in [(4.0f32, 7u32), (5.0, 99), (6.0, 3), (7.0, 12), (12.0, 5), (4.4, 8)] {
        let (mut h, s) = scene(scale);
        h.pixels();
        for step in 0..42 {
            // Each of them for a while.
            let over = step / 6;
            if step % 6 == 0 {
                s.over.set(over as i32)
            }
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let (what, r) = ((seed >> 16) % 12, seed >> 20);
            match what {
                1 => s.x.set((r % 90) as f32 * 0.17 - 5.0),
                2 => s.rows.set(20 + (r % 20) as i32),
                3 => s.round.set((r % 3) as f32 * 2.6),
                _ => h.stage.event(
                    Event::Wheel {
                        x: 5.0 + (r % 50) as f32,
                        y: 10.0 + (r % 60) as f32,
                        dx: 0.0,
                        dy: (r % 97) as f32 * 0.31 - 11.0,
                    },
                    h.now,
                ),
            }
            for _ in 0..1 + r % 3 {
                h.wait(16.0);
                moved[over] += h.last.as_ref().unwrap().moved.is_some() as i32;
            }
            let is = h.pixels().2;
            h.stage.redraw();
            h.wait(1e-6);
            let (w, _, should) = h.pixels();
            // What's see-through is rounded twice, which may come out one apart.
            if let Some(i) = (0..is.len()).find(|i| is[*i].abs_diff(should[*i]) > 1) {
                if let Ok(d) = std::env::var("SHOTS") {
                    h.shot(format!("{d}/moves.png"))
                }
                panic!(
                    "scale {scale}, step {step}, change {what}, over {}: {}, {} is {} instead of {}",
                    s.over.peek(),
                    i / 4 % w as usize,
                    i / 4 / w as usize,
                    is[i],
                    should[i]
                )
            }
        }
    }
    // But for what covers all of it with nothing to see it by, so that all of it is drawn.
    assert!(
        moved.iter().enumerate().all(|(i, n)| *n > 10 || i == 4),
        "frames that moved something: {moved:?}"
    )
}

ui! {
    /// Something plain that's taller than the view, in a list with a line thinner than a pixel right after it.
    Plain() =
        <v w=fill h=fill bg="#ffffff">
            <v h=30 scroll>
                <v bg="#ddeeff" h=130.125>
                    for i in 0..13 { <v h=10><text>"Row {i}"</></> }
                </>
            </>
            <v h=0.01 bg={linear(90, ["#ff0000", "#0000ff"])} />
        </>
}
fn plain(scale: f32) -> Harness {
    let window = Window {
        w: 40.0,
        h: 40.0,
        ..Default::default()
    };
    Harness::new(window, |_| oi_ui::__component(Plain::props())).real_pixels(scale)
}

#[test]
fn a_thin_line_next_to_a_list_leaves_nothing_in_it() {
    for scale in [4.0f32, 5.0, 8.0] {
        let mut h = plain(scale);
        h.pixels();
        let mut moved = 0;
        for dy in [3.0, 1.25, 7.0, -2.0, 5.5, -4.0] {
            let e = Event::Wheel {
                x: 5.0,
                y: 10.0,
                dx: 0.0,
                dy,
            };
            h.stage.event(e, h.now);
            h.wait(16.0);
            moved += h.last.as_ref().unwrap().moved.is_some() as i32;
            let is = h.pixels().2;
            h.stage.redraw();
            h.wait(1e-6);
            let should = h.pixels().2;
            let off = is.iter().zip(&should).filter(|(a, b)| a.abs_diff(**b) > 1).count();
            assert_eq!(off, 0, "scale {scale}, by {dy}")
        }
        assert!(moved >= 5, "something plain is moved as well: {moved} at scale {scale}")
    }
}

/// Whatever draws on what's on screen right now would show it going along with the list and back.
#[test]
fn the_scroll_bar_does_not_go_along() {
    let mut h = plain(4.0);
    for dy in [3.0, 1.25, 7.0, -2.0, 5.5, -4.0] {
        let e = Event::Wheel {
            x: 5.0,
            y: 10.0,
            dx: 0.0,
            dy,
        };
        h.next(Some(e));
        let area = h.last.as_ref().unwrap().moved.unwrap().area;
        // It's 1 wide, 0.75 from the edge.
        assert!(area.w <= 38.25 && area.w > 37.0, "{area:?}, by {dy}")
    }
}

/// The end is halfway between two pixels here.
#[test]
fn holding_the_bar_at_the_end_moves_nothing() {
    let mut h = plain(4.0);
    let to = |h: &mut Harness, y: f32| {
        let e = Event::Move {
            id: 0,
            x: 39.0,
            y,
            touch: false,
        };
        h.stage.event(e, h.now);
        h.wait(16.0)
    };
    to(&mut h, 3.0);
    let e = Event::Down {
        id: 0,
        x: 39.0,
        y: 3.0,
        touch: false,
        shift: false,
    };
    h.stage.event(e, h.now);
    to(&mut h, 38.0);
    // It's only there at the end.
    let last = |h: &Harness| h.get("Row 12").rect.y;
    let end = last(&h);
    for i in 0..6 {
        to(&mut h, 38.0 + (i % 2) as f32);
        assert_eq!(last(&h), end)
    }
}
