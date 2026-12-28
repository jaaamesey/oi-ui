//! `mut`: what's written to says so where it's declared, and where it's lent to something else that writes to it.
//! What doesn't compile without one is in the docs of `Mut`.
#![cfg(feature = "headless")]
use oi_ui::headless::Harness;
use oi_ui::prelude::*;
use oi_ui::reactive::warnings;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, PartialEq)]
struct Todo {
    title: Str,
    done: bool,
}
fn todo(title: &str) -> Todo {
    Todo {
        title: title.into(),
        done: false,
    }
}
#[derive(Clone, PartialEq)]
struct Card {
    name: Str,
    tags: Vec<Str>,
    gone: bool,
}
fn card(name: &str) -> Card {
    Card {
        name: name.into(),
        tags: Vec::new(),
        gone: false,
    }
}
#[derive(Clone, PartialEq)]
struct Column {
    cards: List<Card>,
}
#[derive(Clone, PartialEq)]
struct Board {
    columns: List<Column>,
    grid: Vec<Vec<bool>>,
    chosen: Option<i32>,
}
#[derive(Clone, PartialEq, Default)]
struct Depth(i32);
#[derive(Clone, PartialEq, Debug)]
struct Turns(i32);
impl Turns {
    fn next(&mut self) -> Option<i32> {
        self.0 += 1;
        Some(self.0)
    }
    fn step(&mut self) -> Option<i32> {
        self.next()
    }
}
struct Handle(Signal<i32>);
impl From<Handle> for Signal<i32> {
    fn from(h: Handle) -> Self {
        let _other = Signal::new(0);
        h.0
    }
}
fn use_plain(n: impl Into<Signal<i32>>) -> Signal<i32> {
    n.into()
}
trait DrainAll {
    fn drain_all(&mut self) -> Vec<i32>;
}
impl DrainAll for Vec<i32> {
    fn drain_all(&mut self) -> Vec<i32> {
        core::mem::take(self)
    }
}
#[derive(Clone, PartialEq, Default)]
struct Boxed(Box<i32>);
fn grow(v: &mut Vec<i32>) {
    v.push(100)
}
fn use_pair() -> (Signal<i32>, Signal<i32>) {
    (Signal::new(1), Signal::new(2))
}

