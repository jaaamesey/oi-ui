//! How much there is at once while a list goes from one place to another. It counts all memory, so it's alone in here.
#![cfg(feature = "headless")]
use oi_ui::{element::component, headless::Harness, stage::Event};
use oi_ui_kit::prelude::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Count;
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
#[expect(unsafe_code, reason = "it's how memory is counted")]
// SAFETY: it's all left to the system.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        MOST.fetch_max(NOW.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Count = Count;
/// The most there is on the way, over what there was before.
fn peak(f: impl FnOnce()) -> usize {
    let from = NOW.load(Relaxed);
    MOST.store(from, Relaxed);
    f();
    MOST.load(Relaxed) - from
}

ui! {
    Many(items: Vec<usize>) =
        <v scroll h=fill>
            for item in items key=item { <Line id={item} /> }
        </>
    Line(id: usize) =
        <v pad=1>
            <h>
                <v>
                    <text>"a {id}"</>
                    <text>"b {id}"</>
                </>
                <v>
                    <h>
                        <v bg=primary h=4 w=4 />
                        <text>"c {id}"</>
                    </>
                </>
            </>
        </>
}

/// Rather than both being there until it's drawn.
#[test]
fn rows_that_go_make_room_for_the_ones_that_come() {
    let out = Rc::new(Cell::new(None));
    let o = out.clone();
    let window = Window {
        w: 300.0,
        h: 600.0,
        ..Default::default()
    };
    let mut h = Harness::new(window, move |_| {
        let s: Signal<Vec<usize>> = Signal::new(Vec::new());
        o.set(Some(s));
        component(Many::props().items(s))
    });
    let items = out.get().unwrap();
    h.wait(200.0);
    let (none, all) = (NOW.load(Relaxed), |from: usize| (from..from + 200).collect::<Vec<_>>());
    items.set(all(0));
    h.wait(200.0);
    let screenful = NOW.load(Relaxed) - none;
    let jump = |h: &mut Harness| {
        let p = peak(|| {
            h.send(Event::Wheel {
                x: 100.0,
                y: 60.0,
                dx: 0.0,
                dy: 3000.0,
            });
            h.wait(20.0)
        });
        h.wait(300.0);
        p
    };
    // The first time there's more ahead of it than at the top.
    jump(&mut h);
    let jumped = jump(&mut h);
    let next = all(1000);
    let replaced = peak(|| {
        items.set(next);
        h.wait(20.0)
    });
    println!("a screenful takes {screenful} bytes, a jump {jumped} more, new items {replaced} more");
    // Either of what lets go of them early being gone makes a jump take a third.
    assert!(
        jumped < screenful / 4 && replaced < screenful / 20,
        "a screenful takes {screenful} bytes, a jump {jumped} more, new items {replaced} more"
    )
}
