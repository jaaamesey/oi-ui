**Recommendation: send drawing instructions, not pictures. The app stays in a worker. The page scrolls and draws everything, on one canvas.**

Firefox scrolls much like this: a separate part moves the scroll boxes and redraws from instructions [1][2].

I only read code and docs. I built and measured nothing.

**How it works**
- **App (worker):** your code, layout, and rows made ready ahead. It sends only what changed, as plain data: boxes, text, letter shapes, images, and where fields and lists are.
- **Front (page):** input, the only scrolling engine, and the only renderer. It owns where every list is. The app can ask for a move, or say "rows above grew by this much".
- **Scrolling:** the front changes one number and redraws. It doesn't wait for the app.

**Your wishes**
- **Every list, corners, masks, glass, overlays:** yes. Today's limits come from stacking finished pictures. Here each frame is drawn whole, so future masks work too. The renderer already keeps a list's contents fixed and changes only its offset (checked). Lists inside lists, and lists in something see-through, don't work that way yet and must be added.
- **Freeze:** new touches, wheels, flings and scroll bar drags still work. Past the rows that are ready, it's blank. Taps and typing wait for the app.
- **Fast app:** scrolling is the same as ordinary scrolling. Anything the app works out from the scroll position can be a frame late.
- **Memory:** no list pictures, so I expect about the old level. Your benchmarks say 81 MB before and 180 now.
- **Typing:** no picture comes back, so usually no extra frame (I believe; test below).
- **Power:** it draws only when something moves or changes.
- **First visit:** I expect it between before (585 ms) and now (750 ms).

**What can't be had together**
- Browsers give touches only to the page; a proposal to change that exists [3]. So new scrolls during a freeze need the app off the page.
- **Your swap** (app on the page, drawing in a worker) is best for typing and the keyboard. But in a freeze, only flings already going carry on.
- **The price of mine:** the iPhone keyboard opens only if a field gets focus during the touch [4]. Tapping a visible field works, as the page knows where it is. A button that opens a *new* field must be marked as doing so, and an unmarked one may not open the keyboard.

I'd pay that. If you wouldn't, choose the swap. The split is the same, so most of the work carries over.

**Linux:** same front, in the window thread, with the same messages.
**Game Boy Advance:** same engine, called directly. It has no threads, so a slow app still stops scrolling there.

**The change**
- **Stays:** layout, rows, the scrolling feel, the shaders, the page's text fields.
- **Goes:** the three pictures, the "largest list" choice, the 2D canvas, the second copy of the physics, and the guess about taps near fields.
- **New:** sending frames as data, and lists inside lists.
- **Size:** large, roughly 3,000 lines touched (a guess). I'd expect less code at the end. It's not from scratch.

**Biggest risk:** the page now does the drawing work. On a real iPhone that, plus the trip to the worker, could make typing late or scrolling uneven.

**Smallest test, before building anything:** one throwaway page on your iPhone. A worker sends made-up instructions. The page draws a list in rounded corners under glass.
1. Freeze the worker for 5 seconds. Do new flings and the scroll bar stay smooth?
2. Tap a field. Does the keyboard open?
3. Type. Does each letter show in the same frame as with no worker?

If 1 fails, drop the idea. If only 2 or 3 fails, do the swap.

**Links**
[1] Firefox scrolling: https://source.firefox.dev/docs/gfx/AsyncPanZoom.html
[2] Firefox drawing without layers: https://hacks.mozilla.org/2017/10/the-whole-web-at-maximum-fps-how-webrender-gets-rid-of-jank/
[3] Input for workers, a proposal. I couldn't confirm its status, and believe no browser ships it: https://wicg.github.io/input-for-workers
[4] iPhone keyboard, Apple's answer from 2019 (the code here assumes the same): https://bugs.webkit.org/show_bug.cgi?id=195884