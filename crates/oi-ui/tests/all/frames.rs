//! However many frames there are, and whenever they come, everything is in the same place at the same time.
#![cfg(feature = "headless")]
use oi_ui::{
    element::component,
    headless::{Harness, same_at_any_rate},
    prelude::*,
    stage::Event::{self, *},
};

const RED: Color = Color::hex(0xff0000ff);
const BLUE: Color = Color::hex(0x0000ffff);

ui! {
    Eases() =
        mut on := false
        mut n := 0
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            <v bg={RED} w=5 h=5 dx={ease(on, 600) * 60.0} />
            <v bg={RED} w=5 h=5 dx={ease(on, spring(600, 0.4)) * 60.0} />
            <v bg={RED} w=5 h=5 dx={ease(on, over(400, |t| t * t)) * 60.0} />
            <v role=button label="More" w=10 h=10 onClick={|| n += 1} />
            <v bg={RED} w=5 h=5 dx={ease(n, spring(600, 0.2)) * 7.0} />
            <v bg={RED} w=5 h=5 dx={ease(n, thrown(400, 5)) * 7.0} />
        </>
    /// One thing after another, each some time after the last.
    Chain() =
        mut n := 0
        effect(|| {
            if n > 0 && n < 8 {
                after(37, || n += 1)
            }
        })
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| n = 1} />
            <v bg={RED} w=5 h=5 dx={ease(n, 200) * 10.0} />
        </>
    /// What goes by where something moving has got: an effect that counts, what's only there on part of the way, and an ease after an ease.
    Follows() =
        mut on := false
        t := ease(on, 500)
        mut steps := 0
        mut past := 0
        effect(|| {
            if t > 0.0 && t < 1.0 {
                steps = *steps.peek() + 1
            }
        })
        effect(|| {
            if t > 0.3 {
                past = *past.peek() + 1;
                after(90, || past = *past.peek() + 1)
            }
        })
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            <v bg={RED} w=5 h=5 dx={steps as f32 * 0.1} />
            <v bg={RED} w=5 h=5 dx={ease(past, 200) * 0.1} />
            <v bg={RED} w=5 h=5 dx={ease(t, spring(400, 0.2)) * 60.0} />
            if t > 0.4 {
                <v bg={BLUE} w=20 h=20 motion=300 enter={|t| Pose::new().shift(t.between(60, 0), 0)} />
            }
        </>
    Comes() =
        mut on := false
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            if on {
                <v
                    bg={RED}
                    w=20
                    h=20
                    motion=400
                    enter={|t| Pose::new().shift(t.between(80, 0), 0)}
                    leave={|t| Pose::new().shift(0, t.between(80, 0))}
                />
            }
        </>
    Moves() =
        mut at := 0
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| at += 1} />
            <v h=80 w=fill motion={spring(380, 0.2)} on={at}>
                <v h={at as f32 % 2.0 * 60.0} />
                <v shared="thing" bg={RED} w=20 h=20 />
            </>
        </>
    Long() =
        <v scroll h=100 w=100>
            <v h=600 bg={RED} />
        </>
    Rows() =
        <v scroll h=100 w=100>
            for i in 0..500 { <v h={8.0 + (i * 7 % 13) as f32} bg={if i % 2 == 0 { RED } else { BLUE }} /> }
        </>
    Snaps(mut at: usize = 0) =
        <v>
            <v scroll snap=start snapped={mut at} h=100 w=100>
                for i in 0..60 eager { <v h=33 bg={if i % 2 == 0 { RED } else { BLUE }} /> }
            </>
            <v bg={RED} w=5 h=5 dx={ease(at as i32, 300) * 3.0} />
            <v role=button label="Next" w=10 h=10 onClick={|| at += 2} />
        </>
    /// Rows to go through with Tab, some out of view, in a box that's in another.
    Stops(rows: usize = 40) =
        <v scroll h=100 w=100>
            <v h=60 />
            <v scroll h=80>
                for i in 0..rows {
                    <v
                        role=button
                        label="Row {i}"
                        h={14.0 + (i * 7 % 5) as f32}
                        onClick={|| ()}
                        bg={if i % 2 == 0 { RED } else { BLUE }}
                    />
                }
            </>
            <v h=200 />
            <v role=button label="Last" h=10 onClick={|| ()} />
        </>
}
macro_rules! app {
    ($c:ident $($set:tt)*) => {
        || Harness::new(Window { w: 100.0, h: 150.0, ..Window::default() }, |_| component($c::props()$($set)*))
    };
}
fn press(h: &Harness, name: &str, at: &[f64]) -> Vec<(f64, Event)> {
    let r = h.get(name).rect;
    let (id, x, y, touch) = (0, r.x + r.w / 2.0, r.y + r.h / 2.0, false);
    let down = Down {
        id,
        x,
        y,
        touch,
        shift: false,
    };
    at.iter()
        .flat_map(|t| [(*t, down.clone()), (t + 1.0, Up { id, x, y, touch })])
        .collect()
}
/// A finger, or the mouse, from `x`, `y` down by `by` in `ms`, with an event every 8.
fn swipe(t: f64, (x, y): (f32, f32), by: f32, ms: f64, touch: bool) -> Vec<(f64, Event)> {
    let (n, id) = ((ms / 8.0) as i32, touch as i32);
    let mut all = vec![(
        t,
        Down {
            id,
            x,
            y,
            touch,
            shift: false,
        },
    )];
    all.extend((1..=n).map(|i| {
        (
            t + i as f64 * 8.0,
            Move {
                id,
                x,
                y: y + by * i as f32 / n as f32,
                touch,
            },
        )
    }));
    all.push((
        t + ms + 3.0,
        Up {
            id,
            x,
            y: y + by,
            touch,
        },
    ));
    all
}
fn wheel(t: f64, dy: f32) -> (f64, Event) {
    (
        t,
        Wheel {
            x: 50.0,
            y: 50.0,
            dx: 0.0,
            dy,
        },
    )
}
fn key(t: f64, key: &str) -> (f64, Event) {
    let (key, shift) = key.strip_prefix("Shift+").map_or((key, false), |k| (k, true));
    (
        t,
        Event::Key {
            key: key.into(),
            shift,
            word: false,
        },
    )
}

