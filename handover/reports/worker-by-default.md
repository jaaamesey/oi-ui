## Answer

- **(a) Threaded scrolling on by default on Linux: yes, except for lists that scroll both ways for now.** About 75% sure.
  - The window already had a thread of its own before this work, and it gets the input itself. So a busy app can't stop scrolling, and there's no extra thread to pay for.
  - I read this in the code. I measured nothing on Linux.
- **(b) Threaded scrolling on by default on the web: no, not yet.** About 70% sure.
  - It only fully works with the app in a worker, so it follows from (c).
  - It also makes some of the slowness it's there to hide. It makes spreadsheet frames 2 to 3 times as long.
- **(c) The app in a worker by default on the web: no. Put the app on the page's thread, and let an app ask for the worker.** About 70% sure.
  - Everyone pays for the worker all the time. It only helps when the app is busy for longer than a frame.
  - In ordinary lists I never saw that, on this machine's processor.

**If "scrolling must survive a frozen app" has to be the default, keep the worker.** Without browser scroll containers, nothing else does it.

## The three ways

| | App in the worker (now) | Scrolling in the worker (the owner's idea) | No worker |
|---|---|---|---|
| App frozen, fling under way | goes on | goes on | stops |
| App frozen, new touch or wheel | works | waits | waits |
| Typing, clicks, copying, `window`, saving | by message | direct | direct |
| Pictures cross threads | always | always | never |

**The owner's idea makes sense for a different goal, and what you told them is right.** I froze a page for a second in Chromium:
- A canvas drawn by a worker kept moving, with 60 of 60 frames shown.
- Wheel turns made 209 to 506 ms into the freeze only reached the page after 1,020 ms.

**You left out four things:**
- A finger can't stop a fling while the app is frozen.
- If the app is slow but not frozen, dragging still only moves as often as the app gets round to it.
- Once a worker has the visible canvas, the page can't get it back. So every change goes through the worker, even with nothing scrolling.
- In its favour: app code gets `window` and `document` back, and saving happens at once again.

**My order for a default:** no worker, then the app in the worker, then scrolling in the worker. The last pays for a worker and still doesn't do what it was wanted for.

## What I measured

Software GPU, with a shader that only does a colour. "Before" is 3b4eb5f.

**Longest stretch the app's thread was busy.** This is processor time. Two runs each, while you were also building. A frame is 16.7 ms.

| | Before | Now, threaded off | Now, threaded on |
|---|---:|---:|---:|
| Feed, slow wheel | 4.0–4.6 ms | 2.9–3.0 | 4.1 |
| Feed, fast wheel | 6.0–8.0 | 5.5–5.7 | 5.6–6.6 |
| Sheet, sideways | 10–12 | 11 | **32–34** |
| Sheet, down fast | 22–32 | 23–26 | **53–62** |
| Sheet, sideways fast | 24–35 | 31–34 | **76–115** |

- **Other examples, now, one run each:** TodoMVC took 12 ms at most, components 8, gallery 2 and the REPL 15.
- **On a phone four times slower** (my estimate, not measured), a fast wheel in the feed would go over in about 1 to 15 of 150 frames.

**How much later things show.** My script never asked for a frame, and input came at random moments. "Late" means which of the browser's frames the picture got into.

| | Input to screen, now / before (120 each) | Late? (40 each) |
|---|---:|---|
| Type a letter | 17.6 / 17.2 ms | one frame, nearly always |
| Press from rest | 18.0 / 25.0 | no |
| Let go of a checkbox | 32.9 / 35.0 | about one frame |
| Move onto something | 20.0 / 20.6 | one frame, nearly always |

- **It isn't 1 time in 8, and it isn't your script either.**
  - Typing changes the browser's own text box, which uses up the frame. That happened 160 of 160 times.
  - Mouse moves arrive right at the start of a frame, so a picture that comes 2.5 ms later always misses it.
- **In total milliseconds nothing was slower here.** The old way of showing a picture seems to take longer on the software GPU, which hides the lost frame. A real GPU may show it.
- **Keep two doubts in mind:** the checkbox and mouse rows for "late" were taken while you were building. Safari hands out frames differently, and I haven't tried it.

## What I only read

- **The running cost, from BENCHMARKS.md:**
  - Toggling one takes 1.8 times the processor time, and most other things 1.1 to 1.6 times. Scrolling is about even.
  - The GPU process takes 180 MB instead of 80.
  - It starts about 170 ms later.
  - Those numbers mix the worker with the larger list picture. Nobody has measured them apart.
- **The code:** the web part is 3,716 lines against 2,551. Much of it keeps typing and focus in step across two threads.
- **Which lists get it:** only the largest one, and not if it has rounded corners, is see-through, or is inside another list that scrolls. So many real lists pay and get nothing.
- **Others:**
  - [Flutter](https://flutter.dev/blog/whats-new-in-flutter-3-29) moved apps back onto the main thread on phones. It named text input, accessibility and plugins as what the split had hurt.
  - [Flutter on the web](https://docs.flutter.dev/platform-integration/web/wasm) keeps the app on the page's thread and only draws in a worker.
  - [React Native](https://reactnative.dev/docs/the-new-architecture/landing-page) dropped its message bridge.
  - [Chrome](https://blog.google/chromium/smoother-scrolling-how-we-halved-scroll-jank-in-chrome-on-android/) does the opposite for scrolling, as it has to put up with any page's slow code.
  - A [proposal to send input straight to workers](https://github.com/WICG/input-for-workers) is archived.

## Corrections

- **"There was no threaded scrolling before" is wrong.** 3b4eb5f had it on the web, without a worker. It used a browser scroll container and stacked canvases, and was off by default. The owner has since ruled that out.
- **BENCHMARKS.md says "one to two frames later".** What I saw was none or about one.

## The strongest argument against me

A freeze in the middle of a scroll is far more noticeable than one frame of delay. Whoever writes a slow app won't know to turn the worker on. It's also built already, and it does what the owner asked for.

## What to do next

1. **Don't start over.** Keep the split into a page half and an app half, and make where the app half runs a choice at launch. On one thread, messages would go straight across.
   - They'd need a queue: today one that arrives while the other half is busy is silently dropped.
   - I haven't tried this. It does mean two ways to test.
2. **Turn threaded scrolling off for lists that scroll both ways,** on Linux too, until the extra cost is gone.
3. **Measure the worker and the larger list picture apart,** to know which one costs what.
4. **Try both builds on a real iPhone and a cheap Android.** The old examples are built in `SCRATCH/judge/old/dist`.

**I'd change my mind on (b) and (c) if, on a real phone:**
- ordinary lists often drop frames with the app on the page's thread and don't with the worker, and
- the worker costs little battery, and typing and dragging feel the same.

I changed nothing in the repository, and everything I started has stopped.
