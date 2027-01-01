//! A list the host scrolls by itself: that it looks like any other, and what there is to see while the app is busy.
use oi_ui::{headless::Harness, prelude::*, stage::Event};

const TINT: Color = Color::rgb(0xffd8c0);
const BLUE: Color = Color::rgb(0x3060ff);
ui! {
    /// Rows of many heights, some see-through, with something that's always in front and a list that isn't the largest.
    App(of: usize, over: bool, glass: bool) =
        <v h=fill bg={Color::rgb(0xe8f0ff)}>
            <h px=2 py=1 bg={Color::rgb(0xffffff)}>
                <text>"Above"</>
            </>
            <h h=fill align=stretch>
                <v w=20 h=fill scroll>
                    for i in 0..30 key=i { <text>"s{i}"</> }
                </>
                <v w=fill h=fill scroll>
                    for i in 0..400 key=i {
                        <v
                            px=2
                            py={1.0 + (i * 7 % 5) as f32}
                            bg={if i % 3 == 0 { TINT } else { TINT.alpha(0.3) }}
                            onClick={|| ()}
                        >
                            <text>"Row {i} of {of}"</>
                        </>
                    }
                </>
            </>
            if over { <v pin=end w=12 h=12 r=6 bg={BLUE} onClick={|| ()} /> }
            if glass { <v pin={(start, end)} w=30 h=8 backdropBlur=2 /> }
        </>
}
#[derive(Clone, Copy)]
struct Has {
    of: Signal<usize>,
    over: Signal<bool>,
    glass: Signal<bool>,
}
/// The same app, on a host that scrolls by itself or not.
fn open(on: bool) -> (Harness, Has) {
    let window = Window {
        w: 110.0,
        h: 80.0,
        async_scroll: true,
        ..Window::default()
    };
    let got = std::rc::Rc::new(std::cell::Cell::new(None));
    let give = got.clone();
    let mut h = Harness::new(window, move |_| {
        let has = Has {
            of: Signal::new(1),
            over: Signal::new(true),
            glass: Signal::new(false),
        };
        give.set(Some(has));
        let Has { of, over, glass } = has;
        oi_ui::__component(App::props().of(of).over(over).glass(glass))
    });
    if on {
        h = h.apart()
    }
    h.wait(1000.0);
    (h, got.get().unwrap())
}
fn scrolled(h: &mut Harness, dy: f64) {
    h.send(Event::Scrolled { dx: 0.0, dy })
}
fn is_apart(h: &Harness) -> bool {
    h.last.as_ref().unwrap().apart.is_some()
}
type Shot = (u32, u32, Vec<u8>);
/// How many pixels are more than rounding apart. Drawing one see-through thing on another rounds once more.
fn odd(a: &Shot, b: &Shot) -> usize {
    assert_eq!((a.0, a.1), (b.0, b.1));
    let pairs = a.2.as_chunks::<4>().0.iter().zip(b.2.as_chunks::<4>().0);
    pairs
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
        .count()
}
#[track_caller]
fn looks_the_same(h: &mut Harness, when: &str) {
    assert_eq!(odd(&h.pixels_scrolled((0.0, 0.0)), &h.pixels_in_one()), 0, "{when}")
}

