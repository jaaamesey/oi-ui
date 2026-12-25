//! Layout's promises, held to on random trees whose sizes and content depend on each other in every way
//! `space` allows: nothing is solved twice, nothing loops, and one tree has one answer, whatever was
//! asked first and whatever size it had before.
use oi_ui::{
    Signal,
    element::*,
    grid::at_least,
    reactive::{Scope, untrack, watch_repeats},
    stage::Stage,
    theme::Color,
    window::Window,
};
use std::rc::Rc;

struct Random(u64);
impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

#[derive(Clone)]
struct Node {
    kind: Kind,
    len: [Option<Len>; 2],
    flags: [bool; 8],
    asks: u64,
    kids: Vec<Node>,
}

fn node(r: &mut Random, depth: u32) -> Node {
    let leaf = depth == 0 || r.one_in(5);
    let mut len = || match r.below(8) {
        0..=2 => None,
        3 => Some(Len::U(20.0)),
        4 => Some(Len::Pct(0.5)),
        5 | 6 => Some(Len::Fill(1.0)),
        _ => Some(Len::U(45.0)),
    };
    let len = [len(), len()];
    let kind = if leaf {
        Kind::Text
    } else {
        match r.below(5) {
            0 | 1 => Kind::V,
            2 | 3 => Kind::H,
            _ => Kind::Grid,
        }
    };
    let count = if leaf { 0 } else { 1 + r.below(3) };
    Node {
        kind,
        len,
        flags: core::array::from_fn(|_| r.one_in(4)),
        asks: r.below(8),
        kids: (0..count).map(|_| node(r, depth - 1)).collect(),
    }
}

/// A grid's tracks, and where one of its children goes in them.
fn tracks(p: Props, n: &Node, i: u64) -> Props {
    let one = |i: u64| match i % 6 {
        0 | 1 => Len::Fit,
        2 => Len::Fill(1.0),
        3 => Len::Fill(2.0),
        4 => Len::U(12.0),
        _ => Len::Pct(0.3),
    };
    let several = |i: u64| {
        if i % 5 == 0 {
            at_least(15)
        } else {
            (0..1 + i % 3).map(|k| one(i / 2 + k * 5)).collect::<Vec<_>>().into()
        }
    };
    let p = if n.kind == Kind::Grid {
        p.cols(Val::Is(several(i))).rows(Val::Is(several(i / 3)))
    } else {
        p
    };
    match i % 9 {
        0 => p.col_span(Val::Is(Num(2.0))),
        1 => p.row_span(Val::Is(Num(2.0))),
        2 => p.col(Val::Is(Num(1.0))),
        3 => p.row(Val::Is(Num(1.0))),
        4 => p.col(Val::Is(Num(0.0))).row(Val::Is(Num(0.0))),
        _ => p,
    }
}

fn show(n: &Node, depth: usize) {
    println!(
        "{:depth$}{:?} {:?} gap/pad/start/stretch/max/min/wrap/scroll {:?} asks {}",
        "",
        n.kind,
        n.len,
        n.flags.map(|f| f as u8),
        n.asks
    );
    n.kids.iter().for_each(|k| show(k, depth + 2));
}

fn build(n: &Node) {
    let mut p = Props::default();
    let [w, h] = n.len;
    if let Some(w) = w {
        p = p.w(Val::Is(w))
    }
    if let Some(h) = h {
        p = p.h(Val::Is(h))
    }
    let [gap, pad, start, stretch, max, min, wrap, scroll] = n.flags;
    if gap {
        p = p.gap(Val::Is(Len::U(2.0)))
    }
    if pad {
        p = p.pad(Val::Is(Len::U(1.0)))
    }
    if start {
        p = p.align(Val::Is(Align::Start))
    }
    if stretch {
        p = p.place(Val::Is(Align::Stretch))
    }
    if max {
        p = p.max_w(Val::Is(Len::U(30.0)))
    }
    if min {
        p = p.min_w(Val::Is(Len::U(10.0)))
    }
    if wrap && n.kind == Kind::H {
        p = p.wrap(Val::Is(true.into()))
    }
    if scroll && n.kind != Kind::Text {
        p = p.scroll(Val::Is(if wrap && n.kind == Kind::V {
            Scroll::Both
        } else {
            Scroll::Along
        }))
    }
    let p = tracks(p, n, n.asks * 5 + n.kids.len() as u64 * 3 + gap as u64);
    let (around, asks) = (space(), n.asks);
    if n.kind == Kind::Text {
        let words = Val::of(move || {
            match asks {
                0 | 1 if around.w() > 40 => "some long words that can wrap here",
                2 | 3 if around.h() > 25 => "tall",
                2 | 3 => "a long set of words that wraps",
                4 => "one two three four five six",
                _ => "word",
            }
            .into()
        });
        return el(Kind::Text, p.label(words), || ());
    }
    let kids = Rc::new(n.kids.clone());
    el(n.kind, p, move || {
        let inside = space();
        if asks > 2 || kids.len() < 2 {
            return kids.iter().for_each(build);
        }
        let kids = kids.clone();
        branch(
            move || if asks == 0 { inside.w() > 40 } else { inside.h() > 30 } as usize,
            move |rest| {
                if rest == 0 {
                    build(&kids[0])
                } else {
                    kids[1..].iter().for_each(build)
                }
            },
        )
    })
}

