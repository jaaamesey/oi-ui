//! Functions that are declared in `ui!`, next to what they use.
#![cfg(feature = "headless")]
use oi_ui::{headless::Harness, prelude::*, window::Window};

ui! {
    Values() =
        mut each := 3
        mut name := "tea"
        price := |cups: i32| cups * each
        line := |cups: i32, of: Str| "{cups} {of} is {price(cups)}"
        total := price(1) + price(2)
        cheap := || each < 4
        dearer := |by: i32| {
            each += by;
            if !cheap() {
                name = "good tea"
            }
        }
        <v>
            <text>"one {price(1)}"</>
            <text>{line(4, "cups of {name}")}</>
            <text>"both {total}"</>
            if cheap() { <text>"cheap"</> }
            <v role=button label="dearer" w=10 h=10 onClick={|| dearer(1)} />
            <Table rows=2 cell={|x, y| "{x * each},{y}"} head={|x| "col {x}"} />
            <Table rows=1 cell={|x, _| line(x, name)} />
        </>

    /// It's handed functions, and asks them for what goes where.
    Table(rows: i32, cell: Fn(i32, i32) -> Str, head: Fn(i32) -> Str = |x| "{x}") =
        <v>
            for x in 0..2 { <text>{head(x)}</> }
            for y in 0..rows { <text>"{cell(1, y)}."</> }
        </>
}

#[test]
fn a_function_that_gives_something_back() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Values::props()));
    h.wait(20.0);
    for t in [
        "one 3",
        "4 cups of tea is 12",
        "both 9",
        "cheap",
        "3,1.",
        "col 1",
        "1 tea is 3.",
    ] {
        h.get(t);
    }
    h.click("dearer");
    h.wait(20.0);
    for t in [
        "one 4",
        "4 cups of good tea is 16",
        "both 12",
        "4,1.",
        "1 good tea is 4.",
    ] {
        h.get(t);
    }
}

/// How often each of these was asked, so that it shows when that's too often.
#[derive(Default)]
struct Asked(std::cell::Cell<i32>);
thread_local!(static ASKED: Asked = Asked::default());
fn asked<T>(v: T) -> T {
    ASKED.with(|a| a.0.set(a.0.get() + 1));
    v
}

ui! {
    Asks() =
        mut a := 1
        mut b := 1
        mut on := true
        double := || asked(a * 2)
        either := |first: bool| if first { double() } else { b }
        got := either(on)
        save := || b += 10
        both := || {
            save();
            save()
        }
        <v>
            <text>"got {got}"</>
            <v role=button label="a" w=10 h=10 onClick={|| a += 1} />
            <v role=button label="b" w=10 h=10 onClick={both} />
            <v role=button label="other" w=10 h=10 onClick={|| on = !on} />
        </>
}

/// It goes by what a function reads this time, through any that that asks, and by nothing else.
#[test]
fn what_asks_goes_by_what_a_function_reads() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Asks::props()));
    let mut press = |what: &str, shows: &str, times: i32| {
        let before = ASKED.with(|a| a.0.get());
        if !what.is_empty() {
            h.click(what)
        }
        h.wait(20.0);
        h.get(shows);
        assert_eq!(ASKED.with(|a| a.0.get()) - before, times, "asked after {what:?}");
    };
    press("a", "got 4", 1);
    press("b", "got 4", 0);
    press("other", "got 21", 0);
    press("a", "got 21", 0);
    press("other", "got 6", 1);
}

ui! {
    Breaks() =
        names: Vec<Str> := vec!["one".into(), "two".into()]
        mut at: usize := 0
        name := |i: usize| if i < 9 { names[i] } else { "far off" }
        picked := if at < 1 { names[0] } else { names[1] }
        parsed := |s: Str| s.parse::<i32>()?
        <v>
            <v role=button label="next" w=10 h=10 onClick={|| at += 1} />
            <v failed={|why| <text>"no name, {why}"</>}><text>"name {name(at)}"</></>
            <text>{picked}</>
            <v failed={|why| <text>"no number, {why}"</>}><text>"number {parsed(name(0))}"</></>
        </>
}

/// A function that breaks does so for whoever asked, in the nearest `failed` around that, and works again once it can.
#[test]
fn a_function_fails_where_its_asked() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Breaks::props()));
    h.wait(20.0);
    h.get("name one");
    h.get("no number, ");
    h.click("next");
    h.wait(20.0);
    h.get("name two");
    h.click("next");
    h.wait(20.0);
    h.get("no name, ");
}

ui! {
    /// What's in a signal can be anything, so types say nothing about signals.
    enum Order {
        Cooking { minutes: u32 },
        Ready,
        Eaten { stars: usize },
    }

    Status(mut order: Order) =
        match order {
            Order::Cooking { minutes } => <text>"{minutes} min left"</>,
            Order::Ready => <v role=button label="Eat it" w=10 h=10 onClick={|| order = Order::Eaten { stars: 5 }} />,
            Order::Eaten { stars } => <text>"{stars} out of 5"</>,
        }

    #[derive(Default, Clone)]
    pub struct Table1 {
        number: i32,
        orders: Vec<Order>,
    }
    struct Seats(i32);

    Kitchen() =
        mut table := Table1 {
            orders: vec![Order::Cooking { minutes: 3 }],
            number: 7,
        }
        mut seats := Seats(2)
        <v>
            <text>"table {table.number} for {seats.0}"</>
            for mut o in table.orders { <Status order={mut o} /> }
            <v role=button label="cook" w=10 h=10 onClick={|| table.orders[0] = Order::Ready} />
            <v role=button label="more" w=10 h=10 onClick={|| seats.0 += 1} />
        </>
}

#[test]
fn types_in_ui_need_no_derives() {
    let mut h = Harness::new(Window::default(), |_| oi_ui::element::component(Kitchen::props()));
    h.wait(20.0);
    h.get("table 7 for 2");
    h.get("3 min left");
    for (press, shows) in [("cook", "Eat it"), ("Eat it", "5 out of 5"), ("more", "table 7 for 3")] {
        h.click(press);
        h.wait(20.0);
        h.get(shows);
    }
}
