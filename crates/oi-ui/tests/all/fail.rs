//! What goes wrong stays within the nearest `failed`, and everything else goes on.
#![cfg(feature = "headless")]
use oi_ui::{element::Cursor, headless::Harness, prelude::*, reactive::root, stage::Event, task, window::Window};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn show(app: impl Fn() + 'static) -> Harness {
    Harness::again(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| app(),
    )
}
fn has<const N: usize>(h: &Harness, all: [&str; N]) -> [bool; N] {
    all.map(|s| h.find(s).is_some())
}

fn wheel(h: &mut Harness, x: f32, y: f32, dx: f32, dy: f32) {
    h.send(Event::Wheel { x, y, dx, dy });
}
/// So that nothing looks different for being pointed at.
fn away(h: &mut Harness) {
    h.send(Event::Leave);
    h.wait(600.0);
}

ui! {
    Oops(why: Str, retry: On) =
        <h>
            <text>"Oops, {why}"</>
            <v role=button label="Again" onClick={retry} w=20 h=10 />
        </>
    /// Counts by itself, to tell whether it was made anew.
    Count(label: Str) =
        mut n := 0
        <v role=button label="{label} {n}" onClick={|| n += 1} w=20 h=5 />
}

#[test]
fn an_index_too_far_only_takes_what_is_around_it() {
    ui! {
        Names(names: Vec<Str>, at: usize) =
            <v>
                <Count label="outside" />
                <v failed={|why, retry| <Oops why retry />}>
                    <Count label="inside" />
                    <text>"It's {names[at]}"</>
                </>
                <text>"end"</>
            </>
    }
    let at = root(|| Signal::new(0));
    let mut h = show(move || {
        let names = vec!["Ada".into(), "Grace".into()];
        oi_ui::element::component(Names::props().names(names).at(at))
    });
    h.click("outside 0");
    h.click("inside 0");
    h.wait(20.0);
    assert_eq!(has(&h, ["It's Ada", "outside 1", "inside 1"]), [true; 3]);
    at.set(5);
    h.wait(40.0);
    h.get(":Oops, index out of bounds: the len is 2 but the index is 5");
    assert_eq!(has(&h, ["outside 1", "end", "inside 1"]), [true, true, false]);
    h.click("outside 1");
    h.wait(20.0);
    h.get("outside 2");
    // It's no use as long as that hasn't changed.
    h.click("Again");
    h.wait(40.0);
    h.get(":Oops, index out of bounds: the len is 2 but the index is 5");
    // Once it has, it's right again by itself, and what was in there is new.
    at.set(1);
    h.wait(40.0);
    assert_eq!(
        has(&h, ["It's Grace", "inside 0", "outside 2", "Again"]),
        [true, true, true, false]
    );
}

/// Where something in there can fail, by number.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Where {
    Nowhere,
    Build,
    Element,
    Row,
    Arm,
    Key,
    Size,
    Colour,
    Declared,
    Effect,
    Later,
    Child,
    Hook,
}
const ALL: [Where; 12] = [
    Where::Build,
    Where::Element,
    Where::Row,
    Where::Arm,
    Where::Key,
    Where::Size,
    Where::Colour,
    Where::Declared,
    Where::Effect,
    Where::Later,
    Where::Child,
    Where::Hook,
];
fn trip(on: bool) -> usize {
    assert!(!on, "tripped");
    1
}
ui! {
    use_it(at: Where) -> Signal<usize> =
        n := trip(at == Where::Hook)
        n
    /// Fails as it's made, or not, whatever comes later.
    Made(on: bool, label: Str) =
        trip(oi_ui::reactive::untrack(|| on))
        <text>{label}</>
    Part(at: Where) =
        declared := trip(at == Where::Declared)
        hook := use_it(at)
        effect(|| {
            trip(at == Where::Effect);
        })
        effect(|| {
            if at == Where::Later {
                after(50, || {
                    trip(true);
                })
            }
        })
        trip(oi_ui::reactive::untrack(|| at) == Where::Build)
        <v w={trip(at == Where::Size) * 50} bg={oi_ui::Color::hex(0xff0000 * trip(at == Where::Colour) as u32)}>
            <text>"declared {declared} {hook}"</>
            <v><Made on={at == Where::Element} label="element" /></>
            for i in 0..3 { <Made on={i == 2 && at == Where::Row} label="row {i}" /> }
            if trip(at == Where::Key) == 1 { <text>"arm"</> }
            if at == Where::Arm { <Made on=true label="never" /> }
            <Child on={at == Where::Child} />
        </>
    Child(on: bool) =
        <v><v><text>"child {trip(on)}"</></></>
    Page(at: Where) =
        <v>
            <Count label="outside" />
            <v failed={|why, retry| <Oops why retry />}>
                <Count label="inside" />
                <Part at />
            </>
            <text>"end"</>
        </>
}

