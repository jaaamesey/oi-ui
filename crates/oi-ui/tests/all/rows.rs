//! Long lists: which rows exist, that it can't be told from what's on screen, and what they remember.
#![cfg(feature = "headless")]
use oi_ui::{
    element::{Role, component},
    headless::Harness,
    paint::{Item as Paint, Rect},
    reactive::{effect, on_cleanup, root, untrack, warnings},
    semantics::{Node, semantics},
    stage::Event,
};
use oi_ui_kit::prelude::*;
use std::{cell::RefCell, collections::BTreeMap};

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
}

#[derive(Clone, PartialEq)]
struct Item {
    id: usize,
    words: usize,
}
fn items(ids: std::ops::Range<usize>) -> Vec<Item> {
    ids.map(|id| Item {
        id,
        words: 1 + (id * 7919) % if id % 20 == 0 { 200 } else { 30 },
    })
    .collect()
}
thread_local!(static BUILT: RefCell<BTreeMap<usize, usize>> = RefCell::default());
fn built(id: usize) -> usize {
    BUILT.with(|b| b.borrow().get(&id).copied().unwrap_or(0))
}

ui! {
    Feed(items: List<Item>, mut to: Option<usize> = None, eager = false, forget = false, more: On = || {}) =
        <v scroll h=fill onNearEnd={more}>
            <text>"Above"</>
            <v pad=2 gap=2>
                for item in items key=item.id eager={eager} forget={forget} reveal={mut to} { <Row item /> }
            </>
            <text>"Below"</>
        </>
    Row(item: Item) =
        mut open := false
        mut seen := false
        id := item.id
        effect(|| BUILT.with(|b| *b.borrow_mut().entry(id).or_default() += 1))
        <v
            role=listitem
            label="{id}"
            hover={mut seen}
            onClick={|| open = !open}
            bg={if open { primary } else { surface }}
        >
            <text>{"word ".repeat(item.words)}</>
            if open { <v h=20 /> }
        </>
    Fields(n: usize) =
        <v scroll h=fill>
            for i in 0..n { <Field i /> }
        </>
    Field(i: usize) =
        mut said := Str::from(i.to_string())
        <input value={mut said} label="Field {i}" />
    Buttons(n: usize) =
        <v scroll h=fill>
            <btn>"First"</>
            for i in 0..n h=12 { <btn>"Row {i}"</> }
            <btn>"Last"</>
        </>
    Sections(n: usize) =
        <v scroll h=fill>
            for s in 0..n {
                <v>
                    <text role=heading>"Part {s}"</>
                    for i in 0..40 { <v role=listitem label="{s}.{i}" h={5 + i % 3} /> }
                </>
            }
        </>
    Strip(n: usize) =
        <h scroll h=30 w=fill align=stretch>
            for i in 0..n w={10 + i % 3 * 5} { <v role=listitem label="{i}" /> }
        </>
    Loose(n: usize) =
        <h scroll h=30 w=fill>
            for i in 0..n { <v role=listitem label="{i}" w={10 + i % 3 * 5} h=10 /> }
        </>
    Menu(n: usize) =
        <v h=fill align=start>
            <v scroll max_h=50>
                for i in 0..n { <v role=listitem label="{i}" w=30 h=10 /> }
            </>
        </>
    Centred(n: usize) =
        <v scroll h=fill justify=center>
            for i in 0..n { <v role=listitem label="{i}" h=10 /> }
        </>
    Widest(n: usize) =
        <v scroll h=fill align=start>
            <v>for i in 0..n { <text role=listitem label="{i}">{"wide ".repeat(i % 7)}</> }</>
        </>
    Everything(n: usize) = <v h=fill>for i in 0..n { <v role=listitem label="{i}" h=10 /> }</>
    Across(n: usize) =
        <h scroll w=fill h=40 gap=2>
            for i in 0..n {
                <v pad=2><text>"Card {i}"</></>
            }
        </>
    Short(n: usize) =
        <v scroll w=fill h=fill>
            for i in 0..n { <v role=listitem label="{i}" h=10 /> }
        </>
    /// With something below the list that's in view at the end.
    Footed(mut made: usize) =
        <v scroll w=fill h=fill>
            for i in 0..30 { <Counts i mut made /> }
            <h h=40>for n in ["a", "b", "c"] { <v role=button label={n} w=10 h=10 onClick={|| ()} /> }</>
        </>
    Counts(i: usize, mut made: usize) =
        effect(|| untrack(|| made += 1))
        <v role=listitem label="{i}" h=10 />
    Begins() =
        mut at := 7usize
        <v scroll snap=start snapped={mut at} w=fill h=60>
            for i in 0..20 { <v role=listitem label="{i}" h=40 /> }
        </>
    Heavy(n: usize) =
        <v scroll w=fill h=fill>
            for i in 0..n {
                <v pad=2>
                    <text>"Row {i}"</>
                    <h wrap w=fill>
                        for j in 0..20 {
                            <v w=9 h=3 label="{i}.{j}" role=button onClick={|| ()} />
                        }
                    </>
                </>
            }
        </>
    Grows(tall: bool) =
        <v w=fill h=fill scroll>
            for i in 0..60 {
                <v h={if i == 1 && tall { 40.0 } else { 10.0 }} label="row {i}" role=button onClick={|| ()} />
            }
        </>
    Twice() =
        <v scroll h=fill>
            for i in [1, 2, 2] key=i { <text>"Number {i}"</> }
        </>
}

