use oi_ui::{element::component, headless::Harness, stage::Event, window::Window};
#[test]
fn diag() {
    let mut h = Harness::new(Window { w: 900.0, h: 700.0, ..Default::default() }, |_| component(virtualisation::Sheet::props().rows(100000).columns(1000)));
    let mut x = 7u64;
    let mut far = |most: f32| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((x >> 40) as f32 / (1u32 << 24) as f32 - 0.5) * most };
    for _ in 0..200 { let (dx, dy) = (far(60e3), far(3e6)); h.wait(16.0); h.send(Event::Wheel { x: 500.0, y: 400.0, dx, dy }); }
}
