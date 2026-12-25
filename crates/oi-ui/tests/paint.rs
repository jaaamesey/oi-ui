//! Gradients, blur and arcs, down to the pixel.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*};

const RED: Color = Color::hex(0xff0000ff);
const BLUE: Color = Color::hex(0x0000ffff);

ui! {
    Gradients() =
        <h>
            <v w=25 h=25 bg={linear(90, [RED, BLUE])} />
            <v w=25 h=25 bg={linear(180, [(RED, 0.5), (BLUE, 0.5)])} />
            <v w=25 h=25 bg={radial([RED, BLUE])} />
            <v w=25 h=25 r=full bg={linear(0, [RED, RED.alpha(0.0)])} opacity=0.5 />
        </>

    /// Everything that needs more than the pixel it's at, with something moving behind it and in it.
    Glass(x: f32, on: bool) =
        <v h=fill bg="#ffffff">
            <h h=0 align=start>
                for i in 0..10 { <v w=10 h=100 bg={if i % 2 == 0 { RED } else { BLUE }} /> }
                <fill color="#00000000" />
            </>
            <v h=0><v w=6 h=6 r=full bg="#00ff00" dx={x} dy={x} /></>
            <v h=0><v w=30 h=16 dx=55 dy=2 r=6 glass=3 squircle /></>
            <v h=0>
                <v w=40 h=20 dx=20 dy=20 r=5 backdropBlur=3 bg="#ffffff66" shadow=2>
                    <v w=4 h=4 bg="#000000" dx={x} />
                </>
            </>
            <v h=0>
                <v w=20 h=20 dx=70 dy=50 blur={if on { 2.0 } else { 0.0 }} opacity=0.8>
                    <v w=20 h=10 bg="#222222" />
                    <v w=5 h=5 backdropBlur=1 bg="#ffff0055" />
                </>
            </>
            <v h=0>
                <h w=30 h=10 dx=8 dy=64 fuse=3 gap={1.0 + x * 0.05}>
                    <v w=10 h=8 r=full glass=2 bg="#ffffff44" shadow=1 />
                    <v w=8 h=8 r=2 squircle glass=2 backdropBlur=1 bg="#00ff0044" />
                </>
            </>
            <v h=0><v w=60 h=12 dx=30 dy=46 backdropBlur={fade(180, 3, 0)} /></>
            <v h=0>
                <v w=12 h=20 dx=5 dy=36 blur={fade(0, 2, 0)}>
                    <v w=12 h=20 bg="#222222" />
                </>
            </>
            <v h=0>
                <v w=20 h=10 dx=10 dy=2 bg="#8000ff">
                    <mask><v w=10 h=10 r=full bg="#000000" dx={x * 0.2} /></>
                    <v w=3 h=3 bg="#ffff00" dx={x * 0.1} />
                </>
            </>
            <v h=0 w=20 dx=70 dy=5>
                <v scroll h=20>
                    <v h=60 bg={linear(180, [RED, BLUE])} blur=2 />
                </>
            </>
        </>

    /// Cut to a shape, by a gradient, and with a hole.
    Masks() =
        <v bg="#ffffff" h=fill>
            <v w=25 h=25 bg="#ff0000">
                <mask><v w=10 h=10 bg="#000000" /></>
            </>
            <v w=25 h=25 bg="#ff0000">
                <mask bg={linear(90, ["#000000", "#00000000"])} />
            </>
            <v w=25 h=25 bg="#ff0000">
                <mask out><v w=10 h=10 bg="#000000" /></>
                <v h=5 bg="#0000ff" onClick={|| ()} role=button label="in" />
            </>
        </>

    Near() =
        <v h=fill bg="#ffffff">
            <h fuse=5 gap=1 h=10>
                <v w=6 h=10 r=full glass=2 bg="#ff0000" />
                <v w=6 h=10 r=full glass=2 bg="#ff0000" />
            </>
            <v h=15 />
            <v h=0><v w=12 h=20 bg="#000000" /></>
            <v w=fill h=20 backdropBlur={fade(180, 5, 0)} />
        </>

    Ring() =
        <v w=25 h=25>
            <stroke w=3 from=0.0 sweep=0.25 color="#ff0000" />
        </>
}

fn open(w: f32, h: f32, scale: f32, app: impl FnOnce() + 'static) -> Harness {
    Harness::new(
        Window {
            w,
            h,
            scale,
            ..Default::default()
        },
        move |_| app(),
    )
}
fn at(p: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let i = ((y * p.0 + x) * 4) as usize;
    [p.2[i], p.2[i + 1], p.2[i + 2]]
}
fn near(a: [u8; 3], b: [u8; 3]) {
    assert!(a.iter().zip(&b).all(|(a, b)| a.abs_diff(*b) < 26), "{a:?}, not {b:?}")
}