#[test]
fn it_does_not_matter_where_it_fails() {
    for w in ALL {
        eprintln!("{w:?}");
        let at = root(|| Signal::new(Where::Nowhere));
        let mut h = show(move || oi_ui::element::component(Page::props().at(at)));
        let clean = h.pixels();
        h.click("outside 0");
        h.click("inside 0");
        h.wait(20.0);
        at.set(w);
        h.wait(100.0);
        if matches!(w, Where::Build | Where::Element | Where::Row) {
            // These only go by it as they're made.
            assert_eq!(has(&h, ["outside 1", "inside 1", "end"]), [true; 3], "{w:?}");
        } else {
            assert_eq!(
                has(&h, ["outside 1", "Oops, tripped", "end", "inside 1", "element"]),
                [true, true, true, false, false],
                "{w:?}"
            );
        }
        // From the start as well.
        let at = root(|| Signal::new(w));
        let mut g = show(move || oi_ui::element::component(Page::props().at(at)));
        g.wait(100.0);
        assert_eq!(
            has(&g, ["outside 0", "Oops, tripped", "end", "element"]),
            [true, true, true, false],
            "{w:?} from the start"
        );
        at.set(Where::Nowhere);
        g.wait(40.0);
        if g.find("Again").is_some() {
            g.click("Again");
        }
        g.wait(600.0);
        away(&mut g);
        assert!(g.pixels() == clean, "{w:?} looks different afterwards");
        assert!(!g.stage.is_dirty(), "{w:?} never comes to rest");
    }
}

#[test]
fn a_callback_that_fails_leaves_what_it_belongs_to_as_it_was() {
    ui! {
        Shop(all: Vec<i32>) =
            mut list := all
            <v>
                <v failed={|why, retry| <Oops why retry />}>
                    <Count label="inside" />
                    <v
                        role=button
                        label="Buy"
                        w=20
                        h=5
                        onClick={|| {
                            list.push(9);
                            let _ = list[7];
                            list.push(10)
                        }}
                    />
                    <text>"{list.len()} in it"</>
                </>
                <text>"end"</>
            </>
    }
    let mut h = show(|| oi_ui::element::component(Shop::props().all(vec![1, 2])));
    h.click("inside 0");
    h.click("Buy");
    h.wait(40.0);
    assert_eq!(has(&h, ["Again", "end", "inside 1"]), [true, true, false]);
    h.click("Again");
    h.wait(40.0);
    assert_eq!(
        has(&h, ["Again", "end", "inside 1", "3 in it"]),
        [false, true, true, true]
    );
}

#[test]
fn what_is_changed_in_place_is_not_lost() {
    let all = root(|| Signal::new(vec![1, 2, 3]));
    ui! {
        Sum(mut all: Vec<i32>) =
            <v
                role=button
                label="Try"
                w=20
                h=5
                onClick={|| {
                    all.iter_mut().for_each(|i| {
                        *i += 1;
                        assert!(*i < 4, "enough")
                    })
                }}
            />
    }
    let mut h = show(move || oi_ui::element::component(Sum::props().all(Mut(all))));
    h.click("Try");
    h.wait(20.0);
    assert_eq!(*all.peek(), [2, 3, 4]);
    h.get("Something went wrong");
    h.click("Try again");
    h.wait(20.0);
    h.get("Try");
}

#[test]
fn what_says_that_it_failed_can_fail_too() {
    ui! {
        Both(on: bool) =
            <v failed={|why| <text>"outer, {why}"</>}>
                <text>"heading"</>
                <v failed={|why| <text>"inner, {why} {trip(true)}"</>}><text>"{trip(on)}"</></>
            </>
        /// What's about something that has a `failed` isn't inside of it.
        Own(on: bool) =
            <v failed={|why| <text>"outer, {why}"</>}>
                <v w={trip(on) * 50} failed={|why| <text>"inner, {why}"</>}>
                    <text>"in there"</>
                </>
            </>
    }
    let on = root(|| Signal::new(false));
    let mut h = show(move || oi_ui::element::component(Both::props().on(on)));
    h.get("heading");
    on.set(true);
    h.wait(60.0);
    assert_eq!(has(&h, ["outer, tripped", "heading"]), [true, false]);
    let on = root(|| Signal::new(false));
    let mut h = show(move || oi_ui::element::component(Own::props().on(on)));
    h.get("in there");
    on.set(true);
    h.wait(60.0);
    h.get("outer, tripped");
    on.set(false);
    h.wait(60.0);
    h.get("in there");
}

