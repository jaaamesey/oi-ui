//! Rows of an `atomic` list against the same rows of one that isn't: whatever happens, both look the same.
use oi_ui::{
    headless::Harness,
    paint::{Cmd, Item},
    prelude::*,
    stage::Event,
    window::Window,
};

ui! {
    Lines(names: List<Str>, atomic: bool) =
        <v h=fill scroll gap=1>
            for name in names atomic={atomic} { <Line name /> }
        </>
    Line(name: Str) =
        hovered := false
        open := false
        draft := ""
        <v px=2 gap=1 r=1 bg={if hovered { "#446688" } else { "#224466" }} hover={hovered}>
            <h gap=1>
                <v
                    w=4
                    h=4
                    dx={ease(if open { 1.0 } else { 0.0 }, 200)}
                    bg="#ff8800"
                    role=button
                    label="open {name}"
                    onClick={|| open = !open}
                />
                <text>{name}</>
            </>
            if open {
                <input value={draft} label="note on {name}" w=fill />
                <v h=2 w=20 bg="#ffffff" enter={|t| Pose::new().fade(t)} leave={|t| Pose::new().fade(1 - t)} />
            }
        </>
    /// It comes to rest at one of its rows, each of another size.
    Stops(names: List<Str>, atomic: bool) =
        <v h=fill w=fill scroll snap=start gap=1>
            for name in names atomic={atomic} {
                <v w=fill h={8 + name.len() % 5 * 3} bg="#224466">
                    <text>{name}</>
                </>
            }
        </>
    /// One after the other, with something in between.
    Twice(names: List<Str>, atomic: bool) =
        <v h=fill scroll gap=1>
            for name in names atomic={atomic} { <Line name /> }
            <text>"and"</>
            for name in names atomic={atomic} { <Line name /> }
        </>
}