#[test]
fn gradients_go_where_they_say() {
    let p = open(400.0, 100.0, 1.0, || oi_ui::__component(Gradients::props())).pixels();
    near(at(&p, 1, 50), [255, 0, 0]);
    near(at(&p, 98, 50), [0, 0, 255]);
    let mid = at(&p, 50, 10);
    assert!(mid[0] > 100 && mid[2] > 100, "bright all the way, not {mid:?}");
    near(at(&p, 150, 48), [255, 0, 0]);
    near(at(&p, 150, 52), [0, 0, 255]);
    near(at(&p, 250, 50), [255, 0, 0]);
    near(at(&p, 201, 50), [0, 0, 255]);
    near(at(&p, 350, 98), [255, 128, 128]);
    near(at(&p, 302, 2), [255, 255, 255]);
}

#[test]
fn an_arc_goes_as_far_as_it_says() {
    let p = open(100.0, 100.0, 1.0, || oi_ui::__component(Ring::props())).pixels();
    near(at(&p, 80, 20), [255, 0, 0]);
    near(at(&p, 20, 20), [255, 255, 255]);
    near(at(&p, 50, 50), [255, 255, 255]);
}

/// Glass that's near other glass joins it, and what shows is more blurred the higher up it is.
#[test]
fn glass_runs_together_and_blur_fades() {
    let p = open(100.0, 200.0, 1.0, || oi_ui::__component(Near::props())).pixels();
    let row = |y: u32| (0..100).map(|x| at(&p, x, y)).collect::<Vec<_>>();
    // Between the two, where neither is.
    assert!(
        row(20)[26] != [255; 3] && row(20)[70] == [255; 3],
        "{:?} {:?}",
        row(20)[26],
        row(20)[70]
    );
    // How sharp a line is.
    let sharp = |y: u32| row(y).windows(2).map(|w| w[0][0].abs_diff(w[1][0])).max().unwrap();
    let all = [102, 120, 138, 156, 178].map(sharp);
    assert!(
        all.windows(2).all(|w| w[0] < w[1]) && all[0] < 30 && all[4] > 200,
        "{all:?}"
    );
}

#[test]
fn a_mask_cuts_what_its_in() {
    let mut h = open(100.0, 300.0, 1.0, || oi_ui::__component(Masks::props()));
    let p = h.pixels();
    near(at(&p, 20, 20), [255, 0, 0]);
    near(at(&p, 60, 20), [255, 255, 255]);
    near(at(&p, 20, 60), [255, 255, 255]);
    let faded = [2, 50, 98].map(|x| at(&p, x, 150)[1]);
    assert!(
        faded[0] < 10 && faded[1].abs_diff(128) < 26 && faded[2] > 245,
        "{faded:?}"
    );
    near(at(&p, 20, 220), [255, 255, 255]);
    near(at(&p, 60, 210), [0, 0, 255]);
    near(at(&p, 60, 260), [255, 0, 0]);
    // Only looks change.
    assert!(h.get("in").rect.w == 100.0);
}

/// Blur spreads, so a change to one pixel is a change to those around it. What's redrawn in parts has to come to the same as all of it at once.
#[test]
fn blur_redrawn_in_parts_is_the_same_as_all_at_once() {
    use std::{cell::Cell, rc::Rc};
    for scale in [1.0, 2.0] {
        let signals = Rc::new(Cell::new(None));
        let give = signals.clone();
        let mut h = open(400.0, 300.0, scale, move || {
            let (x, on) = (Signal::new(0.0f32), Signal::new(true));
            give.set(Some((x, on)));
            oi_ui::__component(Glass::props().x(x).on(on))
        });
        let (x, on) = signals.get().unwrap();
        let first = h.pixels();
        let px = |x: f32, y: f32| at(&first, (x * scale) as u32, (y * scale) as u32);
        let glass = px(150.0, 150.0);
        assert!(
            glass[0] > 100 && glass[2] > 100 && glass[0] < 255 && glass[2] < 255,
            "red and blue run into each other behind glass: {glass:?}"
        );
        near(px(20.0, 250.0), [255, 0, 0]);
        let (over, edge, under) = (px(350.0, 205.0), px(350.0, 239.0), px(350.0, 275.0));
        assert!(
            over[0] < edge[0] && edge[0] < under[0],
            "a blurred edge is soft: {over:?} {edge:?} {under:?}"
        );
        for i in 1..14 {
            if i % 5 == 0 {
                on.set(i % 2 == 0)
            }
            x.set(i as f32 * 5.0);
            h.wait(16.0);
            let parts = h.pixels();
            h.stage.redraw();
            h.wait(16.0);
            let whole = h.pixels();
            let off = parts
                .2
                .iter()
                .zip(&whole.2)
                .enumerate()
                .filter(|(_, (a, b))| a.abs_diff(**b) > 1)
                .map(|(i, _)| (i as u32 / 4 % parts.0, i as u32 / 4 / parts.0))
                .next();
            assert_eq!(off, None, "at {i}, scale {scale}");
        }
    }
}

