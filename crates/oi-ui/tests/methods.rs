//! Methods called on signals inside `ui!`, whatever they do with what they're called on.
#![cfg(feature = "headless")]
extern crate alloc;
use oi_ui::{headless::Harness, prelude::*, reactive::warnings};

#[derive(Clone, PartialEq)]
struct Word(Str);
impl Word {
    fn len(&self) -> usize {
        self.0.len()
    }
}

ui! {
    Calls(name: Option<Str>, tried: Result<Str, u32>, size: f32, word: Word) =
        copy := word.clone()
        <v>
            <text>{name.unwrap_or_default()}</>
            <text>{name.map(|n| n.to_uppercase()).unwrap_or_else(|| "none".into())}</>
            <text>{name.is_some_and(|n| n.len() == 3)}</>
            <text>"{tried.ok().unwrap_or_default()} {tried.is_ok()}"</>
            // `Rc` has these too, and mustn't get in the way.
            <text>"{size.min(2.0)} {size.clamp(3.0, 4.0)}"</>
            <text>"{word.len()} {copy.len()}"</>
        </>
}

#[test]
fn any_method_works_on_a_signal() {
    let h = Harness::new(
        Window {
            w: 400.0,
            h: 300.0,
            ..Default::default()
        },
        |_| {
            oi_ui::element::component(
                Calls::props()
                    .name(Some(Str::from("Ada")))
                    .tried(Ok(Str::from("yes")))
                    .size(9.0f32)
                    .word(Word("four".into())),
            )
        },
    );
    for t in ["Ada", "ADA", "true", "yes true", "2 4", "4 4"] {
        assert!(h.find(t).is_some(), "{t}")
    }
    assert!(warnings().is_empty());
}
