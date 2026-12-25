//! What TodoMVC costs without a browser or a GPU: time, work and memory per chore.
//!
//!   cargo run --release -p todomvc --features headless --bin bench            print
//!   … -- check [app.wasm]                                                     fail if anything got over 5% worse
//!   … -- save [app.wasm]                                                      accept today's numbers
//!
//! Times depend on the machine, so they're only printed. Computations, allocations and bytes come out
//! the same everywhere, so those are what `check` holds to `bench/baseline.txt`.
use oi_ui::{
    headless::Harness,
    reactive::{census, computed},
    stage::Event,
    storage,
    window::Window,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};
use std::{alloc::System, collections::BTreeMap, time::Instant};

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

fn measure(n: usize, counts: &mut Counts) {
    let app = |w| oi_ui::element::component(todomvc::App::props().window(w));
    let window = || Window {
        w: 1000.0,
        h: 720.0,
        ..Default::default()
    };
    println!(
        "{n} todos\n{:18}{:>10}{:>14}{:>14}",
        "", "ms", "computations", "allocations"
    );
    let mut time = |name: &str, times: usize, f: &mut dyn FnMut()| {
        let (at, ran, calls) = (Instant::now(), computed(), memory().1);
        for _ in 0..times {
            f()
        }
        let (ms, ran, calls) = (
            at.elapsed().as_secs_f64() * 1000.0 / times as f64,
            (computed() - ran) / times as u64,
            ((memory().1 - calls) / times) as u64,
        );
        println!("{name:18}{ms:>10.3}{ran:>14}{calls:>14}");
        counts.insert(format!("{n} {name}: computations"), ran);
        counts.insert(format!("{n} {name}: allocations"), calls);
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
    let mut h = h.unwrap();
    let bytes = (memory().0 - base) as u64;
    let r = h.get("Checkbox:Todo number 1").rect;
    let (x, y) = (r.x + 5.0, r.y + 5.0);
    time("type a letter", 20, &mut || h.text("a"));
    h.key("Ctrl+a");
    h.key("Backspace");
    time("move the mouse", 20, &mut || {
        h.send(Event::Move {
            id: 0,
            x,
            y: 400.0,
            touch: false,
        })
    });
    time("toggle one", 10, &mut || {
        h.click_at(x, y);
        h.wait(300.0)
    });
    time("scroll one frame", 30, &mut || {
        h.send(Event::Wheel {
            x,
            y,
            dx: 0.0,
            dy: 20.0,
        });
        h.wait(16.0)
    });
    h.send(Event::Wheel {
        x,
        y,
        dx: 0.0,
        dy: -1e6,
    });
    time("resize", 6, &mut || {
        let w = if h.stage.window.peek().w > 500.0 { 480.0 } else { 1000.0 };
        h.resize(w, 720.0)
    });
    let r = h.get("Mark all as complete").rect;
    time("toggle all", 4, &mut || {
        h.click_at(r.x + 5.0, r.y + 5.0);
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
        .unwrap(),
        "check" => {
            let saved = std::fs::read_to_string(BASELINE).expect("no baseline; run `save` first");
            let mut worse = 0;
            for (name, was) in saved.lines().filter_map(|l| l.split_once(" = ")) {
                let was: u64 = was.parse().unwrap();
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