#[test]
fn eases() {
    same_at_any_rate(app!(Eases), |h| press(h, "Go", &[7.0]), 800.0);
    same_at_any_rate(app!(Eases), |h| press(h, "Go", &[7.0, 157.0, 204.0]), 1000.0);
}
/// More often than there are frames, too, and more than are kept.
#[test]
fn eases_that_are_sent_on_again_and_again() {
    let many: Vec<f64> = (0..12).map(|i| 7.0 + i as f64 * 11.0).collect();
    same_at_any_rate(app!(Eases), |h| press(h, "More", &many), 1000.0);
    same_at_any_rate(app!(Eases), |h| press(h, "More", &[7.0, 11.0, 15.0]), 800.0);
}
#[test]
fn what_is_left_for_later() {
    same_at_any_rate(app!(Chain), |h| press(h, "Go", &[7.0]), 800.0)
}
#[test]
fn what_follows_something_that_moves() {
    same_at_any_rate(app!(Follows), |h| press(h, "Go", &[7.0]), 1500.0);
    same_at_any_rate(app!(Follows), |h| press(h, "Go", &[7.0, 311.0]), 1200.0);
}
/// One ease after another lags behind by about as much as either takes, however finely time goes by.
#[test]
fn an_ease_after_an_ease_keeps_up() {
    ui! {
        Twice() =
            mut on := false
            t := ease(on, 300)
            <v>
                <v role=button label="Go" w=10 h=10 onClick={|| on = true} />
                <text>"at {(ease(t, 300) * 100.0) as i32}"</>
            </>
    }
    let mut h = app!(Twice)();
    let at = |h: &Harness| h.get("at ").label[3..].parse::<i32>().unwrap();
    h.click("Go");
    h.wait(150.0);
    assert!((15..87).contains(&at(&h)), "{}", at(&h));
    h.wait(300.0);
    assert!(at(&h) >= 95, "{}", at(&h));
}
#[test]
fn what_comes_goes_and_moves() {
    same_at_any_rate(app!(Comes), |h| press(h, "Go", &[7.0, 457.0]), 1000.0);
    same_at_any_rate(app!(Moves), |h| press(h, "Go", &[7.0, 1007.0]), 2000.0);
}
/// What sets off while it's still on its way does so from where it was last seen, which depends on when that was. It ends up the same.
#[test]
fn what_turns_round_gets_there() {
    for (app, times) in [
        (app!(Comes) as fn() -> Harness, &[7.0, 157.0, 171.0, 402.0][..]),
        (app!(Moves), &[7.0, 157.0]),
    ] {
        let end = |fps: f64| {
            let mut h = app();
            h.wait(1000.0);
            let events = press(&h, "Go", times);
            let frames: Vec<f64> = (0..(2.5 * fps) as usize).map(|i| i as f64 * 1000.0 / fps).collect();
            h.play(&events, &frames, |_, _| ());
            h.pixels().2
        };
        let want = end(1000.0);
        assert!([30.0, 60.0, 144.0].iter().all(|fps| end(*fps) == want))
    }
}
#[test]
fn flings() {
    let long = app!(Long);
    same_at_any_rate(long, |_| swipe(7.0, (50.0, 90.0), -40.0, 64.0, true), 2500.0);
    // Into an edge, and thrown there from far off.
    let edge = |_: &Harness| {
        [
            swipe(7.0, (50.0, 90.0), -20.0, 64.0, true),
            swipe(107.0, (50.0, 20.0), 70.0, 40.0, true),
        ]
        .concat()
    };
    same_at_any_rate(long, edge, 1500.0);
    let far = |_: &Harness| [vec![wheel(7.0, 100.0)], swipe(27.0, (50.0, 20.0), 50.0, 40.0, true)].concat();
    same_at_any_rate(long, far, 1500.0);
    // Pulled past the start, by the content and by the bar.
    same_at_any_rate(long, |_| swipe(7.0, (50.0, 20.0), 60.0, 80.0, true), 1000.0);
    same_at_any_rate(long, |_| swipe(7.0, (99.0, 5.0), 60.0, 200.0, true), 1500.0);
    // Caught on the way.
    let caught = Down {
        id: 1,
        x: 50.0,
        y: 50.0,
        touch: true,
        shift: false,
    };
    let caught = |_: &Harness| {
        [
            swipe(7.0, (50.0, 90.0), -40.0, 64.0, true),
            vec![(207.0, caught.clone())],
        ]
        .concat()
    };
    same_at_any_rate(long, caught, 600.0);
}
/// None of them has a size until it's built, so none may be skipped.
#[test]
fn flings_through_rows() {
    let twice = |_: &Harness| {
        [
            swipe(7.0, (50.0, 90.0), -70.0, 40.0, true),
            swipe(157.0, (50.0, 90.0), -70.0, 40.0, true),
        ]
        .concat()
    };
    same_at_any_rate(app!(Rows), twice, 2500.0);
}
#[test]
fn what_snaps() {
    let snaps = app!(Snaps);
    same_at_any_rate(snaps, |_| swipe(7.0, (50.0, 90.0), -40.0, 64.0, true), 1200.0);
    same_at_any_rate(snaps, |_| swipe(7.0, (50.0, 90.0), -20.0, 200.0, true), 1200.0);
    same_at_any_rate(snaps, |_| vec![wheel(7.0, 10.0), wheel(31.0, 10.0)], 1200.0);
    same_at_any_rate(snaps, |h| press(h, "Next", &[7.0, 107.0]), 1200.0);
}
#[test]
fn keyboard_focus() {
    let keys = |_: &Harness| {
        (0..9)
            .map(|i| key(7.0 + 41.0 * i as f64, "Tab"))
            .chain([key(431.0, "Shift+Tab")])
            .collect()
    };
    same_at_any_rate(app!(Stops), keys, 1000.0);
    // Up to the last thing there is, and back.
    let ends = |_: &Harness| vec![key(7.0, "Shift+Tab"), key(150.0, "Tab"), key(900.0, "Shift+Tab")];
    same_at_any_rate(app!(Stops.rows(4)), ends, 1500.0);
}
/// How often the pointer is heard of makes no difference to where it takes things.
#[test]
fn a_bar_held_by_the_mouse_stays_with_it() {
    let ends = |every: usize| {
        let mut h = app!(Long)();
        let at = |t: usize| {
            5.0 + if t < 200 {
                t as f32 * 0.55
            } else {
                110.0 - (t - 200) as f32 * 0.2
            }
        };
        h.send(Down {
            id: 0,
            x: 99.0,
            y: 5.0,
            touch: false,
            shift: false,
        });
        for t in (every..=400).step_by(every) {
            h.wait(every as f64);
            h.send(Move {
                id: 0,
                x: 99.0,
                y: at(t),
                touch: false,
            })
        }
        h.last.as_ref().unwrap().frame.cmds().map(|c| c.y).fold(0.0, f32::min)
    };
    assert_eq!((ends(4), ends(16)), (ends(40), ends(40)))
}

