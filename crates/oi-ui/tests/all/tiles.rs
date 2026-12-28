#![cfg(feature = "headless")]
//! Loops in grids and in layouts of one's own only build what's near the view too.
use oi_ui::{
    grid::{Ask, Axis, Cell, Room},
    headless::Harness,
    prelude::*,
    stage::Event,
};

/// Every child in the shortest column so far.
fn masonry(ask: &Ask) -> Vec<Cell> {
    let n = 3;
    let w = if let Room::Of(w) = ask.room
        && ask.axis == Axis::X
    {
        w
    } else {
        ask.width
    };
    let w = (w - ask.gap * (n - 1) as f32) / n as f32;
    if ask.axis == Axis::X {
        return ask.kids.iter().map(|_| Cell::new(0.0, w)).collect();
    }
    let mut ends = vec![0.0; n];
    ask.kids
        .iter()
        .map(|k| {
            let c = (0..n).min_by(|a, b| f32::total_cmp(&ends[*a], &ends[*b])).unwrap();
            let cell = Cell::new(ends[c], k.most()).across(c as f32 * (w + ask.gap));
            ends[c] += cell.size + ask.gap;
            cell
        })
        .collect()
}
fn tall(i: i32) -> f32 {
    10.0 + (i * 7919 % 13) as f32
}

ui! {
    Tile(i: i32) =
        mut n := 0
        <v h={tall(i)} onClick={|| n += 1} label="tile {i} {n}" role=button>
            <text>"{i}"</>
        </>
    Wall(items: Vec<i32>, x: Num = 0) =
        <v w=90 h=100 scroll>
            <v h={x} />
            <layout by={masonry} gap=2>
                for i in items key=i { <Tile i={i} /> }
            </>
        </>
    Whole(items: Vec<i32>) =
        <v w=90 h=100 scroll>
            <layout by={masonry} gap=2>
                for i in items key=i eager { <Tile i={i} /> }
            </>
        </>
    Late(items: Vec<i32>, w: Num, all: bool) =
        <v w={w} h=100 scroll>
            <v h=30 />
            <layout by={masonry} gap=2>
                for i in items key=i h={tall(i)} eager={all} { <v label="tile {i}" role=button onClick={|| ()} /> }
            </>
            <text>"end"</>
        </>
    Known(items: Vec<i32>) =
        <v w=90 h=100 scroll>
            <layout by={masonry} gap=2>
                for i in items key=i h={tall(i)} { <v label="tile {i}" role=button onClick={|| ()} /> }
            </>
        </>
    Gallery(items: Vec<i32>, w: Num = 90) =
        <grid w={w} h=100 scroll cols={at_least(20)} gap=1>
            for i in items key=i { <Tile i={i} /> }
        </>
    Even(items: Vec<i32>) =
        <v w=90 h=100 scroll>
            <grid cols=3 rows={each(20)}>
                for i in items key=i { <Tile i={i} /> }
            </>
        </>
    Odd(items: Vec<i32>) =
        <v w=90 h=100 scroll>
            <grid cols=3>
                for i in items key=i {
                    <v colSpan={if i == 5 { 2 } else { 1 }} h=10 label="tile {i}" role=button onClick={|| ()} />
                }
            </>
        </>
    Fits(items: Vec<i32>) =
        <v w=90 h=100 scroll>
            <grid cols={(fit, fill)}>
                for i in items key=i { <v w={5 + i % 3} h=10 label="tile {i}" role=button onClick={|| ()} /> }
            </>
        </>
}
/// What an app makes, for a test to write to.
fn app<T: Copy + 'static>(make: impl FnOnce() -> T + 'static) -> (Harness, T) {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| to.set(Some(make())),
    );
    (h, out.get().unwrap())
}
macro_rules! scene {
    ($c:ident, $n:expr) => {
        app(move || {
            let items = Signal::new((0..$n).collect::<Vec<i32>>());
            oi_ui::element::component($c::props().items(items));
            items
        })
    };
}
/// Tiles there are elements for: which, and where on the page, to the nearest quarter of a unit.
fn built(h: &Harness) -> Vec<(i32, [f32; 4])> {
    let mut all: Vec<_> = h
        .stage
        .elements()
        .iter()
        .filter_map(|e| {
            let i = e
                .style
                .label()?
                .get()
                .strip_prefix("tile ")?
                .split(' ')
                .next()?
                .parse()
                .ok()?;
            let r = h.stage.locate(e);
            Some((i, [r.x, r.y, r.w, r.h].map(|v| (v * 4.0).round() / 4.0)))
        })
        .collect();
    all.sort_by_key(|b| b.0);
    all
}
fn shows(h: &Harness) -> Vec<(i32, [f32; 4])> {
    built(h)
        .into_iter()
        .filter(|b| b.1[1] < 100.0 && b.1[1] + b.1[3] > 0.0)
        .collect()
}
fn wheel(h: &mut Harness, dy: f32) {
    h.send(Event::Wheel {
        x: 25.0,
        y: 15.0,
        dx: 0.0,
        dy,
    })
}