#[test]
fn it_looks_the_same() {
    let (mut h, on) = open(true);
    assert!(is_apart(&h));
    looks_the_same(&mut h, "at first");
    let steps = [
        3.0, 0.25, 10.0, 61.0, -7.3, 300.0, 40.1, 40.1, -5.0, -200.0, 2000.0, 17.0, -90.0, 90000.0, -30.0,
    ];
    for (i, by) in steps.into_iter().enumerate() {
        scrolled(&mut h, by);
        looks_the_same(&mut h, &format!("after step {i}, by {by}"));
        match i {
            // All of the rows look different, those out of view too, and what's in front goes.
            6 => on.of.set(2),
            9 => on.over.set(false),
            _ if i % 4 != 3 => continue,
            _ => {}
        }
        h.wait(400.0);
        assert!(is_apart(&h));
        looks_the_same(&mut h, &format!("at rest after {i}"));
    }
}
/// With nothing new from the app, there's all that's within a screen of the view, and nothing past that.
#[test]
fn it_goes_on_while_the_app_is_busy() {
    let (mut h, _) = open(true);
    scrolled(&mut h, 200.0);
    h.wait(1000.0);
    let there = h.last.clone().unwrap().apart.unwrap();
    for by in [70.0, -70.0, 31.25] {
        let ahead = h.pixels_scrolled((0.0, by));
        scrolled(&mut h, by);
        let real = h.pixels_scrolled((0.0, 0.0));
        // Its bar goes along.
        assert_eq!(odd(&ahead, &real), 0, "after {by}");
        scrolled(&mut h, -by);
        h.wait(1000.0)
    }
    assert!(there.inside.window.h > 72.0 * 3.0, "{}", there.inside.window.h);
    // Far past that there's only what's behind it.
    let (w, _, blank) = h.pixels_scrolled((0.0, 4000.0));
    let at = |x: usize, y: usize| &blank[(y * w as usize + x) * 4..][..3];
    for y in (40..240).step_by(8) {
        assert_eq!(at(200, y), [0xe8, 0xf0, 0xff], "at {y}")
    }
}
/// Most changes are seen at once, so what's in view comes first. Until the rest is drawn, there's nothing to see there rather than what was.
#[test]
fn what_changes_in_view_comes_first() {
    let (mut h, on) = open(true);
    scrolled(&mut h, 200.0);
    h.wait(1000.0);
    let parts = |h: &Harness| {
        let a = h.last.as_ref().unwrap().apart.as_ref().unwrap();
        let drawn: f32 = a.inside.damage.iter().map(|d| d.area()).sum();
        (a.ready, drawn, a.inside.window.w * a.inside.window.h)
    };
    let (all, ..) = parts(&h);
    on.of.set(2);
    h.next(None);
    let (ready, first, whole) = parts(&h);
    assert!(first > 0.0 && first < whole / 2.0, "{first} of {whole}");
    assert!(ready.y > all.y && ready.bottom() < all.bottom(), "{ready:?} of {all:?}");
    looks_the_same(&mut h, "in view");
    // Where it isn't there yet, there's only what's behind it, and what shows is right.
    let early = [60.0, -60.0].map(|by| h.pixels_scrolled((0.0, by)));
    h.next(None);
    let (ready, rest, _) = parts(&h);
    assert_eq!(ready, all);
    assert!(first + rest < whole * 1.1, "{first} and {rest} of {whole}");
    for (early, by) in early.into_iter().zip([60.0, -60.0]) {
        let late = h.pixels_scrolled((0.0, by));
        let (w, rows) = (late.0 as usize, late.1 as usize);
        let line = |s: &Shot, y: usize| s.2[(y * w + 100) * 4..(y * w + w - 70) * 4].to_vec();
        let (mut same, mut none) = (0, 0);
        for y in 40..rows - 60 {
            let (is, will) = (line(&early, y), line(&late, y));
            if is == will {
                same += 1
            } else {
                assert!(
                    is.as_chunks::<4>().0.iter().all(|p| p[..3] == [0xe8, 0xf0, 0xff]),
                    "at {y}, by {by}"
                );
                none += 1
            }
        }
        assert!(same > 0 && none > 0, "{same} and {none}, by {by}");
    }
    assert!(h.is_idle());
    // What's put off goes along with a scroll that comes first.
    on.of.set(3);
    h.next(None);
    scrolled(&mut h, 20.0);
    let a = h.last.as_ref().unwrap().apart.as_ref().unwrap();
    assert_eq!((a.ready.y, a.ready.h), (0.0, a.inside.window.h));
    for by in [0.0, 60.0, -60.0] {
        let soon = h.pixels_scrolled((0.0, by));
        h.stage.redraw();
        h.wait(500.0);
        assert_eq!(odd(&soon, &h.pixels_scrolled((0.0, by))), 0, "by {by}")
    }
}
ui! {
    /// Each row has something blurred that reaches past it.
    Hazy(of: usize) =
        <v h=fill scroll>
            for i in 0..200 key=i {
                <h h=12 px=2 align=center>
                    <v w={30.0 + of as f32} h=8 bg={BLUE} blur=3 />
                    <text>"Row {i} of {of}"</>
                </>
            }
        </>
}
fn hazy() -> (Harness, Signal<usize>) {
    let got = std::rc::Rc::new(std::cell::Cell::new(None));
    let give = got.clone();
    let window = Window {
        w: 110.0,
        h: 80.0,
        ..Window::default()
    };
    let mut h = Harness::new(window, move |_| {
        let of = Signal::new(1);
        give.set(Some(of));
        oi_ui::__component(Hazy::props().of(of))
    })
    .apart();
    h.wait(1000.0);
    scrolled(&mut h, 333.0);
    h.wait(1000.0);
    assert!(is_apart(&h));
    (h, got.get().unwrap())
}
/// A blur can't be drawn in part, so none is cut in two where what's drawn first ends.
#[test]
fn what_is_blurred_is_drawn_at_once() {
    let (mut h, of) = hazy();
    for n in 2..6 {
        of.set(n);
        h.next(None);
        h.wait(500.0);
        let after = [0.0, 40.0, -40.0].map(|by| h.pixels_scrolled((0.0, by)));
        h.stage.redraw();
        h.wait(500.0);
        for (is, by) in after.iter().zip([0.0, 40.0, -40.0]) {
            assert_eq!(odd(is, &h.pixels_scrolled((0.0, by))), 0, "{n}, by {by}")
        }
        scrolled(&mut h, 7.3);
        h.wait(500.0)
    }
}
/// Something that never stops would otherwise have the rest out of date most of the time.
#[test]
fn what_keeps_changing_is_drawn_at_once_before_long() {
    // On a slow machine too.
    for each in [1000.0 / 60.0, 120.0] {
        keeps_changing(each)
    }
}
fn keeps_changing(each: f64) {
    let (mut h, of) = open(true);
    let of = of.of;
    let ready = |h: &Harness| {
        let a = h.last.as_ref().unwrap().apart.as_ref().unwrap();
        a.ready.h == a.inside.window.h
    };
    let mut early = 0;
    for n in 0..60 {
        of.set(n + 2);
        h.now += each - 1000.0 / 60.0;
        h.next(None);
        early += !ready(&h) as usize;
        assert!(n < 30 || ready(&h), "after {n}")
    }
    assert!(early > 1, "only {early} were")
}
#[test]
fn it_can_be_turned_off() {
    let (mut h, on) = open(true);
    scrolled(&mut h, 90.0);
    h.wait(500.0);
    let before = h.pixels_scrolled((0.0, 0.0));
    h.stage.window.update(|w| w.async_scroll = false);
    h.wait(500.0);
    assert!(!is_apart(&h));
    assert_eq!(odd(&before, &h.pixels()), 0);
    h.stage.window.update(|w| w.async_scroll = true);
    h.wait(500.0);
    assert!(is_apart(&h));
    looks_the_same(&mut h, "on again");
    // What's blurred is needed for that, so it's in one.
    on.glass.set(true);
    h.wait(500.0);
    assert!(!is_apart(&h));
    assert_eq!(odd(&h.pixels(), &h.pixels_in_one()), 0);
    let (h, _) = open(false);
    assert!(!is_apart(&h), "the host can't")
}
#[test]
fn it_comes_to_rest() {
    let (mut h, _) = open(true);
    assert!(h.is_idle());
    scrolled(&mut h, 500.0);
    h.wait(1000.0);
    assert!(h.is_idle())
}
/// What's for something in front of it, or for another list, isn't for the host to scroll.
#[test]
fn some_of_it_is_for_others() {
    let (h, _) = open(true);
    let a = h.last.as_ref().unwrap().apart.as_ref().unwrap();
    assert_eq!(a.view, oi_ui::paint::Rect::new(20.0, 8.0, 90.0, 72.0));
    assert_eq!(
        *a.taken.places,
        [(oi_ui::paint::Rect::new(98.0, 68.0, 12.0, 12.0), false)]
    )
}

