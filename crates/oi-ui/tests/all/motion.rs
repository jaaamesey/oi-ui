//! Motion: when it starts, and hooks written where they're used.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*};

ui! {
    Moving() =
        mut on := false
        t := ease(on, 600)
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            <text>"at {t * 100.0:.0}"</>
        </>

    /// The same, with the hook in every kind of place.
    Inline() =
        mut on := false
        half := 0.5 + ease(on, 600) * 0.5
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            <text opacity={1.0 - ease(on, 600) * 0.5}>"at {ease(on, 600) * 100.0:.0}"</>
            <text>"half {half * 100.0:.0}"</>
            <Shown at={ease(on, 600)} rest={1.0 - ease(if on { 1.0 } else { 0.0 }, 600)} />
            if ease(on, 600) > 0.99 { "there" } else if ease(on, 300) > 0.99 { "nearly" } else { "not yet" }
            match (ease(on, 600) * 2.0) as i32 {
                0 => "first half",
                _ => "second half",
            }
            for i in 0..(ease(on, 600) * 3.0) as usize { <text>"dot {i}"</> }
            <v bg={ctx(Palette).primary} h=1 />
        </>
    Shown(at: f32, rest: f32) = <text>"shown {at * 100.0:.0} left {rest * 100.0:.0}"</>
}

fn at(h: &Harness) -> f32 {
    h.find("at ").unwrap().label[3..].parse().unwrap()
}

/// Hosts stop drawing while nothing changes. What starts after that starts then, not at the last frame.
#[test]
fn starts_when_asked_however_long_it_was_still() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Window::default()
        },
        |_| oi_ui::__component(Moving::props()),
    );
    for goal in [100.0, 0.0] {
        h.wait(400.0);
        let from = at(&h);
        h.click("Go");
        assert_eq!(at(&h), from, "jumped as it started");
        h.wait(1000.0 / 60.0);
        assert!((at(&h) - from).abs() < 10.0, "skipped from {from} to {}", at(&h));
        h.wait(700.0);
        assert_eq!(at(&h), goal);
    }
}

#[test]
fn hooks_work_where_theyre_used() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 150.0,
            ..Window::default()
        },
        |_| oi_ui::__component(Inline::props()),
    );
    let has = |h: &Harness, s: &str| {
        assert!(
            h.find(s).is_some(),
            "no {s:?} in\n{}",
            oi_ui::debug::semantics(&h.stage)
        )
    };
    for s in ["at 0", "half 50", "shown 0 left 100", "not yet", "first half"] {
        has(&h, s)
    }
    h.click("Go");
    h.wait(100.0);
    let mid = at(&h);
    assert!(mid > 10.0 && mid < 60.0, "{mid}");
    h.wait(250.0);
    for s in ["nearly", "second half", "dot 0", "dot 1"] {
        has(&h, s)
    }
    h.wait(400.0);
    for s in ["at 100", "half 100", "shown 100 left 0", "there", "dot 2"] {
        has(&h, s)
    }
}

mod own {
    use super::*;
    /// An app's own function, which happens to be called what one of ours is.
    fn ease(t: f32) -> f32 {
        t * t
    }
    ui! { Curve(t = 0.5) = <text>"curve {ease(t) * 100.0:.0}"</> }
    #[test]
    fn a_function_of_the_same_name_is_left_alone() {
        let h = Harness::new(
            Window {
                w: 100.0,
                h: 100.0,
                ..Window::default()
            },
            |_| oi_ui::__component(Curve::props()),
        );
        assert!(h.find("curve 25").is_some());
    }
}

