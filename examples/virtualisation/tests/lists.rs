//! The stress tests, smaller and beside the same with every row built: nothing on screen may differ.
#![cfg(feature = "headless")]
#![expect(clippy::unwrap_used, reason = "a test that stops is one that fails")]
use oi_ui::{
    Font, List,
    element::{Role, component},
    font,
    headless::Harness,
    paint::Rect,
    reactive::warnings,
    semantics::semantics,
    stage::Event,
    window::Window,
};
use virtualisation::{App, Feed, Sheet, posts};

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
        x: 37.5,
        y: 62.5,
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
    let (a, b) = (seen(late, 15.0), seen(all, 15.0));
    let near = |a: &Rect, b: &Rect| {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
            .iter()
            .all(|d| d.abs() < 0.025)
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
    feed_looks_the_same(None)
}
/// However little time there is for rows, they're all there in the end.
#[test]
fn the_feed_looks_the_same_a_row_at_a_time() {
    feed_looks_the_same(Some(1))
}
fn feed_looks_the_same(rows: Option<usize>) {
    let mut r = Random(77);
    let (mine, mut theirs) = (List::from(posts(0, 2000)), List::from(posts(0, 2000)));
    let feed = |list, eager: bool| {
        Harness::new(window(105.0, 150.0), move |_| {
            component(Feed::props().posts(list).eager(eager))
        })
        .exact()
    };
    let (mut late, mut all) = (feed(mine, false), feed(theirs, true));
    if let Some(n) = rows {
        late.rows_per_frame(n)
    }
    let tag = |h: &Harness| seen(h, 15.0).into_iter().find(|s| s.0.starts_with('#'));
    for step in 0..24 {
        let what = match r.below(6) {
            0 | 1 => {
                let by = r.below(1000) as f32 / 4.0 - 100.0;
                wheel(&mut late, 0.0, by);
                format!("wheel {by}")
            }
            2 => {
                late.click(if r.below(2) == 0 { "Middle" } else { "End" });
                late.wait(50.0);
                "jump".into()
            }
            3 => {
                let w = 80.0 + 25.0 * r.below(3) as f32;
                for h in [&mut late, &mut all] {
                    h.resize(w, 150.0)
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
                late.swipe(37.5, 125.0, 0.0, -75.0);
                late.wait(1500.0);
                "fling".into()
            }
        };
        late.wait(400.0);
        // The end loads more, and the other has to have it too.
        if mine.len() > theirs.len() {
            theirs.extend(mine.snapshot().split_off(theirs.len()));
            all.wait(16.0)
        }
        // A post can be taller than the view, so go down to where one starts.
        while tag(&late).is_none() {
            wheel(&mut late, 0.0, 75.0);
            late.wait(400.0)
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
    sheet_looks_the_same(None)
}
#[test]
fn the_sheet_looks_the_same_a_few_cells_at_a_time() {
    sheet_looks_the_same(Some(20))
}
fn sheet_looks_the_same(rows: Option<usize>) {
    let mut r = Random(5);
    let sheet = |eager| {
        Harness::new(window(125.0, 100.0), move |_| {
            component(Sheet::props().rows(60).columns(50).eager(eager))
        })
    };
    let (mut late, mut all) = (sheet(false), sheet(true));
    if let Some(n) = rows {
        late.rows_per_frame(n)
    }
    for step in 0..30 {
        let what = match r.below(4) {
            0..=2 => {
                let (dx, dy) = (r.below(1600) as f32 / 4.0 - 200.0, r.below(1200) as f32 / 4.0 - 150.0);
                for h in [&mut late, &mut all] {
                    wheel(h, dx, dy)
                }
                format!("wheel {dx} {dy}")
            }
            _ => {
                let (dx, dy) = (r.below(400) as f32 / 4.0 - 50.0, r.below(300) as f32 / 4.0 - 37.5);
                for h in [&mut late, &mut all] {
                    h.swipe(62.5, 50.0, dx, dy);
                    h.wait(2500.0)
                }
                format!("fling {dx} {dy}")
            }
        };
        // Both are on one clock, so neither may be ahead.
        for h in [&mut late, &mut all] {
            h.wait(800.0)
        }
        same(&mut late, &mut all, step % 20 == 19, &format!("step {step}: {what}"));
    }
}

/// However little time there is for rows, none in view is ever missing, and what's there only ever moves with the scrolling.
#[test]
fn rows_built_ahead_leave_no_gap_and_move_nothing() {
    let list = List::from(posts(0, 3000));
    let mut h = Harness::new(window(105.0, 150.0), move |_| component(Feed::props().posts(list)));
    h.rows_per_frame(1);
    let mut r = Random(3);
    let (mut gaps, mut old) = (0, seen(&h, 15.0));
    for step in 0..400 {
        if step % 25 == 0 {
            wheel(&mut h, 0.0, r.below(1600) as f32 - 600.0)
        } else if step % 25 < 8 {
            wheel(&mut h, 0.0, r.below(60) as f32 - 20.0)
        }
        h.wait(16.0);
        let new = seen(&h, 15.0);
        let by: Vec<f32> = new
            .iter()
            .filter(|n| n.1.y > 15.0)
            .filter_map(|n| Some(n.1.y - old.iter().find(|o| o.0 == n.0 && o.0.starts_with('#'))?.1.y))
            .collect();
        assert!(by.iter().all(|b| (b - by[0]).abs() < 0.025), "step {step}: {by:?}");
        assert!(
            step % 25 < 8 || by.iter().all(|b| b.abs() < 0.025),
            "step {step} moved by itself: {by:?}"
        );
        // Between two that are there it's never as much as this to the end of the view.
        gaps += (new.iter().map(|n| n.1.y + n.1.h).fold(0.0, f32::max) < 125.0) as usize;
        old = new
    }
    assert_eq!(gaps, 0, "frames with nothing where a row should be")
}

#[test]
fn a_huge_sheet_only_has_the_cells_in_view() {
    let mut h = Harness::new(window(225.0, 175.0), |_| {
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
            r.below(60_000) as f32 / 4.0 - 7_500.0,
            r.below(3_000_000) as f32 / 4.0 - 375_000.0,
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
    wheel(&mut h, 10000.0, 1e6);
    wheel(&mut h, -1e9, -1e9);
    assert!(h.find("Text:Mine").is_some() && h.find("Text:A1").is_none_or(|n| &*n.label != "A1"));
}

/// The fonts are here before anything shows, and there's room for the pictures.
#[test]
fn nothing_moves_when_fonts_and_pictures_come() {
    let fonts = [
        font::ENGLISH[0],
        Font::Eager {
            from: "fonts/greek.ttf.gz",
            covers: font::GREEK,
        },
        Font::Eager {
            from: "fonts/cyrillic.ttf.gz",
            covers: font::CYRILLIC,
        },
        Font::Eager {
            from: "fonts/vietnamese.ttf.gz",
            covers: font::VIETNAMESE,
        },
    ];
    let mut h = Harness::slow(window(105.0, 150.0), &fonts, move |window| {
        component(App::props().window(oi_ui::reactive::Mut(window)))
    });
    assert!(h.find("Text:One moment").is_some() && h.find("Text:#0").is_none());
    h.arrive();
    let mut pictures = 0;
    for step in 0..60 {
        let was = seen(&h, 25.0);
        assert!(!was.is_empty(), "step {step}: no posts");
        pictures += was.iter().filter(|n| n.0 == "A view of the hills").count();
        h.wait(800.0);
        let is = seen(&h, 25.0);
        assert_eq!(is.len(), was.len(), "step {step}: {was:?} became {is:?}");
        for ((name, r), (was_name, was)) in is.iter().zip(&was) {
            let off = (r.y - was.y).abs().max((r.h - was.h).abs());
            assert!(
                name == was_name && off < 0.025,
                "step {step}: {was_name} {was:?} became {name} {r:?}"
            )
        }
        // Further than what's built ahead, so that what's new is in view as it comes.
        wheel(&mut h, 0.0, 900.0)
    }
    assert!(pictures > 10, "only {pictures} pictures")
}

oi_ui::ui! {
    Views() =
        <v scroll h=fill>
            for i in 0..500 {
                <v>
                    <text>"#{i}"</>
                    <img src="pictures/{i % 4}.svg" alt="Hills" w=fill />
                </>
            }
        </>
}

#[test]
fn a_picture_of_unknown_shape_above_moves_nothing_in_view() {
    let mut h = Harness::slow(window(105.0, 150.0), font::ENGLISH, move |_| component(Views::props()));
    wheel(&mut h, 0.0, 1250.0);
    let first = |h: &Harness| seen(h, 0.0).into_iter().find(|s| s.0.starts_with('#') && s.1.y >= 0.0);
    // How tall the pictures are that are just out of sight above.
    let above = |h: &Harness| {
        let hills = |n: &oi_ui::semantics::Node| n.role == Role::Image && n.rect.y < 0.0;
        semantics(&h.stage)
            .iter()
            .filter(|n| hills(n))
            .map(|n| n.rect.h)
            .sum::<f32>()
    };
    // Right at the top, or there'd be a picture above it that's in view.
    let y = first(&h).unwrap().1.y;
    wheel(&mut h, 0.0, y);
    let (was, tall) = (first(&h).unwrap(), above(&h));
    h.arrive();
    // All the while they grow, too.
    for _ in 0..40 {
        h.wait(16.0);
        let now = seen(&h, 0.0).into_iter().find(|s| s.0 == was.0).unwrap();
        assert!(
            (now.1.y - was.1.y).abs() < 0.025,
            "{} went from {} to {}",
            was.0,
            was.1.y,
            now.1.y
        );
    }
    assert!(above(&h) > tall + 25.0, "no picture came");
}
