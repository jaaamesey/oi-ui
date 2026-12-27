//! Moving what's on screen instead of drawing it.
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
/// Goes down the list with the keyboard: how far what's on screen was moved in each frame, and how tall a part of it was
/// drawn again after the first, but for the edge the scroll bar is on.
fn go() -> (Vec<f32>, f32) {
    oi_ui::font::install(oi_ui::font::ENGLISH);
    let window = Window {
        w: 50.0,
        h: 30.0,
        ..Window::default()
    };
    let mut stage = Stage::new(window, |_| oi_ui::__component(Rows::props()));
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
            moved.extend(d.moved.map(|m| (m.from.1 - m.to.1) as f32));
            if i + f > 0 {
                tall = d.damage.iter().filter(|r| r.w > 2.5).map(|r| r.h).fold(tall, f32::max)
            }
        }
    }
    (moved, tall)
}

#[test]
fn what_scrolls_is_moved() {
    let (moved, tall) = go();
    assert!(tall < 10.0, "{tall}");
    assert!(moved.len() > 20, "only {} frames", moved.len());
    assert!(moved.iter().all(|m| *m < 0.0), "{moved:?}");
    // The twelfth row's end is where the view's is.
    assert!((moved.iter().sum::<f32>() - (30.0 - 12.0 * 5.0)).abs() < 1e-3)
}
