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

ui! {
    Icons() =
        <v w=fill h=fill align=start>
            <v w=20 align=stretch><icon path="M0 0h24v24H0z" size=5 role=button label="stretched" /></>
            <h w=20 gap=1><icon path="M0 0h24v24H0z" size=5 px=1 role=button label="beside" /><v w=3 h=3 role=button label="fixed" /><v w=fill h=3 role=button label="rest" /></>
        </>
}

#[test]
fn an_icon_and_a_fixed_box_need_no_nodes_to_know_their_size() {
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Icons::props()));
    let (unit, wide) = (4.0, |h: &Harness, l: &str| h.get(l).rect.w);
    assert_eq!([wide(&h, "stretched"), wide(&h, "beside"), wide(&h, "fixed"), wide(&h, "rest")], [20.0 * unit, 7.0 * unit, 3.0 * unit, 8.0 * unit]);
    // They'd be asked how narrow and how wide they can be, if style didn't say.
    let nodes = |name| census().iter().find(|c| c.0 == name).map_or(0, |c| c.1);
    assert_eq!((nodes("min_w"), nodes("max_w")), (0, 0));
}