ui! {
    Check(mut value: bool, label: Str) = <v w=9 h=9 role=button label={label} onClick={|| value = !value} />
    Steps(label: Str, mut at: i32 = 5) =
        <v w=9 h=9 role=button label={label} onClick={|| at += 1} />
        <text>"at {at}"</>
    Forwards(mut value: bool) = <Check mut value label="forwards" />

    Go(label: Str, on_click: On) = <v w=9 h=9 role=button label={label} onClick={on_click} />
    TakesOut() =
        mut some := Some(1)
        mut xs := vec![1, 2, 3]
        mut seen := 0
        <Go
            label="take"
            onClick={|| {
                if let Some(n) = some.take() {
                    some = Some(n + 1)
                }
            }}
        />
        <Go
            label="pop"
            onClick={|| match xs.pop() {
                Some(x) => {
                    seen = xs.len();
                    xs.push(x * 10)
                }
                None => {}
            }}
        />
        <Go
            label="drain"
            onClick={|| {
                for x in core::mem::take(&mut xs) {
                    if x > 1 {
                        xs.push(x)
                    }
                }
            }}
        />
        mut map := std::collections::BTreeMap::from([(1, 5)])
        mut odd := vec![f32::NAN]
        <Go
            label="map"
            onClick={|| {
                if let Some(old) = map.insert(1, 9) {
                    map.insert(2, old);
                }
            }}
        />
        <Go label="odd" onClick={|| odd.push(1.0)} />
        <text>"{map:?} {odd.len()}"</>
        <text>"{some:?} {xs:?} {seen}"</>
    Outlived() =
        mut turns := Turns(0)
        <Go
            label="go"
            onClick={|| {
                if let Some(n) = turns.next() {
                    turns = Turns(n + 10)
                }
            }}
        />
        <Go
            label="named"
            onClick={|| {
                let n = turns.next();
                if let Some(n) = n {
                    turns = Turns(n + 10)
                }
            }}
        />
        <text>"turns {turns.0}"</>
    Early() =
        mut turns := Turns(0)
        mut seen := 0
        <Go
            label="early"
            onClick={|| {
                if let Some(n) = turns.step() {
                    seen = turns.0;
                    seen += n
                }
            }}
        />
        tell := || seen = turns.0
        <Go
            label="called"
            onClick={|| {
                if let Some(n) = turns.step() {
                    tell();
                    seen += n
                }
            }}
        />
        <Go
            label="after"
            onClick={|| {
                if let Some(n) = turns.step() {
                    seen = n;
                    tell()
                }
            }}
        />
        <text>"seen {seen}"</>
    // Each of these is what plain Rust gives for the same thing.
    Arms() =
        mut turns := Turns(0)
        mut xs := vec![1, 2, 3]
        mut pair := (vec![1], 0)
        mut told := 0
        tell := || told = turns.0
        <Go
            label="match"
            onClick={|| match turns.next() {
                Some(n) if n > 5 => turns = Turns(0),
                Some(n) => {
                    let more = n + 1;
                    turns.0 += more;
                    tell()
                }
                None => {}
            }}
        />
        <Go
            label="while"
            onClick={|| {
                while let Some(n) = turns.next() {
                    if n >= 5 {
                        break;
                    }
                    turns.0 += 1
                }
            }}
        />
        <Go
            label="else"
            onClick={|| {
                if let Some(100) = turns.next() {
                    told = 0
                } else if turns.0 > 5 {
                    told = turns.0 * 100;
                    turns.0 = 1
                }
            }}
        />
        <Go
            label="last"
            onClick={|| {
                if let Some(x) = xs.last_mut() {
                    *x += 1;
                    xs.push(9)
                }
                for x in xs.drain_all() {
                    xs.push(x * 2)
                }
            }}
        />
        <Go
            label="apart"
            onClick={|| {
                if let Some(x) = pair.0.last_mut() {
                    pair.1 += 1;
                    *x = 7
                }
            }}
        />
        <Go
            label="closure"
            onClick={|| {
                if let Some(n) = turns.next() {
                    let add = |by: i32| turns.0 += by + n;
                    add(100)
                }
            }}
        />
        <text>"{turns.0} {told} {xs:?} {pair:?}"</>
    Let() =
        mut xs := vec![1, 2]
        mut told := 0
        untracked mut old := vec![1]
        tell := || told = xs.len()
        <Go
            label="let"
            onClick={|| {
                let r = &mut xs;
                r.push(3);
                r.push(4);
                tell();
                let r = &mut xs[0];
                *r += 10;
                xs.push(5);
                let last = xs.last_mut().unwrap();
                *last += 1;
                let n = xs.len() as i32;
                let Some(first) = xs.first_mut() else { return };
                let part = &mut *first;
                *part += n;
                let o = &mut old;
                o.push(5);
                xs.push(old.len() as i32)
            }}
        />
        <text>"{xs:?} {told}"</>
    // What a review found.
    Used(tell: On<i32>) =
        mut o := Some(vec![1, 2])
        mut n := Some("a".to_string())
        mut turns := Turns(0)
        mut all := vec![1]
        mut seen := vec![]
        untracked mut last := Turns(0)
        <Go
            label="option"
            onClick={|| {
                if let Some(v) = o.map(|v| v.len()) {
                    o = Some(vec![v as i32])
                }
                for x in o.unwrap_or_default() {
                    all.push(x);
                    o = None
                }
                match n.unwrap_or_default() {
                    s => n = Some(s + "b"),
                }
                if let Some(n) = n.map(|s| s.len() as i32) {
                    tell(n)
                }
            }}
        />
        <Go
            label="untracked"
            onClick={|| {
                if let Some(n) = last.next() {
                    seen.push(last.0 + n)
                }
            }}
        />
        <Go
            label="moved"
            onClick={|| {
                let mut rs = Vec::new();
                let r = &mut all;
                rs.push(r);
                rs[0].push(3);
                rs[0].push(4);
                let (a, b) = (&mut all, &mut seen);
                a.push(5);
                b.push(a.len() as i32);
                all.push(6)
            }}
        />
        <Go
            label="comma"
            onClick={|| {
                if let Some(n) = turns.next() {
                    tell(n + 100);
                    turns.0 += 1
                }
            }}
        />
        <Go
            label="chain"
            onClick={|| {
                if let Some(n) = turns.next()
                    && turns.0 == n
                    && {
                        turns.0 += 10;
                        true
                    }
                {
                    seen.push(turns.0)
                }
                let mut sum = 0;
                while let Some(n) = turns.next()
                    && turns.0 < 16
                {
                    sum += n
                }
                seen.push(sum)
            }}
        />
        add := || all.push(all.len() as i32)
        <Go
            label="add"
            onClick={|| {
                if let Some(n) = turns.next() {
                    add();
                    seen = vec![n]
                }
            }}
        />
        <text>"{o:?} {n:?} {turns.0} {all:?} {seen:?}"</>
    Parts() =
        mut p := (vec![1], 0)
        untracked mut last := vec![1]
        mut seen := 0
        tell := || seen = p.0.len() as i32
        told := || seen = last.len() as i32
        <Go
            label="part"
            onClick={|| {
                if let Some(x) = p.0.last_mut() {
                    *x = 2;
                    tell();
                    *x = 3
                }
            }}
        />
        <Go
            label="kept"
            onClick={|| {
                if let Some(x) = last.last_mut() {
                    *x = 2;
                    told();
                    *x = 3
                }
            }}
        />
        <text>"{p:?} {seen}"</>
    Moving(keyed: bool) =
        mut xs := vec![Turns(1), Turns(2), Turns(3)]
        if keyed {
            for mut t in xs key={t.0 % 10} {
                <Go
                    label="more {t.0}"
                    onClick={|| {
                        for x in &mut xs {
                            x.0 += 10
                        }
                        xs.remove(0);
                        t.0 += 100;
                        t.0 += 5;
                        t.0 += 100
                    }}
                />
            }
        } else {
            for mut t in xs {
                <Go
                    label="gone {t.0}"
                    onClick={|| {
                        xs.remove(0);
                        t.0 += 100
                    }}
                />
            }
        }
        mut few := 0..2
        for mut i in few { <Go label="i {i}" onClick={|| i += 10} /> }
        <text>"{xs:?}"</>
    use_sorted(mut xs: Vec<i32>) -> Signal<Vec<i32>> =
        Signal::split(
            || {
                let mut all = xs;
                all.sort_by_key(|x| x % 100);
                all
            },
            |v| xs = v,
        )
    // Its first digit is the key.
    Sorted() =
        mut all := vec![101, 202, 303]
        mut xs := use_sorted(&mut all)
        for mut x in xs key={x / 100} {
            <Go
                label="sort {x / 100}"
                onClick={|| {
                    x += 50;
                    x += 2
                }}
            />
        }
        <text>"{all:?}"</>
    use_most(mut n: Vec<i32>) -> Signal<Vec<i32>> =
        Signal::split(|| n, |v| n = v.into_iter().map(|x| x.min(5)).collect())
    // Without a key.
    Placed() =
        mut all := vec![101, 202, 303]
        mut xs := use_sorted(&mut all)
        for mut x in xs {
            <Go
                label="place {x / 100}"
                onClick={|| {
                    x += 50;
                    x += 2
                }}
            />
        }
        <text>"{all:?}"</>
    Most() =
        mut n := vec![5]
        mut most := use_most(&mut n)
        for mut x in most {
            <Go label="most" onClick={|| x += 4} />
            <text>"row {x}"</>
        }
    Quiet() =
        mut p := (vec![1], 0)
        mut seen := 0
        more := || p.1 += 1
        tell := || seen = p.0[0]
        <Go
            label="quiet"
            onClick={|| {
                if let Some(x) = p.0.last_mut() {
                    *x = 2;
                    more();
                    *x = 3
                }
                let mut count = 0;
                if let Some(x) = p.0.last_mut() {
                    *x += 1;
                    count += *x;
                    tell();
                    count += 1
                }
                seen += count
            }}
        />
        <text>"{p:?} {seen}"</>
    Shown(n: i32) = <text>"n {n}"</>
    // Plain Rust can't say that it writes to what it's given.
    Counts(name: Str, start: i32, also: i32 = 7) =
        mut a := use_plain(start)
        mut b := use_plain(also)
        <Go
            label={name}
            onClick={|| {
                a += 1;
                b += 1
            }}
        />
        <text>"{a} {b}"</>
    Counted() =
        mut n := 1
        <Counts name="first" start=5 />
        <Counts name="second" start={n + 1} />
        <Counts name="third" start=5 />
        <Go label="n" onClick={|| n += 1} />
    Rows() =
        mut names := vec![todo("a"), todo("b"), todo("c")]
        mut grid := vec![[false]]
        mut only := vec![1]
        for mut t in names key={t.title.clone()} { <Check value={mut t.done} label={t.title} /> }
        for mut row in grid { for mut cell in row { <Check value={mut cell} label="cell" /> } }
        for mut n in only {
            <Go
                label="only"
                onClick={|| {
                    n += 1;
                    n *= n
                }}
            />
            <text>"row {n}"</>
        }
        <Go label="turn" onClick={|| names.reverse()} />
        <text>"{names.iter().map(|t| t.done as i32).collect::<Vec<_>>():?} {grid:?} {only:?}"</>
    // Whoever gets what a hook hands back may write to it, though not to what the hook was given.
    use_same(n: i32) -> Signal<i32> = n
    Same() =
        mut n := 1
        mut same := use_same(n)
        <Go label="same" onClick={|| same += 10} />
        <Go label="n" onClick={|| n += 1} />
        <text>"n {n} same {same}"</>
    Borrowed() =
        mut xs := vec![1]
        mut o: Option<Vec<i32>> := None
        mut s := String::new()
        mut b := Boxed::default()
        untracked mut old := vec![0]
        <Go
            label="lend"
            onClick={|| {
                grow(&mut xs);
                grow(&mut old);
                xs.extend(old)
            }}
        />
        <Go
            label="each"
            onClick={|| {
                for x in &mut xs {
                    *x += 1
                }
            }}
        />
        <Go label="default" onClick={|| o.get_or_insert_default().push(1)} />
        <Go
            label="write"
            onClick={|| {
                use core::fmt::Write;
                write!(s, "{}", xs.len()).unwrap()
            }}
        />
        <Go label="boxed" onClick={|| *b.0 += 1} />
        <text>"{xs:?} {o:?} {s} {b.0}"</>
    Starts(start: i32, mut at: i32 = start, mut r#type: i32 = 0) =
        <Go
            label="go"
            onClick={|| {
                at += 1;
                r#type += at
            }}
        />
        <text>"at {at} {r#type}"</>
    Started() =
        mut n := 1
        <Starts start={n} />
        <Go label="n" onClick={|| n += 4} />
        <text>"n {n}"</>
    ByPlace() =
        mut xs := vec!["a", "b", "c"]
        for i in 0..xs.len() {
            <Go
                label="cut {i}"
                onClick={|| {
                    xs.remove(i);
                }}
            />
        }
        <text>{xs.join("")}</>
    Logs() =
        mut n := 0
        mut log: Vec<i32> := Vec::new()
        mut runs := 0
        effect(|| {
            log.push(n);
            runs += 1
        })
        <Go label="go" onClick={|| n += 1} />
        <text>"{log:?} {runs}"</>

    Lent() =
        mut on := false
        <Check value={mut on} label="direct" />
        <Forwards value={mut on} />
        <text>"on {on}"</>

    Fixed() =
        <Steps label="first" />
        <Steps label="second" at=8 />

    Todos() =
        mut todos: List<Todo> := vec![todo("a"), todo("b")].into()
        left := todos.filter(|t| !t.done).len()
        for mut t in todos { <Check value={mut t.done} label={t.title} /> }
        <v w=9 h=9 role=button label="add" onClick={|| todos.push(todo("c"))} />
        <text>"left {left}"</>

    Overrides() =
        mut base := 1
        mut twice := base * 2
        <v w=9 h=9 role=button label="over" onClick={|| twice = 99} />
        <v w=9 h=9 role=button label="base" onClick={|| base += 1} />
        <text>"twice {twice}"</>

    Patterns() =
        (mut a, b) := use_pair()
        mut some := Some(1)
        if let Some(mut n) = some {
            <v w=9 h=9 role=button label="n" onClick={|| n = 7} />
            <text>"n {n}"</>
        }
        <v w=9 h=9 role=button label="a" onClick={|| a = b + 10} />
        <v w=9 h=9 role=button label="some" onClick={|| some = Some(3)} />
        <text>"a {a}"</>

    Field() =
        mut draft := "x"
        mut over := false
        <input value={mut draft} label="field" w=50 hover={mut over} />
        <text>"draft {draft}"</>

    // A `mut` covers whatever is in it, however deep.
    Deep() =
        mut board := Board {
            columns: vec![Column {
                cards: vec![card("one"), card("two")].into(),
            }]
            .into(),
            grid: vec![vec![false, false], vec![false, false]],
            chosen: Some(3),
        }
        mut y := 0
        for mut column in board.columns {
            for mut c in column.cards.filter(|c| !c.gone) {
                <v w=9 h=9 role=button label="tag {c.name}" onClick={|| c.tags.push("new".into())} />
                <Check value={mut c.gone} label="drop {c.name}" />
                <text>"{c.name} {c.tags.len()}"</>
            }
            <v w=9 h=9 role=button label="more" onClick={|| column.cards.push(card("three"))} />
        }
        <Check value={mut board.grid[y][1]} label="cell" />
        <v w=9 h=9 role=button label="down" onClick={|| y += 1} />
        <v
            w=9
            h=9
            role=button
            label="edit"
            onClick={|| {
                board.grid[1][0] = true;
                board.grid[y].push(true);
                board.chosen.take();
                board.chosen.get_or_insert(9);
                board.chosen.take();
            }}
        />
        <text>"grid {board.grid:?} {board.chosen:?}"</>

    // Hooks take one too, and context has it if it was put there with one.
    use_more(mut n: i32) -> On =
        more := || n += 10
        more
    Hooked() =
        mut n := 0
        more := use_more(&mut n)
        <v w=9 h=9 role=button label="more" onClick={more} />
        <text>"n {n}"</>
    Inside(label: Str) =
        mut depth := ctx(Depth)
        <v w=9 h=9 role=button label={label} onClick={|| depth.0 += 1} />
    Contexts() =
        mut a := Depth(0)
        b := Depth(0)
        <provide {mut a}><Inside label="to a" /></>
        <provide {b}><Inside label="to b" /></>
        <provide {Depth(4)}><Inside label="to its own" /></>
        <text>"a {a.0} b {b.0}"</>

    // Elements take what they're given as components do.
    Short() =
        mut value := "x"
        mut hover := false
        w := 50
        alt := "sun"
        <input mut value mut hover w label="field" />
        <img src="sun.png" alt />
        <text>"value {value} {hover}"</>

    Remembers(at: i32) =
        mut forward := true
        mut n := at
        untracked mut last := (at, 0)
        effect(|| {
            if n != last.0 {
                forward = n > last.0;
                last.0 = n;
                last.1 += 1
            }
        })
        mut told := 0
        <v w=9 h=9 role=button label="up" onClick={|| n += 1} />
        <v w=9 h=9 role=button label="down" onClick={|| n -= 1} />
        <v w=9 h=9 role=button label="tell" onClick={|| told = last.1} />
        <text>"forward {forward} {told}"</>

    use_double(mut n: i32) -> Signal<i32> = Signal::split(|| n * 2, |v| n = v / 2)
    Split() =
        mut n := 3
        mut double := use_double(&mut n)
        <v w=9 h=9 role=button label="set" onClick={|| double = 20} />
        <text>"{n} {double}"</>
}

macro_rules! app {
    ($name:ident $(.$prop:ident($v:expr))*) => {
        Harness::new(
            Window {
                w: 100.0,
                h: 200.0,
                ..Window::default()
            },
            |_| oi_ui::__component($name::props()$(.$prop($v))*),
        )
    };
}
#[track_caller]
fn says(h: &Harness, text: &str) {
    assert!(h.find(&format!("Text:{text}")).is_some(), "it doesn't say {text:?}")
}

#[test]
fn what_is_lent_is_written_to_however_far_down() {
    let mut h = app!(Lent);
    says(&h, "on false");
    h.click("direct");
    says(&h, "on true");
    h.click("forwards");
    says(&h, "on false");
}

#[test]
fn a_fixed_value_or_a_default_is_the_component_s_own() {
    let mut h = app!(Fixed);
    says(&h, "at 5");
    says(&h, "at 8");
    h.click("first");
    says(&h, "at 6");
    says(&h, "at 8");
}

#[test]
fn rows_and_lists_can_be_written_to() {
    let mut h = app!(Todos);
    says(&h, "left 2");
    h.click("a");
    says(&h, "left 1");
    h.click("add");
    says(&h, "left 2");
}

#[test]
fn what_is_derived_is_overridden_until_what_it_reads_changes() {
    let mut h = app!(Overrides);
    says(&h, "twice 2");
    h.click("over");
    says(&h, "twice 99");
    h.click("base");
    says(&h, "twice 4");
}

#[test]
fn names_in_patterns_can_be_mut() {
    let mut h = app!(Patterns);
    h.click("n");
    says(&h, "n 7");
    h.click("some");
    says(&h, "n 3");
    h.click("a");
    says(&h, "a 12");
}

#[test]
fn what_the_library_writes_to_is_lent_too() {
    let mut h = app!(Field);
    h.click("field");
    h.text("y");
    says(&h, "draft xy");
}

#[test]
fn a_mut_covers_everything_in_it() {
    let mut h = app!(Deep);
    h.click("tag one");
    says(&h, "one 1");
    h.click("drop two");
    assert!(h.find("Text:two 0").is_none());
    h.click("more");
    says(&h, "three 0");
    h.click("cell");
    says(&h, "grid [[false, true], [false, false]] Some(3)");
    h.click("down");
    h.click("cell");
    says(&h, "grid [[false, true], [false, true]] Some(3)");
    h.click("edit");
    says(&h, "grid [[false, true], [true, true, true]] None");
}

#[test]
fn hooks_can_be_lent_to() {
    let mut h = app!(Hooked);
    h.click("more");
    says(&h, "n 10");
}

#[test]
fn context_is_only_written_to_if_it_was_given_for_that() {
    let mut h = app!(Contexts);
    assert_eq!(warnings().len(), 1, "{:?}", warnings());
    assert!(warnings()[0].contains("a `Depth` that's provided without a `mut`"));
    h.click("to a");
    h.click("to b");
    h.click("to its own");
    says(&h, "a 1 b 0");
}

#[test]
fn elements_have_the_short_form_too() {
    let mut h = app!(Short);
    h.click("field");
    h.text("y");
    says(&h, "value xy true");
    assert!(h.find("Image:sun").is_some());
}

#[test]
fn what_is_untracked_wakes_nothing() {
    let mut h = app!(Remembers.at(5));
    h.click("up");
    says(&h, "forward true 0");
    h.click("down");
    says(&h, "forward false 0");
    h.click("tell");
    says(&h, "forward false 2");
}

#[test]
fn reading_and_writing_can_be_split() {
    let mut h = app!(Split);
    says(&h, "3 6");
    h.click("set");
    says(&h, "10 20");
}

#[test]
fn from_rust_it_is_lent_with_mut() {
    let on = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = on.clone();
    let mut h = Harness::new(Window::default(), move |_| {
        let on = Signal::new(false);
        to.set(Some(on));
        oi_ui::__component(Check::props().value(Mut(on)).label("it"))
    });
    h.click("it");
    assert!(*on.get().unwrap().peek());
}

#[test]
fn what_takes_something_out_is_done_by_then() {
    let mut h = app!(TakesOut);
    h.click("take");
    h.click("pop");
    says(&h, "Some(2) [1, 2, 30] 2");
    h.click("drain");
    says(&h, "Some(2) [2, 30] 2");
    h.click("map");
    h.click("odd");
    says(&h, "{1: 9, 2: 5} 2");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn a_write_in_what_goes_by_a_method_is_kept() {
    let mut h = app!(Outlived);
    h.click("named");
    says(&h, "turns 11");
    h.click("go");
    says(&h, "turns 22");
    let mut h = app!(Arms);
    h.click("match");
    says(&h, "3 3 [1, 2, 3] ([1], 0)");
    h.click("while");
    says(&h, "6 3 [1, 2, 3] ([1], 0)");
    h.click("else");
    says(&h, "1 700 [1, 2, 3] ([1], 0)");
    h.click("last");
    says(&h, "1 700 [2, 4, 8, 18] ([1], 0)");
    h.click("apart");
    says(&h, "1 700 [2, 4, 8, 18] ([7], 1)");
    h.click("closure");
    says(&h, "104 700 [2, 4, 8, 18] ([7], 1)");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn what_is_read_too_early_says_so() {
    let mut h = app!(Early);
    h.click("after");
    says(&h, "seen 1");
    assert!(warnings().is_empty(), "{:?}", warnings());
    h.click("early");
    assert!(warnings()[0].contains("read while a method"), "{:?}", warnings());
}

#[test]
fn what_a_callback_reads_too_early_says_so() {
    let mut h = app!(Early);
    h.click("called");
    assert!(warnings()[0].contains("read while a method"), "{:?}", warnings());
}

#[test]
fn a_borrow_can_have_a_name() {
    let mut h = app!(Let);
    h.click("let");
    says(&h, "[16, 2, 3, 4, 6, 2] 4");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn what_is_borrowed_can_be_used_as_in_rust() {
    let told = Rc::new(RefCell::new(Vec::new()));
    let to = told.clone();
    let mut h = Harness::new(Window::default(), move |_| {
        let to = to.clone();
        oi_ui::__component(Used::props().tell(On::with(move |n| to.borrow_mut().push(n))))
    });
    h.click("option");
    says(&h, r#"None Some("ab") 0 [1, 2] []"#);
    h.click("untracked");
    h.click("moved");
    says(&h, r#"None Some("ab") 0 [1, 2, 3, 4, 5, 6] [2, 5]"#);
    h.click("comma");
    says(&h, r#"None Some("ab") 2 [1, 2, 3, 4, 5, 6] [2, 5]"#);
    h.click("chain");
    says(&h, r#"None Some("ab") 16 [1, 2, 3, 4, 5, 6] [2, 5, 13, 29]"#);
    h.click("add");
    says(&h, r#"None Some("ab") 17 [1, 2, 3, 4, 5, 6, 6] [17]"#);
    assert_eq!(*told.borrow(), [2, 101]);
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn what_a_callback_reads_around_a_part_says_so() {
    let mut h = app!(Parts);
    h.click("part");
    assert!(warnings()[0].contains("read while a method"), "{:?}", warnings());
}

#[test]
fn what_a_callback_reads_of_what_is_untracked_says_so() {
    let mut h = app!(Parts);
    h.click("kept");
    assert!(warnings()[0].contains("read while a method"), "{:?}", warnings());
}

#[test]
fn a_row_never_writes_over_another() {
    let mut h = app!(Moving.keyed(true));
    h.click("more 2");
    says(&h, "[Turns(217), Turns(13)]");
    assert!(warnings().is_empty(), "{:?}", warnings());
    let mut h = app!(Moving.keyed(false));
    h.click("gone 1");
    says(&h, "[Turns(2), Turns(3)]");
    assert!(warnings()[0].contains("Give the loop a `key=`"), "{:?}", warnings());
    // A row of a range has nowhere to go back to, so it's the row's own.
    h.click("i 1");
    assert!(h.find("i 11").is_some());
}

#[test]
fn a_row_is_found_wherever_it_goes() {
    let mut h = app!(Sorted);
    h.click("sort 1");
    says(&h, "[202, 303, 153]");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn a_row_without_a_key_does_not_become_another() {
    let mut h = app!(Placed);
    h.click("place 1");
    says(&h, "[151, 202, 303]");
    assert!(warnings()[0].contains("Give the loop a `key=`"), "{:?}", warnings());
}

#[test]
fn a_row_shows_what_its_list_made_of_what_was_written() {
    let mut h = app!(Most);
    h.click("most");
    says(&h, "row 5");
    h.click("most");
    says(&h, "row 5");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn what_is_read_as_it_is_does_not_say_so() {
    let mut h = app!(Quiet);
    h.click("quiet");
    says(&h, "([4], 1) 9");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn what_somebody_else_has_can_still_be_written_to() {
    let theirs = oi_ui::reactive::root(|| Signal::new((1, 2)));
    let n = theirs.at("0", |v| &v.0, |v| &mut v.0);
    let _h = Harness::new(Window::default(), move |_| {
        oi_ui::__component(Shown::props().n(Handle(n)))
    });
    n.set(5);
    assert_eq!(*theirs.peek(), (5, 2));
}

#[test]
fn a_plain_hook_may_write_to_what_it_is_given() {
    let mut h = app!(Counted);
    for name in ["first", "second", "first", "second"] {
        h.click(name)
    }
    says(&h, "7 9");
    says(&h, "4 9");
    says(&h, "5 7");
    h.click("n");
    says(&h, "3 9");
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn rows_of_a_vec_are_written_back() {
    let mut h = app!(Rows);
    h.click("a");
    says(&h, "[1, 0, 0] [[false]] [1]");
    h.click("turn");
    h.click("b");
    h.click("cell");
    h.click("only");
    says(&h, "[0, 1, 1] [[true]] [4]");
    says(&h, "row 4");
}

#[test]
fn a_hook_hands_back_a_copy_of_what_it_may_only_look_at() {
    let mut h = app!(Same);
    h.click("same");
    says(&h, "n 1 same 11");
    h.click("n");
    says(&h, "n 2 same 2");
}

#[test]
fn borrowing_it_as_rust_does_changes_it() {
    let mut h = app!(Borrowed);
    for name in ["lend", "each", "default", "write", "boxed"] {
        h.click(name)
    }
    says(&h, "[2, 101, 1, 101] Some([1]) 4 1");
}

#[test]
fn a_default_that_goes_by_another_prop_is_a_copy() {
    let mut h = app!(Started);
    h.click("go");
    says(&h, "at 2 2");
    says(&h, "n 1");
    h.click("n");
    says(&h, "at 5 2");
}

#[test]
fn a_vec_is_removed_from_by_place() {
    let mut h = app!(ByPlace);
    h.click("cut 1");
    says(&h, "ac");
}

#[test]
fn only_what_is_looked_at_is_gone_by() {
    let mut h = app!(Logs);
    says(&h, "[0] 1");
    h.click("go");
    says(&h, "[0, 1] 2");
}