ui! {
    /// Rows of things, with something that only moves in one of them.
    Movers(n: usize, x: f32, on: bool, up: f32) =
        <v h=fill scroll>
            <v h={up} />
            for i in 0..n {
                <v w=60 h=8 opacity={if on && i == 1 { 0.5 } else { 1.0 }}>
                    for j in 0..6 { <v w=4 h=1 bg={if on && i == 2 && j == 3 { RED } else { BLUE }} /> }
                    <v w=5 h=1>
                        <v
                            w=5
                            h=1
                            bg="#ff0000"
                            dx={if i == 0 { x } else { 0.0 }}
                            onClick={|| on = !on}
                            role=button
                            label={format!("mover {}", i)}
                        />
                    </>
                    if on && i == 3 { <v w=9 h=1 bg="#ff0000" /> }
                </>
            }
        </>
}

/// Something with nothing in it that moves has only where it was and where it is drawn again, without another walk, and is
/// pressed where it is now.
#[test]
fn moving_takes_no_walk() {
    let (x, on) = (Signal::new(0.0f32), Signal::new(false));
    let mut h = Harness::new(Window::default(), move |_| {
        oi_ui::element::component(Movers::props().n(5usize).x(x).on(on).up(0.0f32))
    });
    let before = h.last.as_ref().unwrap().frame.laid.clone();
    let was = h.get("mover 0").rect;
    // So far that both in one would take longer.
    x.set(90.0);
    h.wait(16.0);
    let d = h.last.as_ref().unwrap();
    assert!(std::rc::Rc::ptr_eq(&before, &d.frame.laid), "it was all walked again");
    // Where it was and where it is, and a pixel around those.
    assert!(
        d.damage.len() == 2 && d.damage.iter().all(|r| r.w <= was.w + 2.0 && r.h <= was.h + 2.0),
        "{:?}",
        d.damage
    );
    let now = h.get("mover 0").rect;
    assert!(now.x > was.x && now.y == was.y);
    h.click_at(was.x + 1.0, was.y + 1.0);
    assert!(!on.get(), "nothing's there any more");
    h.click_at(now.right() - 1.0, now.y + 1.0);
    assert!(on.get());
}

ui! {
    /// A list in a round card with a shadow, which grows with it, in a scroller that can change its size.
    Card(n: usize, room: f32, last: i32, wide: f32, tall: f32) =
        <v w=fill h=fill bg="#ffffff">
            <v scroll h={room} pad=5>
                <v w=50 r=3 clip shadow=1 bg="#fafafa">
                    for i in 0..n {
                        <h h=5 w=fill bg="#ffccaa">
                            <v w=2 h=2 r=full border=0.25 borderColor="#222222" />
                            <text>"{i} is a row {if i == 0 { last } else { 7 }} of them"</>
                        </>
                    }
                </>
                <v h=2 w={wide} r=1 bg="#3355ff" />
                <v w=20 h={tall} r=3 clip>
                    <v h=8.5 w=fill bg="#3355ff" />
                </>
            </>
        </>
}

