//! Drawing only what changed gives the same pixels as drawing everything, for what's cut off, blurred, posed or set in odd ways.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, paint::Rect, prelude::*, stage::Event};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct State {
    a: Signal<f32>,
    b: Signal<f32>,
    c: Signal<f32>,
    n: Signal<i32>,
    k: Signal<i32>,
    on: Signal<bool>,
    t: Signal<Str>,
    f: Signal<Str>,
}
/// With letters that overhang, join, lean on each other, or go the other way.
const WORDS: [&str; 16] = [
    "Avatar",
    "AVATAR",
    "To Wa.",
    "office",
    "offlce",
    "oflice",
    "jjgf",
    "f",
    "",
    "111",
    "711",
    "one two three four five",
    "one two three foul five",
    "fjord fjf ",
    "مرحبا",
    "ab مر cd",
];
fn hue(k: i32) -> Color {
    [Color::hex(0xcc2200ff), Color::hex(0x0044ccff), Color::hex(0x008833aa)][(k % 3) as usize]
}

ui! {
    /// Boxes, clips, blurs, masks and transitions, all of which can change their size around things that stay.
    Boxes(a: f32, b: f32, c: f32, n: i32, k: i32, on: bool, t: Str) =
        <v w=fill h=fill bg="#ffffff">
            <v h=0><v dx=2 dy=2 w={a} h={b} r=4 squircle=1 bg="#ff8800" border=0.5 borderColor="#003366" /></>
            <v h=0><v dx=52 dy=2 w={a} h=12 r=full bg="#ff880088" shadow=2 /></>
            <v h=0><v dx=2 dy=32 w=20 h={b} r=3 shadow=6 shadowColor="#000000" bg="#ddeeff" /></>
            <v h=0><v dx=30 dy=36 w={a} h={b} border=0.25 borderColor="#ff0000" /></>
            <v h=0><v dx=80 dy=36 w={a * 0.1} h={b} bg="#00aa00" /></>
            <v h=0><v dx=60 dy=32 w={a} h=9 r=2 bg={linear(90, ["#ff0000", "#0000ff"])} /></>
            // Clips that grow, round and not, around things that stay.
            <v h=0>
                <v dx=2 dy=66 w={a} h={b} r={c} clip squircle={if on { 1.0 } else { 0.0 }} bg="#eeeecc">
                    <v h=0><v dx=1 dy=1 w=12 h=8 r=1 bg="#884400" shadow=1 /></>
                    <text wrap=false color="#111111">"clipped fjg"</>
                </>
            </>
            <v h=0>
                <v dx=52 dy=66 w=40 h=24 opacity={if on { 0.7 } else { 1.0 }} blur={if k % 2 == 0 { 1.0 } else { 0.0 }}>
                    <v w={a} h={b} r={c} clip bg="#ccddee">
                        <v w=10 h=8 bg="#cc00cc" />
                        <text wrap=false>{t}</>
                    </>
                </>
            </>
            <v h=0>
                <v dx=2 dy=96 w={a} h=20 bg="#8000ff">
                    <mask><v w={b} h=20 r={c} bg="#000000" /></>
                    <v w=12 h=8 bg="#ffff00" />
                    <v w={a * 0.5} h=5 r=1 bg="#00ffff" />
                </>
            </>
            <v h=0>
                <v
                    dx=52
                    dy=96
                    w=40
                    h=20
                    pose={
                        Pose::new()
                            .shift(if on { 1.3 } else { 0.0 }, 0)
                            .fade(if k == 3 { 0.6 } else { 1.0 })
                    }
                >
                    <v w={a} h={b} r={c} clip bg="#aaffaa">
                        <v w=9 h=9 r=2 bg="#222222" shadow=1 />
                        <text wrap=false>{t}</>
                    </>
                </>
            </>
            <v h=0>
                <v
                    dx=2
                    dy=120
                    w=44
                    h=24
                    on={k}
                    motion={over(60, |t| t)}
                    enter={|t| Pose::new().fade(t).slide(1 - t, 0)}
                    leave={|t| Pose::new().slide(-t, 0)}
                    clip
                    r={c}
                >
                    <v w={a} h={b} r=3 bg={hue(k)} clip>
                        <text wrap=false>{t}</>
                        <v w=5 h=5 bg="#ffffff" />
                    </>
                </>
            </>
            <v h=0>
                <v dx=52 dy=120 h={b} w=40 scroll r={c} bg="#eeeeee">
                    for i in 0..n {
                        <h
                            h=6
                            w=fill
                            bg={hue(i)}
                            motion={over(60, |t| t)}
                            enter={|t| Pose::new().fade(t).shift(t, 0)}
                            leave={|t| Pose::new().fade(t)}
                        >
                            <v w=3 h=3 r=full bg="#ffffff" shadow=1 />
                            <text>"r{i}"</>
                        </>
                    }
                </>
            </>
        </>
    /// Text set in every way there is.
    Texts(a: f32, b: f32, n: i32, k: i32, on: bool, t: Str, mut f: Str) =
        <v w=fill h=fill bg="#ffffff">
            <v h=8>
                <text
                    wrap=false
                    size={if k == 1 { 5.0 } else { 4.0 }}
                    weight={if k == 2 { 700.0 } else { 400.0 }}
                    color={hue(k)}
                >
                    {t}
                </>
            </>
            <v h=8 w=40>
                <text w=fill align=center>{t}</>
            </>
            <v h=8 w=40>
                <text w=fill align=end underline={if on { 1.0 } else { 0.4 }} strike={a * 0.02}>{t}</>
            </>
            <v h=8 w={a}>
                <text w=fill lines=1>{t}</>
            </>
            <v h=16 w={a}>
                <text w=fill lines=2>{t}</>
            </>
            <v h=8>
                <text wrap=false inks={[(0usize, hue(0)), ((n + 1) as usize, hue(k)), ((n + 4) as usize, hue(1))]}>
                    "office {t} fluff"
                </>
            </>
            <v h=8>
                <text wrap=false color={if on { Paint::from(hue(k)) } else { linear(90, ["#ff0000", "#0000ff"]) }}>
                    {t}
                </>
            </>
            <v h=8><text wrap=false stroke={if on { 0.25 } else { 0.0 }}>{t}</></>
            <v h=10><text wrap=false>"n = {n}, " <text weight=700>{k}</> " then " <text size=5>{t}</></></>
            <v h=10 w=50 bg="#eeeeee" r=2 clip>
                <input value={mut f} placeholder="What?" w=fill label="field" />
            </>
            <v h=20 w=50 bg="#eeeeee">
                <input value={mut f} multiline w=fill label="area" />
            </>
            <v h=0>
                <v dx=50 w={a} h={b} r=3 clip bg="#ddffdd">
                    <text w=40>{t} " and more"</>
                </>
            </>
            <v h=10 blur={if on { 0.75 } else { 0.0 }}>
                <text wrap=false>{t}</>
            </>
        </>
}

