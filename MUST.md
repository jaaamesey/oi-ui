# Nothing gets merged before all of this is done (the owner's orders)
1. EVERY list on screen scrolls by itself during a freeze, not only the largest: also lists in lists, see-through or animating ones, `snap`, `onPull`, with `foreign` in them, and any length. Each with a test. "don't you fucking forget"
2. Every platform uses the one path: the picture code (`take_apart`, `cut`, `Layers`, the 2D canvas) is deleted.
3. All made-up timers gone (the list is in the summary: LATE, MORE, QUIET, keeps_briefly, PATIENCE, the kit's numbers...).
4. A lost graphics device comes back: test it.
5. Touch, dragging the bar, the sheet, the iPhone keyboard (on the owner's own phone).
6. The fresh adversarial review of the whole session's diff, passed on unedited. Main only after the owner has seen it and says yes.
# Found reading the prototype (fix after it has been measured)
a. `Page::take` draws at once for each frame that arrives, so two that arrive within one screen refresh are both drawn, and the first is never seen.
b. `Heard::hear`: one message it can't read is skipped with a warning, and then every later one builds on a frame that isn't there. It must ask for everything again.
c. `Took` is sent when a frame arrives, not once it's drawn: nothing holds the app back when the graphics card is slow.
d. `oi("help")` still offers `lose`, which is gone.
e. `Stage::draw` sends a frame even if nothing in it is different.
# From the truth-check (truth-report.md), all of it in code we wrote
f. No empty frames on press and release (`page.rs`), and no restyling of the page when nothing needs it. Proved: the wait for a frame goes from 10.8 to 1.2 ms for clicks.
g. `soon()` in `app.rs` makes the worker sit out a frame while the mouse moves, and counts a frame that drew nothing. Not proved yet.
h. The worker draws twice for one click.
i. BENCHMARKS.md lines 23 and 33 are wrong.
