//! The stress tests, smaller and beside the same with every row built: nothing on screen may differ.
#![cfg(feature = "headless")]
use oi_ui::{
    List, Signal,
    element::{Role, component},
    headless::Harness,
    paint::Rect,
    reactive::warnings,
    semantics::semantics,
    stage::Event,
    window::Window,
};
use virtualisation::{Feed, Sheet, posts};

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
}

fn window(w: f32, h: f32) -> Window {
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/web")).unwrap();
    Window {
        w,
        h,
        ..Default::default()
    }
}
fn wheel(h: &mut Harness, dx: f32, dy: f32) {
    h.send(Event::Wheel {
        x: 150.0,
        y: 250.0,
        dx,
        dy,
    })
}
fn seen(h: &Harness, from: f32) -> Vec<(String, Rect)> {
    let w = h.stage.window.peek();
    semantics(&h.stage)
        .into_iter()
        .filter(|n| {
            !n.label.is_empty()
                && n.rect.x < w.w
                && n.rect.y < w.h
                && n.rect.x + n.rect.w > 0.0
                && n.rect.y + n.rect.h > from
        })
        .map(|n| (n.label.to_string(), n.rect))
        .collect()
}
#[track_caller]
fn same(late: &mut Harness, all: &mut Harness, pixels: bool, what: &str) {
    let (a, b) = (seen(late, 60.0), seen(all, 60.0));
    let near = |a: &Rect, b: &Rect| {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
            .iter()
            .all(|d| d.abs() < 0.1)
    };
    let names = |s: &[(String, Rect)]| {
        s.iter()
            .map(|(n, r)| format!("{:.12} {:.1},{:.1} {:.1}x{:.1}\n", n, r.x, r.y, r.w, r.h))
            .collect::<String>()
    };
    assert!(
        a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.0 == b.0 && near(&a.1, &b.1)),
        "{what}\nbuilt late:\n{}\nall built:\n{}",
        names(&a),
        names(&b)
    );
    if !pixels {
        return;
    }
    let ((w, h, a), (_, _, b)) = (late.pixels(), all.pixels());
    let (w, h) = (w as usize, h as usize);
    let far = a
        .iter()
        .zip(&b)
        .enumerate()
        .filter(|(i, (a, b))| (i / 4) % w < w - 14 && i / 4 / w < h - 14 && a.abs_diff(**b) > 24)
        .count();
    assert!(far < 40, "{what}: {far} values look different");
}