ui! {
    /// A list next to one that's larger, once that has enough in it. Its rows have a list that goes sideways.
    Two(rows: usize) =
        <h h=fill align=stretch>
            <v w=20 h=fill scroll>
                for i in 0..30 key=i { <text>"s{i}"</> }
            </>
            <v w=fill h=fill scroll>
                for i in 0..rows key=i {
                    <text>"Row {i}"</>
                    <h h=8 w=fill scroll>
                        for n in 0..30 key=n { <text w=15>"{i}.{n}"</> }
                    </>
                }
            </>
        </>
}
/// These, and which of them is apart by where it is.
fn two(n: usize, on: bool) -> (Harness, Signal<usize>) {
    let window = Window {
        w: 110.0,
        h: 80.0,
        async_scroll: true,
        ..Window::default()
    };
    let got = std::rc::Rc::new(std::cell::Cell::new(None));
    let give = got.clone();
    let mut h = Harness::new(window, move |_| {
        let rows = Signal::new(n);
        give.set(Some(rows));
        oi_ui::__component(Two::props().rows(rows))
    });
    if on {
        h = h.apart()
    }
    h.wait(1000.0);
    (h, got.get().unwrap())
}
fn starts_at(h: &Harness) -> Option<f32> {
    h.last.as_ref().unwrap().apart.as_ref().map(|a| a.view.x)
}
fn travel(h: &Harness) -> f64 {
    h.last.as_ref().unwrap().apart.as_ref().unwrap().travel.1
}
/// Moves a finger up from here.
fn swipe(h: &mut Harness, x: f32, y: f32) {
    let (id, touch) = (1, true);
    h.send(Event::Down {
        id,
        x,
        y,
        touch,
        shift: false,
    });
    for i in 1..=20 {
        h.wait(16.0);
        h.send(Event::Move {
            id,
            x,
            y: y - i as f32,
            touch,
        })
    }
    h.wait(300.0);
    h.send(Event::Up {
        id,
        x,
        y: y - 20.0,
        touch,
    });
    h.wait(1000.0)
}
#[test]
fn it_is_the_largest_that_scrolls() {
    // There's nothing to scroll in the larger one yet.
    let (mut h, rows) = two(1, true);
    assert_eq!(starts_at(&h), Some(0.0));
    rows.set(100);
    h.wait(1000.0);
    assert_eq!(starts_at(&h), Some(20.0));
    looks_the_same(&mut h, "with the other one apart");
    rows.set(1);
    h.wait(1000.0);
    assert_eq!(starts_at(&h), Some(0.0));
    looks_the_same(&mut h, "with the first one again")
}
/// Does the same with a list that isn't apart, which has to look like this one.
#[track_caller]
fn scrolls_as_ever(h: &mut Harness, x: f32, y: f32) {
    let before = travel(h);
    swipe(h, x, y);
    assert!(travel(h) > before + 10.0, "{} from {before}", travel(h));
    let (mut plain, _) = two(100, false);
    swipe(&mut plain, x, y);
    assert_eq!(odd(&h.pixels_scrolled((0.0, 0.0)), &plain.pixels()), 0)
}
/// Whatever the host leaves to the app.
#[test]
fn a_finger_the_app_hears_of_scrolls_it_too() {
    let (mut h, _) = two(100, true);
    scrolls_as_ever(&mut h, 60.0, 60.0)
}
/// A list in it goes sideways, so a finger on that is for the app first. Going up or down, it still scrolls the one around it.
#[test]
fn a_finger_on_a_list_in_it_scrolls_it_too() {
    let (mut h, _) = two(100, true);
    let places = h.last.as_ref().unwrap().apart.as_ref().unwrap().taken.places.clone();
    let list = places.iter().find(|t| t.1 && t.0.y > 30.0);
    let list = list.expect("the lists in it are for the app").0;
    scrolls_as_ever(&mut h, 60.0, list.y + list.h / 2.0)
}
/// Takes the bar of the list on the right by a finger that rested on it, pulls it down and throws it. All that is told `late` at once, as after a
/// long frame. How far the list got by then, and in the end.
fn throw(h: &mut Harness, late: f64) -> (f64, f64) {
    let (id, touch, x) = (1, true, 107.0);
    let (from, y) = (h.now, 4.0);
    let mut all = vec![(
        0.0,
        Event::Down {
            id,
            x,
            y,
            touch,
            shift: false,
        },
    )];
    let to = |i: usize| y + i as f32;
    all.extend((1..=10).map(|i| (200.0 + 16.0 * i as f64, Event::Move { id, x, y: to(i), touch })));
    all.push((
        364.0,
        Event::Up {
            id,
            x,
            y: to(10),
            touch,
        },
    ));
    for (at, e) in all {
        let now = (from + at).max(from + late);
        if late == 0.0 {
            h.wait(now - h.now)
        }
        h.stage.event_from(e, from + at, now)
    }
    h.wait((from + late - h.now).max(16.0));
    let there = travel(h);
    h.wait(3000.0);
    (there, travel(h))
}
/// One whose bar shows.
fn with_bar() -> Harness {
    let (mut h, _) = two(100, true);
    h.wait(50.0);
    scrolled(&mut h, 5.0);
    h.wait(50.0);
    assert_eq!(travel(&h), 5.0);
    h
}
/// What the host scrolls it with looks the way it does in anyone's hand.
#[test]
fn a_bar_that_the_host_has_hold_of_is_thicker() {
    let mut h = with_bar();
    let bar = |h: &Harness| h.last.as_ref().unwrap().apart.as_ref().unwrap().bars[0].clone();
    let before = bar(&h);
    h.send(Event::Bar {
        axis: before.axis,
        on: true,
    });
    h.wait(200.0);
    let held = bar(&h);
    assert_eq!(held.rect.w, before.rect.w + 1.0);
    assert_eq!(
        (held.rect.y, held.run),
        (before.rect.y, before.run),
        "where it is, is up to the host"
    );
    h.send(Event::Bar {
        axis: before.axis,
        on: false,
    });
    h.wait(200.0);
    assert_eq!(bar(&h).rect, before.rect)
}
/// While a frame takes long, nothing is told of what a finger does.
#[test]
fn a_bar_can_be_thrown_during_a_long_frame() {
    let (at_once, late) = (throw(&mut with_bar(), 0.0), throw(&mut with_bar(), 700.0));
    assert!((at_once.1 - late.1).abs() < 1.0, "{late:?} instead of {at_once:?}")
}