mod shapes {
    use super::*;
    ui! {
        /// Takes how it moves as a prop, as anything can.
        Mover(motion: Motion) =
            mut on := false
            <v>
                <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
                <text>"at {ease(on, motion) * 100.0:.1}"</>
            </>
    }
    /// Where it is every frame for a while after a click.
    fn run(h: &mut Harness, frames: usize) -> Vec<f32> {
        h.click("Go");
        (0..frames)
            .map(|_| {
                h.wait(16.0);
                at(h)
            })
            .collect()
    }
    fn open(m: impl Into<Motion>) -> Harness {
        let m = m.into();
        Harness::new(
            Window {
                w: 100.0,
                h: 100.0,
                ..Window::default()
            },
            |_| oi_ui::__component(Mover::props().motion(m)),
        )
    }

    ui! {
        Endless() =
            turn := ease_from(0.0, 1.0, turning(900))
            own := ease_from(0.0, 1.0, Motion::new(|ms| Some(ms / 900.0 % 1.0)))
            count := every(1)
            <v h=fill w=fill>
                <v w=10 h=10 role=progress label="turn" dx={turn * 90.0} />
                <v w=10 h=10 role=progress label="own" dx={own * 90.0} />
                <text>"{count} ms"</>
            </>
    }
    #[test]
    fn what_goes_on_for_good_is_as_smooth_after_a_year() {
        let mut h = Harness::new(
            Window {
                w: 100.0,
                h: 100.0,
                ..Window::default()
            },
            |_| oi_ui::__component(Endless::props()),
        );
        h.wait(50.0);
        for days in [0.0, 1.0, 30.0, 365.0] {
            // A whole number of rounds, so that none of the steps after it goes past the end of one.
            h.play(&[], &[days * 86_400_000.0], |_, _| ());
            let places = |h: &Harness| ["turn", "own"].map(|n| h.find(n).unwrap().rect.x);
            let mut last = places(&h);
            for _ in 0..50 {
                h.play(&[], &[8.0], |_, _| ());
                let now = places(&h);
                for (now, last) in now.into_iter().zip(last) {
                    let by = now - last;
                    assert!((by - 0.8).abs() < 0.01, "{by} in 8 ms after {days} days")
                }
                last = now
            }
            // On to the end of the round.
            h.play(&[], &[500.0], |_, _| ())
        }
        // It has been past the highest number there is by now, and still goes on.
        let count = |h: &Harness| {
            h.find(" ms")
                .unwrap()
                .label
                .trim_end_matches(" ms")
                .parse::<i32>()
                .unwrap()
        };
        let before = count(&h);
        h.play(&[], &[8.0], |_, _| ());
        assert_eq!(count(&h) - before, 8);
    }

    #[test]
    fn any_function_can_be_the_way_something_moves() {
        let went = run(&mut open(over(160, |t| t * t)), 11);
        assert!(
            (went[4] - 25.0).abs() < 0.2,
            "a quarter of the way after half the time, not {}",
            went[4]
        );
        assert_eq!(went[10], 100.0);
        // In steps, and with no end in sight until it says so.
        let went = run(
            &mut open(Motion::new(|ms| {
                (ms < 100.0).then_some(if ms < 50.0 { 0.0 } else { 0.5 })
            })),
            8,
        );
        assert_eq!((went[1], went[4], went[7]), (0.0, 50.0, 100.0));
    }

    #[test]
    fn springs_overshoot_as_much_as_they_are_told_to_and_come_to_rest() {
        let most = |bounce: f32| {
            let mut h = open(spring(300, bounce));
            let went = run(&mut h, 200);
            assert_eq!(went[199], 100.0);
            assert!(!h.stage.is_dirty());
            went.into_iter().fold(0.0, f32::max)
        };
        assert_eq!(most(0.0), 100.0);
        assert!((most(0.3) - 104.6).abs() < 0.5, "{}", most(0.3));
        assert!(most(0.6) > 120.0);
    }

    /// Turned round midway, it slows down first rather than stopping dead.
    #[test]
    fn a_change_midway_keeps_its_speed() {
        let mut h = open(spring(500, 0.0));
        let went = run(&mut h, 6);
        let speed = went[5] - went[4];
        let back = run(&mut h, 200);
        assert!(
            speed > 5.0 && (back[0] - went[5] - speed).abs() < speed * 0.5,
            "going {speed} a frame, then {}",
            back[0] - went[5]
        );
        assert_eq!(back[199], 0.0);
    }
}

