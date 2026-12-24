//! Nothing is kept for what isn't there.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, reactive::census};

fn w(w: f32) -> Window { Window { w, h: 400.0, ..Default::default() } }

ui! {
    Leaves(n: usize) =
        <v w=fill h=fill gap=1>
            for _ in 0..n eager { <v w=4 h=4 bg="#ff0000" r=1 /> }
        </>
}

#[test]
fn what_has_nothing_in_it_keeps_no_places_for_it() {
    let _h = Harness::new(w(100.0), |_| oi_ui::__component(Leaves::props().n(20)));
    let places = census().iter().find(|c| c.0 == "positions").map_or(0, |c| c.1);
    assert!((1..20).contains(&places), "{places} for 20 empty boxes");
}