/// Graphics cards only take pictures so long. Whatever was ready past the view when that was smaller, or the scale was.
#[test]
fn it_is_never_longer_than_a_picture_can_be() {
    let long = |h: &Harness| {
        let a = &h.last.as_ref().unwrap().apart.as_ref().unwrap().inside;
        let scale = a.real_pixels_because("that's what graphics cards count in");
        a.window.w.max(a.window.h) * scale
    };
    let (mut h, _) = open(true);
    h.resize(110.0, 160.0);
    h.wait(2000.0);
    let before = long(&h);
    for per_unit in [12.0, 16.0, 20.0] {
        h = h.real_pixels(per_unit);
        assert!(is_apart(&h) && long(&h) <= 8192.0, "{} at {per_unit}", long(&h));
        looks_the_same(&mut h, "with another scale");
        h.wait(2000.0);
        assert!(h.is_idle() && long(&h) <= 8192.0);
    }
    h.resize(110.0, 320.0);
    assert!(is_apart(&h) && long(&h) <= 8192.0, "{} in a larger window", long(&h));
    looks_the_same(&mut h, "in a larger window");
    h = h.real_pixels(4.0);
    h.resize(110.0, 160.0);
    h.wait(2000.0);
    assert_eq!(long(&h), before)
}

ui! {
    /// Something in front that's moved without anything being laid out, over a list that may take no input.
    Slid(by: f32, still: bool) =
        <v h=fill inert={still}>
            <v h=fill scroll>
                for i in 0..400 key=i { <text>"Row {i}"</> }
            </>
            <v pin=end dx={by} w=12 h=12 bg={BLUE} onClick={|| ()} />
        </>
}
fn slid() -> (Harness, Signal<f32>, Signal<bool>) {
    let got = std::rc::Rc::new(std::cell::Cell::new(None));
    let give = got.clone();
    let window = Window {
        w: 60.0,
        h: 60.0,
        async_scroll: true,
        ..Window::default()
    };
    let mut h = Harness::new(window, move |_| {
        let (by, still) = (Signal::new(0.0f32), Signal::new(false));
        give.set(Some((by, still)));
        oi_ui::__component(Slid::props().by(by).still(still))
    })
    .apart();
    h.wait(1000.0);
    let (by, still) = got.get().unwrap();
    (h, by, still)
}
#[test]
fn what_is_for_others_moves_along() {
    let (mut h, by, _) = slid();
    let at = |h: &Harness| h.last.as_ref().unwrap().apart.as_ref().unwrap().taken.places[0].0.x;
    assert_eq!(at(&h), 48.0);
    by.set(-20.0);
    h.wait(40.0);
    assert_eq!(at(&h), 28.0)
}
#[test]
fn what_takes_no_input_is_not_for_the_host() {
    let (mut h, _, still) = slid();
    assert!(is_apart(&h));
    still.set(true);
    h.wait(40.0);
    assert!(!is_apart(&h));
    still.set(false);
    h.wait(40.0);
    assert!(is_apart(&h))
}

