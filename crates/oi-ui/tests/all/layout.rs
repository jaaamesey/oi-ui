//! Layout, and the claims made for it: right answers, one evaluation each, the same from any direction.
#![cfg(feature = "headless")]
use oi_ui::{
    headless::Harness,
    prelude::*,
    reactive::{computed, warnings},
    stage::{Next, Stage},
};

fn show(w: f32, h: f32, ui: impl Fn() + 'static) -> Harness {
    Harness::new(
        Window {
            w,
            h,
            ..Default::default()
        },
        move |_| ui(),
    )
}
/// x, y, w, h of every descendant that's a box, relative to the window.
fn boxes(h: &Harness) -> Vec<[f32; 4]> {
    h.stage
        .elements()
        .iter()
        .skip(1)
        .map(|e| {
            let r = h.stage.locate(e);
            [r.x, r.y, r.w, r.h]
        })
        .collect()
}

ui! {
    Rows =
        <v w=100 h=50 pad=2 gap=1>
            <v h=10 />
            <h h=fill gap=2>
                <v w=20 h=fill />
                <v w=fill h=50% />
                <v w={Len::Fill(2.0)} h=5 />
            </>
        </>

    /// The case that starts arguments: a fill inside something that fits its content.
    Pill =
        <h align=start><v pad=2><text w=fill>"Hello"</></></>

    Clamped =
        <h w=100>
            <v w=fill max_w=10 h=1 />
            <v w=fill min_w=60 h=1 />
            <v w=fill h=1 />
        </>
    Squeezed =
        <h w=60 gap=0>
            <v w=20 h=1 />
            <text>"one two three four five six seven eight nine ten"</>
        </>
    Wrapped =
        <h wrap w=50 gap=1>
            <v w=20 h=4 />
            <v w=20 h=6 />
            <v w=20 h=5 />
        </>
}

macro_rules! mount {
    ($c:ident) => {
        || oi_ui::element::component($c::props())
    };
}

#[test]
fn space_is_shared_by_weight_after_padding_and_gaps() {
    let h = show(200.0, 150.0, mount!(Rows));
    assert_eq!(
        boxes(&h),
        [
            [0.0, 0.0, 100.0, 50.0],
            [2.0, 2.0, 96.0, 10.0],
            [2.0, 13.0, 96.0, 35.0],
            [2.0, 13.0, 20.0, 35.0],
            [24.0, 21.75, 24.0, 17.5],
            [50.0, 28.0, 48.0, 5.0],
        ]
    );
}

#[test]
fn a_fill_inside_a_fit_resolves_without_a_loop() {
    let h = show(200.0, 150.0, mount!(Pill));
    let b = boxes(&h);
    assert_eq!(
        b[1][2],
        b[2][2] + 4.0,
        "the pill hugs its text, and the text fills the pill"
    );
    assert!(b[2][2] > 7.5 && b[2][2] < 15.0);
    assert!(warnings().is_empty());
}

#[test]
fn limits_give_their_slack_to_the_rest() {
    let b = boxes(&show(200.0, 150.0, mount!(Clamped)));
    assert_eq!([b[1][2], b[2][2], b[3][2]], [10.0, 60.0, 30.0]);
}

#[test]
fn text_shrinks_and_wraps_and_the_row_grows_to_hold_it() {
    let b = boxes(&show(200.0, 150.0, mount!(Squeezed)));
    assert_eq!([b[1][2], b[2][2]], [20.0, 40.0]);
    assert!(b[2][3] >= 12.0 && b[0][3] == b[2][3], "{b:?}");
}

#[test]
fn a_wrapping_row_starts_new_lines() {
    let b = boxes(&show(200.0, 150.0, mount!(Wrapped)));
    assert_eq!(b[0], [0.0, 0.0, 50.0, 12.0]);
    assert_eq!([b[1][1], b[2][1], b[3][0], b[3][1]], [1.0, 0.0, 0.0, 7.0]);
}

ui! {
    /// Content that depends on room, in a tree whose sizes depend on content.
    Responsive =
        wide := space.w > 100
        <v align=start>
            <h>
                <text>{if wide { "A long and roomy label" } else { "Short" }}</>
                <text>"!"</>
            </>
        </>

    /// A really is contradictory: A's text sets the column's width, which wraps B, whose height is what's
    /// left for A's box, which picks A's text.
    Paradox =
        <h align=start h=fill>
            <v h=fill>
                <v h=fill><A /></>
                <text>"some words that wrap when the column is narrow and take more height"</>
            </>
        </>
    A =
        tall := space.h > 100
        <text nowrap>
            {if tall {
                "narrow"
            } else {
                "a very very very very very wide line of text that widens the column"
            }}
        </>
}

