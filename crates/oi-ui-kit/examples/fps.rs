use oi_ui::{headless::Harness, paint::Item, stage::Event::{self, *}, prelude::*};
use oi_ui_kit::prelude::*;

ui! {
    Eases() =
        on := false
        n := 0
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            <v bg=primary w=5 h=5 dx={ease(on, 600) * 60.0} />
            <v bg=primary w=5 h=5 dx={ease(on, spring(600, 0.4)) * 60.0} />
            <v bg=primary w=5 h=5 dx={ease(on, over(400, |t| t * t)) * 60.0} />
            <v role=button label="More" w=10 h=10 onClick={|| n += 1} />
            <v bg=primary w=5 h=5 dx={ease(n, spring(600, 0.2)) * 7.0} />
            <v bg=primary w=5 h=5 dx={ease(n, thrown(400, 5)) * 7.0} />
        </>
    Chain() =
        n := 0
        effect(|| if n > 0 && n < 8 { after(37, || n += 1) })
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| n = 1} />
            <v bg=primary w=5 h=5 dx={ease(n, 200) * 10.0} />
        </>
    Late() =
        on := false
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| after(100, || on = true)} />
            <v bg=primary w=5 h=5 dx={ease(on, 300) * 60.0} />
        </>
    Come() =
        on := false
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| on = !on} />
            if on { <v bg=primary w=20 h=20 motion=400 enter={|t| Pose::new().shift(t.between(80, 0), 0)} leave={|t| Pose::new().shift(0, t.between(80, 0))} /> }
        </>
    Rows() =
        at := 0
        <v>
            <v role=button label="Go" w=10 h=10 onClick={|| at += 1} />
            <v h=80 w=fill motion={spring(380, 0.2)} on={at}>
                <v h={at as f32 % 2.0 * 60.0} />
                <v shared="thing" bg=primary w=20 h=20 />
            </>
        </>
    Long() = <v scroll h=100 w=100><v h=600 bg=primary /></>
    Snap() = <v scroll snap=start h=100 w=100>for i in 0..60 eager { <v h=33 bg={if i % 2 == 0 { Color::hex(0xff0000ff) } else { Color::hex(0xff00ffff) }} /> }</>
    Lazy() = <v scroll h=100 w=100>for i in 0..500 { <v h={8.0 + (i * 7 % 13) as f32} bg={if i % 2 == 0 { Color::hex(0xff0000ff) } else { Color::hex(0xff00ffff) }} /> }</>
    KSwitch() = on := false
        <v pad=10 align=start><switch value={on} label="Go" /></>
    KTabs() = v: Str := "Day"
        <v pad=4><segments names={["Day", "Week", "Go"]} value={v} label="Span" /></>
    KSheet() = open := false
        <v h=fill><btn onClick={|| open = true}>"Go"</>
            <sheet open={open} title="Places">for i in 0..40 { <text>"Row {i}"</> }</></>
    KToast() = open := false
        <v h=fill><btn onClick={|| open = true}>"Go"</><toast open={open} text="Saved" ms=500 /></>
    KDialog() = open := false
        <v h=fill><btn onClick={|| open = !open}>"Go"</><dialog open={open} title="Sure?"><btn>"Yes"</></></>
    KMenu() = open := false
        <v h=fill><btn onClick={|| open = true}>"Go"<menu open={open}><menuItem>"One"</><menuItem>"Two"</></></></>
    KExpand() = open := false
        <v pad=4><expand title="Go" open={open}><v h=30 bg=primary /></><v h=5 bg=primary /></>
    KSpin() = on := false
        <v pad=4><spinner /></>
    KCarousel() = at := 0
        <v h=fill><carousel of=4 at={at}>for i in 0..4 { <slide><v h=60 bg=primary><text>"S{i}"</></></> }</></>
    KSlider() = v := 50.0
        <v pad=10 w=100><slider value={v} label="Go" step=0 /></>
}
type Act = (f64, Event);
fn sample(d: &oi_ui::stage::Drawn) -> Vec<[f32; 7]> {
    d.frame.cmds.iter().flat_map(|c| {
        let b = c.bounds;
        let own = [c.x, c.y, b.x, b.y, b.w, b.h, c.opacity];
        let mut v = vec![own];
        for i in c.items.iter() {
            if let Item::Box { rect, color, .. } = i { v.push([c.x + rect.x, c.y + rect.y, rect.w, rect.h, 0.0, 0.0, color.a as f32 ]) }
            if let Item::Arc { from, sweep, .. } = i { v.push([*from * 10.0, *sweep * 10.0, 0., 0., 0., 0., 0.]) }
        }
        v
    }).collect()
}
type Seen = Vec<(f64, Vec<[f32; 7]>)>;
#[derive(Clone, Copy)]
struct Rate { fps: f64, phase: f64, gap: f64, uneven: bool }
fn play(make: &dyn Fn() -> Harness, acts: &dyn Fn(&Harness) -> Vec<Act>, ms: f64, r: Rate) -> Seen {
    let mut h = make();
    h.wait(1000.0);
    let t0 = h.now;
    let acts = acts(&h);
    let mut last = h.last.take();
    let mut frames: Vec<(f64, bool)> = Vec::new();
    let (mut t, mut seed) = (r.phase, 7u32);
    while t < ms {
        frames.push((t, false));
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        t += if r.uneven { 4.0 + (seed >> 16) as f64 % 30.0 } else { 1000.0 / r.fps }
    }
    let mut s = 0.0;
    while s < ms { frames.push((s, true)); s += 1000.0 / 30.0 }
    if r.gap > 0.0 { frames.retain(|f| f.0 < r.gap || f.0 >= r.gap + 200.0) }
    frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut acts = acts.into_iter().peekable();
    let mut out = Vec::new();
    for (t, note) in frames {
        while let Some(a) = acts.next_if(|a| a.0 <= t) { h.stage.event(a.1, t0 + a.0) }
        if h.stage.is_dirty() || h.stage.next_wake().is_some_and(|w| w <= t0 + t) {
            if let Some(d) = h.stage.draw(t0 + t) { last = Some(d) }
        }
        if note { out.push((t, last.as_ref().map(sample).unwrap_or_default())) }
    }
    out
}
fn press(h: &Harness, q: &str, at: &[f64]) -> Vec<Act> {
    let r = h.get(q).rect;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    at.iter().flat_map(|t| [(*t, Down { id: 0, x, y, touch: false, shift: false }), (*t + 1.0, Up { id: 0, x, y, touch: false })]).collect()
}
/// A finger from (x, y) by (dx, dy) over `ms`, an event every 8 ms, starting at `t`.
fn swipe(t: f64, (x, y): (f32, f32), (dx, dy): (f32, f32), ms: f64, touch: bool) -> Vec<Act> {
    let n = (ms / 8.0) as i32;
    let id = touch as i32;
    let mut v = vec![(t, Down { id, x, y, touch, shift: false })];
    for i in 1..=n { let p = i as f32 / n as f32; v.push((t + i as f64 * 8.0, Move { id, x: x + dx * p, y: y + dy * p, touch })) }
    v.push((t + n as f64 * 8.0 + 3.0, Up { id, x: x + dx, y: y + dy, touch }));
    v
}
fn join(a: Vec<Act>, b: Vec<Act>) -> Vec<Act> { a.into_iter().chain(b).collect() }
fn main() {
    let only = std::env::args().nth(1);
    macro_rules! app { ($c:ident) => { &|| Harness::new(Window { w: 100.0, h: 150.0, ..Window::default() }, |_| oi_ui::__component($c::props())) } }
    let u = |fps: f64| Rate { fps, phase: 0.0, gap: 0.0, uneven: false };
    let base = u(500.0);
    let rates = [("30", u(30.0)), ("60", u(60.0)), ("60+5", Rate { phase: 5.0, ..u(60.0) }), ("90", u(90.0)), ("120", u(120.0)), ("144", u(144.0)), ("uneven", Rate { uneven: true, ..u(60.0) }), ("gap", Rate { gap: 130.0, uneven: true, ..u(60.0) })];
    print!("{:26}", "max off, units (at ms)");
    for r in &rates { print!("{:>14}", r.0) }
    println!();
    let run = |name: &str, make: &dyn Fn() -> Harness, acts: &dyn Fn(&Harness) -> Vec<Act>, ms: f64| {
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) { return }
        let want = play(make, acts, ms, base);
        let moves = want.iter().map(|w| &w.1).collect::<Vec<_>>().windows(2).any(|w| w[0] != w[1]);
        print!("{name:26}");
        for (_, r) in &rates {
            let got = play(make, acts, ms, *r);
            let (mut most, mut when, mut other, mut fade) = (0.0f32, 0.0, 0, 0.0f32);
            for (t, g) in &got {
                let w = &want.iter().find(|w| w.0 == *t).unwrap().1;
                if w.len() != g.len() { other += 1; continue }
                for (a, b) in w.iter().zip(g) {
                    for i in 0..6 { if (a[i] - b[i]).abs() > most { (most, when) = ((a[i] - b[i]).abs(), *t) } }
                    fade = fade.max((a[6] - b[6]).abs())
                }
            }
            if std::env::var("V").is_ok() { eprintln!("{name}: want"); for (t, g) in &got { let w=&want.iter().find(|w| w.0 == *t).unwrap().1; eprintln!("{t:.0}: {:?} | {:?}", w.iter().map(|v| (v[0]*100.).round()/100.).collect::<Vec<_>>(), g.iter().map(|v| (v[0]*100.).round()/100.).collect::<Vec<_>>()) } }
            let end = { let (w, g) = (&want.last().unwrap().1, &got.last().unwrap().1); if w.len() == g.len() { w.iter().zip(g).flat_map(|(a, b)| (0..6).map(move |i| (a[i] - b[i]).abs())).fold(0.0, f32::max) } else { 999.0 } };
            print!("{:>14}", format!("{most:.2}@{when:.0}{}{}", if other > 0 { format!(" #{other}") } else { String::new() }, if end > 0.01 { format!(" e{end:.2}") } else { String::new() }));
            let _ = fade;
        }
        println!("{}", if moves { "" } else { "  NOTHING MOVED" });
    };
    let c = |at: &'static [f64]| move |h: &Harness| press(h, "Go", at);
    run("ease once", app!(Eases), &c(&[7.0]), 1000.0);
    run("ease interrupted", app!(Eases), &c(&[7.0, 157.0]), 1200.0);
    run("ease many", app!(Eases), &|h| press(h, "More", &[7.0, 27.0, 47.0, 67.0, 87.0, 107.0, 127.0, 147.0, 167.0]), 1500.0);
    run("ease 2 in a frame", app!(Eases), &|h| press(h, "More", &[7.0, 11.0, 15.0]), 1500.0);
    run("after, then ease", app!(Late), &c(&[7.0]), 800.0);
    run("after chained", app!(Chain), &c(&[7.0]), 1000.0);
    run("enter", app!(Come), &c(&[7.0]), 800.0);
    run("enter, leave midway", app!(Come), &c(&[7.0, 157.0]), 1000.0);
    run("layout slides", app!(Rows), &c(&[7.0]), 800.0);
    run("layout slides, back", app!(Rows), &c(&[7.0, 157.0]), 1000.0);
    run("fling inside", app!(Long), &|_| swipe(7.0, (50.0, 90.0), (0.0, -40.0), 64.0, true), 3500.0);
    run("fling into edge", app!(Long), &|_| join(swipe(7.0, (50.0, 90.0), (0.0, -20.0), 64.0, true), swipe(107.0, (50.0, 20.0), (0.0, 70.0), 40.0, true)), 2500.0);
    run("glide across edge", app!(Long), &|_| join(vec![(7.0, Wheel { x: 50.0, y: 50.0, dx: 0.0, dy: 100.0 })], swipe(27.0, (50.0, 20.0), (0.0, 50.0), 40.0, true)), 2500.0);
    run("glide across edge, bar", app!(Long), &|_| swipe(7.0, (99.0, 5.0), (0.0, 60.0), 200.0, true), 2500.0);
    run("pull past, let go", app!(Long), &|_| join(swipe(7.0, (50.0, 20.0), (0.0, 60.0), 80.0, true), vec![]), 1500.0);
    run("fling, caught", app!(Long), &|_| join(swipe(7.0, (50.0, 90.0), (0.0, -40.0), 64.0, true), vec![(207.0, Down { id: 1, x: 50.0, y: 50.0, touch: true, shift: false })]), 800.0);
    run("fling, lazy rows", app!(Lazy), &|_| swipe(7.0, (50.0, 90.0), (0.0, -40.0), 64.0, true), 3500.0);
    run("snap", app!(Snap), &|_| swipe(7.0, (50.0, 90.0), (0.0, -40.0), 64.0, true), 2500.0);
    run("snap, slow", app!(Snap), &|_| swipe(7.0, (50.0, 90.0), (0.0, -20.0), 200.0, true), 2500.0);
    run("snap after wheel", app!(Snap), &|_| vec![(7.0, Wheel { x: 50.0, y: 50.0, dx: 0.0, dy: 10.0 })], 2000.0);
    run("bar drag, mouse", app!(Long), &|_| swipe(7.0, (99.0, 5.0), (0.0, 50.0), 200.0, false), 1000.0);
    run("wheel", app!(Long), &|_| vec![(7.0, Wheel { x: 50.0, y: 50.0, dx: 0.0, dy: 40.0 })], 500.0);
    run("kit switch", app!(KSwitch), &c(&[7.0]), 900.0);
    run("kit switch, again", app!(KSwitch), &c(&[7.0, 157.0]), 900.0);
    run("kit tabs", app!(KTabs), &c(&[7.0]), 900.0);
    run("kit sheet opens", app!(KSheet), &c(&[7.0]), 1000.0);
    run("kit sheet flicked shut", app!(KSheet), &|h| join(press(h, "Go", &[7.0]), swipe(707.0, (50.0, 80.0), (0.0, 40.0), 64.0, true)), 1700.0);
    run("kit sheet up", app!(KSheet), &|h| join(press(h, "Go", &[7.0]), swipe(707.0, (50.0, 100.0), (0.0, -30.0), 64.0, true)), 1700.0);
    run("kit toast", app!(KToast), &c(&[7.0]), 1500.0);
    run("kit dialog", app!(KDialog), &c(&[7.0]), 900.0);
    run("kit menu", app!(KMenu), &c(&[7.0]), 900.0);
    run("kit expand", app!(KExpand), &c(&[7.0]), 900.0);
    run("kit spinner", app!(KSpin), &|_| vec![], 1500.0);
    run("kit carousel flick", app!(KCarousel), &|_| swipe(7.0, (80.0, 30.0), (-30.0, 0.0), 64.0, true), 1500.0);
    run("kit slider drag", app!(KSlider), &|h| { let r = h.get("Slider:Go").rect; swipe(7.0, (r.x + 10.0, r.y + r.h / 2.0), (40.0, 0.0), 160.0, false) }, 900.0);

    // How often the pointer is heard of: the same path, said every 4, 16 and 40 ms.
    let there = |x: f32, y: f32, far: f32, step: f64, t0: f64, touch: bool| -> Vec<Act> {
        let id = touch as i32;
        let mut v = vec![(t0, Down { id, x, y, touch, shift: false })];
        let mut t = step;
        while t <= 400.0 { let p = if t < 200.0 { t as f32 / 200.0 } else { 1.0 - 0.4 * (t as f32 / 200.0 - 1.0) }; v.push((t0 + t, Move { id, x, y: y + far * p, touch })); t += step }
        v
    };
    let step = std::cell::Cell::new(0.0);
    let ways: [(&str, &dyn Fn() -> Harness, &dyn Fn(&Harness, f64) -> Vec<Act>); 3] = [
        ("bar, mouse, past end+back", app!(Long), &|_, s| there(99.0, 5.0, 110.0, s, 7.0, false)),
        ("finger past edge + back", app!(Long), &|_, s| there(50.0, 20.0, 110.0, s, 7.0, true)),
        ("sheet up past top + back", app!(KSheet), &|h, s| join(press(h, "Go", &[7.0]), there(50.0, 140.0, -130.0, s, 707.0, true))),
    ];
    for (name, make, acts) in ways {
        let all: Vec<Seen> = [4.0, 16.0, 40.0].iter().map(|s| { step.set(*s); play(make, &|h| acts(h, *s), if name.starts_with("sheet") { 1190.0 } else { 480.0 }, base) }).collect();
        for (i, a) in all.iter().enumerate().skip(1) {
            let (w, g) = (&all[0].last().unwrap().1, &a.last().unwrap().1);
            println!("{name} every {}: ends {} off ({} {})", [4, 16, 40][i], w.iter().zip(g).flat_map(|(a, b)| (0..6).map(move |i| (a[i] - b[i]).abs())).fold(0.0, f32::max), w.len(), g.len());
        }
    }
}