ui! {
    Tall() =
        <v scroll h=100 w=100>
            <v h=20000 bg="#88aaff" />
        </>
}
/// Thrown by its bar, a list goes on for several times as far as the same finger would throw it by what's in it, but not as far as the bar
/// would take it at that speed.
#[test]
fn a_bar_can_be_thrown() {
    let glide = |x: f32, rests: f64, down: f32| {
        let mut h = app!(Tall)();
        let at = |h: &Harness| -h.last.as_ref().unwrap().frame.cmds().map(|c| c.y).fold(0.0, f32::min);
        h.send(Wheel {
            x: 50.0,
            y: 50.0,
            dx: 0.0,
            dy: 5000.0,
        });
        h.wait(200.0);
        let y = |i: usize| 27.0 + i as f32 * down;
        h.send(Down {
            id: 1,
            x,
            y: y(0),
            touch: true,
            shift: false,
        });
        h.wait(rests);
        for i in 1..=10 {
            h.wait(16.0);
            h.send(Move {
                id: 1,
                x,
                y: y(i),
                touch: true,
            })
        }
        let from = at(&h);
        h.send(Up {
            id: 1,
            x,
            y: y(10),
            touch: true,
        });
        h.wait(5000.0);
        at(&h) - from
    };
    let (row, bar) = (glide(50.0, 0.0, -1.0), glide(99.0, 200.0, 1.0));
    assert!(row > 10.0, "{row}");
    assert!((7.0..9.0).contains(&(bar / row)), "{bar} by the bar, {row} without it")
}

