**Yes, there's stupid stuff in it.** None of it is scrolling by the DOM any more. That was at 3b4eb5f, as an option that was off (`web/apart.rs`, 479 lines), and this change deleted it. I only read code for this and ran nothing. Measured numbers are from the benchmarks. I approved the merge as correct and never asked whether the design was worth having. That was too lenient.

## The owner's three questions

**1. Why three hidden canvases?** Two have a reason. One is usually waste.
- **The list:** needed. It's the picture that gets moved.
- **What's behind:** needed, as the list is see-through and gets painted over the visible canvas. But only the part under the list is needed, and it keeps the whole screen.
- **What's in front:** needed only if something lies over the list. If nothing does, the app still draws an empty picture as large as the screen, sends it, and the page keeps it and never uses it (`stage/apart.rs` `take_apart`, `web/page.rs:540` and `601`). `Placed.front` already knows that it's empty. **Real, easy fix: don't make it.**
- Each also exists a second time in the app's worker, as the two can't share graphics memory. That comes with the worker.

**2. "Draw straight away if resting for 15 ms"** (`web/app.rs:720`). **Real, and the number is wrong.**
- **The reason is fair:** the worker waits for its next frame and then the page for its own, so drawing at once saves one wait.
- **15 is "just under a 60 Hz frame".** At 60 Hz, frames are 16.7 ms apart, so it counts as rested on nearly every frame. The frame already asked for still comes too, so something that moves can be drawn twice in one refresh.
- At 120 Hz it never applies during steady input, only after a pause of about two frames.
- **Instead, no timer:** draw at once if no picture is on its way, and otherwise when the page says it has shown the last one. `Took` nearly does that, but is sent on arrival. Sent from the page's own frame, it could replace the 15 ms, and probably the worker's own frame requests. Untested.

**3. Why isn't where the list is one central source?**
- **Two copies can't be avoided.** The app has to know where the list is to build its rows, and the two threads share nothing. **Both of them deciding can be.**
- Today the app's number counts, and the page adds the scrolls that the app hasn't heard of yet (`roll.rs:108`, `146`). That's sound, but it's the wrong way round for something the page moves.
- **Yes, the page could be the only one that decides.** It would say "it's at X", and the app would ask "go to this row" along with a picture. Rows added above need no request, as the start can already be any number.
- **What it takes:** everything in the app that scrolls that list (keys, showing what has focus, stopping at rows) has to become a request. So does handing over when a list starts or stops being apart. One counter stays, so that an old "at X" can't undo a newer request.
- **What it saves:** the list of unheard scrolls and adding them up is only some 40 lines. The real gain is getting rid of the second scrolling engine below.

## The rest, worst first

**Real**

1. **The worker is always on, and only busy apps gain from it.**
   - All it buys is that the largest list keeps scrolling while the app is stuck. Everything else still waits for the app.
   - Every app pays: one to two frames later, first shown after about 750 ms instead of 585, GPU process memory 180 MB instead of 80, and about 1,200 more lines in the web host.
   - `async_scroll` went from off to on for everyone (`window.rs:50`). Turning it off doesn't remove the worker.
   - **I'd have the app run on the page unless it asks for a worker, or drop the worker on the web.** That's the owner's call.

2. **It broke the iPhone keyboard, and covers that with a guess.**
   - Before, the app gave a field the focus during the tap. Now its answer comes after the tap.
   - So there's an invisible text field, `#oi-between`, focused on a double tap or if the tap seems "near" a field (`page.rs:1096`, `stage.rs` `is_by_field`).
   - A button that opens a dialog with a field may no longer open the keyboard. README:356 admits it. Copying can fail in Safari for the same reason.
   - **No better guess fixes this.** Only deciding during the tap does.

3. **Two scrolling engines.** `Roll` (`roll.rs`, about 540 lines without tests) does again what `Fling` and `stage.rs` do: dragging, throwing, bouncing, holding the bar.
   - They already differ. By the bar, `Fling` gives a little past the end and limits how hard it's thrown there (`scroll.rs:1189`). `Roll` does neither.
   - Lists that stop at rows, or that can be pulled, aren't scrolled apart, and that's largely because `Roll` can't do either.
   - **Have one engine on plain numbers, used by both.**

4. **What's in a text field is kept on both sides and merged** (`page.rs:86`, `app.rs:54`, `rebase` in `input.rs:543`). Undo pressed while the app is behind is thrown away (`page.rs:1548`). It comes with the worker. At the least, undo should wait rather than vanish.

5. **`LATEST` 300 ms and `RESTED` 500 ms** (`stage/apart.rs:125`). They're guesses about when to draw the part of the list that's out of view. Raising `LATEST` without limit changed nothing in my earlier benchmark. **Take the whole postponing out, measure, and only put it back if it pays.**

**Real but small**

6. **Lists with rounded corners are never scrolled apart** (`paint/apart.rs:28`). That's only unfinished. Nothing tells the developer why a list isn't.
7. **Two small changes far apart send everything between them,** as only one rectangle is kept (`gpu.rs:1850`).

**Only looks stupid**
- **`AT_ONCE` = 2:** nothing else stops pictures from piling up. The timer-free rule above could replace half of it.
- **Leaving out** lists with glass, masks or the page's own elements: they'd look wrong.

**Taste**
- Seven counters in the page for what has been heard. They're needed as it stands, but hard to follow.

## What I'd do

- **Now:** the empty front picture, the 15 ms, the lost undo, and trying it without `LATEST` and `RESTED`.
- **Then the owner decides on the worker.** If it goes, 2 and 4 go with it. If it stays, do 3 along with the page deciding where the list is.