const W: f32 = 100.0;
const H: f32 = 155.0;
fn scene(texts: bool, scale: f32) -> (Harness, State) {
    let (to, from) = {
        let c = Rc::new(Cell::new(None));
        (c.clone(), c)
    };
    let mut h = Harness::new(
        Window {
            w: W,
            h: H,
            ..Default::default()
        },
        move |_| {
            let s = State {
                a: Signal::new(30.0),
                b: Signal::new(20.0),
                c: Signal::new(3.0),
                n: Signal::new(3),
                k: Signal::new(0),
                on: Signal::new(false),
                t: Signal::new("Avatar".into()),
                f: Signal::new("some text".into()),
            };
            to.set(Some(s));
            if texts {
                oi_ui::__component(Texts::props().a(s.a).b(s.b).n(s.n).k(s.k).on(s.on).t(s.t).f(Mut(s.f)))
            } else {
                oi_ui::__component(Boxes::props().a(s.a).b(s.b).c(s.c).n(s.n).k(s.k).on(s.on).t(s.t))
            }
        },
    )
    .real_pixels(scale);
    if texts {
        h.click("field")
    }
    (h, from.get().unwrap())
}

/// Changes something, and says what.
fn change(h: &mut Harness, s: &State, texts: bool, seed: &mut u32) -> String {
    let mut next = || {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 16) as usize
    };
    let (what, r) = (next() % 10, next());
    match what {
        0 | 1 => {
            s.a.set([0.0, 0.5, 3.0, 8.0, 9.0, 12.0, 20.0, 20.25, 21.0, 30.0, 33.3, 38.0, 45.0][r % 13])
        }
        2 | 3 => {
            s.b.set([0.0, 0.25, 4.0, 9.0, 12.0, 16.0, 16.5, 20.0, 24.0, 27.0][r % 10])
        }
        4 => s.c.set([0.0, 1.0, 3.0, 5.5, 99.0][r % 5]),
        5 => s.n.set((r % 9) as i32),
        6 => s.k.set((r % 4) as i32),
        7 => s.on.set(!*s.on.peek()),
        8 => s.t.set(WORDS[r % 16].into()),
        _ if !texts => h.stage.event(
            Event::Wheel {
                x: 65.0,
                y: 125.0,
                dx: 0.0,
                dy: (r % 60) as f32 * 0.25 - 6.25,
            },
            h.now,
        ),
        _ => {
            let key = |key: &str, shift, word| Event::Key {
                key: key.into(),
                shift,
                word,
            };
            let e = match r % 9 {
                0 => key("ArrowLeft", true, false),
                1 => key("ArrowLeft", false, false),
                2 => key("a", false, true),
                3 => Event::Text("fi".into()),
                4 => Event::Text("W".into()),
                5 => key("Backspace", false, false),
                6 => key("ArrowRight", true, false),
                7 => key("End", false, false),
                _ => Event::Wheel {
                    x: 15.0,
                    y: 82.5,
                    dx: 0.0,
                    dy: (r % 40) as f32 * 0.25 - 5.0,
                },
            };
            h.stage.event(e, h.now)
        }
    }
    format!("{what} by {r}")
}

