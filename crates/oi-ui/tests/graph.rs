//! The reactive core, without any interface.
use oi_ui::{List, Signal, reactive::*};
use std::{cell::Cell, rc::Rc};

#[test]
fn derived_values_are_lazy_memoized_and_writable() {
    root(|| {
        let (count, runs) = (Signal::new(1), Rc::new(Cell::new(0)));
        let r = runs.clone();
        let double = Signal::derive(move || {
            r.set(r.get() + 1);
            count.get() * 2
        });
        assert_eq!(runs.get(), 0, "nothing runs until it's read");
        assert_eq!((double.get(), double.get(), runs.get()), (2, 2, 1));
        double.set(99);
        assert_eq!(double.get(), 99, "a derived value can be overridden");
        count.set(5);
        assert_eq!(double.get(), 10, "until something it depends on changes");
    });
}

#[test]
fn a_diamond_evaluates_each_node_once_and_unchanged_results_stop_there() {
    root(|| {
        let a = Signal::new(1);
        let (b, c) = (
            Signal::derive(move || a.get() % 2),
            Signal::derive(move || a.get() / 10),
        );
        let runs = Rc::new(Cell::new(0));
        let r = runs.clone();
        let d = Signal::derive(move || {
            r.set(r.get() + 1);
            b.get() + c.get()
        });
        d.get();
        a.set(3);
        assert_eq!((d.get(), runs.get()), (1, 1), "neither input changed, so d didn't run");
        a.set(12);
        assert_eq!((d.get(), runs.get()), (1, 2));
    });
}

#[test]
fn fields_wake_only_their_own_readers() {
    #[derive(Clone, PartialEq)]
    struct User {
        name: String,
        age: u32,
    }
    root(|| {
        let u = Signal::new(User {
            name: "Ada".into(),
            age: 36,
        });
        let runs = Rc::new(Cell::new(0));
        let r = runs.clone();
        let name = u.at("name", |u| &u.name, |u| &mut u.name);
        let shout = Signal::derive(move || {
            r.set(r.get() + 1);
            name.get().to_uppercase()
        });
        shout.get();
        u.at("age", |u| &u.age, |u| &mut u.age).set(37);
        assert_eq!((shout.get().as_str(), runs.get()), ("ADA", 1));
        name.set("Grace".into());
        assert_eq!(
            (shout.get().as_str(), u.get().name.as_str(), u.get().age),
            ("GRACE", "Grace", 37)
        );
    });
}

#[test]
fn editing_an_item_leaves_the_list_alone() {
    root(|| {
        let mut list = List::from([1, 2, 3]);
        let runs = Rc::new(Cell::new(0));
        let r = runs.clone();
        let len = Signal::derive(move || {
            r.set(r.get() + 1);
            list.len()
        });
        let odd = Signal::derive(move || list.filter(|v| v % 2 == 1));
        assert_eq!((len.get(), odd.get().snapshot()), (3, vec![1, 3]));
        list.signals()[0].set(4);
        assert_eq!((len.get(), runs.get(), odd.get().snapshot()), (3, 1, vec![3]));
        odd.get().signals()[0].set(9);
        assert_eq!(list.snapshot(), [4, 2, 9], "a filtered list holds the same items");
        list.retain(|v| *v != 2);
        assert_eq!((len.get(), list.snapshot()), (2, vec![4, 9]));
    });
}

#[test]
fn disposing_a_scope_ends_its_effects_and_frees_its_signals() {
    let (scope, a, runs) = (Scope::new(), root(|| Signal::new(0)), Rc::new(Cell::new(0)));
    let (r, cleaned) = (runs.clone(), Rc::new(Cell::new(false)));
    let c = cleaned.clone();
    scope.run(|| {
        effect(move || {
            a.get();
            r.set(r.get() + 1)
        });
        on_cleanup(move || c.set(true))
    });
    a.set(1);
    batch(|| {
        a.set(2);
        a.set(3)
    });
    assert_eq!(runs.get(), 3, "one run at first, one per write or batch");
    scope.dispose();
    a.set(4);
    assert_eq!((runs.get(), cleaned.get()), (3, true));
}

#[test]
#[should_panic(expected = "after the component that owns it was removed")]
fn reading_a_disposed_signal_says_so() {
    let scope = Scope::new();
    let s = scope.run(|| Signal::new(1));
    scope.dispose();
    s.get();
}

#[test]
fn an_effect_that_writes_what_it_read_runs_until_it_settles() {
    root(|| {
        let c = Signal::new(0);
        effect(move || {
            if c.get() < 5 {
                c.set(c.get() + 1)
            }
        });
        assert_eq!(c.get(), 5);
    });
}

#[test]
fn writing_the_same_value_is_not_a_change() {
    root(|| {
        let (a, runs) = (Signal::new(1), Rc::new(Cell::new(0)));
        let double = Signal::derive(move || a.get() * 2);
        let r = runs.clone();
        effect(move || {
            a.get();
            r.set(r.get() + 1)
        });
        double.set(99);
        a.set(1);
        assert_eq!(
            (runs.get(), double.get()),
            (1, 99),
            "an override lasts until a dependency changes"
        );
        a.set(2);
        assert_eq!((runs.get(), double.get()), (2, 4));
    });
}