#[test]
fn content_can_depend_on_room_and_is_right_in_the_same_frame() {
    let mut h = show(200.0, 150.0, mount!(Responsive));
    assert!(h.find("roomy").is_some());
    for (w, label) in [(75.0, "Short"), (100.25, "roomy"), (100.0, "Short"), (225.0, "roomy")] {
        h.resize(w, 150.0); // exactly one frame
        assert!(h.find(label).is_some(), "at {w}");
    }
    assert!(warnings().is_empty());
}

#[test]
fn a_real_contradiction_warns_and_settles_the_same_way_from_anywhere() {
    let answer = |h: &Harness| boxes(h);
    let first = answer(&show(200.0, 125.0, mount!(Paradox)));
    assert_eq!(warnings().len(), 1, "{:?}", warnings());
    assert!(warnings()[0].contains("space.h"));
    assert!(
        show(200.0, 125.0, mount!(Paradox)).find("narrow").is_some(),
        "unbounded room counts as tall"
    );
    // Arriving by resizing, and asking different questions first, changes nothing.
    let mut h = show(75.0, 50.0, mount!(Paradox));
    for (w, tall) in [(125.0, 225.0), (225.0, 75.0), (200.0, 125.0)] {
        h.resize(w, tall)
    }
    assert_eq!(answer(&h), first);
    let mut h = show(200.0, 25.0, mount!(Paradox));
    h.stage.window.update(|w| w.h = 125.0);
    for e in h.stage.elements().iter().rev() {
        oi_ui::reactive::untrack(|| (e.nat_h(), e.max_w()));
    }
    h.wait(20.0);
    assert_eq!(answer(&h), first);
}

ui! {
    Many(window: Window) =
        rows := (0..200).map(|i| i).collect::<Vec<i32>>()
        <v>
            for r in rows {
                <h px=2 py=1>
                    <text>"row {r}"</>
                </>
            }
            <text>{if window.dark { "dark" } else { "light" }}</>
        </>
}

#[test]
fn a_change_reaches_only_what_depends_on_it() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 1250.0,
            ..Default::default()
        },
        |w| oi_ui::element::component(Many::props().window(w)),
    );
    let before = computed();
    h.stage.window.update(|w| w.dark = true);
    h.wait(17.0);
    let one = computed() - before;
    assert!(one < 25, "one text changed among 200 rows, but {one} computations ran");
    assert_eq!(h.last.as_ref().unwrap().damage.len(), 1);
    let before = computed();
    h.wait(200.0);
    assert_eq!(computed(), before, "nothing runs while nothing changes");
}

ui! {
    Clocks(a: i32, b: i32) =
        <v h=fill justify=between>
            <text>"{a}"</>
            <text place=end>"{b}"</>
        </>
}

#[test]
fn far_corners_redraw_as_separate_small_regions() {
    let set = std::rc::Rc::new(std::cell::Cell::new(None));
    let put = set.clone();
    let mut h = Harness::new(Window::default(), move |_| {
        let (a, b) = (Signal::new(1), Signal::new(1));
        put.set(Some((a, b)));
        oi_ui::element::component(Clocks::props().a(a).b(b));
    });
    let (a, b) = set.get().unwrap();
    a.set(2);
    b.set(2);
    h.wait(17.0);
    let damage = &h.last.as_ref().unwrap().damage;
    assert_eq!(damage.len(), 2);
    assert!(damage.iter().all(|d| d.area() < 125.0), "{damage:?}");
}

#[test]
fn every_property_is_solved_once_per_frame() {
    use oi_ui::reactive::watch_repeats;
    watch_repeats();
    for app in [
        mount!(Rows),
        mount!(Pill),
        mount!(Clamped),
        mount!(Squeezed),
        mount!(Wrapped),
        mount!(Responsive),
    ] {
        let mut h = show(200.0, 150.0, app);
        for w in [75.0, 100.25, 100.0, 225.0] {
            watch_repeats();
            h.resize(w, 75.0);
            let (most, name) = watch_repeats();
            assert!(most <= 1, "`{name}` ran {most} times in one frame at {w}");
        }
    }
}

