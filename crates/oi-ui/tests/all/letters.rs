//! Letters are kept in a texture. When that's full the latest move to another, and have to look as they did.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*};
use std::{cell::Cell, rc::Rc};

ui! {
    /// Two lines stay while one shows letters of a size there hasn't been yet.
    Sizes(size: f32) =
        <v w=fill h=fill bg="#ffffff">
            <text size=9 color="#000000">"What stays, from first to last"</>
            <v h=14 w=80 pose={Pose::default().turn(20)} pt=4>
                <text size=7 color="#0000ff">"and turned"</>
            </>
            <text size={size} color="#cc0000" wrap=false>"gdkbhfqp"</>
        </>
}

fn at(size: f32) -> (Harness, Signal<f32>) {
    let window = Window {
        w: 160.0,
        h: 90.0,
        ..Window::default()
    };
    let from = Rc::new(Cell::new(None));
    let to = from.clone();
    let h = Harness::new(window, move |_| {
        let s = Signal::new(size);
        to.set(Some(s));
        oi_ui::__component(Sizes::props().size(s))
    })
    .real_pixels(4.0);
    (h, from.get().unwrap())
}

#[test]
fn letters_that_move_to_another_texture_look_the_same() {
    let (mut h, size) = at(30.0);
    for i in 0..60 {
        let now = 30.0 + i as f32 * 0.5;
        size.set(now);
        h.wait(16.0);
        let is = h.pixels().2;
        // Every so often, as if there had never been any others.
        if i % 6 == 5 {
            let should = at(now).0.pixels().2;
            let off = is.iter().zip(&should).filter(|(a, b)| a.abs_diff(**b) > 1).count();
            assert_eq!(off, 0, "bytes that differ at size {now}")
        }
    }
}