fn top(h: &Harness, name: &str) -> f32 {
    h.get(name).rect.y
}
/// The keyboard takes focus somewhere smoothly, never past it, and ends just where it shows.
#[test]
fn the_keyboard_glides_to_what_it_focuses() {
    let mut h = app!(Stops)();
    for _ in 0..4 {
        h.key("Tab")
    }
    h.wait(1000.0);
    let from = top(&h, "Row 3");
    // The fifth reaches past the end of the box, or of the one that's in.
    h.key("Tab");
    assert_eq!(top(&h, "Row 3"), from, "jumped");
    let mut was = from;
    let mut went = Vec::new();
    for _ in 0..40 {
        h.wait(10.0);
        let y = top(&h, "Row 3");
        assert!(y <= was, "turned round");
        went.push(was - y);
        was = y
    }
    let all: f32 = went.iter().sum();
    let soon: f32 = went[..20].iter().sum();
    assert!(
        all > 5.0 && soon > 0.95 * all && went[..5].iter().sum::<f32>() < 0.6 * all,
        "{went:?}"
    );
    let r = h.get("Row 4").rect;
    assert!((r.y + r.h - 100.0).abs() < 0.05, "{r:?}");
    assert!(!h.stage.is_dirty())
}
/// Focus that a click, a program or a screen reader moves jumps as before, and so does the keyboard's where less motion is asked for.
#[test]
fn nothing_else_glides() {
    let mut h = app!(Stops)();
    let id = |h: &Harness, n: &str| h.get(n).id;
    let last = id(&h, "Last");
    h.send(Focus(last));
    assert!(top(&h, "Last") <= 90.0);
    let mut h = app!(Stops)();
    h.stage.window.update(|w| w.reduced_motion = true);
    h.key("Shift+Tab");
    assert!(top(&h, "Last") <= 90.0)
}
#[test]
fn a_wheel_or_a_finger_stops_it() {
    for touch in [false, true] {
        let mut h = app!(Stops)();
        h.key("Shift+Tab");
        h.wait(50.0);
        let before = top(&h, "Last");
        assert!(before > 95.0, "{before}");
        h.send(if touch {
            Down {
                id: 1,
                x: 50.0,
                y: 50.0,
                touch,
                shift: false,
            }
        } else {
            wheel(0.0, 1.0).1
        });
        let by = if touch { 0.0 } else { 1.0 };
        assert!((top(&h, "Last") - before + by).abs() < 0.05);
        h.wait(500.0);
        assert!((top(&h, "Last") - before + by).abs() < 0.05)
    }
}
/// Rows on the way turn out to have other sizes than thought. It's in view in the end all the same.
#[test]
fn it_gets_there_through_rows_that_grow() {
    let mut h = app!(Stops.rows(400))();
    for _ in 0..60 {
        h.key("Tab");
        h.wait(23.0)
    }
    h.wait(1000.0);
    let on = h.stage.focused().unwrap().id;
    let r = h.get(&format!("#{on}")).rect;
    assert!(
        &*h.get(&format!("#{on}")).label == "Row 59" && r.y >= 0.0 && (r.y + r.h - 100.0).abs() < 0.05,
        "{r:?}"
    )
}
/// A function of time that goes by more than the time can't be the same at any rate, so whoever wrote it is told.
#[test]
fn a_motion_that_counts_is_told_on() {
    use std::{cell::Cell, rc::Rc};
    ui! {
        Counts(asked: Rc<Cell<f32>>) =
            mut on := false
            mut n := 0
            by := asked.clone()
            seen := asked.clone()
            <v>
                <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
                <v
                    w=5
                    h=5
                    dx={ease(
                        on,
                        Motion::new(move |ms| {
                            by.set(by.get() + 0.01);
                            (ms < 300.0).then(|| by.get())
                        }),
                    ) * 60.0}
                />
                if on {
                    <v
                        w=5
                        h=5
                        enter={move |t| {
                            seen.set(seen.get() + 1.0);
                            Pose::new().scale(t).fade(seen.get())
                        }}
                    />
                }
                if on {
                    <v
                        w=5
                        h=5
                        enter={move |t| {
                            n += 1;
                            Pose::new().scale(t)
                        }}
                    />
                }
            </>
    }
    let mut h = Harness::new(Window::default(), |_| {
        component(Counts::props().asked(Rc::new(Cell::new(0.0))))
    });
    let told = |what: &str| oi_ui::reactive::warnings().iter().filter(|w| w.contains(what)).count();
    assert_eq!((told("Motion::new"), told("enter")), (0, 0));
    h.click("Go");
    h.wait(100.0);
    assert_eq!((told("Motion::new"), told("enter")), (1, 1));
}
/// A chain of things that each ask for the next can't keep time from going on, nor does it make up for a night's sleep.
#[test]
fn time_goes_on() {
    ui! {
        Ticks() =
            mut n := 0
            effect(|| {
                let _ = n;
                after(0, || n += 1)
            })
            <text>"at {n}"</>
    }
    let mut h = app!(Ticks)();
    let at = |h: &Harness| h.get("at ").label[3..].parse::<i32>().unwrap();
    let was = at(&h);
    h.play(&[], &[1e8], |_, _| ());
    assert!((1000..1010).contains(&(at(&h) - was)), "{}", at(&h) - was)
}
