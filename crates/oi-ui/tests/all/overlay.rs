//! Showing what each frame drew.
#![cfg(feature = "headless")]
use oi_ui::{
    headless::Harness,
    prelude::*,
    stage::{Drawn, Event::Wheel},
    window::Window,
};

ui! {
    App() =
        mut n := 0
        <v h=fill bg=background>
            <v role=button label="more" w=20 h=10 onClick={|| n += 1} />
            <v w=20 h=10>
                <text>"{n}"</>
            </>
            <v scroll h=40 label="list">
                for i in 0..100 {
                    <v h=6 bg=surface>
                        <text>"Row {i}"</>
                    </>
                }
            </>
            <v w=60 h=20 backdropBlur=2 dy=-15 />
        </>
}
fn app(show: bool) -> Harness {
    let w = Window {
        show_changes: show,
        ..Window::default()
    };
    Harness::new(w, |_| oi_ui::element::component(App::props()))
}
/// How many places are marked.
fn marks(d: &Option<Drawn>) -> usize {
    let d = d.as_ref().expect("something was drawn");
    d.frame.found().iter().filter(|c| c.id == u32::MAX).count()
}
/// What's on screen, a bit at a time, is what drawing all of it would give.
fn same(h: &mut Harness, what: &str) {
    let bits = h.pixels();
    assert!(bits == h.pixels_of_last(), "{what}")
}

/// What's marked is what's drawn without it, and goes with the next frame or when it's turned off.
#[test]
fn it_shows_what_was_drawn() {
    let (mut h, mut plain) = (app(true), app(false));
    for e in [None, Some("more"), Some("more"), None] {
        for h in [&mut h, &mut plain] {
            match e {
                Some(e) => h.click(e),
                None => h.send(Wheel {
                    x: 10.0,
                    y: 40.0,
                    dx: 0.0,
                    dy: 7.0,
                }),
            }
            h.wait(100.0)
        }
        assert!(marks(&h.last) > 0);
        assert_eq!(marks(&plain.last), 0);
        same(&mut h, "it's marked");
    }
    h.stage.window.update(|w| w.show_changes = false);
    h.wait(20.0);
    assert_eq!(marks(&h.last), 0);
    assert!(h.is_idle());
    same(&mut h, "nothing is marked any more");
    assert!(h.pixels().2 == plain.pixels().2, "it looks as it does without");
}