ui! {
    Field =
        mut text := ""
        mut focused := true
        <v w=100 h=20>
            <input value={mut text} focus={mut focused} w=fill h=10 />
        </>
}

/// Events settle the graph themselves, so the stage has to remember that the picture is still old.
#[test]
fn typing_asks_for_a_frame_and_the_caret_blinks() {
    let mut s = Stage::new(Window::default(), |_| mount!(Field)());
    // It only asks for the focus once it's there, so it has that from the next frame on.
    assert!(s.draw(0.0).is_some());
    s.draw(0.5);
    assert!(!s.is_dirty());
    s.event(oi_ui::stage::Event::Text("a".into()), 1.0);
    assert!(s.is_dirty());
    assert!(s.draw(2.0).is_some() && s.draw(3.0).is_none());
    assert!(s.draw(600.0).is_some(), "the caret goes out");
    assert!(s.draw(1100.0).is_some(), "and comes back");
    s.event(oi_ui::stage::Event::Text("b".into()), 1400.0);
    assert!(s.draw(1401.0).is_some());
    assert_eq!(
        s.idle(1401.0),
        Next::At(1930.0),
        "it stays for as long after each letter"
    );
}

ui! {
    /// An ordinary responsive grid: cards share each line, and what's in them depends on their width.
    Grid =
        <h wrap w=100 gap=2>
            <v w=45%><Tile /></>
            <v w=45%><Tile /></>
            <v w=fill min_w=60 h=5 />
            <v w=fill min_w=30 h=5 />
        </>
    Tile =
        <text nowrap>{if space.w > 40 { "a tile with plenty of room" } else { "tile" }}</>
}

#[test]
fn a_wrapping_row_shares_its_lines_and_its_tiles_can_ask_how_wide_they_are() {
    let h = show(200.0, 150.0, mount!(Grid));
    assert!(h.find("plenty").is_some() && warnings().is_empty(), "{:?}", warnings());
    let b = boxes(&h);
    let tops: Vec<_> = [1, 3, 5, 6].iter().map(|i| [b[*i][0], b[*i][2]]).collect();
    assert_eq!(
        tops,
        [[0.0, 45.0], [47.0, 45.0], [0.0, 60.0], [62.0, 38.0]].map(|[x, w]: [f32; 2]| [x, w]),
        "{b:?}"
    );
}

ui! {
    /// Asking for room from an effect, while the interface is still being put together.
    Logged =
        <h w=fill>
            <v w=fill><Logger /></>
            <v w=100 />
        </>
    Logger =
        mut seen := 0.0
        effect(|| seen = space.w.0)
        <text>"room {seen}"</>

    /// The wrong way round: whether there's room depends on what's shown, which depends on that.
    Dithering =
        mut compact := false
        <h w=fill h=5>
            <v w=fill><Meter compact={mut compact} /></>
            <text nowrap>
                {if compact {
                    "x"
                } else {
                    "a long label that takes up a great deal of room in the row"
                }}
            </>
        </>
    Meter(mut compact: bool) =
        effect(|| compact = space.w < 120)
        <text nowrap>"m"</>

    /// Nothing here bends, so what's left of the height is plain.
    Panel =
        <h h=fill align=start>
            <v h=fill>
                <icon path="M0 0 L1 1" size=5 />
                <text nowrap>"A few words"</>
                <v h=fill><Body /></>
            </>
        </>
    Body = <text nowrap>{if space.h > 100 { "tall" } else { "short" }}</>

    Page =
        <v scroll h=fill>
            <Screenful />
        </>
    Screenful = <v min_h={space.h}><text>"page"</></>
}

#[test]
fn an_effect_can_ask_for_room_from_the_start() {
    assert!(show(200.0, 150.0, mount!(Logged)).find("room 100").is_some());
}

#[test]
fn effects_that_set_each_other_off_are_stopped_with_a_warning() {
    let mut h = show(200.0, 150.0, mount!(Dithering));
    assert!(
        warnings().iter().any(|w| w.contains("infinite effect loop")),
        "{:?}",
        warnings()
    );
    let before = boxes(&h);
    h.wait(200.0);
    assert_eq!(boxes(&h), before, "and the picture holds still");
}

