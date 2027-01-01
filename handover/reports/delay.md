**Was the agent full of shit? Partly.** The new version really does show things later than the old one. The reasons you were given were mostly wrong. The 2 ms is real, but it isn't the delay. The delay is waiting for the next frame, and part of that is our own code.

## How I measured
I sent real mouse and key input at random moments and watched the screen's memory for the change. Nothing in the page asked for extra frames. I traced each step separately, in both builds. I used the benchmark's simple shader, as there's no graphics card here.

**From input to screen, median ms**

| | old | new | tries per build |
|---|---:|---:|---:|
| click, held 400 ms (three runs) | 17, 20, 18 | 20, 32, 26 | 12, 30, 30 |
| click, held 80 ms | 28 | 35 | 12 |
| letter | 17 | 25 | 12 |
| mouse move after a rest | 16 | 23 | 12 |
| mouse kept moving | 21 | 40 | 12 |
| selecting text, mouse kept moving | 15 | 56 | 9 |

These are small samples and they swing, so trust the direction more than the exact numbers. In a later run with other work on the machine, the held click came out even (25 old, 23 new). The other kinds I got for both builds were still slower in the new one.

## What actually happens
**Click**
1. Letting go makes our page code ask the browser for a frame.
2. That frame runs at once, with nothing new in it.
3. The picture comes back about 2 ms after the page hears of the click, just too late. It waits for the next frame.

This happened in 20 of 20 traced clicks. In a copy I stopped our code from asking for that frame, and from restyling the page when there's no need:
- Empty frames before the picture went from 20 of 20 to 0 of 12.
- The wait for a frame went from 10.8 to 1.2 ms. **So that cause is proved.**
- To the screen it took 24 and 25 ms, against 32 and 26 without the change, and 20 and 18 in the old build. So it gets part of the way back, and how much isn't settled.

**Letter:** the same miss, 20 of 20. Here the browser also needs a frame for its own text field, so that change won't fix typing.

**Mouse move:** the browser hands a move over inside a frame. The old app drew in that same frame. The worker's picture comes back after it, and needed another frame in all 20 traces.

**Mouse that keeps moving:** there's a second wait on top. The worker usually sits out a whole frame (16.8 ms) before it starts to draw. That's our own rule in `soon()`. I think this is the largest part, but I haven't proved it by changing it.

## Where the 2 ms goes
Median of 20 clicks:

| step | ms |
|---|---:|
| page hears it and tells the worker | 0.2 |
| message gets to the worker | 0.2 |
| worker handles the click, saves, lays out and prepares the drawing | 1.1 |
| picture taken and sent | 0.4 |
| message gets back | 0.2 (sometimes 6) |
| put on the canvas | 0.1 |
| **then it waits for the page's next frame** | **10.8 (0.5 to 16)** |
| browser puts it on the screen | about 7 |

The old app also took 1.7 ms from hearing the click to drawing. So the worker adds under 1 ms of actual steps. The software graphics isn't in the 2 ms, as nothing waits for it there. It does slow down the last row.

## The five claims
1. **"One to two frames later because of the worker": too simple.** It's under a frame for clicks, letters and single moves, about one for a moving mouse, and over two for selecting text.
2. **"2 ms, then it just misses the frame": true, but the evidence given was false.** "11 of 12" was how often it took 2 ms, not how often a frame was missed. "2 ms of extra steps" is wrong too: it's under 1 ms.
3. **"1 in 8", and "the test caused it": both false.** That script asks for no frames. Our own app does. For clicks and letters it missed every time.
4. **"Moves are nearly always a frame late, and faster code can't fix it": the first half is true, the second isn't shown.** Part of the delay is our own waiting. Whether the rest can be avoided in a browser, I don't know.
5. **"The app doesn't compute, it takes 0.06 ms": not shown, and misleading.** About half of the 2 ms is the worker handling the click and preparing the drawing. I didn't split that any further.

**On the later claim about `soon()`:** it says nothing about why quick clicks got slower, as the old build waited for a frame too. It does matter while the mouse keeps moving. There the old build drew in the same frame, and the worker has usually missed it.

## What I'd do, in this order
1. **Stop asking for empty frames on press and release.** `page.rs` lines 1150 and 1203, and the restyling at 1081 and 1091. Only do it when a list is moving or the page has elements of its own in there.
   - Gain: the wait drops from about 11 to 1 ms for clicks.
   - Size: about ten lines, low risk. Check scrollbars, flinging, and pages with their own elements.
   - It worked if a trace shows no empty frame between a click and its picture.
2. **Fix the worker's waiting.** `app.rs` line 721. Line 749 also counts a frame that drew nothing as a frame.
   - Gain: I expect up to a frame while the mouse moves. Not measured: I built it, but never got a usable run.
   - Size: small, medium risk, as it could draw too often.
   - It worked if a moving mouse no longer waits about 17 ms in the worker.
3. **In the same change, stop drawing twice for one click.** In the traces I read, the worker drew again about 1 ms after the first time. That's wasted work. Gain not measured.
4. **Then measure again on a real computer with a graphics card.** If selecting text is still over a frame behind the old version, try having the worker draw straight to the screen's canvas, or taking moves from the browser earlier (`pointerrawupdate`). I tried both in a small test, but the results were unusable. The first is a big change, so don't start it on a guess.
5. **Correct BENCHMARKS.md, lines 23 and 33.** "One to two frames later" is wrong for clicks and letters, and too kind for selecting text. "As it comes back from the worker as a picture" is the wrong reason. Line 23 compares with Solid and React, which I didn't measure.

**What I wouldn't do:** try to shave down the 2 ms. It isn't the problem. I also wouldn't throw out the worker yet. It's what keeps scrolling going while the app is busy, and some of the delay is our own bugs. If dragging is still clearly worse after steps 1 and 2, then it's fair to call the worker the wrong trade.

## What I don't know
- How it is on a real graphics card, a phone, a 120 Hz screen, or in Safari or Firefox.
- How much of the delay for typing and moving can't be avoided.
- Timings with the real shader: I have none to the screen.
- Everything I measured after about 19:05 was disturbed by other work on the machine. I've used none of it except the click result I named above.

I changed nothing in the repo, and everything I started is closed.