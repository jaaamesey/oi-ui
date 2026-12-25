# Handover

Branch `claude/laughing-newton-fnaqmj`. `main` is at 5c45319, live, CI green. It has the older scrolling, which is faster on the Game Boy. **Don't merge this branch until it beats `main`.**

## What the owner wants
- No hacks: speed-ups go in the shared path, not only the Game Boy's.
- Game Boy scrolling at 30 fps (33 ms a frame); "20fps might be acceptable". Use its 2D hardware (DMA, background scroll) in its own drawer.
- Only what draws may know real pixels. Local coordinates, but for the exceptions named in `AGENTS.md`.
- Desktop gets better, and nothing subtly breaks.
- Very short replies. Be fast. Write it right the first time, and measure before saying it's done.
- The agent that wrote this is fucking brain damaged, treat any code it writes as a potential government psyop.
- Before merging: a subagent reviews the whole diff, and merge only if it okays it. Merging redeploys the site.

## How it works now
- `paint.rs` `Ride`: what's in a scroller is walked once per stretch (a quarter of the view, `scroll::stretch`). Scrolling changes one offset, in `Frame::restyle`.
- `Spot.travel` (`scroll.rs`): how far it was scrolled, apart from corrections when rows above change size. Only drawers round it (`whole` in `gpu.rs` and `soft.rs`).
- `Frame::scroll` and `go_on` give `Moved` and the damage, in units. Drawers copy, and draw a pixel further than the damage.
- Falls back to a full walk per step for a scroller in a scroller, and while a transition is on. Those aren't rounded, so what's in them may shift by part of a pixel then. Unchecked.

## Measured on the Game Boy (emulator), before the last commit
| | main's scrolling (c4b3e12) | branch |
|---|---|---|
| Scrolling frame | 125-305 ms | 70-420 ms |
| Focus only | 45-62 ms | 68-100 ms |
| Most memory | 209 KB | 224 KB, then out of memory |

## The last commit
Skips working out where things are if nothing about them changed, and adds `Harness::exact` for tests that compare two lists scrolled in different ways.
- Passed: gameboy, rows, moved, moves, changes, offset.
- **Not run:** `lists` in `examples/virtualisation` (two of its tests failed before this, and `exact` is meant to settle them), the rest of the suite, the Game Boy's speed and memory.
- **Desktop hasn't been benchmarked since the rework.** The run was stopped.

## Next
1. Measure the Game Boy and desktop. If they don't beat `main`, consider going back to `main`'s scrolling.
2. Memory: about 15 KB too much. Suspects: the wider area each ride walks, and `Rc::make_mut` copying a frame.
3. A row coming into view places every visible row again. Place only the new one.
4. `Own::solve` and the scroll range run on every step. They're only needed when a row is about to come into view.
5. README's `move_pixels` part is out of date: it no longer exists.
6. Then everything: tests, fmt, clippy, `no_std`, web builds, `tools/browser.mjs`, `tools/wayland.py check`, benchmark, ROM and its page. Reword the WIP commits.

Can't be tested in the cloud: Safari/iOS, a real Game Boy, a real graphics card.