/// Only what differs is drawn again: the edge of a card that grew, the letters that changed, and nothing that a scroller of
/// another size doesn't cut off. And that's all there was to draw.
#[test]
fn only_what_differs_is_drawn_again() {
    let (n, room, last, wide, tall) = (
        Signal::new(6usize),
        Signal::new(70.0f32),
        Signal::new(11),
        Signal::new(25.0f32),
        Signal::new(9.0f32),
    );
    let window = || Window {
        w: 300.0,
        h: 300.0,
        ..Window::default()
    };
    let mut h = Harness::new(window(), move |_| {
        oi_ui::element::component(Card::props().n(n).room(room).last(last).wide(wide).tall(tall))
    });
    let mut step = |what: &str, most: f32, set: &dyn Fn()| {
        h.last = None;
        set();
        h.wait(16.0);
        let d = h.last.as_ref().map(|d| d.damage.clone()).unwrap_or_default();
        let area: f32 = d.iter().map(|r| r.area()).sum();
        assert!(
            (area > 0.0) == (most > 0.0) && area <= most,
            "{what}: {area} of {most}, {d:?}"
        );
        let at = (n.get(), room.get(), last.get(), wide.get(), tall.get());
        let mut fresh = Harness::new(window(), move |_| {
            oi_ui::element::component(Card::props().n(at.0).room(at.1).last(at.2).wide(at.3).tall(at.4))
        });
        let (is, should) = (h.pixels(), fresh.pixels());
        let off = is.2.iter().zip(&should.2).filter(|(a, b)| a != b).count();
        assert!(off == 0, "{what}: {off} are off, {d:?}");
    };
    step("a letter", 40.0 * 40.0, &|| last.set(12));
    step("one more letter", 230.0 * 40.0, &|| last.set(123));
    step("a longer bar", 60.0 * 24.0, &|| wide.set(32.0));
    step("corners further away", 82.0 * 38.0, &|| tall.set(13.0));
    step("another row", 300.0 * 110.0, &|| n.set(7));
    step("less room, but enough", 0.0, &|| room.set(65.0));
    step("not enough", 300.0 * 300.0, &|| room.set(30.0));
}