#[test]
fn room_is_known_wherever_nothing_bends_and_inside_a_scroller() {
    assert!(
        show(200.0, 150.0, mount!(Panel)).find("tall").is_some() && warnings().is_empty(),
        "{:?}",
        warnings()
    );
    let h = show(200.0, 150.0, mount!(Page));
    assert_eq!(boxes(&h)[1][3], 150.0);
}

ui! {
    Filled(rows: u32) =
        <v scroll h=fill>
            <v h=10 />
            <v h=fill label="Rest" role=button>
                for r in 0..rows { <v h=10 /> }
            </>
        </>
}
#[test]
fn a_fill_in_a_scroller_takes_the_rest_of_the_view_or_more() {
    for (rows, tall) in [(1, 40.0), (9, 90.0)] {
        let h = Harness::new(
            Window {
                w: 25.0,
                h: 50.0,
                ..Default::default()
            },
            move |_| oi_ui::element::component(Filled::props().rows(rows)),
        );
        assert_eq!(h.get("Rest").rect.h, tall);
    }
}

/// Sizes sign up for what they read, and only for what they read the last time.
#[test]
fn a_size_forgets_what_it_no_longer_reads() {
    ui! {
        Either(first: bool, a: Num, b: Num) =
            <h w=100 h=10>
                <v w={if first { Len::U(a.0) } else { Len::U(b.0) }} h=1 />
                <v w=fill h=1 />
            </>
    }
    let (first, a, b) = oi_ui::reactive::root(|| (Signal::new(true), Signal::new(Num(10.0)), Signal::new(Num(20.0))));
    let mut h = show(200.0, 150.0, move || {
        oi_ui::element::component(Either::props().first(first).a(a).b(b))
    });
    let mut widths = |f: &dyn Fn()| {
        let before = computed();
        f();
        h.wait(0.0);
        (boxes(&h)[1][2], computed() - before > 0)
    };
    assert_eq!(widths(&|| b.set(Num(30.0))), (10.0, false));
    assert_eq!(widths(&|| first.set(false)), (30.0, true));
    assert_eq!(widths(&|| a.set(Num(15.0))), (30.0, false));
    assert_eq!(widths(&|| b.set(Num(5.0))), (5.0, true));
    assert_eq!(widths(&|| first.set(true)), (15.0, true));
    assert_eq!(widths(&|| a.set(Num(12.0))), (12.0, true));
}

ui! {
    /// Fields of every kind, in something that scrolls and has more in it than fits, as in most apps.
    Carets(mut text: Str, kind: usize) =
        mut focused := true
        <v h=fill scroll>
            if kind == 0 { <input focus={mut focused} value={mut text} placeholder="What needs doing?" w=75 /> }
            if kind == 1 { <input focus={mut focused} value={mut text} multiline w=30 /> }
            if kind == 2 {
                <v r=4 clip pad=2 bg="#eeeeee">
                    <input focus={mut focused} value={mut text} w=20 />
                </>
            }
            if kind == 3 {
                <v h=40>
                    <v h=20 scroll>
                        <input focus={mut focused} value={mut text} multiline w=30 />
                        <v h=50 />
                    </>
                </>
            }
            if kind == 4 {
                <layer align=center justify=center>
                    <v pad=4 r=4 bg="#ffffff" shadow=2>
                        <input focus={mut focused} value={mut text} placeholder="Name" w=50 />
                    </>
                </>
            }
            for i in 0..50 { <text>"row {i}"</> }
        </>
}

/// Whatever it's in and whatever else is on screen, only the caret is drawn again.
#[test]
fn a_blink_redraws_only_the_caret() {
    for kind in 0..5 {
        for text in ["", "Milk", "Milk and bread and butter and jam and honey"] {
            for selected in [false, true] {
                let mut h = Harness::new(Window::default(), move |_| {
                    oi_ui::element::component(Carets::props().text(Str::from(text)).kind(kind))
                });
                if selected {
                    h.key("Shift+ArrowLeft")
                }
                h.wait(600.0);
                for _ in 0..4 {
                    h.wait(530.0);
                    let damage = &h.last.as_ref().unwrap().damage;
                    assert!(
                        damage.len() == 1 && damage[0].w <= 1.0 && damage[0].h < 10.0,
                        "{kind} {text:?} {selected}: {damage:?}"
                    );
                }
            }
        }
    }
}