fn stage(n: &Node, w: f32, h: f32) -> Stage {
    let n = n.clone();
    Stage::new(
        Window {
            w,
            h,
            ..Default::default()
        },
        move |_| Scope::new().run(|| build(&n)),
    )
}
fn rects(s: &Stage) -> Vec<[f32; 4]> {
    untrack(|| {
        s.elements()
            .iter()
            .map(|e| {
                let r = s.locate(e);
                [r.x, r.y, r.w, r.h]
            })
            .collect()
    })
}

#[test]
fn one_tree_has_one_answer() {
    let count = std::env::var("TREES").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    for seed in 1..=count {
        let mut r = Random(seed * 7919);
        for _ in 0..5 {
            r.below(2);
        }
        let tree = node(&mut r, 4);
        let (w, h) = (50.0 + 25.0 * r.below(4) as f32, 37.5 + 25.0 * r.below(4) as f32);
        println!("seed {seed}");
        if std::env::var("SHOW").is_ok() {
            show(&tree, 0)
        }

        let mut s = stage(&tree, w, h);
        watch_repeats();
        s.draw(0.0);
        assert!(watch_repeats().0 <= 1, "something was solved twice");
        let expected = rects(&s);

        // Ask for properties in any order first.
        let s = stage(&tree, w, h);
        let mut known = vec![s.root().clone()];
        untrack(|| {
            for _ in 0..40 {
                let e = known[r.below(known.len() as u64) as usize].clone();
                match r.below(9) {
                    0 => {
                        e.w();
                    }
                    1 => {
                        e.h();
                    }
                    2 => {
                        e.nat_h();
                    }
                    3 => {
                        e.max_w();
                    }
                    4 => {
                        e.min_w();
                    }
                    5 => {
                        e.offer_h();
                    }
                    6 => {
                        e.offer_w();
                    }
                    7 => {
                        e.positions();
                    }
                    _ => {}
                }
                known.extend(e.children().0.iter().take(r.below(4) as usize).cloned());
            }
        });
        assert_eq!(rects(&s), expected, "asked in another order");

        // Arrive from other sizes.
        let mut s = stage(&tree, 225.0, 225.0);
        for (i, (w, h)) in [(225.0, 225.0), (37.5, 25.0), (105.0, 200.0), (w, h)]
            .into_iter()
            .enumerate()
        {
            s.window.update(|v| (v.w, v.h) = (w, h));
            s.draw(i as f64 * 16.0);
        }
        assert_eq!(rects(&s), expected, "resized into place");
    }
}

/// How many knobs a node and everything in it take.
fn knobs(n: &Node) -> usize {
    4 + n.kids.iter().map(knobs).sum::<usize>()
}