/// What's in view is what would be if everything was there.
#[track_caller]
fn same(a: &Harness, b: &Harness) {
    assert_eq!(shows(a), shows(b))
}

#[test]
fn only_those_near_are_built() {
    for (mut h, items) in [
        scene!(Wall, 5000),
        scene!(Known, 5000),
        scene!(Gallery, 5000),
        scene!(Even, 5000),
    ] {
        let n = built(&h).len();
        assert!(n > 12 && n < 80, "{n}");
        for _ in 0..30 {
            wheel(&mut h, 75.0);
            let (n, s) = (built(&h).len(), shows(&h));
            assert!(n < 140 && s.len() >= 9, "{n} built, {} in view", s.len());
            // No holes: whatever is between the first and the last in view is there as well.
            assert!(s.windows(2).all(|w| w[1].0 - w[0].0 <= 6), "{s:?}");
        }
        items.update(|i| i.truncate(4));
        h.wait(20.0);
        assert_eq!(built(&h).len(), 4);
        items.set(Vec::new());
        h.wait(20.0);
        items.set((0..2000).collect());
        h.wait(20.0);
        assert!((12..140).contains(&built(&h).len()));
    }
}

#[test]
fn they_are_where_they_would_be() {
    let (mut h, _) = scene!(Wall, 300);
    let (mut all, _) = scene!(Whole, 300);
    assert_eq!(built(&all).len(), 300);
    for _ in 0..20 {
        same(&h, &all);
        for h in [&mut h, &mut all] {
            wheel(h, 65.0)
        }
    }
    for _ in 0..8 {
        for h in [&mut h, &mut all] {
            wheel(h, -175.0)
        }
        same(&h, &all);
    }
}

#[test]
fn what_is_in_view_stays_when_there_are_more_above() {
    for (mut h, items) in [scene!(Known, 1000), scene!(Even, 999)] {
        for _ in 0..10 {
            wheel(&mut h, 75.0)
        }
        let was = shows(&h);
        // Three more on top, so each is in the column it was in only if they're even, but none moves up or down much.
        items.update(|i| {
            for n in 0..3 {
                i.insert(0, -1 - n)
            }
        });
        h.wait(20.0);
        let now = shows(&h);
        let kept = was
            .iter()
            .filter(|w| now.iter().any(|n| n.0 == w.0 && (n.1[1] - w.1[1]).abs() <= 15.0))
            .count();
        assert!(kept * 10 >= was.len() * 8, "{was:?}\n{now:?}");
        assert!(built(&h).len() < 140);
    }
}

#[test]
fn rows_keep_what_was_done_to_them() {
    let (mut h, _) = scene!(Wall, 1000);
    h.click("tile 4 0");
    assert!(h.find("tile 4 1").is_some());
    for _ in 0..12 {
        wheel(&mut h, 150.0)
    }
    assert!(!built(&h).iter().any(|b| b.0 == 3) && built(&h).iter().any(|b| b.0 == 4));
    for _ in 0..14 {
        wheel(&mut h, -150.0)
    }
    assert!(h.find("tile 4 1").is_some() && h.find("tile 3 0").is_some());
}

#[test]
fn it_follows_the_width() {
    let (mut h, w) = app(|| {
        let (items, w) = (Signal::new((0..3000).collect::<Vec<i32>>()), Signal::new(Num(90.0)));
        oi_ui::element::component(Gallery::props().items(items).w(w));
        w
    });
    let columns = |h: &Harness| {
        let mut x: Vec<_> = shows(h).iter().map(|b| b.1[0]).collect();
        x.sort_by(f32::total_cmp);
        x.dedup();
        x.len()
    };
    assert_eq!(columns(&h), 4);
    wheel(&mut h, 225.0);
    w.set(Num(45.0));
    h.wait(20.0);
    assert_eq!(columns(&h), 2);
    assert!(built(&h).len() < 140);
}

