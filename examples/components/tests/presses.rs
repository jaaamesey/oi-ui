//! Presses everything there is, and has what's on screen read out right after, as hosts do.
#![cfg(feature = "headless")]
use oi_ui::{element::component, headless::Harness, prelude::Role, semantics::semantics, stage::Event, window::Window};

#[test]
fn everything_can_be_pressed() {
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/web")).unwrap();
    let window = Window {
        w: 320.0,
        h: 1500.0,
        ..Window::default()
    };
    let mut h = Harness::new(window, |w| component(components::App::props().window(w)));
    h.wait(500.0);
    // What can be pressed, and where among what has the same name.
    let there = |h: &Harness| {
        let mut all = Vec::<(String, usize)>::new();
        for n in semantics(&h.stage) {
            if !n.disabled
                && !matches!(
                    n.role,
                    Role::Text | Role::Heading | Role::List | Role::Menu | Role::None
                )
            {
                let name = format!("{:?} {}", n.role, n.label);
                all.push((name.clone(), all.iter().filter(|a| a.0 == name).count()))
            }
        }
        all
    };
    let press = |h: &mut Harness, (name, nth): &(String, usize)| {
        let Some(r) = semantics(&h.stage)
            .into_iter()
            .filter(|n| format!("{:?} {}", n.role, n.label) == *name)
            .nth(*nth)
            .map(|n| n.rect)
        else {
            return;
        };
        let (id, x, y, touch, shift) = (1, r.x + r.w / 2.0, r.y + r.h / 2.0, false, false);
        for e in [
            Event::Move { id, x, y, touch },
            Event::Down { id, x, y, touch, shift },
            Event::Up { id, x, y, touch },
        ] {
            h.stage.event(e, h.now);
            semantics(&h.stage);
        }
        h.wait(500.0)
    };
    let first = there(&h);
    assert!(first.len() > 40, "{first:?}");
    let new_in = |h: &Harness| there(h).into_iter().filter(|m| !first.contains(m)).collect::<Vec<_>>();
    let mut inside = 0;
    for one in &first {
        let had = new_in(&h);
        press(&mut h, one);
        // Then whatever that brought up, which each may well close.
        for m in new_in(&h).into_iter().filter(|m| !had.contains(m)) {
            if !new_in(&h).contains(&m) {
                press(&mut h, one)
            }
            press(&mut h, &m);
            inside += 1
        }
        // What's still open would be in the way.
        h.key("Escape")
    }
    assert!(inside > 5, "only {inside} things were brought up")
}
