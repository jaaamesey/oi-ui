//! Work that's done on the side, in a thread of its own here.
#![cfg(feature = "headless")]
use oi_ui::{font, headless::Harness, prelude::*, window::Window};

fn show(app: impl FnOnce() + 'static) -> Harness {
    Harness::slow(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        font::ENGLISH,
        |_| app(),
    )
}
fn longest((words, than): (List<Str>, usize)) -> Option<Str> {
    words
        .snapshot()
        .into_iter()
        .filter(|w| w.len() > than)
        .max_by_key(|w| w.len())
}

#[derive(Clone, PartialEq)]
struct Titled {
    title: Str,
}

ui! {
    /// With an anonymous function: what it mentions goes along, also in a text.
    Found(notes: Vec<Str>, query: Str, n: i32) =
        found := await background(|| {
            let hits: Vec<&str> = notes.iter().map(|n| &**n).filter(|n| n.contains(&*query)).collect();
            (Str::from(hits.join(" ")), "{n} {query}")
        })
        <text>"{found.0} {found.1}"</>

    /// A field or a method called like something else isn't that, which couldn't go there.
    Alike(titles: Vec<Str>, title: Ui, count: std::rc::Rc<std::cell::Cell<i32>>) =
        all := await background(|| {
            let rows: Vec<Titled> = titles.iter().map(|t| Titled { title: t.clone() }).collect();
            let many = rows.iter().filter(|r| !r.title.is_empty()).count();
            "{many} {rows[0].title}"
        })
        <h>
            {title}
            <text>"{all} {count.get()}"</>
        </>

    Named(words: List<Str>, than: usize) =
        word := await background(longest, (words, than)).alone()
        <text>{word.unwrap_or_default()}</>

    Breaks(at: usize) =
        third := await background(|| vec![1, 2, 3][at])
        <text>"got {third}"</>
    Guarded(at: usize) =
        <v failed={|why, _| <text>"Broken by {why}"</>}><Breaks at /></>

    Later(n: i32) =
        twice := await background(|| n * 2)
        <text opacity={if loading(twice) { 0.5 } else { 1.0 }}>"twice {twice}"</>
    Kept(n: i32) = <v keepOld><Later n /></>
}

fn notes() -> Vec<Str> {
    ["buy milk", "sell milk", "buy bread"].map(Str::from).into()
}

#[test]
fn it_is_given_what_it_mentions_and_done_again_when_that_changes() {
    let (notes, query) = (Signal::new(notes()), Signal::new(Str::from("milk")));
    let mut h = show(move || oi_ui::element::component(Found::props().notes(notes).query(query).n(3)));
    assert!(
        h.find("buy milk sell milk 3 milk").is_none(),
        "there's no waiting for it"
    );
    h.arrive();
    h.get("buy milk sell milk 3 milk");
    query.set("bread".into());
    h.wait(20.0);
    h.get("buy bread 3 bread");
}

#[test]
fn only_what_it_mentions_goes_along() {
    let count = Signal::new(std::rc::Rc::new(std::cell::Cell::new(7)));
    let title = oi_ui::element::Ui::new(|| ());
    let mut h = show(move || oi_ui::element::component(Alike::props().titles(notes()).title(title).count(count)));
    h.arrive();
    h.get("3 buy milk 7");
}

#[test]
fn a_function_with_a_name_is_told_what_with() {
    let words = List::from(["a", "abc", "ab"].map(Str::from));
    let mut h = show(move || oi_ui::element::component(Named::props().words(words).than(1)));
    h.arrive();
    h.get("abc");
    words.clone().push("abcd".into());
    h.wait(20.0);
    h.get("abcd");
}

#[test]
fn one_that_panics_is_for_the_nearest_failed() {
    let at = Signal::new(3);
    let mut h = show(move || oi_ui::element::component(Guarded::props().at(at)));
    h.arrive();
    h.get("Broken by index out of bounds");
    at.set(2);
    h.wait(20.0);
    h.get("got 3");
}

#[test]
fn the_old_one_can_stay_meanwhile() {
    let n = Signal::new(1);
    let mut h = show(move || oi_ui::element::component(Kept::props().n(n)));
    h.arrive();
    h.get("twice 2");
    n.set(2);
    h.wait(700.0);
    h.get("twice 4");
}

#[test]
fn types_come_back_as_they_were() {
    fn back<T: Sent + Clone + PartialEq + std::fmt::Debug>(it: T) {
        let mut all = Vec::new();
        it.put(&mut all);
        let mut from = &all[..];
        assert_eq!(T::get(&mut from), Some(it));
        assert!(from.is_empty());
        // Less than there should be is nothing, rather than something else or a panic.
        for end in 0..all.len() {
            assert_eq!(T::get(&mut &all[..end]), None)
        }
    }
    #[derive(Sent, Clone, PartialEq, Debug)]
    enum Shape<T> {
        Dot,
        Line(T, f64),
        Box { w: T, name: String },
    }
    #[derive(Sent, Clone, PartialEq, Debug)]
    struct Pair(i128, char);
    #[derive(Sent, Clone, PartialEq, Debug)]
    struct Nothing;
    #[derive(Sent, Clone, PartialEq, Debug)]
    enum Never {}
    back(None::<Never>);
    back(vec![
        Shape::Dot,
        Shape::Line(Some(1u8), -0.5),
        Shape::Box {
            w: None,
            name: "ß".into(),
        },
    ]);
    back((Pair(-7, '🙂'), Nothing, [true, false], Color::hex(0x11223344)));
    back(std::collections::BTreeMap::from([
        (1, Ok::<_, Str>(2u64)),
        (2, Err("no".into())),
    ]));
    back(Box::new(std::rc::Rc::new(f32::MAX)));
}
