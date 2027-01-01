# Working on oi-ui

## The unbreakable rule: units

**There are exactly two kinds of length: units and real pixels.** Never add a third. "Logical pixels", CSS pixels and points don't exist here.

- **Units** are what everything is in: markup, components, the public API, layout, scrolling, input and what's to be drawn.
- **Real pixels** are the screen's own. They're for shaders, and for the very edges that can't do without: making bitmaps of letters and pictures, and talking to the platform, whose numbers become units the moment they arrive.
- **Real pixels never appear in code by those who use oi-ui**, unless they're writing a fragment shader.
- **An image's pixels** are a space of their own, not a length on the screen. They may only be named where it's specifically about an image's pixels, and never be mixed with the other two.
- **There's no intrinsic size.** Images, canvases and the like have an aspect ratio, and a quality, which is how good they look when large. They have no size of their own: how many pixels a file has must never matter to a layout.
- **Apps can't get at real pixels**: nothing public says how many go in a unit, except a frame that's handed to whatever draws the screen (`Drawn::real_pixels_because("why")`). Keep it that way. Inside the library, treat that call like an `unsafe` block: as few as possible, each with its reason, looked at twice in a review, and what comes out goes no further than it must. Layout never needs it: a hairline is a length next to nothing, which whatever draws makes one pixel.

If something seems to need an exception, stop and ask the owner.

## Local coordinates

**Where something is, is said from the corner of what it's in, and never from the corner of the screen.** What scrolls says how far in one number of its own, and what's in it doesn't know.

- **Why:** moving something changes one number, not one for everything in it. So whatever was worked out for what's inside still holds, and there's nothing to go through, compare or draw again. Numbers also stay small, so they stay exact in a list of a million rows, and nothing kept from an earlier frame can be in the wrong place because something around it moved.
- **Only these may use the screen's**, and they work it out when it's asked for, instead of keeping it:
  - **Drawing**: the last step, where what's to be drawn goes on the screen.
  - **Input**: finding what's under a pointer or a finger.
  - **The platform**: telling screen readers, keyboards and other windows or pages where something is.
  - **Layers**: placing a menu, a dialog or a tooltip next to something it isn't in.
  - **Transitions**: something on its way from one place to another that isn't in the same thing, for as long as it takes.
- Anything else that needs the screen's is an exception to ask the owner about first. If they agree, it's added here by name.

## Nothing stale

**Never show content that's no longer relevant, unless whoever uses it asked for that by name**, as with `keepOld`. Showing nothing, or a `fallback`, is better than showing what's out of date.

- **Why:** otherwise it's up to the app to say that it's out of date, and it usually won't.
- What's worked out ahead of time, for rows that aren't in view yet say, is thrown away or done again when what it was made from changes. Let the graph see to that. Whatever is kept outside it, like pixels, needs a test that it's never shown out of date.

## What it's all for

**Drawing only what changed, and doing work ahead, are there to save power first.** Scrolling that's fast on devices where it otherwise wouldn't be is a very nice upside.

- A frame with all of that turned off should cost not much more than in an immediate mode library. Partial updates never make up for a slow frame: make the frame faster.
- With nothing going on there's nothing to do: no frames, no rows made ready, nothing worked out. `tests/all/ahead.rs` checks that once lists of many kinds have come to rest.

## Work done ahead

**What's done ahead of time only changes how long later frames take, and never what's in them.** Treat it like work on another thread, which it may be one day: it starts once a frame has been handed over, no frame waits for it or counts on it, and a frame that finds nothing ready does it itself.

