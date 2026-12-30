//! Making rows ready ahead is only ever about time: with it and without, every frame is the same to the pixel.
#![cfg(feature = "headless")]
use oi_ui::{
    Color,
    element::component,
    headless::{Harness, Part, watch},
    reactive::{Untracked, computed, root},
    semantics::{nearby, semantics},
    stage::Event::{self, *},
};
use oi_ui_kit::prelude::*;
use std::cell::Cell;

// How often anything was asked of the library.
thread_local!(static TURNS: Cell<usize> = const { Cell::new(0) });
thread_local!(static TOLD: std::cell::RefCell<Vec<(&'static str, usize)>> = const { std::cell::RefCell::new(Vec::new()) });
fn tell(what: &'static str, i: usize) {
    TOLD.with(|t| t.borrow_mut().push((what, i)))
}
// What rows get at while they're built, though it's not theirs.
thread_local!(static OUTSIDE: Cell<Option<Outside>> = const { Cell::new(None) });
#[derive(Clone, Copy)]
struct Outside {
    built: Signal<usize>,
    last: Untracked<usize>,
    names: List<usize>,
    gone: Signal<usize>,
}
fn outside() -> Outside {
    OUTSIDE.get().unwrap()
}
/// Writes to all of it, and says what was there.
fn meddle(i: usize) -> usize {
    let mut o = outside();
    o.built.update(|n| *n += 1);
    let was = o.last.get();
    o.last.set(i);
    o.names.push(i);
    if o.names.len() > 3 {
        let first = o.names.signals()[0];
        o.names.remove(first)
    }
    storage::save("last", i.to_string());
    was
}
/// Goes wrong unless what's written is there right after.
fn rely(i: usize) -> usize {
    let mut o = outside();
    let n = o.names.len();
    o.names.push(i);
    assert_eq!(*o.names.signals()[n].peek(), i);
    while o.names.len() < n + 3 {
        o.names.extend([i, i])
    }
    o.names.retain(|x| *x != i);
    assert!(!o.names.snapshot().contains(&i));
    o.names.push(i);
    o.built.set(i);
    assert_eq!(*o.built.peek(), i);
    o.last.set(i);
    assert_eq!(o.last.get(), i);
    storage::save("last", i.to_string());
    assert_eq!(storage::load("last").unwrap(), i.to_string().as_str());
    storage::forget("last");
    assert!(storage::load("last").is_none());
    let kept = storage::storage("last", "");
    kept.set(i.to_string().into());
    assert_eq!(kept.get(), i.to_string().as_str());
    n
}
#[derive(Clone, PartialEq, Default, Debug)]
struct Both {
    a: usize,
    b: usize,
}
/// Something that's worked out, and cleans up after itself each time.
fn weigh(n: usize) -> usize {
    let made = Signal::new(2 * n);
    on_cleanup(move || outside().gone.update(|g| *g += *made.peek()));
    *made.peek()
}
fn told() -> String {
    let o = outside();
    format!("{} {} {:?}", o.built.get(), o.gone.get(), o.names.snapshot())
}
fn stored() -> String {
    storage::load("last").map_or(String::new(), |s| s.to_string())
}
/// Says what was kept last, and then keeps something else, all as it's built.
fn keep(i: usize) -> String {
    untrack(|| {
        let kept = storage::storage("last", "");
        let was = kept.get().to_string();
        kept.set(i.to_string().into());
        was
    })
}
thread_local!(static MADE: Cell<usize> = const { Cell::new(0) });
const RED: Color = Color::rgb(0xff0000);
const BLUE: Color = Color::rgb(0x0000ff);
const GREEN: Color = Color::rgb(0x00ff00);
fn made() -> usize {
    MADE.set(MADE.get() + 1);
    MADE.get()
}
/// Some are a lot taller than others, so nobody can guess where one is.
fn tall(i: usize) -> f32 {
    6.0 + (i * 7919 % 17) as f32 + if i.is_multiple_of(9) { 70.0 } else { 0.0 }
}
ui! {
    Plain(ids: List<usize>) =
        <v scroll h=fill gap=1>
            <v h=20 bg={RED} />
            for i in ids key=i { <One i /> }
            <v h=20 bg={RED} />
        </>
    Same(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i h=9 { <v><text>"Row {i}"</></> }
        </>
    Sideways(ids: List<usize>) =
        <h scroll w=fill h=fill>
            for i in ids key=i { <v w={tall(i)} h=20 bg={if i % 2 == 0 { RED } else { BLUE }} shadow=6 /> }
        </>
    Tiles(ids: List<usize>) =
        <v scroll h=fill>
            <grid w=fill cols=3 gap=1>
                for i in ids key=i { <One i /> }
            </>
        </>
    /// Something in each sticks out of it, further than rows are built for without `overhang`.
    Hangs(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i overhang=70 {
                <v h={tall(i)}>
                    <v h=0><v dy=-70 dx={(i % 5) as f32 * 12.0} w=8 h=8 bg={if i % 2 == 0 { RED } else { BLUE }} /></>
                </>
            }
        </>
    /// The same, to the side.
    Leans(ids: List<usize>) =
        <h scroll w=fill h=fill>
            for i in ids key=i overhang=70 {
                <v w={tall(i)} h=20>
                    <v w=0><v dx=-70 dy={(i % 5) as f32 * 4.0} w=8 h=8 bg={if i % 2 == 0 { RED } else { BLUE }} /></>
                </>
            }
        </>
    /// It goes any way, so both the rows and what's in each of them come into view.
    Sheet(ids: List<usize>) =
        <v scroll=both h=fill>
            for i in ids key=i { <Cells i /> }
        </>
    Cells(i: usize) =
        <h h={tall(i)}>for j in 0..200 key=j { <Square i j /> }</>
    Square(i: usize, j: usize) =
        _ = made()
        <v w={tall(j)} h=fill bg={if (i + j) % 2 == 0 { RED } else { BLUE }}>
            <text>"{i} {j}"</>
        </>
    Odd(ids: List<usize>) =
        <v scroll h=fill>
            <grid w=fill cols=3 gap=1>
                for i in ids key=i { <v h={tall(i)} bg={BLUE} colSpan={if i == 40 { 3 } else { 1 }} /> }
            </>
        </>
    Snaps(ids: List<usize>) =
        <v scroll snap=start h=fill>
            for i in ids key=i { <One i /> }
        </>
    Nested(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i {
                <v pad=2 bg={if i % 2 == 0 { RED } else { BLUE }}>
                    for j in 0..(i * 5 % 23) { <v h={4.0 + (j % 3) as f32}><text>"{i} {j}"</></> }
                </>
            }
        </>
    /// Each scrolls to one of its own rows as soon as it's there.
    Shows(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Shown i /> }
        </>
    Shown(i: usize) =
        mut to := Some(6usize)
        <v h=20 pad=1>
            <v scroll h=fill>
                for j in 0..20 key=j reveal={mut to} {
                    <v h=5 bg={if j % 2 == 0 { RED } else { BLUE }}>
                        <text>"{j}"</>
                    </>
                }
            </>
        </>
    /// The 12th wants focus as soon as it's there, and all of them change something of their own.
    Asks() =
        <v scroll h=fill>
            for i in 0..40 key=i { <Asked i /> }
        </>
    Asked(i: usize) =
        mut on := i == 11
        mut text := "x"
        mut seen := false
        mut late := false
        _ = made()
        effect(|| seen = true)
        after(200, || late = true)
        <v h=10 bg={if seen { BLUE } else { RED }}>
            <input label="{i}" value={mut text} focus={mut on} h=8 w=fill />
        </>
    /// Each looks different a while after it's there.
    Late(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Timed /> }
        </>
    Timed() =
        mut seen := false
        after(100, || seen = true)
        <v h=10 bg={if seen { BLUE } else { RED }} />
    /// Each comes in once it's there.
    Eases(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Eased i /> }
        </>
    Eased(i: usize) =
        x := ease_from(0.0, 40.0, 200)
        y := ease(if i % 2 == 0 { x } else { 20.0 }, 100)
        <h h=10 bg={BLUE}>
            <v w={x} h=5 bg={RED} />
            <v w={y} h=5 bg={GREEN} />
        </>
    /// All a row only looks at once: what it began with, and in a style, a text, an `if` and a loop.
    Starts(y: usize) =
        <v scroll h=fill>
            for i in 0..40 key=i {
                <v h=10>
                    <v h=fill w=fill>
                        <Start i y />
                    </>
                </>
            }
        </>
    Start(i: usize, y: usize) =
        mut x := *y.peek()
        <h h=fill w=fill bg={if *y.peek() == 1 { RED } else { BLUE }} onClick={|| x += 1}>
            <text>"{x} {y.peek()}"</>
            if *y.peek() == 1 { <v w=5 h=5 bg={GREEN} /> }
            for j in 0..*y.peek() key=j { <v w=3 h=8 bg={GREEN} /> }
        </>
    /// Each writes to what isn't its own as it's built and as it goes, and shows what it found there.
    Meddles(ids: List<usize>) =
        <v h=fill>
            <text>{told()}</>
            <v scroll h=fill>
                for i in ids key=i { <Meddled i /> }
            </>
        </>
    Meddled(i: usize) =
        was := untrack(|| meddle(i))
        on_cleanup(|| outside().gone.update(|n| *n += 1))
        <v h=10><text>"{i} {was}"</></>
    /// Each tells what the list is in that it's there, as it's built. That shows it, and keeps it.
    Calls(ids: List<usize>) =
        mut count := 0
        mut last := 0
        <v h=fill>
            <text>"{count} {last}"</>
            <Callers
                ids
                onBuilt={|n| {
                    count += 1;
                    last = n;
                    storage::save("last", n.to_string());
                    after(50, || last += 1000)
                }}
            />
        </>
    Callers(ids: List<usize>, on_built: On<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Caller i onBuilt={on_built} /> }
        </>
    Caller(i: usize, on_built: On<usize>) =
        n := untrack(|| {
            on_built.call_with(i);
            i
        })
        <v h=10><text>"{n}"</></>
    /// Each writes to what other things follow from, and counts on those right after. Nothing else may hear of it before the row is there.
    Follows(ids: List<usize>) =
        mut xs := vec![0usize]
        mut ys: List<usize> := List::from(vec![0usize])
        mut both := Both::default()
        count := xs.len()
        twice := weigh(count)
        odd := ys.filter(|x| *x % 2 == 1)
        effect(|| {
            let _ = (count, odd.len(), both.a);
            untrack(|| outside().built.update(|n| *n += 1))
        })
        <v h=fill>
            <text>"{count} {twice} {odd.len()} {both.a} {both.b} {told()}"</>
            <v scroll h=fill>
                for i in ids key=i {
                    <Follower
                        i
                        onAdd={|| {
                            for _ in 0..500 {
                                if twice > 2 * (i % 50) {
                                    break;
                                }
                                xs.push(1)
                            }
                            assert!(twice > 2 * (i % 50), "it never gets there");
                            ys.push(2 * i + 1);
                            assert_eq!(*odd.peek().signals().last().unwrap().peek(), 2 * i + 1);
                            both = Both { a: i, b: i + 1 };
                            assert_eq!((both.a, both.b), (i, i + 1));
                            both.a += 1;
                            assert_eq!(both, Both { a: i + 1, b: i + 1 })
                        }}
                    />
                }
            </>
        </>
    Follower(i: usize, on_add: On) =
        n := untrack(|| {
            on_add.call();
            i
        })
        <v h=10><text>"{n}"</></>
    /// Each takes back what it did, some of it as it was built and some later. That goes wrong if it never did it.
    Undoes(ids: List<usize>) =
        mut open := 0usize
        mut later := 0usize
        <v h=fill>
            <text>"{open} {later}"</>
            <v scroll h=fill>
                for i in ids key=i {
                    <Undoer
                        i
                        onOpen={|| open += 1}
                        onClose={|| open -= 1}
                        onLater={|| later += 1}
                        onLeave={|| later -= 1}
                    />
                }
            </>
        </>
    Undoer(i: usize, on_open: On, on_close: On, on_later: On, on_leave: On) =
        untracked mut handle := None::<usize>
        n := untrack(|| {
            if i % 7 == 6 {
                on_open.call()
            }
            i
        })
        effect(|| {
            handle = Some(i);
            if i % 5 == 4 {
                on_later.call()
            }
        })
        on_cleanup(|| {
            assert_eq!(handle, Some(i));
            if i % 7 == 6 {
                on_close.call()
            }
            if i % 5 == 4 {
                on_leave.call()
            }
        })
        <v h=10><text>"{n}"</></>
    /// What's in a row is only built as the frame comes to it, and begins with what those before it wrote by then.
    Titles(ids: List<usize>) =
        mut section := 0usize
        <v scroll h=fill>
            for i in ids key=i {
                <v h=20>
                    match i % 7 {
                        3 => { <Title onTitle={|| section += 1} /> }
                        5 => { for j in 0..2 key=j { <Under i={i * 10 + j} section /> } }
                        6 => { <text>"{i}, {section.peek()}"</> }
                        _ => { <Under i section /> }
                    }
                </>
            }
        </>
    Title(on_title: On) =
        n := untrack(|| {
            on_title.call();
            1
        })
        <text>"Title {n}"</>
    Under(i: usize, section: usize) =
        mut at := *section.peek()
        <text onClick={|| at += 1}>"{i}, {at}"</>
    /// What's worked out for all of them remembers what it was, says so elsewhere, and comes up as the first row asks for it.
    Wonders(ids: List<usize>) =
        mut a := 3usize
        mut last := 0usize
        since := {
            let now = a;
            untrack(|| {
                let d = now + 1000 - last;
                last = now;
                d
            })
        }
        wide := ease(if ids.len() % 2 == 0 { 40.0 } else { 5.0 }, 400)
        <v h=fill>
            <text>"{last}"</>
            <v scroll h=fill>
                for i in ids key=i {
                    <v h=10>
                        if i % 23 == 22 {
                            <v h=4 w={wide} bg={RED} />
                            <Wonderer
                                i
                                since
                                onAsk={|| {
                                    if i % 2 == 0 {
                                        a = i
                                    }
                                }}
                            />
                        }
                    </>
                }
            </>
        </>
    Wonderer(i: usize, since: usize, on_ask: On) =
        n := untrack(|| {
            on_ask.call();
            since
        })
        <text>"{i} {n}"</>
    /// The 39th writes to what those after it begin with.
    Sections() =
        mut section := 0usize
        <v scroll h=fill>
            for i in 0..300 key=i {
                <v h=10>if i == 39 { <Title onTitle={|| section += 1} /> } else { <Under i section /> }</>
            }
        </>
    /// The same, but there's no `if` that could be built again, and it's looked at in every way there is.
    Plainly(ids: List<usize>) =
        mut section := 0usize
        mut open := 0usize
        <v scroll h=fill>
            for i in ids key=i {
                <v h=10><Begins i section onBegin={|| section += 1} onOpen={|| open += 1} onClose={|| open -= 1} /></>
            }
        </>
    Begins(i: usize, section: usize, on_begin: On, on_open: On, on_close: On) =
        n := untrack(|| {
            if i % 13 == 0 {
                on_begin.call()
            }
            i
        })
        at := *section.peek()
        next := at + 1
        mut own := *section.peek()
        mut of := *next.peek()
        effect(|| on_open.call())
        on_cleanup(|| on_close.call())
        <h>
            <text
                onClick={|| {
                    own += 1;
                    of += 1
                }}
            >
                "{n}: {at} {own} {of}"
            </>
            for j in 0..*section.peek() % 3 key=j { <text>"{j}"</> }
        </>
    /// Which arm it is goes by something outside, and either way it's kept. Nothing in a row writes to that.
    Either(on: bool, count: usize) =
        mut section := 0usize
        mut open := 0usize
        <v h=fill>
            <v scroll h=fill>
                for i in 0..300 key=i {
                    <v h=10 keep={i % 2 == 0}>
                        if on || section > 0 {
                            <text>"other {i}"</>
                        } else {
                            <Begun i onOpen={|| open += 1} onClose={|| open -= 1} />
                        }
                    </>
                }
            </>
            <v h=6>if count > 0 { <Title onTitle={|| section += 1} /> }</>
        </>
    Meddling(does: bool) =
        mut section := 0usize
        <v scroll h=fill>
            for i in 0..300 key=i {
                <v h=10>
                    <Numbered
                        i
                        onMade={|| {
                            if does {
                                section += 1
                            }
                        }}
                    />
                </>
            }
        </>
    /// The 39th writes as it's built, but only once `on` is set.
    Later(on: bool) =
        mut section := 0usize
        <v h=fill>
            <v h=0><text>"count {section}"</></>
            <v scroll h=fill>
                for i in 0..100 key=i {
                    <v h=10>
                        if on && i == 39 { <Title onTitle={|| section += 1} /> }
                        <Under i section />
                    </>
                }
            </>
        </>
    /// What one of them eases to writes as it's worked out, but only once `on` is set. So does which arm it has.
    EasesTo(on: bool) =
        mut count := 0
        <v h=fill>
            <v h=0><text>"count {count}"</></>
            <v scroll h=fill>
                for i in 0..100 key=i { <v h=10><EasedTo i on onWrite={|| count += 1} /></> }
            </>
        </>
    EasedTo(i: usize, on: bool, on_write: On) =
        to := {
            if on && i == 39 {
                untrack(|| on_write.call());
                40.0
            } else {
                20.0
            }
        }
        <v h=5 w={ease(to, 200)} />
        if on { <text>"on"</> } else { <text>"off"</> }
    Numbered(i: usize, on_made: On) =
        n := untrack(|| {
            on_made.call();
            made();
            i
        })
        <text>"{n}"</>
    Begun(i: usize, on_open: On, on_close: On) =
        after(50, || tell("late", i))
        effect(|| {
            on_open.call();
            tell("open", i)
        })
        on_cleanup(|| {
            on_close.call();
            tell("close", i)
        })
        <text>"first {i}"</>
    /// The 39th writes to something, and what's worked out from it remembers what it was.
    Since(a: usize) =
        mut now := a
        mut last := 0usize
        since := {
            let n = now;
            untrack(|| {
                let d = n - last;
                last = n;
                d
            })
        }
        <v h=fill>
            <text>"{since}"</>
            <v scroll h=fill>
                for i in 0..300 key=i {
                    <Comes
                        i
                        onCome={|| {
                            now = 100;
                            _ = *since.peek()
                        }}
                    />
                }
            </>
        </>
    Comes(i: usize, on_come: On) =
        n := untrack(|| {
            if i == 39 {
                on_come.call()
            }
            i
        })
        <v h=10><text>"row {n}"</></>
    /// Each counts on finding what it wrote a moment ago.
    Counts(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Counted i /> }
        </>
    Counted(i: usize) =
        was := untrack(|| rely(i))
        <v h=10><text>"{i} {was}"</></>
    /// Shows what another row has stored last.
    Stores(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Stored i /> }
        </>
    Stored(i: usize) =
        was := stored()
        effect(|| storage::save("last", i.to_string()))
        <v h=10><text>"{i} {was}"</></>
    /// The same with a signal that's kept.
    Keeps(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i { <Keeping i /> }
        </>
    Keeping(i: usize) =
        was := keep(i)
        <v h=10><text>"{i} {was}"</></>
    /// Something outside shows whether any row waits.
    Waits(ids: List<usize>) =
        mut busy := false
        <v h=fill>
            <v h=5 bg={if busy { RED } else { GREEN }} />
            <v scroll h=fill>
                for i in ids key=i {
                    <v h=10 waiting={i % 25 == 24} busy={mut busy} fallback={<v h=fill bg={BLUE} />}>
                        <text>"{i}"</>
                    </>
                }
            </>
        </>
    /// What takes long is left for later, which goes by time.
    Defers(ids: List<usize>) =
        <v scroll h=fill>
            for i in ids key=i {
                <v h=10 deferred fallback={<v h=fill bg={GREEN} />}>
                    <v h=fill bg={if i % 2 == 0 { RED } else { BLUE }} />
                </>
            }
        </>
    /// Opens something with a field that wants focus, in a loop.
    Opens() =
        mut open := false
        mut text := ""
        mut on := true
        <v>
            <v role=button label="Open" w=20 h=10 onClick={|| open = true} />
            if open {
                <v>for i in 0..1 key=i { <input label="field" value={mut text} focus={mut on} h=8 w=40 /> }</>
            }
        </>
    /// Glows far past its own edge, and makes a show of coming and going.
    One(i: usize) =
        _ = made()
        mut open := false
        <v
            h={tall(i) + if open { 10.0 } else { 0.0 }}
            onClick={|| open = !open}
            bg={if i % 2 == 0 { RED } else { BLUE }}
            shadow=8
            motion=300
            enter={|t| Pose::new().shift(t.between(60, 0), 0)}
            leave={|t| Pose::new().shift(0, t.between(60, 0))}
        >
            <text wrap>"Row {i} says something that goes on for a while"</>
        </>
}

type App = fn(List<usize>);
enum Do {
    Send(Event),
    /** Takes out the third from the top, puts new ones at the start and the end, or leaves only a few. */
    Remove,
    Add,
    Cut,
    Size(f32),
}
/// What happens in each frame, an order that's as good as any.
fn wheel(by: f32) -> Option<Do> {
    let (x, y) = (30.0, 30.0);
    Some(Do::Send(Wheel { x, y, dx: by, dy: by }))
}
fn script(seed: u64) -> Vec<Option<Do>> {
    let mut x = seed * 7919 + 11;
    let mut below = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) % n
    };
    let (mut all, touch, id) = (Vec::new(), true, 1);
    for _ in 0..16 {
        match below(9) {
            0 | 1 => (0..12).for_each(|i| all.push(wheel(3.0 + i as f32))),
            2 => (0..8).for_each(|_| all.push(wheel(-11.0))),
            3 => all.push(wheel(below(3000) as f32 - 1200.0)),
            4 | 5 => {
                let by = if below(3) == 0 { 12.0 } else { -12.0 };
                let shift = false;
                let at = |i: i32| 30.0 + by * i as f32;
                let (x, y) = (at(0), at(0));
                all.push(Some(Do::Send(Down { id, x, y, touch, shift })));
                for i in 1..4 {
                    let (x, y) = (at(i), at(i));
                    all.push(Some(Do::Send(Move { id, x, y, touch })))
                }
                let (x, y) = (at(4), at(4));
                all.push(Some(Do::Send(Up { id, x, y, touch })));
                all.extend((0..30).map(|_| None))
            }
            6 => all.push(Some(if below(4) == 0 { Do::Cut } else { Do::Remove })),
            7 => all.push(Some(Do::Add)),
            _ => all.push(Some(Do::Size(50.0 + below(3) as f32 * 15.0))),
        }
        all.extend((0..below(6)).map(|_| None))
    }
    all
}
/// Once all has come to rest and whatever there is to make ready is ready, there's nothing left to do: no frames, no rows and nothing worked
/// out, however long that is.
fn rests(h: &mut Harness, ahead: bool) {
    let is_done = |h: &Harness| if ahead { h.is_idle() } else { !h.stage.is_dirty() };
    for _ in 0..2000 {
        if is_done(h) {
            break;
        }
        h.wait(16.0)
    }
    assert!(is_done(h), "it never comes to rest");
    // What only waits for its time, such as a scroll bar that goes away.
    h.wait(3000.0);
    let did = || (if ahead { TURNS.get() } else { 0 }, MADE.get(), computed());
    let was = did();
    h.wait(1000.0);
    assert_eq!(did(), was, "something still goes on at rest")
}
/// How each frame looks, and how many rows it had to make itself.
fn play(app: App, script: Vec<Option<Do>>, ahead: Option<usize>) -> Vec<(Vec<u8>, usize, Vec<String>)> {
    watch(move |part, go| {
        TURNS.set(TURNS.get() + 1);
        let was = MADE.get();
        if part != Part::Ahead || ahead.is_some() {
            go()
        }
        if part == Part::Ahead {
            MADE.set(was)
        }
    });
    let mut ids = List::from((0..300).collect::<Vec<_>>());
    storage::forget("last");
    OUTSIDE.set(Some(root(|| Outside {
        built: Signal::new(0),
        last: Untracked::new(0),
        names: List::from(vec![0]),
        gone: Signal::new(0),
    })));
    let window = Window {
        w: 60.0,
        h: 60.0,
        ..Window::default()
    };
    let mut h = Harness::new(window, move |_| app(ids)).real_pixels(1.0);
    if let Some(n) = ahead.filter(|n| *n > 0) {
        h.pieces_per_frame(n)
    }
    let mut new = 1000;
    let frame = |what| {
        MADE.set(0);
        let mut event = None;
        match what {
            Some(Do::Send(e)) => event = Some(e),
            Some(Do::Remove) => {
                if ids.len() > 3 {
                    let third = ids.signals()[2];
                    ids.remove(third)
                }
            }
            Some(Do::Add) => {
                ids.insert(0, new);
                ids.insert(ids.len() / 2, new + 1);
                ids.push(new + 2);
                new += 3
            }
            Some(Do::Cut) => ids.retain(|i| i % 5 == 0),
            Some(Do::Size(w)) => h.stage.window.update(|s| s.w = w),
            None => (),
        }
        h.next(event);
        let made = MADE.get();
        // What a screen reader is told, which goes by more than what's in view.
        let said = semantics(&h.stage)
            .into_iter()
            .map(|n| format!("{:?} {} {:?} {}", n.role, n.label, n.rect, n.focused));
        (h.pixels().2, made, said.collect())
    };
    let all = script.into_iter().map(frame).collect();
    rests(&mut h, ahead.is_some());
    all
}
/// More of them with `SEEDS=100`, and with `FROM=50` it starts there.
fn seeds() -> std::ops::RangeInclusive<u64> {
    let or = |name, or| std::env::var(name).map_or(or, |n| n.parse().unwrap());
    or("FROM", 1)..=or("SEEDS", 3)
}
fn same(name: &str, app: App) {
    same_in(name, app, seeds())
}
fn same_in(name: &str, app: App, seeds: std::ops::RangeInclusive<u64>) {
    for seed in seeds {
        // As much as there's to do, or hardly anything at a time.
        let ahead = [0, 1, 9][seed as usize % 3];
        let (without, with) = (play(app, script(seed), None), play(app, script(seed), Some(ahead)));
        assert_eq!(with.len(), without.len());
        let off = with.iter().zip(&without).position(|(a, b)| a.0 != b.0 || a.2 != b.2);
        assert_eq!(
            off, None,
            "{name}, seed {seed}, {ahead} pieces at a time: another picture"
        );
    }
}
macro_rules! same {
    ($($name:ident $app:ident),*) => {$(
        #[test]
        fn $name() {
            same(stringify!($app), |ids| component($app::props().ids(ids)))
        }
    )*};
}
same!(a_list Plain, rows_of_one_size Same, one_that_goes_sideways Sideways, a_grid Tiles, a_grid_with_a_wide_one Odd, one_that_snaps Snaps, rows_that_something_hangs_out_of Hangs, columns_that_something_hangs_out_of Leans, one_that_goes_any_way Sheet, rows_that_do_something_later Late, rows_that_ease_in Eases, lists_in_a_list Nested, lists_that_scroll_to_a_row Shows, rows_that_change_what_is_not_theirs Meddles, rows_that_store_something Stores, rows_that_call_what_they_are_in Calls, rows_that_count_on_what_they_wrote Counts, rows_that_count_on_what_follows Follows, rows_that_take_back_what_they_did Undoes, rows_that_begin_with_what_others_wrote Titles, rows_that_are_the_first_to_ask Wonders, rows_that_look_only_once Plainly, rows_that_are_deferred Defers, rows_that_keep_something Keeps, rows_that_wait Waits);

/// One that scrolls went as what it was in caught up, or while it still glided, and rows came and went before their effects ran.
#[test]
fn what_went_wrong_before() {
    same_in("Shows", |ids| component(Shows::props().ids(ids)), 13..=13);
    same_in("Shows", |ids| component(Shows::props().ids(ids)), 18..=18);
    same_in("Undoes", |ids| component(Undoes::props().ids(ids)), 14..=14)
}

fn down(h: &mut Harness, by: f32) {
    h.send(Wheel {
        x: 30.0,
        y: 30.0,
        dx: 0.0,
        dy: by,
    });
    h.wait(16.0)
}
fn small(app: impl FnOnce() + 'static) -> Harness {
    let mut h = Harness::new(
        Window {
            w: 60.0,
            h: 60.0,
            ..Window::default()
        },
        move |_| app(),
    )
    .real_pixels(1.0);
    h.wait(16.0);
    h
}
/// Several come in one frame, and one of them writes to what the next was made ready with.
#[test]
fn a_row_begins_with_what_the_one_before_it_wrote() {
    let mut h = small(|| component(Sections::props()));
    (0..30).for_each(|_| down(&mut h, 10.0));
    down(&mut h, 60.0);
    h.get("38, 0");
    h.get("40, 1");
}
/// Whether or not it's in an `if`, and nothing's cleaned up that was never there.
#[test]
fn a_row_that_looks_once_looks_when_it_comes() {
    let said = |ahead: bool| {
        watch(move |part, go| {
            if part != Part::Ahead || ahead {
                go()
            }
        });
        let ids = root(|| List::from((0..300).collect::<Vec<_>>()));
        let mut h = small(move || component(Plainly::props().ids(ids)));
        (0..16).for_each(|_| down(&mut h, 10.0));
        down(&mut h, 60.0);
        let seen = semantics(&h.stage)
            .into_iter()
            .filter(|n| n.rect.y >= 0.0 && n.rect.y < 60.0);
        seen.map(|n| n.label.to_string()).collect::<Vec<_>>()
    };
    let without = said(false);
    assert!(without.iter().any(|l| l.starts_with("26: ")), "{without:?}");
    assert_eq!(said(true), without)
}
/// Which arm a row was made ready with may no longer be the one by the time it comes, or in the very frame that it does.
#[test]
fn an_arm_that_never_was_does_nothing() {
    let said = |ahead: bool, count: usize| {
        watch(move |part, go| {
            if part != Part::Ahead || ahead {
                go()
            }
        });
        TOLD.take();
        let (on, n) = root(|| (Signal::new(false), Signal::new(0usize)));
        let mut h = small(move || component(Either::props().on(on).count(n)));
        (0..10).for_each(|_| down(&mut h, 100.0));
        (0..5).for_each(|_| down(&mut h, 10.0));
        h.wait(300.0);
        if count == 0 {
            on.set(true);
            h.wait(300.0)
        } else {
            n.set(count)
        }
        (0..12).for_each(|_| down(&mut h, 10.0));
        h.wait(300.0);
        (0..10).for_each(|_| down(&mut h, 100.0));
        h.wait(300.0);
        let mut told = TOLD.take();
        told.sort();
        told
    };
    for count in 0..2 {
        let without = said(false, count);
        assert!(without.iter().any(|t| t.0 == "open"));
        assert_eq!(said(true, count), without, "{count}")
    }
}
/// Once a row has written to something outside, what others are hangs on whether it came before them, so none are made early.
#[test]
fn rows_that_meddle_are_all_made_as_they_come() {
    let early = |does: bool| {
        let n = std::rc::Rc::new(Cell::new(0));
        let of = n.clone();
        watch(move |part, go| {
            let was = MADE.get();
            go();
            if part == Part::Ahead {
                of.set(of.get() + MADE.get() - was)
            }
        });
        let mut h = small(move || component(Meddling::props().does(does)));
        (0..60).for_each(|_| down(&mut h, 10.0));
        n.get()
    };
    assert!(early(false) > 50);
    // The one that turned out to.
    assert_eq!(early(true), 1)
}
/// What such a row has to build once something changes waits until it comes, and then happens once.
#[test]
fn a_row_that_would_write_later_writes_once() {
    for by in [60.0, 0.0] {
        let on = root(|| Signal::new(false));
        let mut h = small(move || component(Later::props().on(on)));
        (0..30).for_each(|_| down(&mut h, 10.0));
        h.wait(300.0);
        on.set(true);
        down(&mut h, by);
        h.get(if by > 0.0 { "count 1" } else { "count 0" });
        down(&mut h, 60.0 - by);
        h.wait(300.0);
        h.get("count 1");
        h.get("38, 0");
    }
}
/// Nor is what such a row eases to worked out before then.
#[test]
fn what_a_row_eases_to_writes_once() {
    for by in [60.0, 0.0] {
        let on = root(|| Signal::new(false));
        let mut h = small(move || component(EasesTo::props().on(on)));
        (0..30).for_each(|_| down(&mut h, 10.0));
        h.wait(300.0);
        on.set(true);
        down(&mut h, by);
        h.wait(300.0);
        down(&mut h, 60.0 - by);
        h.wait(300.0);
        h.get("count 1");
    }
}
/// What's worked out for a row that isn't there yet hasn't been worked out for anyone else.
#[test]
fn what_a_row_asks_for_early_remembers_nothing() {
    let a = root(|| Signal::new(3usize));
    let mut h = small(move || component(Since::props().a(a)));
    h.get("3");
    (0..40).for_each(|_| down(&mut h, 10.0));
    h.get("97");
}

/// It would be no use otherwise.
#[test]
fn frames_find_their_rows_made() {
    let apps: [(&str, App); 2] = [
        ("one way", |ids| component(Plain::props().ids(ids))),
        ("any way", |ids| component(Sheet::props().ids(ids))),
    ];
    for (name, app) in apps {
        let script = || (0..60).map(|i| wheel(if i < 40 { 7.0 } else { -9.0 })).collect();
        let count = |ahead| play(app, script(), ahead)[1..].iter().map(|f| f.1).sum::<usize>();
        let (with, without) = (count(Some(0)), count(None));
        assert!(
            with * 3 < without,
            "{name}: {with} made in frames, and {without} without"
        )
    }
}
/// However little is done at a time, it all gets done while there's nothing else to do. Time goes on meanwhile, which is nothing to a row
/// that eases once it's there.
#[test]
fn what_takes_many_goes_is_finished() {
    let apps: [(&str, App); 4] = [
        ("one way", |ids| component(Plain::props().ids(ids))),
        ("with eases", |ids| component(Eases::props().ids(ids))),
        ("a grid", |ids| component(Tiles::props().ids(ids))),
        ("any way", |ids| component(Sheet::props().ids(ids))),
    ];
    let side_by_side = apps.map(|(name, app)| {
        std::thread::spawn(move || {
            // A step, and plenty of time until the next. One way at a time, as what's past the corner is only made once either of its sides
            // is in view.
            let step = |i| {
                let (dx, dy) = if i < 8 { (0.0, 7.0) } else { (7.0, 0.0) };
                Some(Do::Send(Wheel {
                    x: 30.0,
                    y: 30.0,
                    dx,
                    dy,
                }))
            };
            let script = (0..16 * 300)
                .map(|i| if i % 300 == 299 { step(i / 300) } else { None })
                .collect();
            let made: Vec<_> = play(app, script, Some(1))[1..]
                .iter()
                .map(|f| f.1)
                .filter(|n| *n > 0)
                .collect();
            assert!(made.is_empty(), "{name}: {made:?} made in frames")
        })
    });
    side_by_side.into_iter().for_each(|t| t.join().unwrap())
}
/// The first frame has no time for it either.
#[test]
fn no_frame_makes_rows_for_later() {
    watch(|part, go| {
        if part == Part::Frame {
            MADE.set(0);
            go();
            assert!(MADE.get() <= 11, "{} in one frame", MADE.get())
        } else {
            go()
        }
    });
    let window = Window {
        w: 60.0,
        h: 60.0,
        ..Window::default()
    };
    let ids = List::from((0..300).collect::<Vec<_>>());
    let mut h = Harness::new(window, move |_| component(Plain::props().ids(ids)));
    for dy in [5.0, 900.0, -300.0, 5.0] {
        h.send(Wheel {
            x: 30.0,
            y: 30.0,
            dx: 0.0,
            dy,
        });
        h.wait(50.0)
    }
}
/// Only one that's really there can have it, and a row that only changes something of its own is made once.
#[test]
fn a_row_asks_for_focus_once_it_is_there() {
    let play = |ahead: bool| {
        watch(move |part, go| {
            if part != Part::Ahead || ahead {
                go()
            }
        });
        MADE.set(0);
        let window = Window {
            w: 60.0,
            h: 60.0,
            ..Window::default()
        };
        let mut h = Harness::new(window, |_| component(Asks::props()));
        h.wait(500.0);
        assert!(h.stage.focused().is_none(), "it's out of view, and not in the list");
        let made = MADE.get();
        for _ in 0..12 {
            h.send(Wheel {
                x: 30.0,
                y: 30.0,
                dx: 0.0,
                dy: 5.0,
            });
            h.wait(16.0)
        }
        (
            made,
            MADE.get(),
            h.stage.focused().map(|e| e.style.label().map(|l| l.get().to_string())),
        )
    };
    let ((_, without, asked), (early, with, also)) = (play(false), play(true));
    assert_eq!((&asked, &also), (&Some(Some("11".into())), &asked));
    assert!(early > 11, "{early} rows are ready");
    assert!(
        with <= without + 6,
        "{with} made, and {without} without: some more, but none twice"
    )
}
/// A phone only opens its keyboard for what a tap focuses, and not for what gets focus in the next frame.
#[test]
fn a_tap_focuses_a_field_in_a_loop() {
    let window = Window {
        w: 60.0,
        h: 60.0,
        touch: true,
        ..Window::default()
    };
    let mut h = Harness::new(window, |_| component(Opens::props()));
    let (id, x, y, touch, shift) = (1, 5.0, 5.0, true, false);
    h.stage.event(Down { id, x, y, touch, shift }, h.now + 1.0);
    h.stage.event(Up { id, x, y, touch }, h.now + 2.0);
    let has = h
        .stage
        .focused()
        .and_then(|e| e.style.label().map(|l| l.get().to_string()));
    assert_eq!(has, Some("field".into()))
}
/// What it was made from can be something else by the time it's used, however deep inside that is.
#[test]
fn a_row_is_made_from_what_there_is_when_it_comes() {
    let play = |ahead: bool| {
        watch(move |part, go| {
            if part != Part::Ahead || ahead {
                go()
            }
        });
        let window = Window {
            w: 60.0,
            h: 60.0,
            ..Window::default()
        };
        let y = root(|| Signal::new(1));
        let mut h = Harness::new(window, move |_| component(Starts::props().y(y)));
        h.wait(300.0);
        y.set(2);
        h.send(Wheel {
            x: 30.0,
            y: 30.0,
            dx: 0.0,
            dy: 45.0,
        });
        h.wait(300.0);
        h.pixels().2
    };
    assert!(play(true) == play(false))
}

/// A screen reader is told of rows up to a screen away, as going through them is how it gets any further.
#[test]
fn a_screen_reader_finds_rows_further_on() {
    let ids = root(|| List::from((0..300).collect::<Vec<_>>()));
    let window = Window {
        w: 60.0,
        h: 90.0,
        ..Window::default()
    };
    let mut h = Harness::new(window, move |_| component(Same::props().ids(ids))).real_pixels(1.0);
    // They're 9 tall, so ten are in view.
    let last = |h: &Harness| {
        let all = nearby(&h.stage);
        all.iter()
            .filter_map(|n| n.label.strip_prefix("Row ")?.parse::<usize>().ok())
            .max()
            .unwrap()
    };
    h.wait(16.0);
    let before = h.pixels().2;
    assert!(last(&h) < 19, "nobody listens, so few are built");
    h.read_out(true);
    h.wait(16.0);
    assert!(last(&h) >= 19, "up to a screen away, and not only to {}", last(&h));
    assert_eq!(h.pixels().2, before, "it looks no different");
    h.read_out(false);
    h.wait(16.0);
    assert_eq!(h.pixels().2, before);
}