/// A press comes in when something just broke, and nothing has noticed yet.
#[test]
fn what_is_pressed_still_is_when_something_else_broke() {
    ui! {
        Next(at: i32) =
            <v>
                <Count label="count" />
                <v failed={|why, retry| <Oops why retry />}>
                    <v w=10 h=10 bg={oi_ui::Color::rgb(100 / at as u32)} leave={|t| Pose::new().fade(t)} />
                </>
            </>
    }
    let at = root(|| Signal::new(2));
    let mut h = show(move || oi_ui::element::component(Next::props().at(at)));
    // In the middle of it.
    let (x, y) = (10.0, 2.5);
    let press = |h: &mut Harness, on: bool| {
        let now = h.now;
        let e = if on {
            Event::Down {
                id: 1,
                x,
                y,
                touch: false,
                shift: false,
            }
        } else {
            Event::Up {
                id: 1,
                x,
                y,
                touch: false,
            }
        };
        h.stage.event(e, now)
    };
    at.set(0);
    press(&mut h, true);
    press(&mut h, false);
    h.wait(40.0);
    assert_eq!(has(&h, ["count 1", "Again"]), [true; 2]);
}

/// Hosts ask about things between frames, when there's nothing that lays out or draws.
#[test]
fn what_a_host_asks_about_can_break() {
    ui! {
        Asked(over: bool, at: usize) =
            <v>
                <Count label="count" />
                <v failed={|why, retry| <Oops why retry />}>
                    <v
                        role=button
                        label="here"
                        w=20
                        h=10
                        cursor={if [true, false][if over { at } else { 0 }] {
                            Cursor::Text
                        } else {
                            Cursor::Columns
                        }}
                    />
                </>
            </>
    }
    let (over, at) = root(|| (Signal::new(false), Signal::new(1)));
    let mut h = show(move || oi_ui::element::component(Asked::props().over(over).at(at)));
    h.click("count 0");
    h.hover("here");
    h.wait(20.0);
    assert_eq!(h.stage.cursor(), Cursor::Text);
    at.set(2);
    over.set(true);
    assert_eq!(h.stage.cursor(), Cursor::Default);
    h.wait(20.0);
    assert_eq!(has(&h, ["count 1", "Again", "here"]), [true, true, false]);
    at.set(1);
    h.click("Again");
    h.wait(20.0);
    assert_eq!(has(&h, ["count 1", "Again", "here"]), [true, false, true]);
}

/// Something broke with the focus in it, a host noticed, and input comes in before the next frame.
#[test]
fn input_that_comes_right_after_something_broke_is_for_the_rest() {
    ui! {
        Field(at: usize) =
            mut text := Str::from("some")
            <v>
                <Count label="count" />
                <v failed={|why, retry| <Oops why retry />}>
                    <input value={mut text} label="field" w=50 h=6 dx={[0.0, 1.0][at]} />
                </>
            </>
    }
    let inputs: [fn(f32) -> Event; 5] = [
        |_| Event::Key {
            key: "ArrowLeft".into(),
            shift: false,
            word: false,
        },
        |_| Event::Text("x".into()),
        |y| Event::Down {
            id: 1,
            x: 5.0,
            y,
            touch: false,
            shift: false,
        },
        |y| Event::Move {
            id: 1,
            x: 6.0,
            y,
            touch: false,
        },
        |y| Event::Up {
            id: 1,
            x: 5.0,
            y,
            touch: false,
        },
    ];
    for held in [false, true] {
        for (ask, input) in (0..3).flat_map(|a| inputs.iter().map(move |i| (a, i))) {
            let at = root(|| Signal::new(0));
            let mut h = show(move || oi_ui::element::component(Field::props().at(at)));
            h.click("count 0");
            h.click("field");
            let y = 9.0;
            if held {
                h.send(Event::Down {
                    id: 1,
                    x: 5.0,
                    y,
                    touch: false,
                    shift: false,
                })
            }
            at.set(5);
            match ask {
                0 => drop(oi_ui::debug::semantics(&h.stage)),
                1 => drop(h.stage.caret()),
                _ => assert!(h.stage.is_dirty()),
            }
            let now = h.now;
            h.stage.event(input(y), now);
            h.wait(20.0);
            assert_eq!(has(&h, ["count 1", "Again"]), [true; 2], "{ask} {held}");
        }
    }
}

