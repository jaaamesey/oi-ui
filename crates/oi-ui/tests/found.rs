#![cfg(feature = "headless")]
//! What a review found, so that it stays fixed.
use oi_ui::{headless::Harness, prelude::*, stage::Event};

fn app<T: Copy + 'static>(make: impl FnOnce() -> T + 'static) -> (Harness, T) {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| to.set(Some(make())),
    );
    (h, out.get().unwrap())
}
fn at(h: &mut Harness, x: u32, y: u32) -> [u8; 3] {
    let (w, _, p) = h.pixels();
    let i = ((y * w + x) * 4) as usize;
    [p[i], p[i + 1], p[i + 2]]
}

ui! {
    Field(mut text: Str) = <v pad=2><input value={mut text} label="field" /></>
    /// Each square goes from its own colour to black.
    Many(n: i32) =
        <h wrap w=100 bg="#ffffff">
            for i in 0..n { <v w=5 h=5 bg={linear(90, [Color::rgb(0x00aa00 + i as u32), Color::rgb(0)])} /> }
        </>
    Huge(size: Num) =
        <v w=100 h=100 bg="#ffffff">
            <v h=0><icon path="M0 0h24v24H0z" size={size} color="#ff0000" /></>
        </>
    Results(items: Vec<i32>, more: On) =
        <v h=100 scroll onNearEnd={more}>
            for i in items key=i { <v h=10 label="{i}" /> }
        </>
    List() =
        <v h=100 scroll>
            for i in 0..100 { <v h=10 label="row {i}" role=button onClick={|| ()} /> }
        </>
}

#[test]
fn undo_is_by_where_it_was_typed() {
    let (mut h, text) = app(|| {
        let t = Signal::new(Str::from(""));
        oi_ui::element::component(Field::props().text(Mut(t)));
        t
    });
    h.click("field");
    for c in ["h", "e", "l", "l", "o"] {
        h.text(c)
    }
    h.key("Home");
    for c in ["a", "b"] {
        h.text(c)
    }
    assert_eq!(&**text.peek(), "abhello");
    h.key("Ctrl+z");
    assert_eq!(&**text.peek(), "hello");
    h.key("Ctrl+z");
    assert_eq!(&**text.peek(), "");
    h.key("Ctrl+Shift+z");
    h.key("Ctrl+Shift+z");
    assert_eq!(&**text.peek(), "abhello");
}

#[test]
fn there_can_be_any_number_of_gradients() {
    let (mut h, _) = app(|| oi_ui::element::component(Many::props().n(Signal::new(300))));
    // Twenty in each row, and the start of the last one in the last.
    let [r, g, b] = at(&mut h, 19 * 20 + 1, 14 * 20 + 10);
    assert!(r < 20 && g > 130 && b < 60, "{r} {g} {b}");
}

#[test]
fn an_icon_can_be_as_large_as_it_likes() {
    let (mut h, _) = app(|| oi_ui::element::component(Huge::props().size(Signal::new(Num(700.0)))));
    assert_eq!(at(&mut h, 200, 200), [255, 0, 0]);
}

#[test]
fn other_results_can_have_more_too() {
    let (mut h, (items, n)) = app(|| {
        let (items, n) = (Signal::new((0..12).collect::<Vec<i32>>()), Signal::new(0));
        oi_ui::element::component(
            Results::props()
                .items(items)
                .more(On::new(move || n.update(|n| *n += 1))),
        );
        (items, n)
    });
    h.wait(20.0);
    assert_eq!(*n.peek(), 1);
    items.set((100..112).collect());
    h.wait(20.0);
    assert_eq!(*n.peek(), 2);
    // The same ones the other way round aren't more.
    items.set((100..112).rev().collect());
    h.wait(20.0);
    assert_eq!(*n.peek(), 2);
}

#[test]
fn a_glide_that_is_caught_can_still_be_pulled_past_the_edge() {
    let (mut h, _) = app(|| oi_ui::element::component(List::props()));
    let pad = |h: &mut Harness, dy: f32| {
        h.wait(16.0);
        h.send(Event::Pad {
            x: 25.0,
            y: 25.0,
            dx: 0.0,
            dy,
        })
    };
    for _ in 0..4 {
        pad(&mut h, 5.0)
    }
    h.send(Event::PadUp);
    h.wait(30.0);
    for _ in 0..12 {
        pad(&mut h, -15.0)
    }
    let y = h.get("row 0").rect.y;
    assert!(y > 5.0, "{y}");
}

#[test]
fn there_can_be_many_large_letters() {
    // Far more than what they're kept in has room for at first.
    let (mut h, _) = app(|| oi_ui::element::component(Letters::props()));
    let (_, _, p) = h.pixels();
    let lit = |y: std::ops::Range<usize>| y.clone().any(|y| (0..400).any(|x| p[(y * 400 + x) * 4] < 100));
    assert!(lit(0..200) && lit(200..400));
    assert!(
        oi_ui::reactive::warnings().is_empty(),
        "{:?}",
        oi_ui::reactive::warnings()
    );
}
ui! {
    Letters() =
        <v w=100 h=100 bg="#ffffff" ink="#000000">
            for i in 0..12 { <v h=0><text size={90 + i * 3} dy={-30}>"MWQ@"</></> }
        </>
}
