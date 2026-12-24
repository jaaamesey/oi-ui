//! Holds the long lists to what they promise: no frame of a fling, and no jump, takes over 8 ms.
//!
//!   cargo run --release -p virtualisation --features headless --bin virtualisation-bench            everything
//!   … -- feed|sheet                                                                                  one of them
//!
//! Times are for everything up to handing over a frame, without the GPU's part.
use oi_ui::{
    List,
    element::component,
    headless::Harness,
    reactive::untrack,
    stage::{Event, Stage},
    window::Window,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};
use std::{alloc::System, time::Instant};
use virtualisation::{COLUMNS, Feed, ROWS, Sheet, posts};

#[global_allocator]
static MEMORY: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;
/// How many bytes are in use, and how many times any were asked for.
fn memory() -> (usize, usize) {
    let s = MEMORY.stats();
    (s.bytes_allocated - s.bytes_deallocated, s.allocations + s.reallocations)
}

const LIMIT: f64 = 8.0;
fn window() -> Window {
    Window {
        w: 1000.0,
        h: 720.0,
        ..Default::default()
    }
}
fn feed(n: usize) -> Harness {
    Harness::new(window(), move |_| {
        component(Feed::props().posts(List::from(posts(0, n))))
    })
}
fn sheet() -> Harness {
    Harness::new(window(), |_| component(Sheet::props().rows(ROWS).columns(COLUMNS)))
}
fn mib() -> f64 {
    memory().0 as f64 / 1048576.0
}
fn ms(f: impl FnOnce()) -> f64 {
    let at = Instant::now();
    f();
    at.elapsed().as_secs_f64() * 1000.0
}

/// Prints the middle, the 99th percentile and the longest. Under the limit if even the longest is, but for one hiccup in 200.
fn say(what: &str, mut all: Vec<f64>) -> bool {
    all.sort_by(f64::total_cmp);
    let at = |p: f64| all[((all.len() - 1) as f64 * p) as usize];
    let ok = at(0.995) <= LIMIT;
    println!(
        "{what:34}{:>8.2}{:>8.2}{:>8.2}{}",
        at(0.5),
        at(0.99),
        at(1.0),
        if ok { "" } else { "   OVER" }
    );
    ok
}

/// Throws the list one way after another and times every frame until it rests.
fn flings(h: &mut Harness, dirs: &[(f32, f32)]) -> Vec<f64> {
    let mut all = Vec::new();
    for (dx, dy) in dirs.iter().cycle().take(12) {
        h.send(Event::Down {
            id: 1,
            x: 500.0,
            y: 400.0,
            touch: true,
            shift: false,
        });
        for i in 1..=5 {
            h.now += 16.0;
            all.push(ms(|| {
                h.send(Event::Move {
                    id: 1,
                    x: 500.0 + dx * i as f32 / 5.0,
                    y: 400.0 + dy * i as f32 / 5.0,
                    touch: true,
                })
            }));
        }
        h.send(Event::Up {
            id: 1,
            x: 500.0 + dx,
            y: 400.0 + dy,
            touch: true,
        });
        for _ in 0..90 {
            all.push(ms(|| h.wait(16.0)))
        }
    }
    all
}
/// Goes somewhere else entirely, as by the scroll bar.
fn jumps(h: &mut Harness, both: bool) -> Vec<f64> {
    let mut x = 7u64;
    let mut far = |most: f32| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((x >> 40) as f32 / (1u32 << 24) as f32 - 0.5) * most
    };
    (0..200)
        .map(|_| {
            let (dx, dy) = (if both { far(60e3) } else { 0.0 }, far(3e6));
            h.wait(16.0);
            ms(|| {
                h.send(Event::Wheel {
                    x: 500.0,
                    y: 400.0,
                    dx,
                    dy,
                })
            })
        })
        .collect()
}

fn main() {
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/web")).unwrap();
    let only = std::env::args().nth(1).unwrap_or_default();
    let mut ok = true;
    // Fonts and other one-off costs come out of a first run.
    drop((feed(100), sheet()));
    println!("{:34}{:>8}{:>8}{:>8}   ms", "", "middle", "99%", "most");
    if only != "sheet" {
        let base = mib();
        let mut h = feed(100_000);
        let built = mib() - base;
        ok &= say(
            "feed: fling",
            flings(&mut h, &[(0.0, -380.0), (0.0, -380.0), (0.0, 380.0)]),
        );
        ok &= say("feed: jump", jumps(&mut h, false));
        // Nothing was touched, so having been everywhere shouldn't cost more than having been nowhere. Every post's size stays known.
        let once = mib() - base;
        jumps(&mut h, false);
        println!(
            "{:34}{built:>8.1}{once:>8.1}{:>8.1}   MiB: at first, after 200 jumps, after 400",
            "feed: memory",
            mib() - base
        );
    }
    if only != "feed" {
        let mut h = sheet();
        ok &= say(
            "sheet: fling",
            flings(
                &mut h,
                &[(-300.0, -380.0), (-380.0, 0.0), (0.0, -380.0), (380.0, 380.0)],
            ),
        );
        ok &= say("sheet: jump", jumps(&mut h, true));
    }
    if only != "sheet" {
        for n in [100, 100_000] {
            let mut h = feed(n);
            h.send(Event::Wheel {
                x: 500.0,
                y: 400.0,
                dx: 0.0,
                dy: 1e9,
            });
            h.wait(100.0);
            let count = |h: &Harness| h.get("Text:0 posts").label.to_string();
            let mut all = Vec::new();
            for _ in 0..40 {
                let was = count(&h);
                h.send(Event::Wheel {
                    x: 500.0,
                    y: 400.0,
                    dx: 0.0,
                    dy: -3000.0,
                });
                all.push(ms(|| {
                    h.send(Event::Wheel {
                        x: 500.0,
                        y: 400.0,
                        dx: 0.0,
                        dy: 1e9,
                    })
                }));
                assert_ne!(count(&h), was, "the end should have loaded more");
            }
            say(&format!("feed: 50 more, at {n}"), all);
        }

        // Where the time goes when nothing is left out: making rows, giving everything a size and a place, and drawing what's in view.
        let n = 2000;
        let base = mib();
        let mut stage = Stage::new(window(), move |_| {
            component(Feed::props().posts(List::from(posts(0, n))).eager(true))
        });
        let mut all = Vec::new();
        let made = ms(|| all = untrack(|| stage.elements()));
        let built = mib() - base;
        let sized = ms(|| {
            untrack(|| {
                all.iter().for_each(|e| {
                    e.w();
                    e.h();
                    e.positions();
                })
            })
        });
        let laid = mib() - base;
        let drawn = ms(|| {
            stage.draw(16.0);
        });
        let each = |mib: f64| mib * 1024.0 / n as f64;
        println!(
            "\n{n} posts, every one built: {made:.0} ms to make, {sized:.0} ms to lay out, {drawn:.1} ms for the first frame. {:.1} KiB each once made, {:.1} KiB once laid out.",
            each(built),
            each(laid)
        );
    }
    if !ok {
        println!("\nSomething took over {LIMIT} ms.");
        std::process::exit(1)
    }
}