/// The app may only hear of it once it's done with something else, and that's no reason for the bar to have gone already.
#[test]
fn its_bar_shows_after_the_app_was_busy() {
    let (mut h, _) = two(100, true);
    let touch = true;
    h.send(Event::Down {
        id: 1,
        x: 60.0,
        y: 60.0,
        touch,
        shift: false,
    });
    h.send(Event::Cancel { id: 1 });
    h.wait(3000.0);
    let bars = |h: &Harness| h.last.as_ref().unwrap().apart.as_ref().unwrap().bars.len();
    assert_eq!(bars(&h), 0, "it's there for a moment only");
    // No frame came in between.
    h.now += 5000.0;
    h.stage.event(Event::Scrolled { dx: 0.0, dy: 5.0 }, h.now);
    h.wait(16.0);
    assert_eq!(bars(&h), 1)
}

std::thread_local!(static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
fn row(i: usize) -> String {
    BUILT.with(|b| b.set(b.get() + 1));
    format!("row {i}")
}
ui! {
    /// It counts the rows it builds.
    Counted() =
        <v h=fill scroll>
            for i in 0..5000 key=i { <text h=10>{row(i)}</> }
        </>
}
/// A busy app hears of many scrolls at once, and only what's there in the end counts.
#[test]
fn many_scrolls_cost_no_more_than_one() {
    let after = |steps: usize| {
        let mut h = Harness::new(Window::default(), |_| oi_ui::__component(Counted::props())).apart();
        h.wait(1000.0);
        let before = BUILT.with(|b| b.get());
        for _ in 0..steps {
            let dy = 6000.0 / steps as f64;
            h.stage.event(Event::Scrolled { dx: 0.0, dy }, h.now)
        }
        h.wait(16.0);
        assert!((travel(&h) - 6000.0).abs() < 0.01, "{}", travel(&h));
        BUILT.with(|b| b.get()) - before
    };
    assert_eq!(after(60), after(1))
}
