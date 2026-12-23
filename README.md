# TODO: real, non-clanker written readme
# oi-ui

Own Interface. A Rust UI library that draws everything itself with WebGPU: reactivity, layout and paint are one graph.

`no_std`, no DOM layout, no JavaScript framework. An early first cut, built around [TodoMVC](examples/todomvc/src/lib.rs).

```rust
use oi_ui::prelude::*;
oi_ui::launch!(App); // makes `main`, for a window or a web page

ui! {
    App(window: Window) =
        count := 0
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
| `examples/todomvc` | the app, its tests, `agent` and `bench` |
| `examples/gallery` | pictures |
| `tools` | checks in a real window and a real browser |
| `bench` | the same app in Solid and React, and the [results](BENCHMARKS.md) |

In a window, on Linux with Wayland:

```bash
cargo run -p todomvc
```

On the web:

```bash
./build-web.sh todomvc
```

That needs `rustup target add wasm32v1-none` and `wasm-bindgen-cli`; `wasm-opt` is used if present. Serve `dist/todomvc`.

The tests:

```bash
cargo test --workspace --features oi-ui/headless,todomvc/headless,gallery/headless
```

## How it works

**State.** `x := 0` is a signal, `y := x * 2` follows it. Reads track, down to one field of a struct. Plain `Clone + PartialEq` types work, with no derive.

**Layout.** Each size is its own node, solved when asked for, in an order that can't loop: widths, then heights, then positions. Nothing is measured and laid out again. [A test](examples/todomvc/tests/app.rs) holds the whole app to one evaluation per value per frame.

**Container queries.** `space.w` is the room the container offers, siblings included, and can change what's rendered, not only how. It never depends on content, so layout can't loop. One case is a contradiction by nature: `space.h` in a fill, next to text that wraps, in a column whose own width comes from its content. Style alone gives it away, so nothing is tried and undone: the height counts as unbounded and a warning says how to settle it. [Random trees](crates/oi-ui/tests/random.rs) hold layout to one answer from any order and any history. Effects can still chase each other by writing what they read; those are stopped with a warning.

**Tokens** come through context. `bg=surface` reads `Palette`, `r=xl` reads `Radii`, `style=label` reads `Type`, from the nearest `<provide>`. Declare your own `Palette` type and bare names resolve to it, so typos don't compile.

**Units** are a quarter of a rem. `50%`, `fill`, `fit` and `hairline` also work.

**Components** in [`kit.rs`](crates/oi-ui/src/kit.rs) are written with the same `ui!`. Copy one to change it.

**Text** is unhinted, greyscale and positioned to a quarter pixel, as on macOS.

**Fonts** need no setup. English is built in; Greek, Cyrillic, Arabic, Japanese and so on are fetched when some text first needs them, and so is the shaper that joined-up scripts take. Emoji, and scripts we have no font for, are drawn by the browser, or with the system's fonts in a window. To choose for yourself:

```rust,ignore
oi_ui::launch!(App, fonts: [
    Font::Static(include_bytes!("body.ttf")),                        // inside the app
    Font::Eager { from: "fonts/title.ttf", covers: font::LATIN },    // fetched at the start
    Font::Lazy { from: "fonts/latin.ttf.gz", covers: font::LATIN },  // fetched when first used
]);
```

**Pictures** are `<img src="photo.jpg" alt="Dawn" w=fill />`: JPEG, PNG or SVG, from an address or from `include_bytes!`. They keep their shape; in a box of another shape they `fit=cover` it, or `fit=contain`. Each is made at the size it shows at, so a photo takes no more memory than its thumbnail, and an SVG that grows is drawn again, sharp. See the [gallery](examples/gallery/src/lib.rs).

**Async.** `await` in a declaration starts work, and the parts that use the value appear once it's there:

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

All four requests go out together; only what needs an earlier answer waits for it. When `id` changes they're made again, and the old values stay until the new ones are here. Leaving cancels. Any `Future` works, not only `fetch`.

**Waiting.** Text whose font is on its way keeps its room and appears when it can. To show something meanwhile, give any container a `fallback={<text>"One moment"</>}`. It stands in until everything inside is ready, be it fonts, pictures or anything awaited, once: later arrivals never bring it back. On an `<img>` it's for that picture alone. `waiting={..}` holds it for reasons of your own, and `font::loading()` says whether anything is on its way.

**Scrolling** is [iOS's](crates/oi-ui/src/input.rs), under a finger and a trackpad alike: a list pulled past its end stays there until you let go. Scroll bars are always there for a mouse or trackpad, and only while scrolling for fingers.

**On the web,** accessibility and input go through an invisible DOM mirror with real `<input>`s, so keyboards, IMEs, clipboard shortcuts and screen readers work. On touch screens fingers land on those inputs, so the system's keyboard, paste menu and selection handles are its own. It covers the screen and one screen either side, and [costs little](BENCHMARKS.md), so it's always on.

**In a window,** the desktop's own services do the same: input methods, both clipboards, screen readers (through [AccessKit](https://accesskit.dev)), dark mode, text size and reduced motion, all followed as they change. Undo, a trackpad's glide, and keeping `storage` in `~/.local/share` are ours. Loading happens on other threads.

**Long text** goes in a `<textarea>`, which wraps, or with `nowrap` slides sideways. `indent="    "` makes it one for code: Tab, Enter and Backspace keep the lines in step. `inks` colours stretches of it, `marks` underlines them, and `selection` can be read and set. `<code_editor>` puts all that together with numbered lines, in `style=code`.

**Things that aren't ours,** like an `<iframe>` or a map, go in a place kept for them: `<v foreign="preview" h=fill />` puts the page's element with that id exactly there, with the same corners, for as long as it's shown. In a window, what's inside the tag stands in for it.

**Kept between visits.** `draft := use_storage("draft", "")` is a signal that saves itself. `copy("..")` puts text on the clipboard, `insert("..")` types into whichever field has focus, and `rewrite("..", caret)` replaces all it says. `onSave` is Ctrl+S or Cmd+S.

## Seeing what it does

The `agent` binary runs the app with no window, in well under a second:

```bash
cargo run -p todomvc --features headless --bin agent -- 390x700@2 dark 'type Buy milk' 'key Enter' see 'shot a.png' 'why #12.w'
```

`oi("see")` and the rest work in the browser console too.

`tools/wayland.py` does it in a real window, on a Wayland desktop of its own that needs no screen. It takes two seconds, and everything goes through the desktop: keys, trackpad, clipboard, screen reader.

```bash
tools/wayland.py todomvc 800x700@2 'type Buy milk' 'key Return' see 'shot a.png'
```
```bash
tools/wayland.py check
```

## Not there yet

- Windows on macOS, Windows, or X11. On Wayland, never tried with a finger, a real trackpad or a real graphics card, nor on GNOME, which leaves the title bar to us.
- Sideways scrolling outside text fields, scroll snapping, multi-touch, rich text input.
- Timers, menus and other things that float, and shortcuts for a whole app. Nothing of ours can be drawn over a `foreign` place.
- [Reactive SVG](sloproadmap/inline-svg.md) is an idea.
- Pinching enlarges the picture as it is, at its old resolution. Zoomed in, it takes two fingers to move around: one still scrolls the app.
- A panic stops the app where it is, with a message only in the console.
- Scripts drawn by the browser are a word at a time, so the caret skips over whole words. Thai may break lines inside words.
- Only Safari, since 26.2, says at once when fingers leave a trackpad. Elsewhere that's [guessed](crates/oi-ui/src/coasting.rs). In older Safaris, and while zoomed in, a stretched list goes back once the fingers have been still for 150 ms, even if they're still there.
- `await` in hooks. `Map`, portals, text effects, layers beyond `fill` and `stroke`, list virtualisation.
- `#[derive(Store)]` and `#[palette]` turned out not to be needed so far.
- Hooks must state their return type.
- WGSL is compiled by the browser at start, once. WebGPU takes nothing precompiled.
- Content reaching more than 64px outside its row in a long column can be culled with it. A column with a `fill` or `stroke` of its own isn't culled.