- **Having loaded doesn't mean having been seen.** It's a good guess otherwise, but rows are made ready before they're needed, and their pictures start to load then. Their effects and awaits wait until a frame has the row in its list, which is still a little before it can be seen. What animates by itself (`ease_from`, `enter`) does go by being seen: it sets off in the first frame that it's in view of whatever scrolls.
- **It only runs with time and memory to spare.** That goes for any optimisation that spends memory to save time: look whether there's enough before it takes any, leave enough for the next frame, and do without when there isn't. Nothing can be done once memory has run out, as a failed allocation ends the app (a red screen on the Game Boy Advance, where only one request that's far too large is caught). There a platform says whether there's room with `bare::Host::has_room`.
- A new platform gets this by itself: `Stage::idle` is the only thing that says when to draw next, and it does the work. So call it once input is passed on and a frame is on its way to the screen, and don't add another way to ask.
- `crates/oi-ui/tests/all/ahead.rs` plays the same things with and without, and compares every pixel. If it finds a difference, the code is wrong and not the test.

## The rest

- Never tell the owner that something is done, fixed or measured on your own word alone. When an ask is done, have another agent check what you're about to claim against the code and the tests, and say what it found.
- **A review finds bad code by reading it.** Go through every loop, search and special case in the change. Ask what each costs as rows, effects and elements add up, whether it should exist at all, and whether it hides a cause that should be fixed instead. Say what's clumsy, wasteful or wrong without waiting for a failing test or a timing to show it. If it took a test to find what's plain from the code, the review was too lenient. Whoever writes the code does the same before asking for one.
- **A review doesn't take the author's word for anything.** Check what commit messages, docs, comments, benchmark numbers and reports to the owner say against the code and the real output, and report what's false, overstated or left out. Test results can be taken as they are.
- `./target/debug/agent help` drives TodoMVC headlessly. `see` prints what's on screen by name, `tree` the elements, `why #ID.PROP` where a size came from, `shot F.png` a picture. Look at the picture.
- What a host does (keys, clipboard, trackpad, scale, screen readers) is quickest seen in a real window: `cargo build -p todomvc && tools/wayland.py todomvc 800x700@2 'type Hi' see 'shot F.png'` takes 2 s. Prefer it to the browser unless the change is in `web.rs`. `tools/wayland.py check` tests it all in 25 s; its `help` says what it needs. Python must be the system's (3.12 here).
- Tests: `cargo test --workspace --features oi-ui/headless,todomvc/headless,gallery/headless,virtualisation/headless,repl/headless,components/headless,oi-ui-kit/headless,gameboy/headless`. On a new machine, first `apt-get update && apt-get install -y mesa-vulkan-drivers fonts-noto-color-emoji`, or every test that draws fails with "no GPU". The library's own are one program, `crates/oi-ui/tests/all`, so that they run side by side: put new ones in there, with a `mod` in `main.rs`.
- `examples/components/tests/looks.rs` compares the components with pictures of how they looked. If they're meant to look different, save new ones with `LOOKS=save cargo test -p components --features headless --test looks`, and look at them.
- Native comes first; the web is where we started because it's the hardest. What any native host needs goes in `native.rs`, not `headless.rs` or `wayland.rs`.
- Browser: `./build-web.sh && ./build-web.sh gallery && ./build-web.sh components && node tools/browser.mjs shots`. It has parts, and `node tools/browser.mjs shots - todos,phone` runs only those; the REPL's need `./build-web.sh repl`. For `async_scroll`, `./build-web.sh virtualisation && node tools/frozen.mjs`. It needs Playwright, and Xvfb on Linux: headless Chromium shows software WebGPU as blank.
- CI has no tests that depend on how fast the machine is: a flaky test is a bug, so fix it or take it out. That leaves out `tools/wayland.py check`, `tools/browser.mjs` and `tools/frozen.mjs`. Run them yourself before merging, above all when anything in `wayland` or `web` changed.
- Game Boy Advance: `examples/gameboy/build.sh`, then `tools/gba.c` (it says how to build it) presses buttons and takes pictures. With `build.sh --features times` it logs what each frame took, from the press on. `examples/gameboy/check.sh` saves todos and starts again with them, as CI does. There's 256 KB for everything, so memory counts. `examples/gameboy/web/build.sh` puts it in a page with an emulator.
- Performance: `cargo run --release -p todomvc --features headless --bin bench -- check`. Only `save` a worse baseline on purpose.
- The library is `no_std`. Check with `rustup target add wasm32v1-none && cargo check -p oi-ui --target wasm32v1-none`.
- Unsafe code is banned: the compiler refuses it. Where nothing safe can do it (exporting a function from wasm, say), an `expect` right there says why.
- `unwrap` is banned as well: a panic takes all that the nearest `failed` is around, and on the Game Boy Advance the whole app. Deal with it, or say in an `expect` why it can't happen. What the browser refuses is warned about, and the app goes on (`tried` in `web.rs`). Rules are set aside with `#[expect(.., reason = "..")]`, never `#[allow]`. The list is in `Cargo.toml`.
- Layout must stay single-pass. A property may only read ones earlier in the order at the top of `layout.rs`.
- Global signals belong to the stage (`Clocks` in `animate.rs`). One made lazily belongs to whichever node asked first, and dies with it.
- Markup must never look worse than unoptimised React markup. We own the DSL and every layer, so where Rust shows through (clones, wrappers, long paths, ceremony), fix the DSL or the library, not the example.
- Components go in `crates/oi-ui-kit`, which may only use what `COMPONENTS.md` promises everyone. Their looks come from tokens, never from numbers that an app can't change.
- Code is for people to read. Run `cargo run -q -p oi-ui-fmt` before committing: it's `cargo fmt` that knows `ui!` too, and CI refuses anything else.
- Answer questions as they come up, before going on with the work, even in the middle of it. Run anything long in the background, so that there's always room to answer.