/// Whatever comes, goes, moves or swaps places, what differs is inside what's redrawn.
#[test]
fn damage_covers_every_difference() {
    use oi_ui::paint::{Clip, Cmd, Rect, damage};
    // As low as they are, or two that are close would be cheaper as one.
    let screen = Rect::new(0.0, 0.0, 250.0, 2.5);
    let items = std::rc::Rc::new(oi_ui::paint::Items::new());
    let cmd = |id: u32, x: f32| {
        let r = Rect::new(x, 0.0, 2.5, 2.5);
        Cmd {
            id,
            items: items.clone(),
            x,
            y: 0.0,
            clip: Clip {
                rect: screen,
                shape: screen,
                r: 0.0,
                smooth: 0.0,
            },
            opacity: 1.0,
            bounds: r,
            layer: None,
            whole: None,
            spread: 0.0,
        }
    };
    let old: Vec<Cmd> = (0..6).map(|i| cmd(i, i as f32 * 25.0)).collect();
    let with = |f: &dyn Fn(&mut Vec<Cmd>)| {
        let mut new = old.clone();
        f(&mut new);
        damage(&old, &new, screen)
    };
    let at = |d: &[Rect], xs: &[f32]| {
        let mut got: Vec<f32> = d.iter().map(|r| r.x).collect();
        got.sort_by(f32::total_cmp);
        assert_eq!(got, xs)
    };
    at(&with(&|_| {}), &[]);
    at(&with(&|n| n[2] = cmd(2, 62.5)), &[50.0, 62.5]);
    at(&with(&|n| n.insert(3, cmd(9, 62.5))), &[62.5]);
    at(
        &with(&|n| {
            n.remove(3);
        }),
        &[75.0],
    );
    at(
        &with(&|n| {
            n.remove(0);
            n[4] = cmd(5, 175.0)
        }),
        &[0.0, 125.0, 175.0],
    );
    at(
        &with(&|n| {
            n.pop();
            n.insert(0, cmd(9, 225.0))
        }),
        &[125.0, 225.0],
    );
    at(&with(&|n| n.clear()), &[0.0, 25.0, 50.0, 75.0, 100.0, 125.0]);
    assert_eq!(with(&|n| n.swap(1, 4)), [screen]);
    // However many there are, it's never all of the screen for a few small things.
    let many: Vec<Cmd> = (0..40)
        .map(|i| cmd(100 + i, i as f32 * 3.0))
        .chain([cmd(200, 225.0)])
        .collect();
    let got = damage(&[], &many, screen);
    assert!(
        got.len() <= 8
            && many.iter().all(|c| got.iter().any(|g| g.holds(c.bounds)))
            && got.iter().map(|g| g.area()).sum::<f32>() < 312.5,
        "{got:?}"
    );
    // Something blurred is redrawn whole if any of what it depends on is, and so is whatever that touches.
    let whole = |c: Cmd, x: f32, w: f32| Cmd {
        whole: Some(Rect::new(x, 0.0, w, 2.5)),
        ..c
    };
    let (old, mut new) = {
        let o: Vec<Cmd> = old
            .iter()
            .enumerate()
            .map(|(i, c)| match i {
                1 => whole(c.clone(), 22.5, 30.0),
                3 => whole(c.clone(), 51.25, 30.0),
                _ => c.clone(),
            })
            .collect();
        (o.clone(), o)
    };
    new[2] = Cmd {
        opacity: 0.5,
        ..new[2].clone()
    };
    assert_eq!(damage(&old, &new, screen), [Rect::new(22.5, 0.0, 58.75, 2.5)]);
    new[2] = old[2].clone();
    new[5] = cmd(5, 175.0);
    assert_eq!(damage(&old, &new, screen).len(), 2);
}

ui! {
    Barely(h: f32) =
        <v scroll w=40 h=20 label="box" role=list>
            <v h={h} />
        </>
}
#[test]
fn what_only_rounding_makes_too_tall_gets_no_scroll_bar() {
    for (tall, bar) in [(20.0, false), (20.05, false), (21.0, true)] {
        let h = Harness::new(
            Window {
                w: 100.0,
                h: 100.0,
                ..Default::default()
            },
            move |_| oi_ui::element::component(Barely::props().h(tall)),
        );
        let bars = h
            .last
            .as_ref()
            .unwrap()
            .frame
            .cmds()
            .flat_map(|c| c.items.to_vec())
            .filter(|i| matches!(i, oi_ui::paint::Item::Box { rect, .. } if rect.w == 1.0))
            .count();
        assert_eq!(bars == 1, bar, "{tall}: {bars}");
    }
}