fn window(w: f32, h: f32) -> Window {
    Window {
        w,
        h,
        ..Default::default()
    }
}
fn feed(list: List<Item>, eager: bool) -> (Harness, Signal<Option<usize>>) {
    let to = Signal::new(None);
    (
        Harness::new(window(75.0, 100.0), move |_| {
            component(Feed::props().items(list).to(Mut(to)).eager(eager))
        })
        .exact(),
        to,
    )
}
fn wheel(h: &mut Harness, dx: f32, dy: f32) {
    h.send(Event::Wheel {
        x: 25.0,
        y: 15.0,
        dx,
        dy,
    })
}
fn rows(h: &Harness) -> Vec<Node> {
    semantics(&h.stage)
        .into_iter()
        .filter(|n| n.role == Role::ListItem)
        .collect()
}
fn row(h: &Harness, name: &str) -> Option<Node> {
    rows(h).into_iter().find(|n| *n.label == *name)
}
/// What can be seen: names and where they are.
fn seen(h: &Harness) -> Vec<(String, Rect)> {
    let w = h.stage.window.peek();
    semantics(&h.stage)
        .into_iter()
        .filter(|n| {
            n.role != Role::None
                && n.rect.x < w.w
                && n.rect.y < w.h
                && n.rect.x + n.rect.w > 0.0
                && n.rect.y + n.rect.h > 0.0
        })
        .map(|n| (n.label.to_string(), n.rect))
        .collect()
}
#[track_caller]
fn same(late: &Harness, all: &Harness, what: &str) {
    let (a, b) = (seen(late), seen(all));
    let near = |a: &Rect, b: &Rect| {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
            .iter()
            .all(|d| d.abs() < 0.025)
    };
    let names = |s: &[(String, Rect)]| {
        s.iter()
            .map(|(n, r)| format!("{:.12} {:.2},{:.2} {:.2}x{:.2}\n", n, r.x, r.y, r.w, r.h))
            .collect::<String>()
    };
    assert!(
        a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.0 == b.0 && near(&a.1, &b.1)),
        "{what}\nbuilt late:\n{}\nall built:\n{}",
        names(&a),
        names(&b)
    );
}
/// Puts `all` where `late` is: the same row at the same place.
fn align(late: &Harness, all: &mut Harness) {
    for _ in 0..2 {
        let Some(at) = rows(late).into_iter().find(|n| n.rect.y + n.rect.h > 0.0) else {
            return;
        };
        let by = row(all, &at.label).expect("a row that shouldn't be there").rect.y - at.rect.y;
        if by != 0.0 {
            wheel(all, 0.0, by)
        }
    }
}

