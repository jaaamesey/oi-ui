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
        // Only its bar, which is a unit wide, isn't there yet.
        let n = odd(&ahead, &real);
        assert!(n < 4 * 72 * 4, "{n} pixels differ after {by}");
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
    assert_eq!(*a.taken, [(oi_ui::paint::Rect::new(98.0, 68.0, 12.0, 12.0), false)])
}
