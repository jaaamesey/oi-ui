//! What's in view while it scrolls is there in the very frame that shows it, however far that went and however uneven the rows are. Each
//! event gets one frame here, as it does on a screen, and that's looked at before anything else happens.
#![cfg(feature = "headless")]
use oi_ui::{
    element::component,
    headless::Harness,
    paint::{Item as Paint, Rect},
    stage::{Drawn, Event},
};
use oi_ui_kit::prelude::*;

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

const RED: Color = Color::rgb(0xff0000);
/// Some are taller than the view and many hardly show, so no guess at one is ever good.
fn tall(i: usize) -> f32 {
    match (i * 7919 + 13) % 101 {
        r if r < 8 => 70.0,
        r if r < 40 => 3.0,
        r => 6.0 + (r % 17) as f32,
    }
}
fn many(s: usize) -> usize {
    s * 31 % 37
}

// Whatever is in these is red from edge to edge.
ui! {
    Row(i: usize) =
        <v w=fill bg={RED}>
            <v h={tall(i) / 2.0} />
            <v h={tall(i) / 2.0} />
        </>
    Plain(n: usize) =
        <v scroll w=fill h=fill>
            for i in 0..n { <Row i={i} /> }
        </>
    Sideways(n: usize) =
        <h scroll w=fill h=fill align=stretch>
            for i in 0..n { <v w={tall(i)} bg={RED} /> }
        </>
    Known(n: usize) =
        <v scroll w=fill h=fill>
            for i in 0..n h={tall(i)} { <v w=fill bg={RED} /> }
        </>
    Two(n: usize) =
        <v scroll w=fill h=fill>
            <v h=33 w=fill bg={RED} />
            for i in 0..n { <Row i={i} /> }
            for i in 0..n { <Row i={i + 5} /> }
            <v h=21 w=fill bg={RED} />
        </>
    /// The same, and a list in each section, of rows that are only how they look.
    Atomic(n: usize) =
        <v scroll w=fill h=fill>
            <v h=33 w=fill bg={RED} />
            for i in 0..n atomic { <Row i={i} /> }
            for s in 0..n {
                <v h=5 w=fill bg={RED} />
                for i in 0..many(s) atomic { <Row i={i + s} /> }
            }
        </>
    Sections(n: usize) =
        <v scroll w=fill h=fill>
            for s in 0..n {
                <v w=fill>
                    <v h=5 w=fill bg={RED} />
                    for i in 0..many(s) { <Row i={i + s} /> }
                    <v h=9 w=fill bg={RED} />
                </>
            }
        </>
    Loose(n: usize) =
        <v scroll w=fill h=fill>
            for s in 0..n {
                <v h=5 w=fill bg={RED} />
                for i in 0..many(s) { <Row i={i + s} /> }
            }
        </>
    Deep(n: usize) =
        <v scroll w=fill h=fill>
            for s in 0..n {
                <v w=fill>
                    <v h=5 w=fill bg={RED} />
                    for t in 0..s % 5 {
                        <v w=fill py=2 bg={RED}>
                            <v h=20 w=fill />
                            for i in 0..many(s + t) { <Row i={i + s} /> }
                        </>
                    }
                </>
            }
        </>
    Columns(n: usize) =
        <v scroll w=fill h=fill>
            for s in 0..n {
                <h w=fill>
                    <v w=60>
                        <v h=5 w=fill bg={RED} />
                        for i in 0..many(s) { <Row i={i + s} /> }
                    </>
                    <v w=30>for i in 0..many(s) / 2 { <Row i={i + s} /> }</>
                </>
            }
        </>
    Tiles(n: usize) =
        <grid scroll w=fill h=fill cols=3>
            for i in 0..3 * n { <Row i={i / 3} /> }
        </>
    TilesInSections(n: usize) =
        <v scroll w=fill h=fill>
            for s in 0..n {
                <v w=fill>
                    <v h=5 w=fill bg={RED} />
                    <grid w=fill cols=3>
                        for i in 0..3 * many(s) { <Row i={i / 3 + s} /> }
                    </>
                </>
            }
        </>
}

/// The first place along the view with nothing there, near the start of each row.
fn gap(d: &Drawn, long: f32, across: bool) -> Option<f32> {
    let boxes: Vec<Rect> = (d.frame.cmds())
        .flat_map(|c| {
            c.items
                .iter()
                .map(|i| (c.x, c.y, c.clip.rect, i.clone()))
                .collect::<Vec<_>>()
        })
        .filter_map(|(x, y, clip, i)| match i {
            Paint::Box { rect, color, .. } if color == RED => Some(rect.at(x, y).intersect(clip).grow(0.02)),
            _ => None,
        })
        .collect();
    let mut all = (0..(long * 2.0) as usize).map(|i| 0.13 + i as f32 * 0.5);
    all.find(|at| {
        let (x, y) = if across { (*at, 4.0) } else { (4.0, *at) };
        !boxes.iter().any(|b| b.contains(x, y))
    })
}

