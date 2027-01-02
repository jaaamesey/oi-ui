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

ui! {
    /// Lists in lists in a list, up and down and sideways.
    Nested() =
        <v w=fill h=fill px=2.3 py=2.3 bg="#ffffff">
            <v h=fill scroll gap=1.3 bg="#f4f4f4">
                for i in 0..12 {
                    <text>"Row {i}"</>
                    <h h=24.7 scroll gap=1.1 r={if i % 2 == 0 { 3.0 } else { 0.0 }} bg="#ddeeff">
                        for j in 0..9 {
                            <v w=22.3 h=fill bg={if j % 2 == 0 { Color::hex(0xffeeddff) } else { Color::CLEAR }}>
                                <text>"{i} {j}"</>
                                <v h=14.9 scroll bg="#cceecc" r={if j % 3 == 0 { 2.0 } else { 0.0 }}>
                                    for k in 0..8 {
                                        <v h=5.3 onClick={|| ()}>
                                            <text>"{j} {k}"</>
                                        </>
                                    }
                                </>
                            </>
                        }
                    </>
                }
            </>
        </>
}

/// Each of them is moved by itself, and nothing is gone through again for that while it stays in the same stretch.
#[test]
fn lists_in_lists_are_moved_too() {
    for (scale, mut seed) in [(4.0f32, 7u32), (5.0, 99), (4.4, 8), (2.75, 31)] {
        let window = Window {
            w: 60.0,
            h: 70.0,
            ..Default::default()
        };
        let mut h = Harness::new(window, |_| oi_ui::__component(Nested::props())).real_pixels(scale);
        h.pixels();
        let (mut moved, mut deep, mut same) = (0, 0, 0);
        for step in 0..60 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let r = seed >> 16;
            let by = (r % 97) as f32 * 0.071 - 2.9;
            let sideways = r % 3 == 0;
            let e = Event::Wheel {
                x: 5.0 + (r % 50) as f32,
                y: 5.0 + (r / 50 % 60) as f32,
                dx: if sideways { by } else { 0.0 },
                dy: if sideways { 0.0 } else { by },
            };
            let was = h.stage.shown().laid.clone();
            h.stage.event(e, h.now);
            if step % 4 == 3 {
                let at = (5.0 + (r % 47) as f32, 5.0 + (r % 59) as f32);
                turn(&mut h, at.0, at.1, if sideways { (0.0, by) } else { (by, 0.0) })
            }
            h.wait(16.0);
            same += Rc::ptr_eq(&was, &h.stage.shown().laid) as i32;
            if let Some(m) = &h.last.as_ref().unwrap().moved {
                moved += 1;
                deep += (m.area.h < 30.0) as i32
            }
            let is = h.pixels().2;
            h.stage.redraw();
            h.wait(1e-6);
            let (w, _, should) = h.pixels();
            if let Some(i) = (0..is.len()).find(|i| is[*i].abs_diff(should[*i]) > 1) {
                if let Ok(d) = std::env::var("SHOTS") {
                    h.shot(format!("{d}/nested.png"))
                }
                let (x, y) = (i / 4 % w as usize, i / 4 / w as usize);
                panic!(
                    "scale {scale}, step {step}: {x}, {y} is {} instead of {}",
                    is[i], should[i]
                )
            }
        }
        assert!(
            moved > 25 && deep > 10 && same > 15,
            "{moved} moved, {deep} of them in another, {same} without going through it all"
        )
    }
}

ui! {
    /// Lists that scroll sideways, in one whose edge cuts them off partway.
    Sideways(r: f32) =
        <v w=fill h=fill px=2.3 py=2.3 bg="#ffffff">
            <v h=50 scroll bg="#f4f4f4">
                for i in 0..12 {
                    if r > 0.0 { <text>"Row {i}"</> }
                    <h w={if r > 0.0 { 18.0 } else { 55.0 }} h=20 scroll r={r} bg="#ddeeff">
                        for k in 0..30 {
                            <v w=3 h=fill bg={if k % 2 == 0 { Color::hex(0x000000ff) } else { Color::CLEAR }} />
                        }
                    </>
                }
            </>
        </>
}
fn sideways(r: f32, scale: f32) -> Harness {
    let window = Window {
        w: 60.0,
        h: 70.0,
        ..Default::default()
    };
    Harness::new(window, move |_| oi_ui::__component(Sideways::props().r(r))).real_pixels(scale)
}
fn turn(h: &mut Harness, x: f32, y: f32, (dx, dy): (f32, f32)) {
    h.stage.event(Event::Wheel { x, y, dx, dy }, h.now)
}
/// Whether that's what drawing all of it gives.
fn is_right(h: &mut Harness) -> bool {
    let is = h.pixels().2;
    h.stage.redraw();
    h.wait(1e-6);
    is.iter().zip(&h.pixels().2).all(|(a, b)| a.abs_diff(*b) <= 1)
}

/// The edge that does stays on a whole pixel while the list in it may be rounded up or down.
#[test]
fn a_list_cut_off_by_another_is_right_at_that_edge() {
    for scale in [2.0, 2.75, 3.0, 4.0, 5.0, 8.0] {
        for by in [1.1, 1.2, 1.3, 1.4, 1.55, 1.7] {
            let mut h = sideways(0.0, scale);
            turn(&mut h, 10.0, 10.0, (0.0, by));
            h.wait(400.0);
            h.pixels();
            turn(&mut h, 10.0, 10.0, (3.0, 0.0));
            h.wait(16.0);
            assert!(h.last.as_ref().unwrap().moved.is_some());
            assert!(is_right(&mut h), "at scale {scale}, after {by}")
        }
    }
}

