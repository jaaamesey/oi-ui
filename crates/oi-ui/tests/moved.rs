//! Moving what's on screen instead of drawing it, unless an app would rather not.
use oi_ui::{
    prelude::*,
    stage::{Event, Stage},
};

ui! {
    Rows() =
        <v h=fill scroll>
            for i in 0..40 {
                <v h=5 pt=1 onClick={|| ()}>
                    <text>{i}</>
                </>
            }
        </>
}

const PIXEL: f32 = 0.25;
/// Goes down the list with the keyboard: how far what's on screen was moved in each frame, and how tall a part of it was drawn again after the first.
fn go(moves: bool) -> (Vec<f32>, f32) {
    oi_ui::font::install(oi_ui::font::ENGLISH);
    let window = Window {
        w: 50.0,
        h: 30.0,
        ..Window::default()
    };
    let mut stage = Stage::new(window, move |_| {
        oi_ui::move_pixels(moves);
        oi_ui::__component(Rows::props())
    });
    stage.set_real_pixels(1.0 / PIXEL);
    let (mut now, mut moved, mut tall) = (0.0, Vec::new(), 0.0f32);
    for i in 0..12 {
        let key = Event::Key {
            key: "Tab".into(),
            shift: false,
            word: false,
        };
        stage.event(key, now);
        for f in 0..40 {
            now += 16.0;
            let Some(d) = stage.draw(now) else { continue };
            moved.extend(d.moved.map(|m| m.y));
            if i + f > 0 {
                tall = d.damage.iter().map(|r| r.h).fold(tall, f32::max)
            }
        }
    }
    (moved, tall)
}

#[test]
fn what_scrolls_is_moved_unless_an_app_says_not_to() {
    let (moved, tall) = go(false);
    assert!(moved.is_empty() && tall > 20.0, "{tall}, {moved:?}");
    let (moved, tall) = go(true);
    assert!(tall < 10.0, "{tall}");
    assert!(moved.len() > 20, "only {} frames", moved.len());
    assert!(
        moved.iter().all(|m| *m < 0.0 && (m / PIXEL).fract() == 0.0),
        "{moved:?}"
    );
    // The twelfth row's end is where the view's is.
    assert_eq!(moved.iter().sum::<f32>(), 30.0 - 12.0 * 5.0)
}
