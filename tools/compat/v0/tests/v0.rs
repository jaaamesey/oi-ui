//! That it doesn't only compile. As with the library itself, never to be edited.
#![cfg(feature = "headless")]
use compat_v0::*;
use oi_ui::{headless::Harness, prelude::*};

ui! {
    App() =
        n := 0
        v := 0.5
        open := false
        pick := "One"
        <v pad=4 gap=4 w=100>
            <pill onClick={|| n += 1}>"Hit {n}"</>
            <provide {Brand { height: 20.0, ..Brand::default() }}><pill tone=quiet disabled onClick={|| n += 10}>"Tall"</></>
            <knob value={v} label="Knob" onChange={|| n += 100} />
            <pill onClick={|| open = true}>"Open"</>
            <pick options={["One", "Two"]} value={pick} />
            <shelf><v h=4 role=listitem label="a" /><v h=4 role=listitem label="b" /></>
            <wall />
            <turns open={open} />
        </>
        <pop open={open}><text>"Boo"</></>
}

#[test]
fn it_all_still_works() {
    let mut h = Harness::new(Window { w: 400.0, h: 600.0, ..Default::default() }, |_| oi_ui::__component(App::props()));
    let size = |h: &Harness, n: &str| { let r = h.get(n).rect; (r.w, r.h) };
    h.click("Hit 0");
    h.click("Tall");
    assert_eq!((size(&h, "Button:Hit").1, size(&h, "Button:Tall").1), (40.0, 80.0));
    let r = h.get("Knob").rect;
    h.click_at(r.x + r.w * 0.25, r.y + 5.0);
    assert_eq!(h.get("Knob").range.map(|r| r.at), Some(0.25));
    h.key("ArrowRight");
    assert_eq!(h.get("Knob").range.map(|r| r.at), Some(0.35));
    assert!(h.find("Hit 201").is_some());
    h.click("Open");
    h.wait(300.0);
    assert!(h.find("Dialog:Pop").is_some());
    h.wait(600.0);
    assert!(h.find("Dialog:Pop").is_none() && h.find("small").is_some());
    h.click("Button:One"); h.click("Two");
    assert!(h.find("Button:Two").is_some() && h.find("One").is_none());
    assert_eq!((size(&h, "a").0, size(&h, "b").0), (184.0, 92.0));
    let (first, last) = (h.get("brick 0").rect, h.get("brick 3").rect);
    assert!(last.x > first.x && last.y > first.y);
}
