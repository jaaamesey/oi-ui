# TODO: real, non-clanker written readme
# oi-ui

A Rust UI library that renders with WebGPU instead of the DOM. State, layout and painting share one reactive graph.

It's `no_std` and at an early stage. Try it in the [browser REPL](https://jaaamesey.github.io/oi-ui/repl/), or see the [TodoMVC example](examples/todomvc/src/lib.rs).

```rust
use oi_ui_kit::prelude::*;
oi_ui::launch!(App); // defines `main` for native and web

ui! {
    App(window: Window) =
        mut count := 0
        <v h=fill align=center justify=center gap=4 bg=background>
            <text style=display>"{count}"</>
            <btn onClick={|| count += 1}>"Oi!"</>
        </>
}
```

## Layout

| Path | What |
|---|---|
| `crates/oi-ui` | the library |
| `crates/oi-ui-macros` | `ui!` |
| `crates/oi-ui-kit` | components: buttons, switches, sliders, fields, menus, dialogs and more |
| `examples/components` | all of them, with their tokens to play with |
| `examples/todomvc` | TodoMVC, its tests, and the `agent` and `bench` binaries |
| `examples/gameboy` | TodoMVC on a Game Boy Advance, drawn by its processor. [Try it in an emulator](https://jaaamesey.github.io/oi-ui/gameboy/) |
| `examples/gallery` | image loading |
| `examples/virtualisation` | a feed of 100,000 posts and a spreadsheet, scrolled hard |
| `examples/repl` | the [browser REPL](examples/repl/README.md) |
| `tools` | native window and browser tests |
| `bench` | TodoMVC in Solid and React, for [comparison](BENCHMARKS.md) |

Native (Linux with Wayland):

```bash
cargo run -p todomvc
```

Web:

```bash
./build-web.sh todomvc
```

This needs `rustup target add wasm32v1-none` and `wasm-bindgen-cli`, and uses `wasm-opt` if installed. Then serve `dist/todomvc`.

Tests:

```bash
cargo test --workspace --features oi-ui/headless,todomvc/headless,gallery/headless,virtualisation/headless,repl/headless,components/headless,oi-ui-kit/headless,gameboy/headless
```

## How it works

**State.** `x := 0` declares a signal, and `y := x * 2` is derived from it. Dependencies are tracked per struct field, and nothing keeps track of what can't change, such as a prop that's given as `w=50`. Any type that's `Clone` and `PartialEq` will do: reading one gives you a copy, and writing the same again changes nothing. A `struct` or an `enum` that's declared in `ui!` is both by itself.

**What's written to is `mut`**, as in Rust, which is what checks it: `mut x := 0`. That covers everything in it, however deep, such as `board.columns[1].cards`, and Rust warns about most that aren't needed. `mut y := x * 2` stays as it was written until `x` changes. Whatever writes to something of yours has to be lent it, with `{mut x}`, or `mut x` if it has the same name:

```rust
use oi_ui::prelude::*;
ui! {
    struct Todo { title: Str, done: bool }
    Check(mut on: bool) = <v role=checkbox checked={on} onClick={|| on = !on} />
    Todos(mut todos: List<Todo>) =
        mut title := ""
        for mut t in todos.filter(|t| !t.done) { <h><Check on={mut t.done} /><text>{t.title}</></> }
        <input value={mut title} onEnter={|| todos.push(Todo { title, done: false })} />
        <Clear mut todos />
    Clear(mut todos: List<Todo>) = <v role=button onClick={|| todos.retain(|t| !t.done)} />
}
```

Hooks are lent things as Rust functions are, `use_hook(&mut x)`, and `<provide {mut x}>` lends to whatever does `mut x := ctx(X)`. `untracked mut x := 0` is for callbacks and effects to remember something by. Nothing on screen can go by it, so writing to it costs nothing.

`for mut t in todos` writes to the items themselves, in a `List` as well as in a `Vec` or an array. A callback that changes such a `Vec` in some other way before it writes to a row needs a `key=` on the loop, to find that row again. Without one the write is dropped, and debug builds warn. If what it goes through was only just worked out, as with `xs.iter().rev().collect::<Vec<_>>()`, each row has a copy.

In callbacks and effects, a method or a `&mut` works on a copy. That's put back at the end of the statement. After `let r = &mut xs`, or in `if let Some(x) = xs.last_mut()`, it's once what was borrowed isn't used any more, or right before the next statement that writes to the same thing. If it's still used after that it doesn't compile, as in Rust. So changing something twice in one statement needs a name for the first: `let x = it.next();`. So does reading `it` in `if let Some(x) = it.next() { .. }` while `x` is still needed, which debug builds warn about. Changing something isn't reading it: an effect with `queue.pop()` in it goes by `queue` only if it also looks at it, as `queue.is_empty()` does.

**Functions** are declared like anything else, next to what they use. What asks one keeps up with all it reads, and one that only does something is a callback:

```rust
use oi_ui::prelude::*;
ui! {
    Split(bill: f32) =
        mut people := 2
        money := |amount: f32| "${amount:.2}"
        each := |percent: i32| bill * (100 + percent) as f32 / 100.0 / people as f32
        invite := |more: i32| people = (people + more).max(1)
        <v>
            <text>"Without a tip {money(each(0))}"</>
            <v role=button label="One more" onClick={|| invite(1)} />
            <Tips says={|percent| "{percent}% makes {money(each(percent))}"} />
        </>
    Tips(says: Fn(i32) -> Str) = <v>for p in [10, 15, 20] { <text>{says(p)}</> }</>
}
```

They're handed values of their own, not references. One that breaks does so in the nearest `failed` around whatever asked. What gives markup is a component. [Try it](https://jaaamesey.github.io/oi-ui/repl/) under Functions.

**Time.** `seconds := every(1000)` is how many times 1000 ms have gone by since it was made: 0, then 1. It goes by the time and not by frames, so it never drifts. How long one takes is given once, and doesn't follow a signal. While nothing on screen or in an effect goes by it, nothing happens.

**Motion and hooks.** `dx={on.ease(0, 60, 200)}` goes from 0 to 60 over 200 ms when `on` turns true, and back. `bg={on.ease(pal.surface, pal.primary, 200)}` does so with colours. For several things that move as one, `t := ease(on, 200)` goes from 0 to 1, and `t.between(0, 60)` from any value to another. Numbers and colours can be followed directly: `ease(if on { 60 } else { 0 }, 200)`, and `ease(on, spring(400, 0.3))` springs. Any function of time will do: `Motion::new(|ms| (ms < 300.0).then(|| ms / 300.0))` goes from 0 to 1, or past it. How many frames there are never makes a difference to where things are, so it may go by nothing but the time, and debug builds warn if it doesn't. It can be passed around like any value. It can be used in place, as in `opacity={1.0 - ease(done, 200) * 0.5}`, or named with `:=`. `ease_from`, `every`, `storage` and `ctx` work the same way. Your own hooks have to start with `use_`, so `ui!` can tell them from plain functions. Hooks can't be called inside closures. `ease_from`, like `enter`, sets off once it's in view, so what appears further down a page doesn't animate before anyone gets there.

**Layout** is single-pass. Each size is its own node in the graph, computed on demand: widths first, then heights, then positions. [A test](examples/todomvc/tests/app.rs) checks that nothing is computed twice in a frame.

**Container queries.** `space.w` is the space a container has available, including what siblings use. It can change what's rendered as well as how it's styled. It never depends on content, so it can't cause a layout loop.

`space.h` has one circular case: inside a `fill`, next to wrapping text, in a column whose width comes from its content. The height is then treated as unbounded, and a warning says how to fix it. [Randomised tests](crates/oi-ui/tests/all/random.rs) check that layout doesn't depend on evaluation order. Effects can still loop by writing to signals they read; those are stopped with a warning.

**Design tokens** come from context. `bg=surface` reads `Palette`, `r=xl` reads `Radii` and `style=label` reads `Type`, from the nearest `<provide>`. `Motions` holds the springs, and the kit's `Sizes` holds heights, padding and outlines, and its `Material` how much glass there is (`Material::plain()` for none):

```rust
use oi_ui_kit::prelude::*;
ui! {
    Branded() =
        <provide {Palette::light().around("#0a7d55")} {Type::default().font("Lora")} {Radii::default().scaled(0.5)} {Sizes { control: 11.0, ..Sizes::default() }}>
            <btn>"Green, square and tall"</>
        </>
}
```

If you define your own `Palette`, names resolve to its fields, so typos are compile errors.

**Units** are a quarter of a rem. `border=1/8` is an eighth of one, and anywhere in `ui!` `1/3` is a third rather than Rust's 0. `50%`, `fill`, `fit` and `hairline` also work. A hairline is the thinnest line a screen can show. It takes no room, so it's for lines, not gaps, and around the outside of a box it's drawn just inside the edge.

**Grids.** `<grid cols={(48, fill, fit)} gap=4>`, or `cols=3`, or `cols={at_least(60)}` for as many as fit. Children go in order, or where `col`, `row`, `colSpan` and `rowSpan` say.

**Your own layouts** are functions, and run in the same single pass as the built-in ones. This is masonry with two columns:

```rust
use oi_ui::{grid::{Ask, Axis, Cell}, prelude::*};

/// Asked for widths first, then for heights. Each child goes in the shorter column.
fn masonry(ask: &Ask) -> Vec<Cell> {
    let w = (ask.width - ask.gap) / 2.0;
    if ask.axis == Axis::X { return ask.kids.iter().map(|_| Cell::new(0.0, w)).collect() }
    let mut ends = [0.0; 2];
    ask.kids.iter().map(|kid| {
        let c = if ends[1] < ends[0] { 1 } else { 0 };
        let cell = Cell::new(ends[c], kid.most()).across(c as f32 * (w + ask.gap));
        ends[c] += cell.size + ask.gap;
        cell
    }).collect()
}

ui! { Wall() = <layout by={masonry} gap=4><v h=20 /><v h=8 /><v h=10 /></> }
```

The kit has one for any number of columns: `<layout by={masonry(60)}>`.

**Effects.** `bg={linear(90, ["#5b4bd6", "#f0a35e"])}` and `radial(..)` are gradients. `outline=0.5 outlineColor=primary` draws a line around the outside that takes no room. `blur=2` blurs an element, and `backdropBlur=2` what's behind it. `glass=4` makes a lens that thick, which bends what's behind around its edges, splits it a little into colours and catches light on the rim. The bend is [measured from Apple's](crates/oi-ui/src/glass.wgsl). `glass` works on text too. Inside `fuse=4`, pieces of glass that get that close run together like drops. `shadow=2` lifts something up, and glows with a `shadowColor`.

Blurs can vary: `backdropBlur={fade(180, 4, 0)}` goes from 4 to none, top to bottom, for a bar that things scroll under. `squircle` rounds corners like Apple's, and `squircle=0.5` halfway to that. In a container with a `<mask>`, the rest shows only where what's in the mask is, or isn't with `<mask out>`.

**Blur is cheap to repeat.** Pictures are made smaller until little blur is needed, and blurs that don't lie on each other share their render passes.

**Layers.** `<layer>` draws over everything: the whole window, or next to what it's in with `at=below`. `onDismiss` makes it keep the focus until Escape or a press outside.

**Coming and going.** `enter` and `leave` say how something looks when it's `t` of the way here. It's a function, so anything goes: `Pose` fades, moves, scales, turns, tilts and blurs. What leaves is already gone, state and all. Only the last picture of it is still drawn, so there's no need to keep it around until it's out of sight.

```rust
use oi_ui::prelude::*;
ui! {
    Note(open: bool) =
        if open { <v enter={|t| Pose::new().fade(t).scale(0.9 + 0.1 * t)} leave={|t| Pose::new().fade(t).slide(t - 1, 0)}><text>"Saved"</></> }
}
```

**Tree transitions** are like the web's view transitions, but for any part of the tree, and any number at once. Whenever what `on` says is another, `<v on={page}>` goes from how it looked to how it looks. Whatever has the same `shared` name before and after turns from the one into the other, and the rest fades, or does what the `enter` and `leave` of that `<v>` say. Everything can be pressed all along, and a change midway carries on from there.

```rust
use oi_ui::prelude::*;
ui! {
    Photos(mut open: bool) =
        <v on={open} motion={spring(420, 0.15)} flight={arc}>
            if open { <img shared="dawn" src="dawn.jpg" alt="Dawn" w=fill onClick={|| open = false} /> }
            else { <img shared="dawn" src="dawn.jpg" alt="Dawn" w=20 r=md onClick={|| open = true} /> }
        </>
}
```

`motion` is how it moves, and `flight={|from, to, t| ..}` which way named things take. With `t={some_signal}` it isn't up to the clock but to whatever sets that, such as a finger, for as long as it likes and in either direction. It's over once that's 1. Setting `on` back before then calls it off. `keep` holds on to the arms of an `if` or `match` in it that aren't shown, so that going back finds them as they were. Effects and awaits in there pause until it's shown again, so what the condition promises always holds inside. The kit's `<pages at={mut deep}>` is made of these, and so goes back with a swipe.

`pose={..}` shows anything turned, scaled or tilted, without a transition. Layout doesn't notice, as with CSS transforms.

**Gestures and keys.** `onDrag={|d| ..}` says how far and how fast, and with `axis=x` leaves scrolling the other way alone. `onKey={|k| ..}` gets keys while focused. `arrows` on a container lets the arrow keys go through what's in it.

`onHold` is a long press, and `onMenu={|spot| ..}` a right click, a long press or the menu key. `onPull={|p| ..}` gets a finger's movement before anything inside scrolls, and `p.take(..)` keeps some of it, which is how a sheet and the list in it share one motion. `snap=start` makes a scroller come to rest at its children, and `snapped={mut at}` says which, or goes to it, without passing all in between if it has `motion={at_once()}`.

**Timers.** `after(500, || ..)` runs something later, unless what asked for it is gone.

**Components** in [`oi-ui-kit`](crates/oi-ui-kit/src) are written with the same `ui!` macro, so you can copy and modify them, or [write your own library](COMPONENTS.md).

**On top of something.** `pin` puts an element over what's in its container, without taking up room: `pin=end` in the bottom right corner, `pin={(center, start)}` in the middle of the top, `pin=stretch` over all of it. What comes first is drawn underneath. `dx` and `dy` move it from there.

**Text** is unhinted, greyscale and positioned to a quarter pixel, as on macOS. `wrap=balance` evens out the lines of a heading and `wrap=pretty` those of a paragraph, `align=stretch` justifies, `lines=2` ends in an ellipsis, `trim` removes the space above capitals, and `features="tnum"` turns on OpenType features. Text can be a gradient, an outline, or follow a path: `<text path={circle(12.0, 2.5)}>`. A `<text>` inside a `<text>` is part of its paragraph:

```rust
use oi_ui::prelude::*;
ui! { Note() = <text wrap=pretty>"Some of it "<text weight=bold color=primary>"stands out"</>"."</> }
```

With `onClick` a part is a link, which can break across lines and which Tab and screen readers find:

```rust
use oi_ui::prelude::*;
ui! { Terms(mut open: bool) = <text>"Read the "<text onClick={|| open = true} color=primary underline>"terms and conditions"</>" first."</> }
```

**Fonts** need no setup. English is built in. Fonts for Greek, Cyrillic, Arabic, Hebrew, Hindi, Thai, Japanese, Korean and others are downloaded when first needed, as is the shaper for complex scripts. Emoji and unsupported scripts are drawn by the browser on the web, and with system fonts natively. To use your own, which leaves the built-in one out of the app:

```rust,ignore
oi_ui::launch!(App, fonts: [
    Font::Static(include_bytes!("body.ttf")),                        // inside the app
    Font::Eager { from: "fonts/title.ttf", covers: font::LATIN },    // fetched at the start
    Font::Lazy { from: "fonts/latin.ttf.gz", covers: font::LATIN },  // fetched when first used
    Font::Named("Lora", &Font::Static(include_bytes!("lora.ttf"))), // for text styles that ask for it
]);
```

**Images** are `<img src="photo.jpg" alt="Dawn" w=fill />`. JPEG, PNG and SVG work, from a URL or `include_bytes!`. When the box has a different aspect ratio, `fit` is `cover` (the default), `contain`, `stretch`, or repeats it: `fit={tiled(8)}` both ways with each that wide, `tile_x` as high as the box and `tile_y` as wide. `pixelated` keeps pixel art sharp when it's enlarged. An image has a shape and a quality, but no size of its own: with only `w`, or an `h` in units, the other follows from its shape. Otherwise it's as wide as there's room for, so in something that's only as wide as its content it needs a `w`. How many pixels the file has never matters to the layout. Its shape isn't known until it arrives, so say it with `aspect=16/9` and there's room for it from the start. Images are stored at their displayed size to save memory, and SVGs are re-rendered when resized. See the [gallery](examples/gallery/src/lib.rs).

**Async.** `await` in a declaration starts the work, and anything using the value renders once it's ready:

```rust
use oi_ui::prelude::*;
ui! {
    Profile(id: u32) =
        name := await fetch_text("users/{id}/name")
        bio := await fetch_text("users/{id}/bio")
        <text>"{name.unwrap_or_default()}: {bio.unwrap_or_default()}"</>

    Profiles() =
        <v fallback={<text>"One moment"</>}>
            <Profile id=1 />
            <Profile id=2 />
        </>
}
```

All four requests here run in parallel. When `id` changes they're sent again. Until the new values are here, what uses them isn't shown, so a page never says one thing in one place and another in the next. It keeps its state, and is back once they are. Unmounting cancels them. Any `Future` works, not only `fetch`.

To keep the old ones on screen meanwhile, put the component right inside something with `keepOld`. Then `loading(name)` says whether a newer value is on its way, for dimming the old one: `opacity={if loading(name) { 0.5 } else { 1.0 }}`.

**What comes late.** A picture, text that waits for its font, or anything with a `fallback` grows to its new height once what it waited for is here, and what's around it goes along rather than jumping. `<provide {Motions { arriving: at_once(), ..Motions::default() }}>` turns that off, or has it move some other way. Without anything to wait for it's as tall as it is from the start, and changes for any other reason are never animated by themselves.

**Errors.** Put a `?` after what can fail, and the value is what's in the `Ok` or `Some`. If it isn't one, the nearest `failed` around it shows instead of everything inside. The same goes for a panic, such as an `unwrap()` or an index that's too far:

```rust
use oi_ui::prelude::*;
ui! {
    Bio(id: u32) =
        bio := await fetch_text("users/{id}/bio")?
        <text>{bio}</>

    Card(id: u32) =
        <v failed={|why, retry| <h role=button onClick={retry}><text>"{why}. Try again"</></>} fallback={<text>"One moment"</>}>
            <Bio id />
        </>
}
```

- `retry` starts what's inside anew, and sends its requests again. When it's a request that failed, everything else stays and only that is sent again. It also happens by itself when what the failure went by changes, like `id` here.
- When `onClick` or another callback fails, everything is there again after `retry`, as it was. That doesn't happen by itself.
- Put a `failed` around each part that can do without the others. All outside of it goes on, and keeps its state.
- An app has one around all of it by itself, for what nothing else catches. That says that something went wrong, and trying again starts the app over, unless it was only a callback that failed. Only what didn't load says so in its own place.
- A `?` in an `async` block or in a closure within an expression is Rust's own.
- On the web, nothing that was going on is cleaned up, as [WebAssembly stops where it is](https://doc.rust-lang.org/stable/rustc/platform-support/wasm32-unknown-unknown.html). Signals and all else in oi-ui are put right, but a `RefCell` of yours stays borrowed if it was.
- Native apps need `panic = "unwind"`, which is what Cargo does unless told otherwise.
- The Game Boy demo catches panics too, and cleans up as little as the web does. Each one costs some memory for good, and once that's full the app still ends. Whoever writes a host for another machine without an operating system does so with `Host::caught`. Without that a panic ends the app.

**Loading states.** Add `fallback={<text>"Loading"</>}` to any container to show it until the fonts, images and async values inside are ready. It comes back when something inside waits for a value, like another page, or a newer value. It doesn't for fonts and pictures that come later, or for rows that scroll into view. With `keepOld`, an `if`, a `match` or a component directly inside keeps showing what it did until the next thing is ready. `busy={mut waiting}` binds a signal to whether any of that is going on, to show a spinner anywhere. On an `<img>` it covers just that image. `waiting={..}` keeps the fallback up for your own reasons, and `font::loading()` says whether any fonts are still loading. Without a fallback, text waiting for a font takes up its space but stays invisible.

**Layout that takes long.** `deferred` builds and measures what's inside for at most 8 ms of each frame, so that the rest of the app keeps moving. Later changes only measure again what they affect, and go the same way:

```rust
use oi_ui::prelude::*;
ui! {
    Reports(rows: usize) =
        mut slow := false
        <v>
            if slow { <text>"Working on it"</> }
            <v deferred busy={mut slow} fallback={<text>"One moment"</>}>
                for i in 0..rows eager { <text>"Line {i}"</> }
            </>
        </>
}
```

- The `fallback` shows until it's done, also after a change, unless that's done within the frame. With `keepOld` the last picture stays instead, though it can't be pressed. `busy` says so once that has taken 200 ms.
- A changing width never makes it start over. It finishes for the width it began with, shows that if there's `keepOld`, and goes again.
- Other changes can undo what's done. If at least half of the work was for nothing, at some point it does the rest in one go and warns: after 500 ms while only the `fallback` shows, or 5 seconds while an old picture does. `deadline=1000` sets that yourself, in milliseconds, and `deadline={f32::INFINITY}` never gives up. So keep what changes all the time, like a clock, outside.
- It stops between elements, so one enormous text still takes as long as it takes, and so does creating the rows of an `eager` loop. A text field that's being typed in should stay outside.
- Lists don't need it: they only build what's near the view.

[Try it](https://jaaamesey.github.io/oi-ui/repl/) under Deferred, with a switch to see the difference.

**Scrolling** follows [iOS's physics](crates/oi-ui/src/input.rs) for touch, and for trackpads natively. On the web, trackpad scrolling uses the browser's own events and doesn't overscroll. Scroll bars are always visible with a mouse or trackpad, and only while scrolling with touch.

Add `scroll` to a container to scroll it the way it's laid out, `scroll=x` or `scroll=y` to choose, or `scroll=both` to go any way, diagonals included.

**Lists.** `for` only builds the rows near the screen, so a list of 100,000 starts as fast as one of 100:

```rust
use oi_ui::prelude::*;
ui! {
    struct Message { id: u32, text: Str }
    Messages(messages: Vec<Message>, more: On) =
        <v scroll h=fill onNearEnd={more}>
            for m in messages key=m.id {
                <v pad=2><text>{m.text}</></>
            }
        </>
}
```

> **Rows off screen may not exist.** A row is built when it first comes near the screen, and may be dropped once it's far away. Its effects and awaits only run while it exists. Rows about to come into view may be made ready early, to save time later. Their effects and awaits wait until they're really in the list, but their pictures may load by then. One that never gets there runs no `on_cleanup` either, so set up in an effect whatever has to be taken down. **Neither a picture that loaded nor an effect that ran means anyone has seen the row**: it's in the list a little before it can be seen. Put work that must happen for every item outside the loop, or write `for m in messages eager { .. }` to build every row and keep it.

- A row whose state has changed is kept. `forget` drops those too, which saves memory but loses what was typed or opened in them.
- `h=8` (or `w=8` in a row) after the list sets every row's size, so none need measuring. The body then has to be a single element.
- What's in view is always there. Rows further on are made ready between frames, once one has been handed over and for about 4 ms at a time, or longer if a single row takes that. That only changes how long later frames take, and never what's in them. A row that has something `deferred` or stored in it gets nothing out of this: the frame that needs it makes it. Once a row changes a signal outside of it while it's built, no row in the app is made ready any more, as what's in one then hangs on which came before it. Do that in an effect instead. Something of your own that isn't a signal, like a `Cell`, isn't watched, so don't change that while building. A row that comes into view before it's ready is finished in that frame, so one that takes long can hold that up: put `deferred` in it.
- `eager` is for effects that must run for every row. It doesn't make anything faster.
- `overhang=100` is for rows that something hangs far out of, such as a picture that sticks up 100 units above its row. A list only builds rows near the screen, and it can't know what hangs out of one it hasn't built. So anything that hangs out by more than 16 units, or 4 in what scrolls both ways or where there's little memory, may be missing until its row is close. With `overhang`, every frame builds rows that much further out. Those take time, so don't ask for more than hangs out. In a list in a list, both need it.
- `reveal={mut to}` scrolls to the row whose key is put in `to`, a signal, whether it's built or not.
- `onNearEnd` on the scrolling container says when to load more, once each time the list grows.
- In a `<grid>` or a layout of your own it works the same if the loop is all there is in it. Give `h=` if you can: without it, tiles of different heights may change column after a jump into the middle of the list.
- Every row is still built when nothing around the list scrolls, when the list's width comes from its widest row, or when something centres or spreads it by its total height. In a grid, also when a column fits its content, or when a row has a `colSpan` or a `row` of its own.

See the [feed and spreadsheet](examples/virtualisation/src/lib.rs).

**Web input and accessibility** put real, invisible `<input>`s over the canvas, so keyboards, IMEs and clipboard shortcuts work. Screen readers find an "Enable accessibility" button, as in Flutter, and pressing it mirrors the rest of the interface to the DOM. Until then the browser's own find in page and tests that go by role see only the text fields; `oi("mirror on")` turns it on from a script. On touch screens you get the system keyboard, paste menu and selection handles. The mirror covers the visible screen plus one screen either side ([what it costs](BENCHMARKS.md)).

**Native input and accessibility** use the desktop's input methods, clipboards and screen readers (through [AccessKit](https://accesskit.dev)). Dark mode, text size and reduced motion follow the system settings. `storage` is saved in `~/.local/share`.

**Multi-line text** uses `<textarea>`, which wraps by default and scrolls sideways with `nowrap`. For code, `indent="    "` handles indentation for Tab, Enter and Backspace, `inks` sets syntax colours, `marks` adds underlines, and `selection` can be read and set. `pointed` is the word a mouse is on. `writing` is what there is of a word up to the caret, and where. `<code_editor>` combines these with line numbers, and shows what `about={|at| ..}` says of a word next to it. While someone types, or presses Ctrl+Space, `asked={mut a}` says where, and it offers the `suggestions` it's given for that.

**Embedding page elements.** `<v foreign="preview" h=fill />` positions the page element with that id, such as an `<iframe>` or a map, over the `<v>`. Natively, the `<v>`'s children are shown instead.

**Scrolling moves what's on screen already,** and draws only what comes into view and whatever is over it, such as a bar or a dialog. That goes by whole pixels of the screen. `oi_ui::move_pixels(false)` has all of it drawn instead.

**Scrolling goes on while the app is busy.** The largest list that has something to scroll is drawn by itself, up to a screen further on either side, and the thread with the window or the page moves it: the app has one of its own. Past what's drawn there's nothing to see until the app gets to it. What changes in view is drawn first, and what's past it once there's time. `window.async_scroll = false` turns it off, at any time. `examples/virtualisation` has a button for it, and one that freezes the app.
- It takes the memory of several more screens, and more of it on the web, where the page and the app both have them.
- Only the list and its scroll bar move. Whatever else depends on how far it has scrolled catches up afterwards.
- A list scrolls the usual way if its corners are rounded, if it's see-through or on its way somewhere, if it's in another one that scrolls, if there's glass in it or over it, if it's masked or has `snap`, if `onPull` is around it, if it's over about 6,500 real pixels long on screen, or if there's a `foreign` element in it.
- What starts on a text field, on a list in it, on something that can be dragged or on something in front of it still waits for the app.

**On the web an app runs in a worker.** The page only takes input and puts what the app drew on its canvas. So:
- An app's own code has no `window` or `document`. What's there is what [workers have](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Functions_and_classes_available_to_workers), such as `fetch`. A page that has something to tell its app can do that with the module's `worker()`.
- A page with a content security policy has to allow `blob:` workers, and in a sandboxed frame `data:` ones.
- What an app keeps with `storage` is written a moment after it changes, or once the app is no longer busy. Whoever closes the tab before that loses it.
- An iPhone may not open its keyboard by itself when a single tap has the app focus a field somewhere else, as it only does so during the tap. Tapping the field should, and so should double-tapping or tapping what it's in (a label, say), unless the app is busy. Safari may refuse `copy("..")` for the same reason. None of this has been tried.

**Storage, clipboard and saving.** `mut draft := storage("draft", "")` is a signal that persists. `copy("..")` writes to the clipboard, `insert("..")` types into the focused field, `typing()` says whether there is one, and `rewrite("..", caret)` replaces its text. `onSave` handles Ctrl+S or Cmd+S.

## Formatting

`oi-fmt` formats Rust files, `ui!` included: rustfmt does the Rust, and markup is laid out as Prettier does JSX.

```bash
cargo install --git https://github.com/jaaamesey/oi-ui oi-ui-fmt
```

```bash
oi-fmt
```

`oi-fmt --check` is for CI. It goes by `max_width` and `tab_spaces` in your `rustfmt.toml`. To format on save, tell rust-analyzer:

```json
"rust-analyzer.rustfmt.overrideCommand": ["oi-fmt", "--stdin"]
```

An `if` or `for` that starts on a new line after its `{` stays that way, and one that doesn't goes on one line if it fits. A `ui!` that doesn't parse is left as it is.

## Debugging

The `agent` binary runs the app headlessly:

```bash
cargo run -p todomvc --features headless --bin agent -- 98x175@8 dark 'type Buy milk' 'key Enter' see 'shot a.png' 'why #12.w'
```

The same commands work in the browser console, such as `await oi("see")`.

**What's redrawn.** With `window.show_changes = true`, or `oi("changes")` in the console, every frame shows what it drew again in pink, and what it only moved in blue. That stays until the next frame. The [REPL](https://jaaamesey.github.io/oi-ui/repl/) has a button for it, and the Game Boy demo has it on Select. While it's off it costs next to nothing. While it's on nothing is really moved.

`tools/wayland.py` does the same in a real window, on a virtual Wayland desktop. It tests the keyboard, trackpad, clipboard and screen reader support.

```bash
tools/wayland.py todomvc 800x700@2 'type Buy milk' 'key Return' see 'shot a.png'
```
```bash
tools/wayland.py check
```

## Known limitations

- `onBlur` isn't called when the focused element itself goes, so that `onBlur={save}` doesn't save what `onEscape` just cancelled. Its `focus` signal does become false.
- Native windows only work on Wayland, not macOS, Windows or X11. Touch, physical trackpads, hardware GPUs and GNOME are untested. GNOME windows have no title bar.
- No sticky headers, multi-touch or rich text input.
- No app-wide shortcuts. Nothing can be drawn over a `foreign` element.
- No [reactive SVG](sloproadmap/inline-svg.md).
- Pinch zoom doesn't re-render at a higher resolution. When zoomed in, one finger still scrolls the app, so panning takes two.
- In scripts without a bundled font, such as Tamil, the caret moves by whole words on the web. Thai may break lines inside words.
- No `await` in hooks or `Map`.
- Hooks must declare their return type.
- Shaders are compiled at startup, because WebGPU doesn't support precompiled ones. Native apps keep the result in `~/.cache` for the next start. On the web that's up to the browser: Chrome does, Firefox doesn't yet.
- In a list that scrolls, what hangs far out of a row can be missing until the row is near the screen, unless the loop says so with `overhang`.
