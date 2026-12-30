//! Time as a signal.
#![cfg(feature = "headless")]
use oi_ui::{
    headless::Harness,
    prelude::*,
    stage::{Event::Wheel, Next},
    window::Window,
};

ui! {
    Watch(later: bool) =
        seconds := every(1000)
        thirds := every(1000 / 3)
        left := (5 - seconds).max(0)
        mut ticks := 0
        effect(|| {
            if seconds > 0 {
                ticks += 1
            }
        })
        <v>
            <text>"{seconds} gone, {left} to go, {thirds} thirds"</>
            if later { <Since /> }
            <text>"{ticks} ticks"</>
        </>
    Since() =
        n := every(100)
        <text>"since {n}"</>
    Alone(mut shown: bool = true) =
        n := every(100)
        <v>
            if shown { <text>"at {n}"</> }
            <v role=button label="show" w=10 h=10 onClick={|| shown = !shown} />
        </>
    Rows() =
        <v scroll h=20 label="list">
            for i in 0..200 key=i { <Since /> }
        </>
}

fn watch(later: Signal<bool>) -> Harness {
    Harness::new(Window::default(), move |_| {
        oi_ui::element::component(Watch::props().later(later))
    })
}

/// Has it be there for `ms`, of which making a `Harness` takes some.
fn until(h: &mut Harness, ms: f64) {
    h.wait(1000.0 + 1000.0 / 60.0 + ms - h.now)
}

/// It goes by the time alone, so one long frame ends up where many short ones do.
#[test]
fn it_counts_the_time_and_not_the_frames() {
    for steps in [1, 3, 7, 40, 500] {
        let mut h = watch(Signal::new(false));
        h.get("0 gone, 5 to go, 2 thirds");
        let left = 1000.0 + 1000.0 / 60.0 + 3510.0 - h.now;
        let frames: Vec<_> = (1..=steps).map(|i| left * i as f64 / steps as f64).collect();
        h.play(&[], &frames, |_, _| {});
        h.get("3 gone, 2 to go, 10 thirds");
        h.get(if steps < 4 { " ticks" } else { "3 ticks" });
    }
}

/// Nothing is due while nobody looks. Whoever does so later finds what it is by then.
#[test]
fn it_only_goes_on_while_its_looked_at() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Alone::props()));
    until(&mut h, 1010.0);
    h.get("at 10");
    assert!(matches!(h.stage.idle(h.now), Next::At(_)));
    h.click("show");
    h.wait(200.0);
    assert!(matches!(h.stage.idle(h.now), Next::Wait), "nothing is left to wait for");
    until(&mut h, 1910.0);
    h.click("show");
    h.wait(1.0);
    h.get("at 19");
    h.wait(100.0);
    h.get("at 20");
}

/// Since whoever asks for it is there, which for a row is once it's in the list and not when it was made ready.
#[test]
fn it_counts_from_when_its_there() {
    let later = Signal::new(false);
    let mut h = watch(later);
    until(&mut h, 1500.0);
    later.set(true);
    h.wait(1.0);
    h.get("since 0");
    h.wait(110.0);
    h.get("since 1");
    h.get("1 gone");

    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Rows::props()));
    until(&mut h, 1010.0);
    h.get("since 10");
    h.send(Wheel {
        x: 5.0,
        y: 5.0,
        dx: 0.0,
        dy: 400.0,
    });
    h.wait(1.0);
    h.get("since 0");
}

/// Counting is nothing an app did, so a row that has done so is let go of like any other.
#[test]
fn rows_that_count_are_let_go_of() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Rows::props()));
    let mut nodes = Vec::new();
    for _ in 0..8 {
        h.wait(250.0);
        let says = h.stage.describe();
        let many = says.split(' ').next().and_then(|n| n.parse::<usize>().ok());
        nodes.push(many.expect("it starts with how many there are"));
        h.send(Wheel {
            x: 5.0,
            y: 5.0,
            dx: 0.0,
            dy: 100.0,
        });
    }
    assert!(nodes[7] < nodes[0] * 2, "{nodes:?}");
}
