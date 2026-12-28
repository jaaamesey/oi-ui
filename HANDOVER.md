# Handover: pre-rendering only after a frame

Unfinished. Don't merge this branch. Delete this file and `handover/` before anything goes to main.

## The ask, in the owner's words

> we render extra content a frame ahead, when we have time to, as a nice gesture to the next frame. the next frame then pulls from that so it doesn't need to do all that work itself (unless something changes to invalidate that computation). there is NOTHING in this approach that should influence how things actually render, it should only impact performance numbers for each frame.

Also asked for: it works on every platform by itself, including the Game Boy Advance at 0.4 screens; it's skipped when memory is short; both ways of scrolling; `overhang` on `for`; `ease_from` and `enter` start when in view; no work at rest, tested; tests in parallel; numbers for main, off and on.

## What went wrong

This was meant to move one step. Instead much of the list code was rewritten (`rows.rs` about 550 changed lines, the library about 900 added and 350 removed). It's slower than main in two tests **even with pre-rendering off**.

Suggested: start from main's list code, make only the move, and check it against main with pre-rendering off in both. Add the rest after that, one at a time. The owner hasn't agreed to this yet. Take what's useful from here.

## Numbers

Desktop, no real GPU, slowest 1% of frames in ms, middle of 5 runs, pre-rendering **off in both**:

| | main | here |
|---|---|---|
| spreadsheet jump | 9.1 | **10.2** (runs vary a lot) |
| 50 more, list of 100 | 2.2 | **2.8** |
| spreadsheet fling | 2.7 | 2.6 |
| feed fling | 0.59 | 0.58 |
| feed jump | 3.0 | 2.1 |
| 50 more, list of 100,000 | 3.6 | 2.9 |

The cause isn't known. Unproven places to look, as they run also when it's off: how far past the edge a frame builds (`around`), how much is kept (`spare`), when effects of new rows run (`reactive.rs`).

With it **on** here (1.0 screens, 3 runs, slightly older code): feed fling 0.08, spreadsheet fling 2.4, spreadsheet jump 10.4. 2.0 screens isn't worth it.

Game Boy, scroll frames, main (as it is) / here off / here at 0.4:

| | middle, ms | frames over 150 ms |
|---|---|---|
| 6 todos | 71 / 75 / 53 | 5 / 9 / 3 |
| 16 todos | 81 / 88 / 94 | 5 / 29 / 22 |

With 16 it runs short of memory and stops preparing rows. That this is why it stutters is a guess. The fix in here (`is_short` in `rows.rs`: let go of rows gone past first) builds, but was **never run**.

## Not done

- The full tests, clippy, `no_std`, web builds, `tools/browser.mjs`, `tools/wayland.py check` and `examples/gameboy/check.sh` haven't been run on this code. It compiles with its tests; that's all. The formatter hasn't been run either.
- Known to fail: `components_look_as_they_did` (the spinner is at another angle, as it now starts in view). `what_takes_many_goes_is_finished` failed for lists that scroll any way; the test was changed since and not run.
- A row made ahead that reads the clock is thrown away as soon as time moves on. A check that fails loudly in debug builds was promised, not written.
- `deferred` content goes by time, so it shows sooner when made ahead. That breaks the ask; the owner hasn't decided.
- No review of the final code.

## Measuring

- `handover/main-timing.patch` goes on main (`cfe0669`) so its benchmark separates frames from work ahead. Then on both: `cargo build --release -p virtualisation --features headless --bin virtualisation-bench`, and run it with `feed` or `sheet`. `AHEAD=off` turns pre-rendering off, on main too. **Always compare off with off and on with on.** Nothing else may be running.
- Game Boy: `handover/gba3.sh` builds, `gscroll.sh` scrolls a list, `gbapress.py` sums up. Paths in them are from the old machine.

## Working with the owner

Short answers in plain English. Answer the question first. Don't quote a number before checking that the run finished and compares like with like.