ui! {
    /// Things that are out of view, all but for something in them.
    Beyond(by: f32, look: i32) =
        hits := 0
        <v w=fill h=fill bg="#ffffff">
            <v h=0>
                <v h=102 />
                <v w=20 h=10 bg="#00ff00" shadow=6 shadowColor="#000000" />
            </>
            <v h=0>
                <v dx=-60 dy=5 w=20 h=20>
                    <v><v h=0><v dx={by} w=10 h=10 bg="#ff0000" role=button label="far" onClick={|| hits += 1} /></></>
                </>
            </>
            <v h=0>
                <v dx=-60 dy=40 w=20 h=10 clip>
                    <v h=0><v dx=62 w=10 h=10 bg="#0000ff" /></>
                </>
            </>
            <v h=0>
                <v dx=-60 dy=70 w=20 h=10>
                    <v h=0>
                        <v w=10 h=10 bg={if look == 1 { Color::hex(0xff00ffff) } else { Color::hex(0x00ffffff) }} />
                    </>
                </>
            </>
            <text>"pressed {hits}"</>
        </>
}
#[test]
fn what_reaches_into_view_from_outside_is_there() {
    let (to, from) = {
        let c = std::rc::Rc::new(std::cell::Cell::new(None));
        (c.clone(), c)
    };
    let mut h = Harness::new(
        Window {
            w: 400.0,
            h: 400.0,
            ..Default::default()
        },
        move |_| {
            let s = (Signal::new(10.0f32), Signal::new(0));
            to.set(Some(s));
            oi_ui::__component(Beyond::props().by(s.0).look(s.1))
        },
    );
    let (by, look) = from.get().unwrap();
    let at = |h: &mut Harness, x: usize, y: usize| {
        let (w, _, px) = h.pixels();
        let i = (y * w as usize + x) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    assert_eq!(at(&mut h, 20, 40), [255; 3], "it's still out of view");
    assert!(at(&mut h, 40, 398)[0] < 250, "the shadow of what's out of view");
    assert_eq!(at(&mut h, 12, 180), [255; 3], "cut off by what's out of view");
    by.set(62.0);
    h.wait(16.0);
    assert_eq!(
        at(&mut h, 20, 40),
        [255, 0, 0],
        "it's in view, though what it's in isn't"
    );
    h.click_at(20.0, 40.0);
    assert!(h.find("pressed 1").is_some(), "and can be pressed");
    // What's all out of view can change as much as it likes.
    h.last = None;
    look.set(1);
    h.wait(16.0);
    assert!(
        h.last.as_ref().is_none_or(|d| d.damage.is_empty()),
        "nothing on screen has changed"
    );
    by.set(10.0);
    h.wait(16.0);
    assert_eq!(at(&mut h, 20, 40), [255; 3], "it's gone again");
}

ui! {
    /// A lot in something that's cut off lower or higher.
    Cut(h: f32, r: f32) =
        <v w=fill h=fill bg="#ffffff">
            <v w=fill h={h} r={r} clip bg="#ddeeff">
                <v h=0><v w=80 h=90 dx=5 dy=2 bg="#ff8800" /></>
                <v h=0><v w=60 h=70 dx=10 dy=8 r=3 bg="#0088ff" /></>
                <Stays />
            </>
        </>
    Stays() = <v gap=2>for i in 0..12 { <text>"row {i} of what stays"</> }</>
}
#[test]
fn only_what_a_clip_uncovers_is_drawn_again() {
    for r in [0.0, 6.0] {
        let (to, from) = {
            let c = std::rc::Rc::new(std::cell::Cell::new(None));
            (c.clone(), c)
        };
        let mut h = Harness::new(
            Window {
                w: 400.0,
                h: 400.0,
                ..Default::default()
            },
            move |_| {
                let s = Signal::new(60.0f32);
                to.set(Some(s));
                oi_ui::__component(Cut::props().h(s).r(Signal::new(r)))
            },
        );
        let high = from.get().unwrap();
        h.pixels();
        for to in [70.0, 64.0, 64.5, 80.0] {
            let by = (to - *high.peek()).abs() * 4.0;
            high.set(to);
            h.wait(16.0);
            let is = h.pixels().2;
            // With round corners, those and what's between them too.
            let most = 400.0 * (by + if r > 0.0 { 2.0 * (r * 4.0 * 1.3 + 4.0) } else { 4.0 });
            let much: f32 = h.last.as_ref().unwrap().damage.iter().map(|r| r.area()).sum();
            assert!(much <= most, "r {r}, to {to}: {much} rather than at most {most}");
            h.last = None;
            h.stage.redraw();
            h.wait(1e-6);
            assert!(
                is.iter().zip(&h.pixels().2).all(|(a, b)| a.abs_diff(*b) <= 1),
                "r {r}, to {to}"
            );
        }
    }
}

ui! {
    /// Something that goes away slowly, and reaches into view from something that's out of it.
    Leaver(on: bool) =
        <v w=fill h=fill bg="#ffffff">
            <v h=104 />
            <v h=10>
                <v h=0>
                    if on {
                        <v
                            dy=-12
                            w=20
                            h=20
                            bg="#ff0000"
                            motion={over(200, |t| t)}
                            leave={|t| Pose::new().fade(1 - t)}
                        />
                    }
                </>
            </>
        </>
}
#[test]
fn what_reaches_into_view_can_take_its_time_to_leave() {
    let on = Signal::new(true);
    let mut h = Harness::new(
        Window {
            w: 400.0,
            h: 400.0,
            ..Default::default()
        },
        move |_| oi_ui::__component(Leaver::props().on(on)),
    );
    let red = |h: &mut Harness| {
        let (w, _, px) = h.pixels();
        let i = (390 * w as usize + 20) * 4;
        255 - px[i + 1]
    };
    assert_eq!(red(&mut h), 255);
    on.set(false);
    h.wait(100.0);
    assert!((60..200).contains(&red(&mut h)), "it's on its way");
    h.wait(300.0);
    assert_eq!(red(&mut h), 0, "it's gone");
}

ui! {
    /// The same line around something: its own, or that of something in it.
    Lined(own: bool, on: bool, r: f32) =
        line := if on { 0.5 } else { 0.0 }
        <v w=fill h=fill bg="#ffffff" pad=5>
            if own {
                <v w=20 h=10 r={r} bg="#ddeeff" outline={line} outlineColor="#0044cc" />
            } else {
                <v w=20 h=10 r={r} bg="#ddeeff">
                    if on { <stroke w=0.5 align=outside color="#0044cc" /> }
                </>
            }
        </>
}
#[test]
fn an_outline_comes_and_goes_without_a_walk() {
    for (scale, r) in [(1.0, 0.0f32), (1.0, 3.0), (1.5, 3.0), (2.0, 99.0)] {
        let new = |own: bool, on: Signal<bool>| {
            Harness::new(
                Window {
                    w: 200.0,
                    h: 100.0,
                    scale,
                    ..Default::default()
                },
                move |_| oi_ui::__component(Lined::props().own(own).on(on).r(r)),
            )
        };
        let [none, should] = [false, true].map(|on| new(false, Signal::new(on)).pixels().2);
        let on = Signal::new(false);
        let mut h = new(true, on);
        assert!(none == h.pixels().2, "there's nothing to see while it's 0 thick");
        let before = h.last.as_ref().unwrap().frame.laid.clone();
        on.set(true);
        h.wait(16.0);
        assert!(
            std::rc::Rc::ptr_eq(&before, &h.last.as_ref().unwrap().frame.laid),
            "it was all walked again"
        );
        assert!(should == h.pixels().2, "{scale} {r}");
        on.set(false);
        h.wait(16.0);
        assert!(none == h.pixels().2, "{scale} {r}: it's gone");
    }
}