#[test]
fn building_late_looks_the_same() {
    // Each half on its own thread's graph, and both lists edited alike.
    let first = std::env::var("SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1u64);
    std::thread::scope(|s| {
        for seed in first..first + 4 {
            s.spawn(move || {
                let mut r = Random(seed * 7919);
                let (mine, theirs) = (List::from(items(0..700)), List::from(items(0..700)));
                let ((mut late, to), (mut all, _)) = (feed(mine, false), feed(theirs, true));
                let mut next = 10_000;
                for step in 0..70 {
                    let n = mine.len();
                    let before = seen(&late)
                        .into_iter()
                        .find(|(l, b)| b.y >= 0.0 && l.parse::<usize>().is_ok());
                    let top = row(&late, "0").is_none_or(|r| r.rect.y < -25.0);
                    let mut held = false;
                    let what = match r.below(10) {
                        0..=2 => {
                            let by = r.below(1600) as f32 * 0.25 - 200.0;
                            wheel(&mut late, 0.0, by);
                            format!("wheel {by}")
                        }
                        3 => {
                            let k = mine.signals()[r.below(n)].peek().id;
                            to.set(Some(k));
                            late.wait(16.0);
                            assert!(
                                row(&late, &k.to_string()).is_some_and(|n| n.rect.y > -n.rect.h && n.rect.y < 100.0),
                                "{k} should show"
                            );
                            format!("reveal {k}")
                        }
                        4 => {
                            let y = if r.below(2) == 0 { 75.0 } else { -75.0 };
                            late.swipe(25.0, if y > 0.0 { 12.5 } else { 87.5 }, 0.0, y);
                            late.wait(r.below(2000) as f64);
                            late.click_at(-1.25, -1.25);
                            late.wait(700.0);
                            format!("fling {y}")
                        }
                        5 => {
                            let w = 50.0 + 12.5 * r.below(5) as f32;
                            for h in [&mut late, &mut all] {
                                h.resize(w, 100.0)
                            }
                            late.wait(16.0);
                            format!("resize {w}")
                        }
                        6 => {
                            held = true;
                            let (at, count) = (r.below(n), 1 + r.below(60));
                            for mut l in [mine, theirs] {
                                l.splice(at, items(next..next + count))
                            }
                            next += count;
                            late.wait(16.0);
                            all.wait(16.0);
                            format!("insert {count} at {at}")
                        }
                        7 => {
                            held = true;
                            let (m, k) = (3 + r.below(9), r.below(3));
                            let seen = before.as_ref().map(|b| b.0.clone());
                            for mut l in [mine, theirs] {
                                l.retain(|i| i.id % m != k || Some(i.id.to_string()) == seen)
                            }
                            late.wait(16.0);
                            all.wait(16.0);
                            format!("remove {k} mod {m}")
                        }
                        8 => {
                            let (at, words) = (r.below(n), r.below(200));
                            held = seen(&late)
                                .iter()
                                .all(|s| s.0 != mine.signals()[at].peek().id.to_string());
                            for l in [mine, theirs] {
                                l.signals()[at].update(|i| i.words = words)
                            }
                            late.wait(16.0);
                            all.wait(16.0);
                            format!("edit {at}")
                        }
                        // Opens or closes one that's in full view.
                        _ => {
                            align(&late, &mut all);
                            if let Some((_, b)) = seen(&late)
                                .into_iter()
                                .find(|(l, b)| l.parse::<usize>().is_ok() && b.y >= 0.0 && b.y + 2.0 < 100.0)
                            {
                                for h in [&mut late, &mut all] {
                                    h.click_at(25.0, b.y + 1.25)
                                }
                            }
                            "open".into()
                        }
                    };
                    let what = format!("seed {seed}, step {step}: {what}");
                    late.wait(16.0);
                    // Nothing that happens elsewhere moves what's being looked at. The end may have to.
                    if held
                        && top
                        && let Some((name, was)) = before
                        && seen(&late).iter().all(|s| s.0 != "Above" && s.0 != "Below")
                        && let Some(now) = row(&late, &name)
                    {
                        assert!(
                            (now.rect.y - was.y).abs() < 0.025,
                            "{what}: {name} moved from {} to {}",
                            was.y,
                            now.rect.y
                        )
                    }
                    align(&late, &mut all);
                    same(&late, &all, &what);
                    if step % 23 == 0 {
                        // All but the scroll bar, which can only guess.
                        let ((w, _, a), (_, _, b)) = (late.pixels(), all.pixels());
                        let far = a
                            .iter()
                            .zip(&b)
                            .enumerate()
                            .filter(|(i, (a, b))| (i / 4) % (w as usize) < w as usize - 14 && a.abs_diff(**b) > 24)
                            .count();
                        assert!(far < 40, "{what}: {far} values look different");
                    }
                }
                assert!(rows(&late).len() < rows(&all).len() / 2);
                assert!(warnings().is_empty(), "{:?}", warnings());
            });
        }
    })
}

#[test]
fn only_what_is_near_gets_built_and_what_nobody_touched_goes() {
    let (mut h, _) = feed(List::from(items(0..100_000)), false);
    let few = rows(&h).len();
    assert!(few < 40, "{few} rows");
    for _ in 0..40 {
        wheel(&mut h, 0.0, 225.0)
    }
    assert!(rows(&h).len() < 100);
    assert!(row(&h, "0").is_none() && h.command("tree").contains("more rows"));
    wheel(&mut h, 0.0, -2.5e8);
    assert_eq!(
        (built(0), row(&h, "0").unwrap().rect.y.round()),
        (2, seen(&h)[1].1.y.round())
    );
    // A pointer passing over isn't a reason to keep one.
    h.hover("ListItem:1");
    wheel(&mut h, 0.0, 2.5e4);
    h.send(Event::Move {
        id: 0,
        x: 74.75,
        y: 99.75,
        touch: false,
    });
    wheel(&mut h, 0.0, 2.5e4);
    assert!(row(&h, "1").is_none());
}

#[test]
fn a_row_with_something_changed_in_it_stays_unless_told_to_forget() {
    for forget in [false, true] {
        let list = List::from(items(0..5000));
        let mut h = Harness::new(window(75.0, 100.0), move |_| {
            component(Feed::props().items(list).forget(forget))
        });
        let small = h.get("ListItem:1").rect.h;
        h.click("ListItem:1");
        assert!(h.get("ListItem:1").rect.h > small + 12.5);
        let count = built(1);
        // The pointer and the focus have to be somewhere else, or it would be held.
        wheel(&mut h, 0.0, 2.5e4);
        h.click_at(25.0, 50.0);
        wheel(&mut h, 0.0, 2.5e3);
        assert_eq!(row(&h, "1").is_none(), forget);
        wheel(&mut h, 0.0, -2.5e8);
        assert_eq!(
            (h.get("ListItem:1").rect.h > small + 12.5, built(1) - count),
            if forget { (false, 1) } else { (true, 0) }
        );
    }
}

#[test]
fn a_row_with_the_focus_stays() {
    let mut h = Harness::new(window(75.0, 100.0), |_| component(Fields::props().n(3000)));
    h.click("Field 2");
    wheel(&mut h, 0.0, 1.25e4);
    h.text("!");
    assert_eq!(h.stage.focused().map(|_| ()), Some(()));
    let field = semantics(&h.stage)
        .into_iter()
        .find(|n| &*n.label == "Field 2")
        .unwrap();
    assert_eq!(field.value.as_deref(), Some("2!"));
}

#[test]
fn the_keyboard_reaches_every_row() {
    let mut h = Harness::new(window(75.0, 100.0), |_| component(Buttons::props().n(300)));
    let on = |h: &Harness| {
        semantics(&h.stage)
            .into_iter()
            .find(|n| n.focused)
            .map(|n| (n.label.to_string(), n.rect))
    };
    h.key("Tab");
    assert_eq!(on(&h).unwrap().0, "First");
    for i in 0..300 {
        h.key("Tab");
        h.wait(500.0);
        let (name, at) = on(&h).unwrap();
        assert_eq!(name, format!("Row {i}"));
        assert!(at.y >= 0.0 && at.y + at.h <= 100.0, "{name} is at {}", at.y);
    }
    h.key("Tab");
    assert_eq!(on(&h).unwrap().0, "Last");
    h.key("Tab");
    h.key("Shift+Tab");
    h.key("Shift+Tab");
    assert_eq!(on(&h).unwrap().0, "Row 299");
}

#[test]
fn the_end_asks_for_more_once() {
    let mut list = List::from(items(0..100));
    let asked = Signal::new(0);
    let mut h = Harness::new(window(75.0, 100.0), move |_| {
        component(
            Feed::props()
                .items(list)
                .more(On::new(move || asked.set(*asked.peek() + 1))),
        )
    });
    assert_eq!(*asked.peek(), 0);
    wheel(&mut h, 0.0, 2.5e8);
    for _ in 0..5 {
        h.wait(50.0);
        wheel(&mut h, 0.0, -7.5);
    }
    assert_eq!(*asked.peek(), 1);
    list.extend(items(101..103));
    h.wait(50.0);
    assert_eq!(*asked.peek(), 2, "two more weren't enough");
    list.extend(items(103..200));
    h.wait(50.0);
    assert_eq!(*asked.peek(), 2);
    wheel(&mut h, 0.0, 2.5e8);
    assert_eq!(*asked.peek(), 3);
}

#[test]
fn a_dragged_scroll_bar_stays_with_the_pointer() {
    let (mut h, _) = feed(List::from(items(0..5000)), false);
    let thumb = |h: &Harness| {
        h.last
            .as_ref()
            .unwrap()
            .frame
            .cmds()
            .flat_map(|c| c.items.iter().map(|i| (c.y, i.clone())).collect::<Vec<_>>())
            .filter_map(|(y, i)| match i {
                Paint::Box { rect, .. } if rect.x > 70.0 && rect.w <= 2.0 => Some(y + rect.y),
                _ => None,
            })
            .next_back()
            .unwrap()
    };
    let start = thumb(&h);
    let at = |y: f32| Event::Move {
        id: 0,
        x: 73.75,
        y,
        touch: false,
    };
    h.send(at(2.5));
    h.send(Event::Down {
        id: 0,
        x: 73.75,
        y: 2.5,
        touch: false,
        shift: false,
    });
    for i in 1..=80 {
        let y = 2.5 + i as f32;
        h.now += 16.0;
        h.send(at(y));
        assert!(
            (thumb(&h) - start - i as f32).abs() < 0.25,
            "the pointer went {}, the bar {}",
            i,
            thumb(&h) - start
        )
    }
    h.send(at(125.0));
    assert!(seen(&h).iter().any(|s| s.0 == "Below"));
}

#[test]
fn loops_in_loops_are_both_built_late() {
    let mut h = Harness::new(window(75.0, 100.0), |_| component(Sections::props().n(500)));
    assert!(rows(&h).len() < 100, "{}", rows(&h).len());
    for by in [87.5, 1250.0, 175.0, -75.0, 22_500.0, -500.0] {
        wheel(&mut h, 0.0, by);
        assert!(rows(&h).len() < 300, "{}", rows(&h).len());
        // Whatever is in view follows on, with nothing missing.
        let all: Vec<_> = seen(&h)
            .into_iter()
            .filter(|s| s.0.contains('.'))
            .map(|s| {
                let (a, b) = s.0.split_once('.').unwrap();
                a.parse::<usize>().unwrap() * 40 + b.parse::<usize>().unwrap()
            })
            .collect();
        assert!(all.len() > 8 && all.windows(2).all(|w| w[1] == w[0] + 1), "{all:?}");
    }
}

#[test]
fn rows_go_sideways_too() {
    let mut known = Harness::new(window(75.0, 50.0), |_| component(Strip::props().n(10_000)));
    let mut loose = Harness::new(window(75.0, 50.0), |_| component(Loose::props().n(10_000)));
    for h in [&mut known, &mut loose] {
        for by in [62.5, 750.0, -100.0, 2000.0] {
            wheel(h, by, 0.0);
            assert!(rows(h).len() < 60);
            let all: Vec<_> = seen(h).into_iter().filter(|s| !s.0.is_empty()).collect();
            assert!(
                all.windows(2).all(|w| (w[0].1.x + w[0].1.w - w[1].1.x).abs() < 0.025)
                    && all[0].1.x <= 0.0
                    && all.last().unwrap().1.x + all.last().unwrap().1.w >= 75.0,
                "{all:?}"
            );
        }
    }
    // With the sizes known, so is where everything is: three rows to every 45 units.
    let gone = 2712.5f32;
    assert_eq!(
        row(&known, &((gone / 45.0) as usize * 3).to_string()).unwrap().rect.x,
        -(gone % 45.0)
    );
    wheel(&mut known, 2.5e8, 0.0);
    assert_eq!(seen(&known).last().unwrap().0, "9999");
}

#[test]
fn every_row_is_built_when_something_needs_them_all() {
    let count = |h: Harness| rows(&h).len();
    let w = || window(75.0, 50.0);
    assert_eq!(
        count(Harness::new(w(), |_| component(Everything::props().n(500)))),
        500,
        "nothing scrolls"
    );
    assert_eq!(
        count(Harness::new(w(), |_| component(Centred::props().n(500)))),
        500,
        "centred by their height"
    );
    assert_eq!(
        count(Harness::new(w(), |_| component(Widest::props().n(500)))),
        500,
        "as wide as the widest"
    );
}

#[test]
fn a_menu_fits_its_rows_until_there_are_too_many() {
    let menu = |n| Harness::new(window(75.0, 150.0), move |_| component(Menu::props().n(n)));
    let few = menu(3);
    assert_eq!((rows(&few).len(), row(&few, "2").unwrap().rect.y), (3, 20.0));
    let mut many = menu(2000);
    assert_eq!(seen(&many).iter().filter(|s| s.1.y < 50.0).count(), 5);
    wheel(&mut many, 0.0, 2.5e8);
    assert_eq!(row(&many, "1999").unwrap().rect.y, 40.0);
}

#[test]
fn rows_that_share_a_key_all_show() {
    let h = Harness::new(window(75.0, 100.0), |_| component(Twice::props()));
    assert_eq!(
        semantics(&h.stage).iter().filter(|n| &*n.label == "Number 2").count(),
        2
    );
    assert!(warnings().iter().any(|w| w.contains("share a key")));
}

/// Also while a finger is on it, or while it glides, where a step doesn't look for rows again.
#[test]
fn what_grows_out_of_view_moves_nothing_in_it() {
    for lifts in [false, true] {
        let tall = Signal::new(false);
        let mut h = Harness::new(window(100.0, 200.0), move |_| component(Grows::props().tall(tall)));
        let (id, x, touch, mut y) = (0, 50.0, true, 180.0);
        h.send(Event::Down {
            id,
            x,
            y,
            touch,
            shift: false,
        });
        for _ in 0..24 {
            y -= 1.0;
            h.wait(16.0);
            h.send(Event::Move { id, x, y, touch })
        }
        if lifts {
            h.send(Event::Up { id, x, y, touch })
        }
        let at = |h: &Harness| h.get("row 12").rect.y;
        h.wait(1.0);
        let was = at(&h);
        h.wait(1.0);
        let step = at(&h) - was;
        assert_eq!(step < 0.0, lifts, "it should only glide once it's let go of");
        tall.set(true);
        h.wait(1.0);
        let off = at(&h) - was - 2.0 * step;
        assert!(off.abs() < 0.5, "it jumped by {off}, gliding: {lifts}")
    }
}

/// What's in view once a list was left alone, whose rows take several frames each.
fn after(app: impl FnOnce(Signal<Window>) + 'static, pieces: usize, (dx, dy): (f32, f32), times: usize) -> Vec<String> {
    let mut h = Harness::new(window(100.0, 60.0), app);
    h.pieces_per_frame(pieces);
    for _ in 0..times {
        h.send(Event::Wheel {
            x: 10.0,
            y: 10.0,
            dx,
            dy,
        });
        h.wait(16.0)
    }
    for _ in 0..600 {
        h.wait(16.0)
    }
    let seen = semantics(&h.stage);
    let seen = seen
        .iter()
        .filter(|n| n.rect.x < 100.0 && n.rect.x + n.rect.w > 0.0 && n.rect.y < 60.0 && n.rect.y + n.rect.h > 0.0);
    let named = seen.filter(|n| n.label.starts_with("Card") || n.label.starts_with("Row"));
    named.map(|n| n.label.to_string()).collect()
}
#[test]
fn rows_that_take_several_frames_all_get_there() {
    for pieces in [1, 2, 7] {
        let across = after(|_| component(Across::props().n(500)), pieces, (9.0, 0.0), 60);
        assert!(across.len() > 2, "sideways, {pieces} at a time: {across:?}");
        for (by, times) in [(9.0, 60), (3000.0, 1), (900.0, 5)] {
            let down = after(|_| component(Heavy::props().n(500)), pieces, (0.0, by), times);
            assert!(!down.is_empty(), "{times} times {by}, {pieces} at a time")
        }
    }
}

/// Where the rows in view are, from the top.
fn in_view(h: &Harness) -> Vec<(String, f32)> {
    let all = semantics(&h.stage).into_iter();
    all.filter(|n| n.rect.y < 60.0 && n.rect.y + n.rect.h > 0.0 && !n.label.is_empty())
        .map(|n| (n.label.to_string(), n.rect.y))
        .collect()
}
/// A frame is laid out once, so what it shows has to be right the first time.
#[test]
fn a_list_that_is_cut_short_shows_its_end_at_once() {
    let n = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = n.clone();
    let mut h = Harness::new(window(100.0, 60.0), move |_| {
        let n = Signal::new(500);
        to.set(Some(n));
        component(Short::props().n(n))
    });
    h.send(Event::Wheel {
        x: 10.0,
        y: 10.0,
        dx: 0.0,
        dy: 4000.0,
    });
    h.wait(500.0);
    n.get().unwrap().set(30);
    h.stage.draw(h.now + 16.0);
    let seen = in_view(&h);
    assert_eq!(seen.last(), Some(&("29".to_string(), 50.0)), "{seen:?}");
    assert_eq!(seen.len(), 6, "{seen:?}")
}
/// Nobody sees those, so they'd only cost time, and tests that go by what's on screen can't tell.
#[test]
fn no_rows_are_built_for_nothing() {
    for ahead in [0.0, 1.0] {
        let made = root(|| Signal::new(0));
        let window = Window {
            ahead,
            ..window(100.0, 60.0)
        };
        let mut h = Harness::new(window, move |_| component(Footed::props().made(Mut(made))));
        h.send(Event::Wheel {
            x: 10.0,
            y: 10.0,
            dx: 0.0,
            dy: 4000.0,
        });
        h.wait(1000.0);
        let before = *made.peek();
        assert!(before >= 2, "{before} at the start");
        // By less than a row, and back.
        for by in [-3.0, 3.0, -4.0, 4.0, -2.0, 2.0] {
            h.send(Event::Wheel {
                x: 10.0,
                y: 10.0,
                dx: 0.0,
                dy: by,
            });
            h.wait(300.0)
        }
        for name in ["a", "b", "c", "a"] {
            h.click(name);
            h.wait(300.0)
        }
        let more = *made.peek() - before;
        assert!(more <= 1, "{more} more were, with {ahead} of a view ahead")
    }
}
/// Whatever draws it keeps what it made for as long as that's where it was, so a rounding error would have all of it made again.
#[test]
fn scrolling_leaves_where_things_start_exactly_as_it_was() {
    let mut h = Harness::new(window(100.0, 60.0), |_| component(Heavy::props().n(200)));
    let mut steps = 0;
    // A glide gets to places that no sum is exact for.
    for dy in [-41.3, -27.7, 18.1, -50.9] {
        h.swipe(50.0, 55.0, 0.0, dy);
        for _ in 0..60 {
            h.wait(17.0);
            for s in h.last.as_ref().unwrap().frame.scrolled() {
                assert_eq!(s.start, (0.0, 0.0), "{:?} on", s.travel);
                steps += 1
            }
        }
    }
    assert!(steps > 100, "it only moved {steps} times")
}
#[test]
fn one_that_begins_at_a_child_shows_that_at_once() {
    let mut stage = oi_ui::stage::Stage::new(window(100.0, 60.0), |_| component(Begins::props()));
    stage.draw(0.0);
    let seen: Vec<_> = semantics(&stage)
        .into_iter()
        .filter(|n| n.rect.y == 0.0 && !n.label.is_empty())
        .collect();
    assert_eq!(seen.iter().map(|n| &*n.label).collect::<Vec<_>>(), ["7"])
}

thread_local! {
    /// How many rows of `Between` there are, the most there were, and how many were made. An effect would only be told once the old
    /// ones are gone.
    static THERE: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}
fn counted() -> usize {
    let [now, most, made] = THERE.get();
    THERE.set([now + 1, most.max(now + 1), made + 1]);
    on_cleanup(|| {
        let [now, most, made] = THERE.get();
        THERE.set([now - 1, most, made])
    });
    now + 1
}
ui! {
    Between(h: f32) =
        <v scroll w=fill h=fill>
            <v h={h} />
            for i in 0..100 { <Counted i /> }
            <v h={h} />
        </>
    Counted(i: usize) =
        _ = counted()
        <v role=listitem label="{i}" h=10 />
}
/// The old rows go before the new ones come, or for a moment it takes twice the memory, which not everything it runs on has.
#[test]
fn a_long_way_in_one_go_never_has_both_the_old_rows_and_the_new() {
    let window = Window {
        ahead: 0.0,
        ..window(100.0, 60.0)
    };
    let mut h = Harness::new(window, |_| component(Between::props().h(45.0)));
    // Above the list, below it and in the middle, from each of the others.
    for dy in [500.0, 4000.0, -4000.0, 4000.0, -480.0, -4000.0] {
        THERE.set([THERE.get()[0], 0, 0]);
        h.send(Event::Wheel {
            x: 10.0,
            y: 10.0,
            dx: 0.0,
            dy,
        });
        h.wait(300.0);
        let [now, most, _] = THERE.get();
        assert!((1..=9).contains(&now), "{now} after {dy}");
        assert!(most <= 9, "{most} at once on the way {dy}, where {now} are enough")
    }
}
/// One of its rows is there all the same, for its size. It has to be the same one.
#[test]
fn scrolling_towards_a_list_and_away_from_it_builds_nothing() {
    for ahead in [0.0, 0.5, 1.0] {
        let window = Window {
            ahead,
            ..window(100.0, 60.0)
        };
        let mut h = Harness::new(window, |_| component(Between::props().h(3000.0)));
        let mut scroll = |dy| {
            h.send(Event::Wheel {
                x: 10.0,
                y: 10.0,
                dx: 0.0,
                dy,
            });
            h.wait(100.0)
        };
        // Before it, and then past its end.
        for to in [0.0, 9000.0] {
            scroll(to);
            let now = THERE.get()[0];
            assert!(now > 0, "none at {to}, with {ahead} of a view ahead");
            THERE.set([now, 0, 0]);
            let dy = if to == 0.0 { 20.0 } else { -20.0 };
            (0..30).for_each(|_| scroll(dy));
            assert_eq!(THERE.get()[2], 0, "made from {to} on, with {ahead} of a view ahead")
        }
    }
}
