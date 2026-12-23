# Writing a component library

A library for oi-ui is an ordinary crate that depends on `oi-ui`. [`oi-ui-kit`](crates/oi-ui-kit) is one, and uses nothing others can't.

```rust
use oi_ui::prelude::*;

/// Its own words: `<pill tone=quiet>`.
#[derive(Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Tone { Loud, Quiet }

/// Its own tokens, found with `ctx` and changed with `<provide>`.
#[derive(Clone, PartialEq)]
pub struct Pills { pub height: f32 }
impl Default for Pills { fn default() -> Self { Pills { height: 9.0 } } }

ui! {
    Pill(on_click: On = || {}, tone: Tone = Tone::Loud) =
        pal := ctx(Palette)
        <h h={ctx(Pills).height} px=4 r=full style=label role=button onClick={on_click}
            bg={if tone == Tone::Loud { pal.primary } else { pal.surface_high }}>
            {children}
        </>
}

/// Lowercase tags look in whichever `kit` is in scope.
pub mod kit { pub use super::*; }
```

To use several libraries, write their components in full (`<Pill />`, `<their::Pill />`), or make a `kit` module of your own that picks from each.

## What stays the same

Rust has no stable ABI, so everything is compiled together, and compatibility is about source: a library written for one oi-ui should compile and behave the same with later ones, as old React components do. Within a major version, that goes for:

- `ui!`: the syntax, the built-in tags and their props.
- Components: `Name::props()`, a method per prop, `children`. A prop with a default can be added without breaking anyone.
- State: `Signal`, `:=`, `effect`, `ctx`, `<provide>`, `use_` hooks.
- Tokens: the names in `Palette`, `Radii`, `Type` and `Motions`. More may be added, so start from `..Palette::light()`.
- Motion: `ease`, `ease_from`, `between`, `.ease`, `Motion::new`, `spring`, `turning`, `after`.
- Transitions: `enter`, `leave`, `shared`, `on`, `t`, `flight`, `keep`, `motion`, `pose`, and `Pose` and `Area`.
- Layout: `Arrange`, `Ask`, `Kid`, `Room` and `Cell`.
- Input: `onDrag`, `onPull`, `onHold`, `onMenu`, `onKey`, `snap`, `snapped`, `<layer>`, roles, `range`, `expanded`.
- Looks: `glass`, `fuse`, `blur`, `backdropBlur`, `fade`, `squircle`, `<mask>`, gradients.
- `pin`, for what lies over something without taking up room.

What's `#[doc(hidden)]`, or only written by `ui!`, may change at any time.

[`tools/compat`](tools/compat) keeps a library written for each version, which CI compiles and runs against the current one. They're never edited to make them pass.

Two versions of oi-ui in one app don't share state, so depend on a range (`oi-ui = "0.1"`) rather than one release, as with a peer dependency.