#[test]
fn all_are_built_when_the_layout_needs_them() {
    assert_eq!(built(&scene!(Odd, 200).0).len(), 200);
    let fits = built(&scene!(Fits, 200).0);
    assert_eq!(fits.len(), 200);
    assert!(fits.iter().all(|b| b.1[0] == 0.0 || b.1[0] == 7.0));
}

#[test]
fn the_end_can_be_reached() {
    for (mut h, _) in [scene!(Wall, 2000), scene!(Known, 2000), scene!(Gallery, 2000)] {
        for _ in 0..3 {
            wheel(&mut h, 2.5e6)
        }
        let s = shows(&h);
        assert!(s.iter().any(|b| b.0 == 1999), "{s:?}");
        let end = s.iter().map(|b| b.1[1] + b.1[3]).fold(f32::MIN, f32::max);
        assert!((end - 100.0).abs() <= 0.25, "{end}");
    }
}

/// Whatever is done to the list or to the view, what shows is where it'd be with every row there.
#[test]
fn it_is_as_if_all_were_there() {
    for seed in 1..12u32 {
        let mut x = seed.wrapping_mul(0x9e37_79b9);
        let mut below = |n: u32| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x % n
        };
        let mut both = [false, true].map(|all| {
            app(move || {
                let (items, w) = (Signal::new((0..400).collect::<Vec<i32>>()), Signal::new(Num(90.0)));
                oi_ui::element::component(Late::props().items(items).w(w).all(Signal::new(all)));
                (items, w)
            })
        });
        let mut new = 400;
        for step in 0..60 {
            let (what, a, b) = (below(8), below(1000) as usize, below(9) as usize);
            new += 10;
            for (h, (items, w)) in &mut both {
                match what {
                    0 => items.update(|i| {
                        for n in 0..b {
                            i.insert(a % (i.len() + 1), new + n as i32)
                        }
                    }),
                    1 => items.update(|i| {
                        for _ in 0..b {
                            if !i.is_empty() {
                                i.remove(a % i.len());
                            }
                        }
                    }),
                    2 => items.update(|i| {
                        if !i.is_empty() {
                            let n = i.len();
                            let v = i.remove(a % n);
                            i.insert((a * 7) % n, v)
                        }
                    }),
                    3 => w.set(Num(40.0 + (a % 50) as f32)),
                    4 => wheel(h, a as f32 * 5.0 - 2500.0),
                    _ => wheel(h, a as f32 * 0.25 - 100.0),
                }
                h.wait(20.0);
            }
            let (some, all) = (built(&both[0].0), built(&both[1].0));
            let all: std::collections::BTreeMap<_, _> = all.into_iter().collect();
            let Some(first) = some.first() else {
                assert!(all.is_empty());
                continue;
            };
            let by = all[&first.0][1] - first.1[1];
            for (i, r) in &some {
                let o = all[i];
                assert!(
                    (o[0] - r[0]).abs() < 0.5
                        && (o[2] - r[2]).abs() < 0.5
                        && (o[3] - r[3]).abs() < 0.5
                        && (o[1] - r[1] - by).abs() < 0.75,
                    "{seed} {step} {what}: {i} at {r:?} rather than {o:?}, {by} off"
                )
            }
            for (i, o) in &all {
                let y = o[1] - by;
                if y < 99.5 && y + o[3] > 0.5 {
                    assert!(
                        some.iter().any(|s| s.0 == *i),
                        "{seed} {step} {what}: {i} is missing at {y}"
                    )
                }
            }
            assert!(some.len() < 160, "{}", some.len());
        }
    }
}

ui! {
    Asked(items: Vec<i32>, mut to: Option<i32>) =
        <v w=90 h=100 scroll>
            <layout by={masonry} gap=2>
                for i in items key=i reveal={mut to} { <Tile i={i} /> }
            </>
        </>
}

#[test]
fn one_can_be_asked_for_and_tab_gets_to_all() {
    let (mut h, to) = app(|| {
        let (items, to) = (Signal::new((0..3000).collect::<Vec<i32>>()), Signal::new(None));
        oi_ui::element::component(Asked::props().items(items).to(Mut(to)));
        to
    });
    to.set(Some(2500));
    h.wait(20.0);
    assert!(
        shows(&h)
            .iter()
            .any(|b| b.0 == 2500 && b.1[1] >= 0.0 && b.1[1] + b.1[3] <= 100.0),
        "{:?}",
        shows(&h)
    );
    assert!(built(&h).len() < 140);
    let (mut h, _) = scene!(Wall, 120);
    for i in 0..120 {
        h.key("Tab");
        assert!(h.get(&format!("tile {i} 0")).focused)
    }
}