type Step = (&'static str, fn(&mut Harness, &List<Str>));

type App = fn(List<Str>, bool);
const LINES: App = |names, atomic| oi_ui::__component(Lines::props().names(names).atomic(atomic));
const STOPS: App = |names, atomic| oi_ui::__component(Stops::props().names(names).atomic(atomic));
const TWICE: App = |names, atomic| oi_ui::__component(Twice::props().names(names).atomic(atomic));

/// Every frame of an app that all of this happens to, one step after the other.
fn frames(app: App, atomic: bool, steps: &[Step]) -> Vec<(String, Vec<Cmd>)> {
    let names = List::from((0..40).map(|i| Str::from(format!("line {i}"))).collect::<Vec<_>>());
    let window = Window {
        w: 100.0,
        h: 80.0,
        ..Default::default()
    };
    let mut h = Harness::new(window, move |_| app(names, atomic));
    let mut out = Vec::new();
    for (what, f) in steps {
        f(&mut h, &names);
        for frame in 0..30 {
            let cmds = h.stage.shown().cmds().map(|c| c.into_owned());
            let seen: Vec<_> = cmds.filter(|c| c.bounds.area() > 0.0).collect();
            assert!(!seen.is_empty());
            out.push((format!("{what}, {frame} frames on"), seen));
            h.wait(16.0)
        }
    }
    out
}
/// Whether both look the same. Text knows only whether it's the very same, so that goes by its letters.
fn alike(a: &Item, b: &Item) -> bool {
    let letters = |i: &Item| {
        let Item::Text { text, .. } = i else { return Vec::new() };
        let mut all = Vec::new();
        text.glyphs(|g| all.push((g.font, g.make, g.id, g.size, g.x, g.y)));
        all
    };
    match (a, b) {
        (
            Item::Text {
                x,
                y,
                color,
                stroke,
                inks,
                ..
            },
            Item::Text {
                x: x2,
                y: y2,
                color: color2,
                stroke: stroke2,
                inks: inks2,
                ..
            },
        ) => (x, y, color, stroke, inks) == (x2, y2, color2, stroke2, inks2) && letters(a) == letters(b),
        _ => a == b,
    }
}
/// The first thing that isn't the same on screen, but for which element it comes from.
fn differs(a: &[(String, Vec<Cmd>)], b: &[(String, Vec<Cmd>)]) -> Option<String> {
    a.iter().zip(b).find_map(|((when, a), (_, b))| {
        if a.len() != b.len() {
            return Some(format!("{when}: {} things rather than {}", b.len(), a.len()));
        }
        a.iter().zip(b).enumerate().find_map(|(i, (a, b))| {
            let place = |c: &Cmd| (c.x, c.y, c.bounds, c.opacity);
            if place(a) != place(b) {
                return Some(format!(
                    "{when}: thing {i} is at {:?} rather than {:?}",
                    place(b),
                    place(a)
                ));
            }
            let same = a.items.len() == b.items.len() && a.items.iter().zip(b.items.iter()).all(|(a, b)| alike(a, b));
            (!same).then(|| format!("{when}: thing {i}, at {:?}, looks different", place(a)))
        })
    })
}
fn point(h: &mut Harness, x: f32, y: f32) {
    h.send(Event::Move {
        id: 0,
        x,
        y,
        touch: false,
    })
}
fn wheel(h: &mut Harness, dy: f32) {
    h.send(Event::Wheel {
        x: 50.0,
        y: 40.0,
        dx: 0.0,
        dy,
    })
}

const ALL: &[Step] = &[
    ("it starts", |_, _| ()),
    ("the pointer comes", |h, _| point(h, 50.0, 3.0)),
    ("goes on to another row", |h, _| point(h, 50.0, 21.0)),
    ("a row opens", |h, _| h.click_at(4.0, 21.0)),
    ("another does", |h, _| h.click_at(4.0, 3.0)),
    ("the pointer leaves", |h, _| h.send(Event::Leave)),
    ("something's typed in there", |h, _| {
        h.click_at(50.0, 9.0);
        assert!(h.stage.typing());
        h.text("so")
    }),
    ("and out again", |h, _| h.key("Escape")),
    ("it closes", |h, _| h.click_at(4.0, 3.0)),
    ("an item changes", |_, names| names.signals()[1].set("changed".into())),
    ("one goes", |_, names| names.remove(names.signals()[2])),
    ("one comes", |_, names| names.insert(0, "new".into())),
    ("it scrolls", |h, _| wheel(h, 60.0)),
    ("and back", |h, _| wheel(h, -60.0)),
    ("it's another width", |h, _| h.resize(60.0, 80.0)),
    ("the keyboard goes through it", |h, _| (0..3).for_each(|_| h.key("Tab"))),
];

/// All of it at once and in turn, as a row that's in use is another than one that was left alone for a while.
const SOON: &[Step] = &[
    ("an item changes", |_, names| names.signals()[1].set("changed".into())),
    ("the next does, and one goes", |_, names| {
        names.signals()[2].set("this too".into());
        names.remove(names.signals()[0])
    }),
    ("it scrolls", |h, _| wheel(h, 90.0)),
    ("one in view changes", |_, names| {
        names.signals()[12].set("far down".into())
    }),
    ("all the way", |h, _| wheel(h, 5000.0)),
    ("one of the last does", |_, names| {
        names.signals()[36].set("at the end".into())
    }),
    ("most go", |_, names| {
        (0..30).for_each(|_| names.remove(names.signals()[0]))
    }),
];
const FAR: &[Step] = &[
    ("it starts", |_, _| ()),
    ("into the second", |h, _| wheel(h, 420.0)),
    ("a little on", |h, _| wheel(h, 30.0)),
    ("the first gets shorter", |_, names| {
        (0..5).for_each(|_| names.remove(names.signals()[3]))
    }),
    ("and back", |h, _| wheel(h, -350.0)),
];
const SWIPES: &[Step] = &[
    ("it starts", |_, _| ()),
    ("a swipe", |h, _| h.swipe(50.0, 60.0, 0.0, -20.0)),
    ("a longer one", |h, _| h.swipe(50.0, 70.0, 0.0, -55.0)),
    ("and back", |h, _| h.swipe(50.0, 20.0, 0.0, 30.0)),
];

#[test]
fn whatever_happens_both_look_the_same() {
    let all = [
        ("lines", LINES, ALL),
        ("lines", LINES, SOON),
        ("two lists", TWICE, ALL),
        ("two lists", TWICE, SOON),
        ("two lists", TWICE, FAR),
        ("stops", STOPS, SWIPES),
        ("stops", STOPS, SOON),
    ];
    for (name, app, steps) in all {
        let plain = frames(app, false, steps);
        let same = differs(&plain, &frames(app, false, steps));
        assert_eq!(same, None, "{name}: it's not even the same twice");
        assert_eq!(differs(&plain, &frames(app, true, steps)), None, "{name}");
    }
}

/// How many values there are with a list on screen that nothing goes on in.
fn values(atomic: bool, steps: &[Step]) -> usize {
    let app = LINES;
    let count = || oi_ui::reactive::census().iter().map(|c| c.1).sum::<usize>();
    let before = count();
    let names = List::from((0..40).map(|i| Str::from(format!("line {i}"))).collect::<Vec<_>>());
    let window = Window {
        w: 100.0,
        h: 80.0,
        ..Default::default()
    };
    let mut h = Harness::new(window, move |_| app(names, atomic));
    for (_, f) in steps {
        f(&mut h, &names);
        h.wait(500.0)
    }
    h.wait(500.0);
    count() - before
}
#[test]
fn a_row_that_nothing_goes_on_in_keeps_next_to_nothing() {
    let (plain, atomic) = (values(false, &ALL[..1]), values(true, &ALL[..1]));
    assert!(atomic * 4 < plain, "{atomic} values rather than {plain}");
    // One that was only passed over is as it was, so it rests again.
    let passed = values(true, &[ALL[0], ALL[1], ALL[2], ALL[5]]);
    assert!(
        passed <= atomic + 2,
        "{passed} values after the pointer has gone, {atomic} before it came"
    );
}