#[test]
fn the_feed_looks_the_same_built_late() {
    let mut r = Random(77);
    let (mine, theirs) = (List::from(posts(0, 2000)), List::from(posts(0, 2000)));
    let feed = |list, eager| {
        Harness::new(window(420.0, 600.0), move |_| {
            component(Feed::props().posts(list).eager(eager))
        })
    };
    let (mut late, mut all) = (feed(mine, false), feed(theirs, true));
    let tag = |h: &Harness| seen(h, 60.0).into_iter().find(|s| s.0.starts_with('#'));
    for step in 0..24 {
        let what = match r.below(6) {
            0 | 1 => {
                let by = r.below(1000) as f32 - 400.0;
                wheel(&mut late, 0.0, by);
                format!("wheel {by}")
            }
            2 => {
                late.click(if r.below(2) == 0 { "Middle" } else { "End" });
                late.wait(50.0);
                "jump".into()
            }
            3 => {
                let w = 320.0 + 100.0 * r.below(3) as f32;
                for h in [&mut late, &mut all] {
                    h.resize(w, 600.0)
                }
                late.wait(16.0);
                format!("resize {w}")
            }
            4 => {
                for h in [&mut late, &mut all] {
                    h.click("5 new posts")
                }
                "new".into()
            }
            _ => {
                late.swipe(150.0, 500.0, 0.0, -300.0);
                late.wait(1500.0);
                "fling".into()
            }
        };
        // The end loads more, and the other has to have it too.
        if mine.len() > theirs.len() {
            theirs.extend(mine.snapshot().split_off(theirs.len()));
            all.wait(16.0)
        }
        // A post can be taller than the view, so go down to where one starts.
        while tag(&late).is_none() {
            wheel(&mut late, 0.0, 300.0)
        }
        for _ in 0..2 {
            let Some((name, at)) = tag(&late) else { break };
            let there = all.get(&format!("Text:{name}")).rect.y;
            if there != at.y {
                wheel(&mut all, 0.0, there - at.y)
            }
        }
        same(&mut late, &mut all, step % 8 == 7, &format!("step {step}: {what}"));
    }
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn the_sheet_looks_the_same_built_late() {
    let mut r = Random(5);
    let sheet = |eager| {
        Harness::new(window(500.0, 400.0), move |_| {
            component(Sheet::props().rows(60).columns(50).eager(eager))
        })
    };
    let (mut late, mut all) = (sheet(false), sheet(true));
    for step in 0..30 {
        let what = match r.below(4) {
            0..=2 => {
                let (dx, dy) = (r.below(1600) as f32 - 800.0, r.below(1200) as f32 - 600.0);
                for h in [&mut late, &mut all] {
                    wheel(h, dx, dy)
                }
                format!("wheel {dx} {dy}")
            }
            _ => {
                let (dx, dy) = (r.below(400) as f32 - 200.0, r.below(300) as f32 - 150.0);
                for h in [&mut late, &mut all] {
                    h.swipe(250.0, 200.0, dx, dy);
                    h.wait(2500.0)
                }
                format!("fling {dx} {dy}")
            }
        };
        same(&mut late, &mut all, step % 20 == 19, &format!("step {step}: {what}"));
    }
}

#[test]
fn a_huge_sheet_only_has_the_cells_in_view() {
    let mut h = Harness::new(window(900.0, 700.0), |_| {
        component(
            Sheet::props()
                .rows(virtualisation::ROWS)
                .columns(virtualisation::COLUMNS),
        )
    });
    let mut r = Random(9);
    for _ in 0..25 {
        wheel(
            &mut h,
            r.below(60_000) as f32 - 30_000.0,
            r.below(3_000_000) as f32 - 1_500_000.0,
        );
        let cells = seen(&h, 0.0).len();
        assert!(
            (150..700).contains(&cells) && semantics(&h.stage).len() < 1500,
            "{cells} in view, {} in all",
            semantics(&h.stage).len()
        );
    }
    wheel(&mut h, 1e9, 1e9);
    // What's edited is kept, however far away it goes.
    wheel(&mut h, -1e9, -1e9);
    h.double_click("A1");
    h.key("Ctrl+a");
    h.text("Mine");
    h.key("Enter");
    wheel(&mut h, 40_000.0, 1e6);
    wheel(&mut h, -1e9, -1e9);
    assert!(h.find("Text:Mine").is_some() && h.find("Text:A1").is_none_or(|n| &*n.label != "A1"));
}

#[test]
fn a_picture_that_comes_late_moves_nothing_in_view() {
    let list: Signal<List<_>> = Signal::new(List::from(posts(0, 3000)));
    let list = *list.peek();
    let mut h = Harness::slow(window(420.0, 600.0), oi_ui::font::ENGLISH, move |_| {
        component(Feed::props().posts(list))
    });
    wheel(&mut h, 0.0, 5000.0);
    let first = |h: &Harness| seen(h, 60.0).into_iter().find(|s| s.0.starts_with('#') && s.1.y > 60.0);
    // Somewhere with a picture on its way, just out of sight above.
    let above = |h: &Harness| {
        semantics(&h.stage)
            .into_iter()
            .filter(|n| n.role == Role::Image && n.rect.y < 0.0)
            .map(|n| n.rect.h)
            .sum::<f32>()
    };
    let waits = |h: &Harness| {
        semantics(&h.stage)
            .into_iter()
            .any(|n| n.role == Role::Image && n.rect.y < 0.0)
    };
    while first(&h).is_none() || !waits(&h) {
        wheel(&mut h, 0.0, 150.0)
    }
    let (was, tall) = (first(&h).unwrap(), above(&h));
    h.arrive();
    h.wait(50.0);
    assert!(above(&h) > tall + 100.0, "no picture came");
    let now = seen(&h, 0.0).into_iter().find(|s| s.0 == was.0).unwrap();
    assert!(
        (now.1.y - was.1.y).abs() < 0.1,
        "{} went from {} to {}",
        was.0,
        was.1.y,
        now.1.y
    );
}