/// What an app keeps outside of its UI isn't in any `failed`, so it's for whatever asks for it.
#[test]
fn what_is_kept_outside_of_an_app_breaks_what_asks_for_it() {
    ui! {
        Asks(half: i32, act: On) =
            <v>
                <Count label="count" />
                <v role=button label="act" w=10 h=10 onClick={act} />
                <v failed={|why, retry| <Oops why retry />}><text>"half {half}"</></>
            </>
    }
    let (n, half, seen, act) = root(|| {
        let (n, seen) = (Signal::new(1), Signal::new(0));
        effect(move || seen.set(*seen.peek() + 10 / *n.it()));
        let act = On::new(move || assert!(*n.peek() != 7, "act"));
        (n, Signal::derive(move || 10 / *n.it()), seen, act)
    });
    let mut h = show(move || oi_ui::element::component(Asks::props().half(half).act(act)));
    h.click("count 0");
    h.wait(20.0);
    assert_eq!((has(&h, ["count 1", "half 10"]), *seen.peek()), ([true; 2], 10));
    n.set(0);
    h.wait(40.0);
    assert_eq!((has(&h, ["count 1", "Again"]), *seen.peek()), ([true; 2], 10));
    n.set(5);
    h.wait(40.0);
    assert_eq!(
        (has(&h, ["count 1", "half 2", "Again"]), *seen.peek()),
        ([true, true, false], 12)
    );
    // A callback breaks nothing that shows, but whoever pressed it has to know.
    n.set(7);
    h.click("act");
    h.wait(40.0);
    assert_eq!(has(&h, ["Something went wrong", "count 1"]), [true, false]);
    h.click("Try again");
    h.wait(40.0);
    assert_eq!(has(&h, ["Something went wrong", "count 1"]), [false, true]);
}