/// Only one of them is moved, and with it whatever was there of the other.
#[test]
fn lists_in_each_other_scroll_in_one_frame() {
    for by in [0.25, 0.5, 0.75, 2.0] {
        let mut h = sideways(9.0, 4.0);
        h.pixels();
        turn(&mut h, 10.0, 20.0, (5.0, 0.0));
        turn(&mut h, 10.0, 4.0, (0.0, 1.0));
        h.wait(600.0);
        h.pixels();
        turn(&mut h, 10.0, 20.0, (by, 0.0));
        turn(&mut h, 40.0, 20.0, (0.0, 0.75));
        h.wait(16.0);
        assert!(h.last.as_ref().unwrap().moved.is_some());
        assert!(is_right(&mut h), "by {by}")
    }
}

ui! {
    /// A list with no background of its own, over something uneven and after something opaque it doesn't touch.
    After() =
        <v h=10 bg="#00ff00" />
        <v h=2 />
        <v h=40 scroll>
            for i in 0..40 {
                <v h=8 w=5 bg="#ffffff" />
                <v h=2 />
            }
        </>
    /// One whose scroll bar is cut off by the one it's in, or nearly.
    Below(tall: f32) =
        <v h=4 bg="#00ff00" />
        <v h=30 scroll bg="#f4f4f4">
            <v h=10 />
            <h h={tall} scroll bg="#ddeeff">
                for k in 0..30 { <v w=6 h=fill bg={if k % 2 == 0 { Color::hex(0x000000ff) } else { Color::CLEAR }} /> }
            </>
            <v h=100 />
        </>
    Uneven(tall: f32) =
        <v w=fill h=fill bg={linear(120, ["#ff0000", "#0000ff", "#ff0000"])}>
            if tall == 0.0 { <After /> } else { <Below tall /> }
        </>
    UnevenInside() =
        <v w=fill h=fill scroll bg={linear(180, ["#ff0000", "#0000ff"])}>
            <After />
            <v h=50 />
        </>
}
#[test]
fn what_is_around_a_list_stays() {
    let window = Window {
        w: 60.0,
        h: 60.0,
        ..Default::default()
    };
    for tall in [0.0, 22.0, 23.0, 25.0, 28.0, 33.0, 40.0] {
        for inside in [false, true].into_iter().take(if tall == 0.0 { 2 } else { 1 }) {
            let mut h = Harness::new(window.clone(), move |_| {
                if inside {
                    oi_ui::__component(UnevenInside::props())
                } else {
                    oi_ui::__component(Uneven::props().tall(tall))
                }
            })
            .real_pixels(4.0);
            h.pixels();
            for by in [1.0, 1.0, 2.0] {
                turn(&mut h, 20.0, 20.0, if tall == 0.0 { (0.0, by) } else { (by, 0.0) });
                h.wait(16.0);
                // Nothing can be moved over a gradient without it.
                assert_eq!(
                    h.last.as_ref().unwrap().moved.is_some(),
                    tall > 0.0,
                    "{tall} tall, by {by}"
                );
                assert!(is_right(&mut h), "{tall} tall, by {by}, in another: {inside}")
            }
        }
    }
}

ui! {
    /// As many lists in each other as that.
    Deep(more: i32, pick: bool) =
        if more == 0 {
            <h h=14 scroll bg="#ddeeff">
                for k in 0..40 {
                    <v w=3 h=fill bg={if (k % 2 == 0) == pick { Color::hex(0x000000ff) } else { Color::CLEAR }} />
                }
            </>
        } else {
            <v
                h={10.0 + 10.0 * more as f32}
                scroll
                bg={if more % 2 == 0 { Color::hex(0xeeffeeff) } else { Color::hex(0xffeeeeff) }}
            >
                <v h=3 />
                <Deep more={more - 1} pick />
                <v h=200 />
            </>
        }
}
/// Each is rounded by itself, which adds up.
#[test]
fn lists_many_deep_are_right() {
    for (deep, scale, part) in [
        (4, 1.0, 0.45),
        (4, 2.75, -0.45),
        (6, 1.0, 0.45),
        (6, 2.0, -0.45),
        (6, 4.0, 0.3),
    ] {
        let window = Window {
            w: 60.0,
            h: 90.0,
            ..Default::default()
        };
        let pick = Signal::new(false);
        let mut h =
            Harness::new(window, move |_| oi_ui::__component(Deep::props().more(deep).pick(pick))).real_pixels(scale);
        h.pixels();
        let by = (scale.round() + part) / scale;
        for at in 0..deep {
            // Right under the next one in, which is where only this is.
            let next = if at == deep - 1 {
                14.0
            } else {
                10.0 * (deep - at) as f32
            };
            turn(&mut h, 10.0, at as f32 * (3.0 - by) + 3.0 + next + 1.0, (0.0, by));
            h.wait(400.0)
        }
        assert!(is_right(&mut h));
        turn(&mut h, 10.0, deep as f32 * (3.0 - by) + 7.0, (4.0, 0.0));
        h.wait(16.0);
        assert!(h.last.as_ref().unwrap().moved.is_some());
        assert!(is_right(&mut h), "{deep} deep at scale {scale}");
        pick.set(true);
        h.wait(16.0);
        assert!(is_right(&mut h), "{deep} deep at scale {scale}, in another colour")
    }
}
