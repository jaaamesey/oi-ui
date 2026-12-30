//! What TodoMVC costs without a browser or a GPU: time, work and memory per chore.
//!
//!   cargo run --release -p todomvc --features headless --bin bench            print
//!   … -- check [app.wasm]                                                     fail if anything got over 5% worse
//!   … -- save [app.wasm]                                                      accept today's numbers
//!
//! What's built for later frames once one has been handed over is counted apart, as `ahead`: nobody waits for that.
//!
//! Times depend on the machine, so they're only printed. Computations, allocations and bytes come out
//! the same everywhere, so those are what `check` holds to `bench/baseline.txt`.
use oi_ui::{
    headless::{Harness, Part, watch},
    reactive::{census, computed},
    stage::Event,
    storage,
    window::Window,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};
use std::{alloc::System, cell::Cell, collections::BTreeMap, time::Instant};

#[global_allocator]
static MEMORY: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;
/// How many bytes are in use, and how many times any were asked for.
fn memory() -> (usize, usize) {
    let s = MEMORY.stats();
    (s.bytes_allocated - s.bytes_deallocated, s.allocations + s.reallocations)
}

const BASELINE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bench/baseline.txt");

/// Name → a count that shouldn't grow.
type Counts = BTreeMap<String, u64>;

/// What something took: milliseconds, computations and allocations.
type Cost = (f64, u64, usize);
fn cost(f: impl FnOnce()) -> Cost {
    let (at, ran, calls) = (Instant::now(), computed(), memory().1);
    f();
    (
        at.elapsed().as_secs_f64() * 1000.0,
        computed() - ran,
        memory().1 - calls,
    )
}
thread_local! {
    /// The longest frame since this was last taken, and all that was done ahead.
    static LONGEST: Cell<f64> = const { Cell::new(0.0) };
    static AHEAD: Cell<Cost> = const { Cell::new((0.0, 0, 0)) };
}

fn measure(n: usize, counts: &mut Counts) {
    let app = |w| oi_ui::element::component(todomvc::App::props().window(oi_ui::reactive::Mut(w)));
    let window = || Window {
        w: 250.0,
        h: 180.0,
        ..Default::default()
    };
    println!(
        "{n} todos\n{:18}{:>10}{:>10}{:>14}{:>14}{:>10}{:>14}{:>14}",
        "", "a frame ms", "all ms", "computations", "allocations", "ahead ms", "computations", "allocations"
    );
    let mut time = |name: &str, times: usize, f: &mut dyn FnMut()| {
        let (mut longest, mut all) = (0.0, (0.0, 0, 0));
        AHEAD.take();
        for _ in 0..times {
            LONGEST.take();
            let c = cost(&mut *f);
            all = (all.0 + c.0, all.1 + c.1, all.2 + c.2);
            longest += LONGEST.take() / times as f64
        }
        let ahead = AHEAD.take();
        let each = |c: Cost| (c.0 / times as f64, c.1 / times as u64, (c.2 / times) as u64);
        let (ms, ran, calls) = each((all.0 - ahead.0, all.1 - ahead.1, all.2 - ahead.2));
        let later = each(ahead);
        println!(
            "{name:18}{longest:>10.3}{ms:>10.3}{ran:>14}{calls:>14}{:>10.3}{:>14}{:>14}",
            later.0, later.1, later.2
        );
        for (what, ran, calls) in [("", ran, calls), (" ahead", later.1, later.2)] {
            counts.insert(format!("{n} {name}{what}: computations"), ran);
            counts.insert(format!("{n} {name}{what}: allocations"), calls);
        }
    };
    // Fonts and other one-off costs come out of a first, empty run.
    storage::save("todos", "");
    drop(Harness::new(window(), app));
    let base = memory().0;
    storage::save(
        "todos",
        (0..n)
            .map(|i| format!("{}Todo number {i}", if i % 3 == 0 { 'x' } else { '-' }))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let mut h = None;
    time("start", 1, &mut || h = Some(Harness::new(window(), app)));
    let mut h = h.expect("it was just made");
    let bytes = (memory().0 - base) as u64;
    let r = h.get("Checkbox:Todo number 1").rect;
    let (x, y) = (r.x + 1.25, r.y + 1.25);
    time("type a letter", 20, &mut || h.text("a"));
    h.key("Ctrl+a");
    h.key("Backspace");
    time("move the mouse", 20, &mut || {
        h.send(Event::Move {
            id: 0,
            x,
            y: 100.0,
            touch: false,
        })
    });
    time("toggle one", 10, &mut || {
        h.click_at(x, y);
        h.wait(300.0)
    });
    time("scroll one frame", 30, &mut || {
        h.send(Event::Wheel { x, y, dx: 0.0, dy: 5.0 });
        h.wait(16.0)
    });
    h.send(Event::Wheel {
        x,
        y,
        dx: 0.0,
        dy: -1e6,
    });
    time("resize", 6, &mut || {
        let w = if h.stage.window.peek().w > 125.0 { 120.0 } else { 250.0 };
        h.resize(w, 180.0)
    });
    let r = h.get("Mark all as complete").rect;
    time("toggle all", 4, &mut || {
        h.click_at(r.x + 1.25, r.y + 1.25);
        h.wait(300.0)
    });
    time("filter", 4, &mut || {
        let to = if h.stage.window.peek().route.is_empty() {
            "/active"
        } else {
            ""
        };
        h.stage.window.update(|w| w.route = to.into());
        h.wait(300.0)
    });
    println!(
        "{:18}{:>10.1} KiB, {:.1} a row",
        "memory",
        bytes as f64 / 1024.0,
        bytes as f64 / 1024.0 / n as f64
    );
    counts.insert(format!("{n} memory: bytes"), bytes);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("", |a| a);
    let mut counts = Counts::new();
    watch(|part, go| {
        let c = cost(go);
        match part {
            Part::Frame => LONGEST.set(LONGEST.get().max(c.0)),
            Part::Load => {}
            Part::Ahead => {
                let a = AHEAD.get();
                AHEAD.set((a.0 + c.0, a.1 + c.1, a.2 + c.2))
            }
        }
    });
    for n in [100, 1000] {
        measure(n, &mut counts);
        println!()
    }
    if let Some(wasm) = args.get(1) {
        counts.insert(
            "wasm: bytes".into(),
            std::fs::metadata(wasm).expect("no such wasm file").len(),
        );
    }
    match mode {
        "census" => {
            for (name, count) in census().iter().take(24) {
                println!("{name:16}{count:>8}")
            }
        }
        "save" => std::fs::write(
            BASELINE,
            counts.iter().map(|(k, v)| format!("{k} = {v}\n")).collect::<String>(),
        )
        .expect("the baseline can be written to"),
        "check" => {
            let saved = std::fs::read_to_string(BASELINE).expect("no baseline; run `save` first");
            let mut worse = 0;
            for (name, was) in saved.lines().filter_map(|l| l.split_once(" = ")) {
                let was: u64 = was.parse().expect("the baseline has whole numbers");
                let Some(&now) = counts.get(name) else { continue };
                // A little slack, so tiny counts don't trip over one more step.
                if now as f64 > was as f64 * 1.05 + 4.0 {
                    worse += 1;
                    println!("WORSE   {name}: {was} → {now}")
                } else if (now as f64) < was as f64 * 0.95 - 4.0 {
                    println!("better  {name}: {was} → {now}")
                }
            }
            if worse > 0 {
                println!("\nIf that's intended, run `bench save` and commit the new baseline with the reason.");
                std::process::exit(1)
            }
            println!("no regressions")
        }
        _ => {}
    }
}