ui! {
    Ways(mut on: bool) =
        t := ease(on, over(100, |t| t))
        x := ease(if on { 60 } else { 20 }, over(100, |t| t))
        <v
            w={t.between(10, 20)}
            h={t.between(2, 3.5)}
            bg={t.between("#000000", "#ffffff")}
            label="box"
            role=button
            onClick={|| on = !on}
        />
        <v w={x} h=1 label="whole" role=button onClick={|| ()} />
        <v
            w={on.ease(10, 30, over(100, |t| t))}
            h=1
            bg={on.ease("#000000", Color::rgb(0xff0000), 100)}
            label="short"
            role=button
            onClick={|| ()}
        />
        <v w={(!on).ease(5, 9, 100) * 2} h=1 label="not" role=button onClick={|| ()} />
}
#[test]
fn things_go_between_two_values() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        |_| oi_ui::element::component(Ways::props().on(false)),
    );
    let size = |h: &Harness, n: &str| {
        let r = h.get(n).rect;
        (r.w, r.h)
    };
    assert_eq!((size(&h, "box"), size(&h, "whole").0), ((10.0, 2.0), 20.0));
    assert_eq!((size(&h, "short").0, size(&h, "not").0), (10.0, 18.0));
    h.click("box");
    h.wait(50.0);
    assert!((10.25..29.75).contains(&size(&h, "short").0));
    h.wait(1000.0);
    assert_eq!((size(&h, "box"), size(&h, "whole").0), ((20.0, 3.5), 60.0));
    assert_eq!((size(&h, "short").0, size(&h, "not").0), (30.0, 10.0));
    assert_eq!(0.5.between(6, 2), Num(4.0));
    assert_eq!(Num(1.5).between(0, 10), Num(15.0));
}

/// What sets off by itself does so once it's in view, however long it has been there by then.
#[test]
fn it_sets_off_once_in_view() {
    ui! {
        Far() =
            <v scroll h=fill w=fill>
                <v h=110 />
                <Comes name="grows" />
                <Slides />
                <v enter={|t| Pose::new().fade(t).slide(t - 1.0, 0)} h=10 w=20 bg={Color::rgb(0xff0000)} />
                <v h=200 />
            </>
        Comes(name: Str) =
            t := ease_from(0.0, 1.0, over(1000, |t| t))
            <v h={t * 10.0}><text label={name}>"{name} {t * 100.0:.0}"</></>
        /// Until it has set off it's nowhere near the view.
        Slides() =
            t := ease_from(0.0, 1.0, over(1000, |t| t))
            <v dx={(t - 1.0) * 500.0} h=10>
                <text>"slides {t * 100.0:.0}"</>
            </>
    }
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Window::default()
        },
        |_| oi_ui::element::component(Far::props()),
    );
    let at = |h: &Harness, name: &str| h.get(name).label.rsplit(' ').next().unwrap().parse::<i32>().unwrap();
    h.wait(3000.0);
    assert!(!h.stage.is_dirty(), "it draws while nothing that moves is in view");
    assert_eq!((at(&h, "grows"), at(&h, "slides")), (0, 0));
    h.send(oi_ui::stage::Event::Wheel {
        x: 50.0,
        y: 50.0,
        dx: 0.0,
        dy: 15.0,
    });
    let from = h.pixels().2;
    h.wait(500.0);
    assert!((40..60).contains(&at(&h, "grows")) && (40..60).contains(&at(&h, "slides")));
    assert!(h.pixels().2 != from);
    h.wait(1000.0);
    assert_eq!((at(&h, "grows"), at(&h, "slides")), (100, 100));
    assert!(!h.stage.is_dirty())
}
