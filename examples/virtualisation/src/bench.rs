//! Holds the long lists to what they promise: no frame of a fling, and no jump, takes over 8 ms.
//!
//!   cargo run --release -p virtualisation --features headless --bin virtualisation-bench            everything
//!   … -- feed|sheet|more                                                                             one of them, or only loading more of the feed
//!
//! Times are for everything up to handing over a frame, without the GPU's part. Rows built ahead after that are listed apart: hosts give
//! those a few milliseconds at a time, and so does this. `AHEAD=off` leaves it out, to see what it's good for.
use oi_ui::{
    List,
    element::component,
    headless::{Harness, Part, on_the_clock, watch},
    reactive::untrack,
    stage::{Event, Stage},
    window::Window,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};
use std::{
    alloc::System,
    cell::{Cell, RefCell},
    time::Instant,
};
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
        w: 250.0,
        h: 180.0,
        ..Default::default()
    }
}
fn feed(n: usize) -> Harness {
    let h = Harness::new(window(), move |_| {
        component(Feed::props().posts(List::from(posts(0, n))))
    });
    on_the_clock();
    h
}
fn sheet() -> Harness {
    let h = Harness::new(window(), |_| component(Sheet::props().rows(ROWS).columns(COLUMNS)));
    on_the_clock();
    h
}
fn mib() -> f64 {
    memory().0 as f64 / 1048576.0
}
thread_local! {
    /// What was built ahead since this was last taken, in milliseconds, and the same for each time something was measured.
    static AHEAD: Cell<f64> = const { Cell::new(0.0) };
    /// What getting pictures took, which hosts do on other threads.
    static LOADS: Cell<f64> = const { Cell::new(0.0) };
    static LATER: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}
/// How long something takes, without what's built ahead and without getting pictures.
fn ms(f: impl FnOnce()) -> f64 {
    AHEAD.take();
    LOADS.take();
    let at = Instant::now();
    f();
    let (all, ahead) = (at.elapsed().as_secs_f64() * 1000.0, AHEAD.take());
    LATER.with(|l| l.borrow_mut().push(ahead));
    all - ahead - LOADS.take()
}

/// Prints the middle, the 99th percentile and the longest, of frames and of what was built ahead after each. Under the limit if even the
/// longest frame is, but for one hiccup in 200.
fn say(what: &str, mut all: Vec<f64>) -> bool {
    let mut later = LATER.take();
    all.sort_by(f64::total_cmp);
    later.sort_by(f64::total_cmp);
    let of = |all: &[f64], p: f64| all[((all.len() - 1) as f64 * p) as usize];
    let at = |p| of(&all, p);
    let ok = at(0.995) <= LIMIT;
    println!(
        "{what:34}{:>8.2}{:>8.2}{:>8.2}{:>12.2}{:>8.2}{:>8.2}{}",
        at(0.5),
        at(0.99),
        at(1.0),
        of(&later, 0.5),
        of(&later, 0.99),
        of(&later, 1.0),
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
            x: 125.0,
            y: 100.0,
            touch: true,
            shift: false,
        });
        for i in 1..=5 {
            h.now += 16.0;
            all.push(ms(|| {
                h.send(Event::Move {
                    id: 1,
                    x: 125.0 + dx * i as f32 / 5.0,
                    y: 100.0 + dy * i as f32 / 5.0,
                    touch: true,
                })
            }));
        }
        h.send(Event::Up {
            id: 1,
            x: 125.0 + dx,
            y: 100.0 + dy,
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
            let (dx, dy) = (if both { far(15e3) } else { 0.0 }, far(75e4));
            h.wait(16.0);
            ms(|| {
                h.send(Event::Wheel {
                    x: 125.0,
                    y: 100.0,
                    dx,
                    dy,
                })
            })
        })
        .collect()
}

fn main() {
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/web")).expect("run where it was built");
    let only = std::env::args().nth(1).unwrap_or_default();
    let mut ok = true;
    // Fonts and other one-off costs come out of a first run.
    drop((feed(100), sheet()));
    let off = std::env::var("AHEAD").is_ok_and(|a| a == "off");
    watch(move |part, go| {
        if off && part == Part::Ahead {
            return;
        }
        let at = Instant::now();
        go();
        let took = at.elapsed().as_secs_f64() * 1000.0;
        match part {
            Part::Ahead => AHEAD.set(AHEAD.get() + took),
            Part::Load => LOADS.set(LOADS.get() + took),
            Part::Frame => {}
        }
    });
    println!("{:34}{:^24}    {:^24}", "", "a frame, ms", "built ahead after it, ms");
    println!(
        "{:34}{:>8}{:>8}{:>8}{:>12}{:>8}{:>8}",
        "", "middle", "99%", "most", "middle", "99%", "most"
    );
    if only != "sheet" && only != "more" {
        let base = mib();
        let mut h = feed(100_000);
        let built = mib() - base;
        ok &= say(
            "feed: fling",
            flings(&mut h, &[(0.0, -95.0), (0.0, -95.0), (0.0, 95.0)]),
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
    if only != "feed" && only != "more" {
        let mut h = sheet();
        ok &= say(
            "sheet: fling",
            flings(&mut h, &[(-75.0, -95.0), (-95.0, 0.0), (0.0, -95.0), (95.0, 95.0)]),
        );
        ok &= say("sheet: jump", jumps(&mut h, true));
    }
    if only != "sheet" {
        for n in [100, 100_000] {
            let mut h = feed(n);
            h.send(Event::Wheel {
                x: 125.0,
                y: 100.0,
                dx: 0.0,
                dy: 1e9,
            });
            h.wait(100.0);
            let count = |h: &Harness| h.get("Text:0 posts").label.to_string();
            let mut all = Vec::new();
            for _ in 0..40 {
                let was = count(&h);
                h.send(Event::Wheel {
                    x: 125.0,
                    y: 100.0,
                    dx: 0.0,
                    dy: -750.0,
                });
                all.push(ms(|| {
                    h.send(Event::Wheel {
                        x: 125.0,
                        y: 100.0,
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
