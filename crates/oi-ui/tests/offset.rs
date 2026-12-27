#![cfg(feature = "headless")]
//! What's in a scroller is only gone through again if it has changed. The harness checks, after every frame in a debug build, that
//! going through all of it would find just the same, to the last bit. This gives it all sorts of things to be wrong about.
use oi_ui::{headless::Harness, prelude::*, reactive::census, stage::Event};

ui! {
    Zoo(n: i32, tall: bool, open: bool, count: i32) =
        mut typed := "some"
        <v h=fill w=fill bg={Color::hex(0xeef0f4ff)} pad=2.3 gap=1.1>
            <h gap=2>
                <v w=9 h=3 bg={Color::hex(0xcc4444ff)} r=1 />
                <text>"Fixed {n}"</>
            </>
            <v h=fill w=fill>
                <v
                    h=fill
                    w=fill
                    scroll
                    r=3
                    bg={Color::hex(0xffffffff)}
                    border=0.5
                    border_color={Color::hex(0x8888ffff)}
                    pad=1.7
                    gap=1.3
                >
                    <text style=display>"Top"</>
                    for i in 0..count {
                        <h
                            gap=2
                            pad=0.7
                            r=2
                            clip={i % 3 == 0}
                            bg={if i % 2 == 0 { Color::hex(0xddeeffff) } else { Color::hex(0xffeeddff) }}
                        >
                            <v
                                w=5
                                h={if tall && i == 3 { 9.0 } else { 4.3 }}
                                r=full
                                bg={Color::hex(0x339966ff)}
                                shadow=1
                            />
                            <text>"Row {i} of {n}"</>
                            if i == 4 {
                                <v w=6 h=4 opacity=0.5 bg={Color::hex(0x0000ffff)}>
                                    <v w=10 h=2 bg={Color::hex(0xff0000ff)} />
                                </>
                            }
                            if i % 3 == 0 {
                                <v w=4 h=4 r=2 dx={n % 5} bg={Color::hex(0x00aa88ff)} />
                                <v w=8 h=5 r=1 dy={n % 3} clip bg={Color::hex(0xffff00ff)}>
                                    <h w=12 clip pad=0.3>
                                        <text>"Cut {n}"</>
                                    </>
                                </>
                            }
                            if i % 7 == 3 {
                                <v w=5 h=5 blur=0.4>
                                    <text>"dim"</>
                                </>
                            }
                            if i % 6 == 5 && tall {
                                <v
                                    w=5
                                    h=5
                                    enter={|t| Pose::new().fade(t)}
                                    leave={|t| Pose::new().fade(1 - t)}
                                    bg={Color::hex(0x880088ff)}
                                >
                                    <text>"in"</>
                                </>
                            }
                            if i == 1 { <input value={mut typed} w=16 /> }
                            if i % 5 == 2 {
                                <v w=20 h=8 scroll bg={Color::hex(0xffffffff)}>
                                    for j in 0..6 { <text>"{i}.{j}"</> }
                                </>
                            }
                        </>
                    }
                </>
                <v pin={(end, end)} dx=-3 dy=-2 w=9 h=9 r=full bg={Color::hex(0xaa00aaff)} shadow=2 opacity=0.8 />
                <v pin={(stretch, start)} h=3 bg={Color::hex(0xffffff80)} />
                if open {
                    <v pin=center w=20 h=12 r=2 bg={Color::hex(0x222222ff)} shadow=3>
                        <text color={Color::hex(0xffffffff)}>"Over"</>
                    </>
                }
            </>
        </>
}

fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

#[test]
fn what_only_moved_is_what_it_would_be_anew() {
    for case in 0..24u32 {
        let mut seed = 0x9e37_79b9 ^ (case + 1).wrapping_mul(7919);
        let out = std::rc::Rc::new(std::cell::Cell::new(None));
        let to = out.clone();
        let window = Window {
            w: 83.32,
            h: 57.75,
            ahead: (case % 2) as f32,
            ..Default::default()
        };
        let mut h = Harness::new(window, move |_| {
            let s = (Signal::new(0), Signal::new(false), Signal::new(false), Signal::new(14));
            to.set(Some(s));
            oi_ui::element::component(Zoo::props().n(s.0).tall(s.1).open(s.2).count(s.3))
        })
        .real_pixels([2.8, 5.6, 4.2][case as usize % 3]);
        let (n, tall, open, count) = out.get().unwrap();
        for step in 0..80 {
            let far = [0.357, 0.714, 1.43, 2.5, 4.64, 11.43, 1.18, 0.132][next(&mut seed) as usize % 8];
            let dy = if next(&mut seed) % 3 == 0 { -far } else { far };
            let (x, y) = (
                (next(&mut seed) % 233) as f32 * 0.357,
                10.7 + (next(&mut seed) % 120) as f32 * 0.357,
            );
            match next(&mut seed) % 24 {
                0 => n.set(step),
                1 => tall.set(!*tall.peek()),
                2 => open.set(!*open.peek()),
                3 => count.set(6 + (next(&mut seed) % 20) as i32),
                4 | 5 => h.send(Event::Move {
                    id: 0,
                    x,
                    y,
                    touch: false,
                }),
                _ => (),
            }
            h.send(Event::Wheel { x, y, dx: 0.0, dy });
            h.wait(17.0)
        }
    }
}

#[test]
fn rows_that_are_gone_leave_nothing_behind() {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let mut h = Harness::new(Window::default(), move |_| {
        let count = Signal::new(4);
        to.set(Some(count));
        oi_ui::element::component(Zoo::props().n(0).tall(false).open(false).count(count))
    });
    let count = out.get().unwrap();
    let nodes = || census().iter().map(|c| c.1).sum::<usize>();
    let mut round = || {
        count.set(20);
        h.wait(500.0);
        count.set(4);
        h.wait(500.0);
        nodes()
    };
    // What's only asked for once there are many stays with the list.
    let before = round();
    for _ in 0..5 {
        assert_eq!(round(), before);
    }
}

ui! {
    Arriving =
        <v h=fill w=fill scroll>
            for _i in 0..500 {
                <v h=10><v w=fill h=10 bg="#ff0000" enter={|t| Pose::new().fade(t)} /></>
            }
        </>
}
/// What's in a row that only scrolled into view was there all along, so it doesn't make an entrance.
#[test]
fn scrolling_to_something_is_no_entrance() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Arriving::props()));
    h.wait(1000.0);
    for _ in 0..3 {
        h.send(Event::Wheel {
            x: 50.0,
            y: 50.0,
            dx: 0.0,
            dy: 300.0,
        });
        h.wait(46.0);
        let (w, _, p) = h.pixels();
        let at = ((200 * w + 200) * 4) as usize;
        assert_eq!(p[at..at + 3], [255, 0, 0])
    }
}
