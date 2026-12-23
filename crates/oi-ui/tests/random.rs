//! Layout's promises, held to on random trees whose sizes and content depend on each other in every way
//! `space` allows: nothing is solved twice, nothing loops, and one tree has one answer, whatever was
//! asked first and whatever size it had before.
use oi_ui::{element::*, reactive::{Scope, untrack, watch_repeats}, stage::Stage, window::Window};
use std::rc::Rc;

struct Random(u64);
impl Random {
    fn below(&mut self, n: u64) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 11) % n }
    fn one_in(&mut self, n: u64) -> bool { self.below(n) == 0 }
}

#[derive(Clone)]
struct Node { kind: Kind, len: [Option<Len>; 2], flags: [bool; 8], asks: u64, kids: Vec<Node> }

fn node(r: &mut Random, depth: u32) -> Node {
    let leaf = depth == 0 || r.one_in(5);
    let mut len = || match r.below(8) { 0..=2 => None, 3 => Some(Len::U(20.0)), 4 => Some(Len::Pct(0.5)), 5 | 6 => Some(Len::Fill(1.0)), _ => Some(Len::U(45.0)) };
    let len = [len(), len()];
    let kind = if leaf { Kind::Text } else if r.one_in(3) { Kind::V } else { Kind::H };
    let count = if leaf { 0 } else { 1 + r.below(3) };
    Node { kind, len, flags: core::array::from_fn(|_| r.one_in(4)), asks: r.below(8), kids: (0..count).map(|_| node(r, depth - 1)).collect() }
}

fn show(n: &Node, depth: usize) {
    println!("{:depth$}{:?} {:?} gap/pad/start/stretch/max/min/wrap/scroll {:?} asks {}", "", n.kind, n.len, n.flags.map(|f| f as u8), n.asks);
    n.kids.iter().for_each(|k| show(k, depth + 2));
}

fn build(n: &Node) {
    let mut p = Props::default();
    let [w, h] = n.len;
    if let Some(w) = w { p = p.w(Val::Is(w)) }
    if let Some(h) = h { p = p.h(Val::Is(h)) }
    let [gap, pad, start, stretch, max, min, wrap, scroll] = n.flags;
    if gap { p = p.gap(Val::Is(Len::U(2.0))) }
    if pad { p = p.pad(Val::Is(Len::U(1.0))) }
    if start { p = p.align(Val::Is(Align::Start)) }
    if stretch { p = p.place(Val::Is(Align::Stretch)) }
    if max { p = p.max_w(Val::Is(Len::U(30.0))) }
    if min { p = p.min_w(Val::Is(Len::U(10.0))) }
    if wrap && n.kind == Kind::H { p = p.wrap(Val::Is(true)) }
    if scroll && n.kind != Kind::Text { p = p.scroll(Val::Is(if wrap && n.kind == Kind::V { Scroll::Both } else { Scroll::Along })) }
    let (around, asks) = (space(), n.asks);
    if n.kind == Kind::Text {
        let words = Val::of(move || match asks {
            0 | 1 if around.w() > 40 => "some long words that can wrap here",
            2 | 3 if around.h() > 25 => "tall",
            2 | 3 => "a long set of words that wraps",
            4 => "one two three four five six",
            _ => "word",
        }.into());
        return el(Kind::Text, p.label(words), || ())
    }
    let kids = Rc::new(n.kids.clone());
    el(n.kind, p, move || {
        let inside = space();
        if asks > 2 || kids.len() < 2 { return kids.iter().for_each(build) }
        let kids = kids.clone();
        branch(move || if asks == 0 { inside.w() > 40 } else { inside.h() > 30 } as usize, move |rest| if rest == 0 { build(&kids[0]) } else { kids[1..].iter().for_each(build) })
    })
}

fn stage(n: &Node, w: f32, h: f32) -> Stage {
    let n = n.clone();
    Stage::new(Window { w, h, ..Default::default() }, move |_| Scope::new().run(|| build(&n)))
}
fn rects(s: &Stage) -> Vec<[f32; 4]> { untrack(|| s.elements().iter().map(|e| { let r = s.locate(e); [r.x, r.y, r.w, r.h] }).collect()) }

#[test]
fn one_tree_has_one_answer() {
    let count = std::env::var("TREES").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    for seed in 1..=count {
        let mut r = Random(seed * 7919);
        for _ in 0..5 { r.below(2); }
        let tree = node(&mut r, 4);
        let (w, h) = (200.0 + 100.0 * r.below(4) as f32, 150.0 + 100.0 * r.below(4) as f32);
        println!("seed {seed}");
        if std::env::var("SHOW").is_ok() { show(&tree, 0) }

        let mut s = stage(&tree, w, h);
        watch_repeats();
        s.draw(0.0);
        assert!(watch_repeats().0 <= 1, "something was solved twice");
        let expected = rects(&s);

        // Ask for properties in any order first.
        let s = stage(&tree, w, h);
        let mut known = vec![s.root().clone()];
        untrack(|| for _ in 0..40 {
            let e = known[r.below(known.len() as u64) as usize].clone();
            match r.below(9) {
                0 => { e.w(); } 1 => { e.h(); } 2 => { e.nat_h(); } 3 => { e.max_w(); } 4 => { e.min_w(); }
                5 => { e.offer_h(); } 6 => { e.offer_w(); } 7 => { e.positions(); }
                _ => {}
            }
            known.extend(e.children().0.iter().take(r.below(4) as usize).cloned());
        });
        assert_eq!(rects(&s), expected, "asked in another order");

        // Arrive from other sizes.
        let mut s = stage(&tree, 900.0, 900.0);
        for (i, (w, h)) in [(900.0, 900.0), (150.0, 100.0), (420.0, 800.0), (w, h)].into_iter().enumerate() {
            s.window.update(|v| (v.w, v.h) = (w, h));
            s.draw(i as f64 * 16.0);
        }
        assert_eq!(rects(&s), expected, "resized into place");
    }
}