/// Whether what's on screen is what drawing all of it again gives. No time passes, so whatever moves stays where it is.
fn is_as_new(h: &mut Harness) -> Result<(), String> {
    // What fades is rounded twice, which may come out one apart.
    let is = h.pixels().2;
    // Without a last frame there's one now, though nothing has changed.
    h.last = None;
    h.stage.redraw();
    h.wait(1e-6);
    assert!(
        h.last
            .as_ref()
            .is_some_and(|d| d.damage == [Rect::new(0.0, 0.0, d.window.w, d.window.h)]),
        "it isn't all drawn again"
    );
    let (w, _, should) = h.pixels();
    if is == should {
        return Ok(());
    }
    let off: Vec<usize> = (0..is.len()).filter(|i| is[*i].abs_diff(should[*i]) > 1).collect();
    let Some(first) = off.first().map(|i| i / 4) else {
        return Ok(());
    };
    Err(format!(
        "{} are off by up to {}, first {}, {}",
        off.len(),
        off.iter().map(|i| is[*i].abs_diff(should[*i])).max().unwrap(),
        first % w as usize,
        first / w as usize
    ))
}

fn stays_right(texts: bool) {
    for (scale, mut seed) in [(4.0f32, 7u32), (5.0, 5), (6.0, 99), (8.0, 3)] {
        let (mut h, s) = scene(texts, scale);
        h.pixels();
        for step in 0..50 {
            let what = change(&mut h, &s, texts, &mut seed);
            h.wait(16.0 * (1 + step % 3) as f64);
            if let Err(e) = is_as_new(&mut h) {
                panic!("scale {scale}, step {step}, {what}: {e}")
            }
        }
    }
}
#[test]
fn boxes() {
    stays_right(false)
}
#[test]
fn texts() {
    stays_right(true)
}

ui! {
    /// Rounder than round, a shadow that's wider than its box is far from the edge, and lines much closer than their letters are tall.
    Odd(which: i32) =
        <v w=fill h=fill bg="#ffffff">
            <v h=0><v dx=2 dy=2 w=40 h={if which == 0 { 50.0 } else { 40.0 }} r=8 squircle=4 bg="#ff0000" /></>
            <v h=0><v dx=52 dy=8 w=30 h={if which == 1 { 44.0 } else { 34.0 }} shadow=6 shadowColor="#000000" /></>
            <v h=0><text dx=2 dy=80 wrap=false size=20 leading=4>{if which == 2 { "fjÅgjf" } else { "fjÅljf" }}</></>
            // A letter and, further on, a colour.
            <v h=0>
                <text dx=2 dy=110 wrap=false inks={[(0usize, hue(0)), (8usize, hue(if which == 3 { 1 } else { 2 }))]}>
                    {if which == 3 { "nbcdefghijkl" } else { "ubcdefghijkl" }}
                </>
            </>
        </>
}
#[test]
fn odd_ones_too() {
    for scale in [4.0, 5.0, 8.0] {
        let which = Signal::new(-1);
        let mut h = Harness::new(
            Window {
                w: W,
                h: H,
                ..Default::default()
            },
            move |_| oi_ui::__component(Odd::props().which(which)),
        )
        .real_pixels(scale);
        h.pixels();
        for turn in [0, -1, 1, -1, 2, -1, 3, -1] {
            which.set(turn);
            h.wait(16.0);
            let damage = &h.last.as_ref().unwrap().damage;
            assert!(
                damage.iter().map(|r| r.area()).sum::<f32>() < W * H * 0.5,
                "{turn} has to be drawn in parts for this to show anything: {damage:?}"
            );
            if let Err(e) = is_as_new(&mut h) {
                panic!("scale {scale}, turn {turn}: {e}")
            }
        }
    }
}