/// Like `build`, but every size, every text and which children there are follow a knob, from `at` on.
fn live(n: &Node, k: &Rc<Vec<Signal<u64>>>, at: usize) {
    let knob = |i: usize| {
        let k = k.clone();
        move || k[at + i].get()
    };
    // One in eight sizes hangs on the very first knob too, as when many things share a setting.
    let len = |i: usize| {
        let (own, all) = (knob(i), k[0]);
        Val::of(move || match own() % 8 {
            0..=2 => Len::Fit,
            3 => Len::U(20.0),
            4 => Len::Pct(0.5),
            5 | 6 => Len::Fill(1.0),
            _ => Len::U((all.get() % 50) as f32),
        })
    };
    let around = space();
    let mut p = Props::default()
        .w(len(0))
        .h(len(1))
        .bg(Val::Is(Color::hex(0x336699ff).into()));
    let [gap, pad, start, fades, moves, _, wrap, scroll] = n.flags;
    let own = knob(2);
    if gap {
        p = p.gap(Val::Is(Len::U(2.0)))
    }
    if pad {
        p = p.pad(Val::of(move || Len::U((own() % 3) as f32)))
    }
    if start {
        p = p.align(Val::Is(Align::Start))
    }
    if fades {
        let own = knob(2);
        p = p.opacity(Val::of(move || Num((own() % 3) as f32 / 2.0)))
    }
    if moves {
        let own = knob(2);
        p = p.dx(Val::of(move || Len::U((own() % 5) as f32)))
    }
    if wrap && n.kind == Kind::H {
        let own = knob(2);
        p = p.wrap(Val::of(move || (own() % 2 == 0).into()))
    }
    if scroll && n.kind != Kind::Text {
        p = p.scroll(Val::Is(Scroll::Along))
    }
    let p = tracks(p, n, n.asks * 5 + n.kids.len() as u64 * 3 + gap as u64);
    let own = knob(3);
    if n.kind == Kind::Text {
        return el(
            Kind::Text,
            p.label(Val::of(move || {
                match own() % 4 {
                    0 => "word",
                    1 => "some long words that can wrap here",
                    2 if around.w() > 40 => "it depends on the room",
                    _ => "one two three",
                }
                .into()
            })),
            || (),
        );
    }
    let (kids, k) = (n.kids.clone(), k.clone());
    el(n.kind, p, move || {
        let mut from = at + 4;
        for (i, kid) in kids.into_iter().enumerate() {
            let (own, k, at) = (own.clone(), k.clone(), from);
            from += knobs(&kid);
            branch(
                move || (own() >> i) as usize % 4,
                move |on| {
                    if on > 0 {
                        live(&kid, &k, at)
                    }
                },
            )
        }
    })
}

/// What was there before leaves no trace: whatever changes, it comes to the same as starting from there.
#[test]
fn changing_comes_to_the_same_as_starting_over() {
    let count = std::env::var("TREES").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    for seed in 1..=count {
        let mut r = Random(seed * 104729);
        for _ in 0..5 {
            r.below(2);
        }
        let tree = Rc::new(node(&mut r, 4));
        println!("seed {seed}");
        let k = Rc::new(Scope::new().run(|| (0..knobs(&tree)).map(|_| Signal::new(r.below(64))).collect::<Vec<_>>()));
        let start = |w: f32, h: f32| {
            let (tree, k) = (tree.clone(), k.clone());
            Stage::new(
                Window {
                    w,
                    h,
                    ..Default::default()
                },
                move |_| Scope::new().run(|| live(&tree, &k, 0)),
            )
        };
        // Not what's ready just out of view, which goes by where it was scrolled before.
        let drawn = |f: &oi_ui::paint::Frame| {
            let shows = f.cmds.iter().filter(|c| c.bounds.area() > 0.0 || c.layer.is_some());
            shows.map(|c| (c.bounds, c.clip, c.opacity)).collect::<Vec<_>>()
        };
        let (mut w, mut h) = (100.0, 75.0);
        let mut s = start(w, h);
        let mut shown = s.draw(0.0).unwrap().frame;
        // There's only ever one window, so the ones to compare with come once this one is through.
        let steps: Vec<_> = (1..=12)
            .map(|step| {
                for _ in 0..=r.below(3) {
                    k[r.below(k.len() as u64) as usize].set(r.below(64))
                }
                if r.one_in(4) {
                    (w, h) = (37.5 + r.below(500) as f32 * 0.25, 25.0 + r.below(400) as f32 * 0.25);
                    s.window.update(|v| (v.w, v.h) = (w, h))
                }
                if let Some(d) = s.draw(step as f64 * 16.0) {
                    shown = d.frame
                }
                (
                    w,
                    h,
                    k.iter().map(|k| k.get()).collect::<Vec<_>>(),
                    rects(&s),
                    drawn(&shown),
                )
            })
            .collect();
        drop(s);
        for (i, (w, h, values, laid, seen)) in steps.into_iter().enumerate() {
            k.iter().zip(values).for_each(|(k, v)| k.set(v));
            let mut fresh = start(w, h);
            let frame = fresh.draw(0.0).unwrap().frame;
            assert_eq!(laid, rects(&fresh), "step {}: laid out differently", i + 1);
            assert_eq!(seen, drawn(&frame), "step {}: drawn differently", i + 1);
        }
    }
}