/// Every way of getting somewhere, in an order that's as good as any.
fn check<C: Fn(Signal<usize>) + Copy + 'static>(name: &str, across: bool, app: C) {
    // As much as there's time for in a frame, from hardly anything to all of it.
    for pieces in [1, 4, usize::MAX] {
        for seed in 1..4 {
            let of = std::rc::Rc::new(std::cell::Cell::new(None));
            let to = of.clone();
            let window = Window {
                w: 100.0,
                h: 60.0,
                ..Default::default()
            };
            let mut h = Harness::new(window, move |_| {
                let n = Signal::new(600);
                to.set(Some(n));
                app(n)
            });
            h.pieces_per_frame(pieces);
            let (n, mut random) = (of.get().unwrap(), Random(seed * 7 + 3));
            let (mut long, mut frames) = (if across { 100.0 } else { 60.0 }, 0);
            let mut frame = |h: &mut Harness, long: f32, event: Option<Event>, what: &str| {
                frames += 1;
                if let Some(at) = gap(h.next(event), long, across) {
                    panic!(
                        "{name}, {pieces} pieces a frame, seed {seed}: nothing at {at} in frame {frames}, after {what}"
                    )
                }
            };
            let wheel = |by: f32| {
                let (dx, dy) = if across { (by, 0.0) } else { (0.0, by) };
                Event::Wheel {
                    x: 10.0,
                    y: 10.0,
                    dx,
                    dy,
                }
            };
            let finger = |at: f32| if across { (50.0 + at, 30.0) } else { (50.0, 30.0 + at) };
            for _ in 0..40 {
                match random.below(10) {
                    0..=3 => {
                        let by =
                            random.of(&[4.0, 13.0, 37.0, 55.0, 90.0, 300.0, 700.0, 5000.0]) * random.of(&[1.0, -1.0]);
                        for _ in 0..=random.below(5) {
                            frame(&mut h, long, Some(wheel(by)), &format!("a wheel by {by}"))
                        }
                    }
                    // Away from the edges, as it can be pulled past those.
                    4..=6 => {
                        frame(&mut h, long, Some(wheel(-1e6)), "going to the start");
                        for _ in 0..3 {
                            frame(
                                &mut h,
                                long,
                                Some(wheel(random.of(&[700.0, 900.0, 1100.0]))),
                                "going away from it",
                            )
                        }
                        let by = random.of(&[3.0, 9.0, 25.0, 45.0]) * random.of(&[1.0, -1.0]);
                        let (id, touch, shift) = (1, true, false);
                        let ((x, y), mut at) = (finger(0.0), 0.0);
                        frame(&mut h, long, Some(Event::Down { id, x, y, touch, shift }), "a finger");
                        for _ in 0..4 {
                            at += by;
                            let (x, y) = finger(at);
                            frame(
                                &mut h,
                                long,
                                Some(Event::Move { id, x, y, touch }),
                                &format!("a drag by {by}"),
                            )
                        }
                        let (x, y) = finger(at);
                        frame(&mut h, long, Some(Event::Up { id, x, y, touch }), "letting go");
                        for _ in 0..random.below(50) {
                            frame(&mut h, long, None, &format!("a glide from {by}"))
                        }
                    }
                    7 => {
                        long = 40.0 + random.below(60) as f32;
                        (h.stage.window).update(|w| if across { w.w = long } else { w.h = long });
                        frame(&mut h, long, None, &format!("getting {long} long"))
                    }
                    8 => {
                        let new = 400 + random.below(300);
                        n.set(new);
                        frame(&mut h, long, None, &format!("{new} rows"))
                    }
                    _ => (0..3).for_each(|_| frame(&mut h, long, None, "nothing")),
                }
            }
        }
    }
}

macro_rules! all {
    ($($name:ident $what:ident $across:literal)*) => {$(
        #[test]
        fn $name() {
            check(stringify!($name), $across, |n| component($what::props().n(n)))
        }
    )*};
}
all! {
    rows Plain false
    rows_side_by_side Sideways true
    rows_of_known_height Known false
    two_lists Two false
    atomic_lists Atomic false
    sections Sections false
    sections_without_a_box Loose false
    sections_in_sections Deep false
    sections_of_columns Columns false
    a_grid Tiles false
    sections_of_grids TilesInSections false
}

/// The bar goes by how long everything is thought to be, which changes with every row.
#[test]
fn dragging_the_scroll_bar() {
    let window = Window {
        w: 100.0,
        h: 60.0,
        ..Default::default()
    };
    let mut h = Harness::new(window, |_| component(Sections::props().n(600)));
    let (id, x, touch, shift) = (0, 98.6, false, false);
    h.next(Some(Event::Move { id, x, y: 3.0, touch }));
    h.next(Some(Event::Down {
        id,
        x,
        y: 3.0,
        touch,
        shift,
    }));
    for i in 0..90 {
        let y = 3.0 + if i < 45 { i } else { 90 - i } as f32;
        let seen = h.next(Some(Event::Move { id, x, y, touch }));
        assert_eq!(gap(seen, 60.0, false), None, "in frame {i}")
    }
}

/// Then it's at the end there is now, at once, and not wherever that was before.
#[test]
fn far_fewer_rows_under_a_finger_or_in_a_glide() {
    for lifts in [false, true] {
        let rows = Signal::new(600);
        let window = Window {
            w: 100.0,
            h: 60.0,
            ..Default::default()
        };
        let mut h = Harness::new(window, move |_| component(Plain::props().n(rows)));
        let (id, x, touch, shift) = (1, 50.0, true, false);
        for _ in 0..4 {
            h.next(Some(Event::Wheel {
                x,
                y: 10.0,
                dx: 0.0,
                dy: 900.0,
            }));
        }
        h.next(Some(Event::Down {
            id,
            x,
            y: 50.0,
            touch,
            shift,
        }));
        for y in [40.0, 30.0, 20.0] {
            h.next(Some(Event::Move { id, x, y, touch }));
        }
        if lifts {
            h.next(Some(Event::Up { id, x, y: 20.0, touch }));
            h.next(None);
        }
        rows.set(50);
        let gap = gap(h.next(None), 60.0, false);
        // A glide goes on past the end a little, and comes back.
        assert!(
            gap.is_none_or(|at| lifts && at > 40.0),
            "gliding: {lifts}, nothing at {gap:?}"
        )
    }
}