ui! {
    Counted(tries: Rc<Cell<u32>>) =
        mut left := 0
        <v>
            <v role=button label="break" w=10 h=10 onClick={|| left = 2} />
            <v role=button label="mend" w=10 h=10 onClick={|| left = 0} />
            <v failed={|why, retry| <Oops why retry />}><Leaving left={mut left} tries /></>
        </>
    Leaving(mut left: usize, tries: Rc<Cell<u32>>) =
        on_cleanup(|| left += 1)
        <text>{count(&tries, ["fine", "fine too"], left)}</>
}
fn count(tries: &Cell<u32>, of: [&'static str; 2], at: usize) -> &'static str {
    tries.set(tries.get() + 1);
    of[at]
}
/// Throwing away what broke may change what it broke by.
#[test]
fn it_does_not_try_again_because_of_what_it_threw_away() {
    let tries = Rc::new(Cell::new(0));
    let mut h = {
        let tries = tries.clone();
        show(move || oi_ui::element::component(Counted::props().tries(tries.clone())))
    };
    h.click("break");
    h.wait(100.0);
    let tried = tries.get();
    h.wait(1000.0);
    assert_eq!(
        (tries.get(), h.stage.is_dirty(), has(&h, ["Again"])),
        (tried, false, [true])
    );
    h.click("mend");
    h.wait(100.0);
    assert_eq!(has(&h, ["fine", "Again"]), [true, false]);
}

ui! {
    /// What's thrown away changes what it breaks by, though not directly.
    Follows(tries: Rc<Cell<u32>>) =
        mut left := 0
        mut twice := 0
        mut up := false
        effect(|| twice = left * 2)
        <v>
            <v role=button label="break" w=10 h=10 onClick={|| up = !up} />
            <v failed={|why, retry| <Oops why retry />}><Follower left={mut left} twice up tries /></>
        </>
    Follower(mut left: usize, twice: usize, up: bool, tries: Rc<Cell<u32>>) =
        on_cleanup(|| left += 1)
        <text>{count(&tries, ["fine", "no"], if up { twice + 2 } else { 0 })}</>
    /// Each writes what the other breaks by.
    Rivals(tries: Rc<Cell<u32>>) =
        mut a := 0
        mut b := 0
        mut up := false
        <v>
            <v role=button label="break" w=10 h=10 onClick={|| up = !up} />
            <v failed={|why, retry| <Oops why retry />}><Rival mine={mut a} other={b} up tries={tries.clone()} /></>
            <v failed={|why, retry| <Oops why retry />}><Rival mine={mut b} other={a} up tries /></>
        </>
    Rival(mut mine: usize, other: usize, up: bool, tries: Rc<Cell<u32>>) =
        effect(|| mine += 1)
        <text>{count(&tries, ["fine", "no"], if up { other + 2 } else { 0 })}</>
    /// It's in a list for as long as it's there, and goes by how many are.
    Lists(tries: Rc<Cell<u32>>) =
        mut all := Vec::<u32>::new()
        mut many := 0
        mut up := false
        effect(|| many = all.len())
        <v>
            <v role=button label="break" w=10 h=10 onClick={|| up = !up} />
            <v failed={|why, retry| <Oops why retry />}><Listed all={mut all} many up tries /></>
        </>
    Listed(mut all: Vec<u32>, many: usize, up: bool, tries: Rc<Cell<u32>>) =
        effect(|| {
            all.push(1);
            on_cleanup(|| {
                all.pop();
            })
        })
        <text>{count(&tries, ["fine", "no"], if up { many + 2 } else { 0 })}</>
    /// It waits before it breaks, and that it has waited isn't news.
    Waits(tries: Rc<Cell<u32>>) =
        mut left := 0
        mut up := false
        <v>
            <v role=button label="break" w=10 h=10 onClick={|| up = !up} />
            <v failed={|why, retry| <Oops why retry />}><Waiter left={mut left} up tries /></>
        </>
    Waiter(mut left: usize, up: bool, tries: Rc<Cell<u32>>) =
        mut here := false
        on_cleanup(|| left += 1)
        after(5, || here = true)
        <text>{count(&tries, ["fine", "no"], if up && here { left + 2 } else { 0 })}</>
}
/// Nor does it for good when that takes a detour.
#[test]
fn it_comes_to_rest_whatever_trying_again_changes() {
    type App = fn(Rc<Cell<u32>>) -> Harness;
    let apps: [App; 4] = [
        |t| show(move || oi_ui::element::component(Follows::props().tries(t.clone()))),
        |t| show(move || oi_ui::element::component(Rivals::props().tries(t.clone()))),
        |t| show(move || oi_ui::element::component(Lists::props().tries(t.clone()))),
        |t| show(move || oi_ui::element::component(Waits::props().tries(t.clone()))),
    ];
    for (i, app) in apps.into_iter().enumerate() {
        let tries = Rc::new(Cell::new(0));
        let mut h = app(tries.clone());
        h.wait(100.0);
        tries.set(0);
        h.click("break");
        h.wait(1000.0);
        let tried = tries.get();
        assert!(tried < 50, "{i}: {tried}");
        h.wait(1000.0);
        assert_eq!(
            (tries.get(), h.stage.is_dirty(), has(&h, ["Again"])),
            (tried, false, [true]),
            "{i}"
        );
        // It still does once something else happens.
        h.click("break");
        h.wait(100.0);
        assert_eq!(has(&h, ["fine", "Again"]), [true, false], "{i}");
    }
}

/// A callback goes to what it's written in, even if it breaks by something from outside of the app.
#[test]
fn a_callback_goes_to_what_is_around_it() {
    ui! {
        Calls(n: i32) =
            <v>
                <Count label="count" />
                <v failed={|why, retry| <Oops why retry />}>
                    <v role=button label="now" w=20 h=10 onClick={|| assert!(n > 0)} />
                    <v role=button label="later" w=20 h=10 onClick={|| after(50, || assert!(n > 0))} />
                </>
            </>
    }
    for name in ["now", "later"] {
        let n = root(|| {
            let zero = Signal::new(0);
            Signal::derive(move || 10 / *zero.it())
        });
        let mut h = show(move || oi_ui::element::component(Calls::props().n(n)));
        h.click("count 0");
        h.click(name);
        h.wait(200.0);
        assert_eq!(has(&h, ["count 1", "Again", name]), [true, true, false]);
        h.click("Again");
        h.wait(20.0);
        assert_eq!(has(&h, ["count 1", "Again", name]), [true, false, true]);
    }
}

/// Work that breaks before it first waits is done again once what it broke by changes.
#[test]
fn work_that_broke_is_done_again_by_itself() {
    ui! {
        Works(n: i32) =
            tenth := 10 / n
            <v failed={|why, retry| <Oops why retry />}><Worked tenth /></>
        Worked(tenth: i32) =
            got := await async { tenth + 1 }
            <text>"got {got}"</>
    }
    let n = root(|| Signal::new(0));
    let mut h = show(move || oi_ui::element::component(Works::props().n(n)));
    h.wait(50.0);
    assert_eq!(has(&h, ["Again"]), [true]);
    n.set(5);
    h.wait(50.0);
    assert_eq!(has(&h, ["Again", "got 3"]), [false, true]);
}

#[test]
fn an_app_without_any_says_so_itself() {
    ui! {
        Bare(at: i32) =
            <v>
                <Count label="count" />
                <text>"{100 / at}"</>
            </>
    }
    let at = root(|| Signal::new(2));
    let mut h = show(move || oi_ui::element::component(Bare::props().at(at)));
    h.click("count 0");
    at.set(0);
    h.wait(40.0);
    assert_eq!(
        has(&h, ["Something went wrong", "Try again", "count 1"]),
        [true, true, false]
    );
    if let Ok(to) = std::env::var("SHOT") {
        h.shot(&to);
    }
    h.click("Try again");
    h.wait(40.0);
    h.get("Something went wrong");
    at.set(4);
    h.wait(40.0);
    assert_eq!(has(&h, ["25", "count 0", "Try again"]), [true, true, false]);
}

/// Answers requests.
fn say(h: &mut Harness, net: &mut Vec<task::Want>, from: &str, with: Option<&str>) {
    net.extend(task::wanted());
    let i = net.iter().position(|w| *w.from == *from);
    let i = i.unwrap_or_else(|| panic!("nobody asked for {from}"));
    net.remove(i).answer(with.map(|w| w.into()));
    h.wait(40.0);
}

#[test]
fn what_does_not_load_says_so_and_can_be_tried_again() {
    ui! {
        Bio(id: i32) =
            bio := await fetch_text("bio/{id}")?
            more := await fetch_text("more/{bio}")?
            <text>"{bio} {more}"</>
        Friend(id: i32) =
            <v fallback={<text>"One moment"</>}>
                <text>"Friend {id}"</>
                <Bio id />
                <text>"end"</>
            </>
    }
    let id = root(|| Signal::new(1));
    let mut h = show(move || oi_ui::element::component(Friend::props().id(id)));
    h.slow = true;
    id.set(2);
    h.wait(40.0);
    let mut net = Vec::new();
    h.get("One moment");
    say(&mut h, &mut net, "bio/2", None);
    assert_eq!(
        has(&h, ["This didn’t load", "Friend 2", "end", "One moment"]),
        [true, true, true, false]
    );
    h.click("Try again");
    h.wait(40.0);
    h.get("One moment");
    say(&mut h, &mut net, "bio/2", Some("Ada"));
    h.get("One moment");
    say(&mut h, &mut net, "more/Ada", Some("Lovelace"));
    assert_eq!(has(&h, ["Ada Lovelace", "This didn’t load"]), [true, false]);
    // Another one is another chance.
    id.set(3);
    h.wait(40.0);
    say(&mut h, &mut net, "bio/3", None);
    h.get("This didn’t load");
    id.set(4);
    h.wait(40.0);
    assert_eq!(has(&h, ["This didn’t load", "One moment"]), [false, true]);
}

#[test]
fn work_that_panics_failed() {
    ui! {
        Work(on: bool) =
            <v failed={|why, retry| <Oops why retry />}><Job on /></>
        Job(on: bool) =
            done := await async { trip(on) }
            <text>"done {done}"</>
    }
    let on = root(|| Signal::new(true));
    let mut h = show(move || oi_ui::element::component(Work::props().on(on)));
    h.get("Oops, tripped");
    on.set(false);
    h.wait(40.0);
    h.get("done 1");
}

/// `?` in place of `unwrap`: it's what isn't there that's missing, and not the app.
#[test]
fn a_question_mark_goes_to_the_nearest_failed() {
    fn find(all: &[i32], i: usize) -> Result<i32, String> {
        all.get(i).copied().ok_or_else(|| format!("there's no {i}"))
    }
    ui! {
        One(all: Vec<i32>, i: usize, got: Rc<Cell<i32>>) =
            one := find(&all, i)?
            <text>"declared {one}"</>
            <text>{all.get(i)?}</>
            // Closures inside of something have their own.
            <text>"none {all.iter().filter_map(|a| Some(a.checked_div(0)? + 1)).count()}"</>
            <v role=button label="Get" w=20 h=5 onClick={|| got.set(find(&all, i + 1)?)} />
        Look(all: Vec<i32>, i: usize, got: Rc<Cell<i32>>) =
            <v>
                <v failed={|why, retry| <Oops why retry />}><One all i got /></>
                <text>"end"</>
            </>
    }
    let (i, got) = (root(|| Signal::new(0)), Rc::new(Cell::new(0)));
    let mut h = show({
        let got = got.clone();
        move || oi_ui::element::component(Look::props().all(vec![7, 8]).i(i).got(got.clone()))
    });
    assert_eq!(has(&h, ["declared 7", "7", "none 0"]), [true; 3]);
    h.click("Get");
    h.wait(20.0);
    assert_eq!(got.get(), 8);
    i.set(1);
    h.wait(20.0);
    h.click("Get");
    h.wait(20.0);
    assert_eq!(has(&h, ["Oops, there's no 2", "end"]), [true; 2]);
    h.click("Again");
    h.wait(20.0);
    h.get("declared 8");
    i.set(2);
    h.wait(40.0);
    assert_eq!(has(&h, ["Oops, there's no 2", "end"]), [true; 2]);
    i.set(0);
    h.wait(40.0);
    h.get("declared 7");
}

#[test]
fn every_broken_row_is_only_itself() {
    ui! {
        Rows(bad: usize) =
            <v scroll h=fill>
                for i in 0..200 {
                    <v h=10 failed={|| <text>"bad {i}"</>}>
                        <Row i bad />
                    </>
                }
            </>
        Row(i: usize, bad: usize) =
            <text>"row {i} {trip(i % bad == 0)}"</>
    }
    let bad = root(|| Signal::new(1000usize));
    let mut h = show(move || oi_ui::element::component(Rows::props().bad(bad)));
    bad.set(2);
    h.wait(60.0);
    assert_eq!(has(&h, ["bad 0", "row 1 1", "bad 2", "row 3 1", "bad 8"]), [true; 5]);
    wheel(&mut h, 50.0, 50.0, 0.0, 500.0);
    h.wait(200.0);
    assert_eq!(has(&h, ["bad 52", "row 53 1"]), [true; 2]);
}

// Whatever is going on when an app's own code fails, it's all there afterwards. Every place it's called from is made to fail once.
thread_local!(static CALLS: Cell<(u32, u32)> = const { Cell::new((0, u32::MAX)) });
fn may_fail<T>(v: T) -> T {
    if oi_ui::stage::is_checking() {
        return v;
    }
    let (n, at) = CALLS.get();
    CALLS.set((n + 1, at));
    assert!(n != at, "call {n}");
    v
}
ui! {
    Busy(open: bool, list: Vec<i32>, log: Rc<RefCell<Vec<i32>>>) =
        total := may_fail(list.iter().sum::<i32>())
        mut seen := 0
        effect(|| seen = may_fail(total))
        effect(|| {
            log.borrow_mut().push(may_fail(1));
            on_cleanup(|| {
                may_fail(log.borrow_mut().pop());
            })
        })
        <v scroll h=60 keep>
            <text ink={may_fail(oi_ui::Color::hex(0x336699))}>"total {total} {seen}"</>
            if may_fail(open) { <Open list /> } else { <text>{may_fail("closed")}</> }
            for i in list key=i h={may_fail(8)} {
                <v bg={may_fail(oi_ui::Color::hex(0xeeeeee))}><text>"item {may_fail(i)}"</></>
            }
        </>
    Open(list: Vec<i32>) =
        big := ease(may_fail(list.len()) as f32, over(200, |x| x))
        <v h={big * 2.0} fallback={<text>"wait"</>}>
            <text>"open {may_fail(list.len())}"</>
            <Late />
        </>
    Late() =
        got := await async { may_fail(5) }
        <text>"late {may_fail(got)}"</>
    Whole(many: bool, mut open: bool, mut list: Vec<i32>, log: Rc<RefCell<Vec<i32>>>) =
        <v>
            <h>
                <v role=button label="toggle" w=20 h=5 onClick={|| open = !open} />
                <v role=button label="add" w=20 h=5 onClick={|| list.push(list.len() as i32 + 1)} />
            </>
            <v h=70 failed={|why, retry| <Oops why retry />}>
                if many { <Many open list log /> } else { <Busy open list log /> }
            </>
            <text>"end"</>
        </>
}
ui! {
    /// Rows that deal with it by themselves, many more than show, and something over all of it that comes and goes.
    Many(open: bool, list: Vec<i32>, log: Rc<RefCell<Vec<i32>>>) =
        mut typed := "abc"
        far := may_fail(list.len()) * 100
        <input value={mut typed} label="typed" h=8 w={may_fail(30)} />
        <v scroll h=50>
            for i in 0..far key=i {
                <v h=10 failed={|why, retry| <Oops why retry />}>
                    <h gap={may_fail(1)} bg={may_fail(oi_ui::Color::hex(0xeeffee))}>
                        <text>"row {may_fail(i)}"</>
                        if i % 3 == may_fail(0) { <Noted i log /> }
                    </>
                </>
            }
        </>
        if may_fail(open) {
            <layer align=center justify=end inert>
                <v
                    enter={|t| Pose::new().fade(may_fail(t))}
                    leave={|t| Pose::new().fade(may_fail(t))}
                    w={may_fail(30)}
                    h=20
                    r={may_fail(2)}
                    bg={may_fail(oi_ui::Color::hex(0xffeeaa))}
                >
                    <text>"over {may_fail(typed.len())}"</>
                </>
            </>
        }
    Noted(i: usize, log: Rc<RefCell<Vec<i32>>>) =
        effect(|| {
            log.borrow_mut().push(may_fail(i as i32));
            on_cleanup(|| {
                let at = log.borrow().iter().position(|n| *n == i as i32);
                log.borrow_mut().remove(at.expect("it went in once"));
            })
        })
        <text>{may_fail("noted")}</>
}
fn play(many: bool, fail_at: u32) -> (u32, Vec<u8>, Vec<i32>) {
    CALLS.set((0, fail_at));
    let (open, list) = root(|| (Signal::new(false), Signal::new(vec![1, 2, 3])));
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut h = show({
        let log = log.clone();
        move || {
            oi_ui::element::component(
                Whole::props()
                    .many(many)
                    .open(Mut(open))
                    .list(Mut(list))
                    .log(log.clone()),
            )
        }
    });
    let retry = |h: &mut Harness| {
        h.get("end");
        if h.find("Again").is_some() {
            h.click("Again");
            h.wait(20.0);
            assert!(
                h.find("Again").is_none(),
                "it only fails once: {}",
                oi_ui::debug::semantics(&h.stage)
            );
        }
    };
    retry(&mut h);
    for what in ["toggle", "add", "toggle", "toggle"] {
        h.click(what);
        h.wait(37.0);
        retry(&mut h);
    }
    wheel(&mut h, 50.0, 40.0, 0.0, 10.0);
    h.wait(100.0);
    wheel(&mut h, 50.0, 40.0, 0.0, -50.0);
    h.wait(700.0);
    retry(&mut h);
    // To press that, it may have been scrolled to.
    wheel(&mut h, 50.0, 40.0, 0.0, -50.0);
    h.wait(700.0);
    away(&mut h);
    assert!(!h.stage.is_dirty(), "never comes to rest");
    let pixels = h.pixels().2;
    let mut logged = log.borrow().clone();
    logged.sort();
    // How many rows are there past the last that shows goes by how it was scrolled before.
    logged.retain(|row| *row < 5);
    (CALLS.get().0, pixels, logged)
}
#[test]
fn wherever_it_fails_it_ends_up_as_if_it_had_not() {
    wherever(false)
}
#[test]
fn wherever_a_long_list_fails_it_ends_up_as_if_it_had_not() {
    wherever(true)
}
fn wherever(many: bool) {
    let (calls, clean, logged) = play(many, u32::MAX);
    let logged = &logged;
    assert!(calls > 80, "{calls}");
    let mut wrong: Vec<_> = std::thread::scope(|s| {
        let clean = &clean;
        let some = |from| {
            // Each in a thread of its own, so that one that goes wrong leaves nothing behind for the next.
            let check = move |at| match std::thread::spawn(move || play(many, at)).join() {
                Ok((_, pixels, l)) if pixels == *clean && l == *logged => None,
                Ok((_, pixels, l)) => Some((
                    at,
                    format!("same picture {}, logged {l:?} not {logged:?}", pixels == *clean),
                )),
                Err(_) => Some((at, "it didn't stay there".into())),
            };
            s.spawn(move || (from..calls).step_by(4).filter_map(check).collect::<Vec<_>>())
        };
        let all: Vec<_> = (0..4).map(some).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    wrong.sort();
    assert!(wrong.is_empty(), "{} of {calls}: {wrong:#?}", wrong.len());
}

/// `AT=24` (and `MANY=1` for the long list) plays the one above with just that call failing.
#[test]
fn one_of_those() {
    let Ok(at) = std::env::var("AT") else { return };
    let many = std::env::var("MANY").is_ok();
    let (_, clean, logged) = play(many, u32::MAX);
    let (_, pixels, l) = play(many, at.parse().unwrap());
    assert!(pixels == clean, "looks different");
    assert_eq!(l, logged);
}
