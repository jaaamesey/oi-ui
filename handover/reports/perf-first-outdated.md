**Provisional: no winner yet. So far pictures (A2) takes less processor time for most things, and instructions (B) takes less for deleting and filtering.**

There were 2 rounds for TodoMVC (1000 todos) and only 1 for scrolling. My rule, set before I saw any of B's numbers, asks for 6 rounds before a difference counts as real. So nothing below is proven.

Processor ms for each action, with no waiting in it, lowest to highest run. A2 ran twice each round under two names, so its range includes the noise.

| | A2, all | B, all | A2, page + worker | B, page + worker |
|---|---:|---:|---:|---:|
| scroll step (1 round) | 16.9–18.4 | 19.4 | 4.0–4.4 | 4.6 |
| fling, each frame (1 round) | 7.6–8.7 | 15.6 | 2.3–2.6 | 2.7 |
| type a letter | 18–21 | 22–23 | 7 | 7 |
| add a todo | 32–40 | 39–42 | 12–13 | 12 |
| tick one (about 20 frames of fading) | 134–172 | 218–232 | 58 | 53 |
| hover a row | 14–16 | 17–20 | 5 | 5 |
| delete one | 31–38 | 25–30 | 11 | 10 |
| switch filter | 39–49 | 34–40 | 11–12 | 12 |
| tick all | 219–237 | 298–308 | 58–60 | 76 |
| a second of blinking caret | 24–29 | 32–34 | 7–8 | 6 |
| a second of nothing | 2.3–2.4 | 2.3 | 0.2 | 0.1 |

"All" is the page, worker, graphics process and browser. It leaves out the threads of the software that stands in for a graphics card. The last two columns are medians.

**What it suggests**
- **The app's side is about even.** Page and worker together take much the same in both, except for ticking all, where B takes more.
- **Nearly all of B's extra is in the graphics process.** A fling frame takes 11 ms there, against 3.5 to 4. B copies the whole canvas for every frame, even for a caret. I suspect that's part of it, but haven't checked that or whether A2 does the same.
- **B's page thread does more, as feared, but not much.** It takes 2.8 ms for a scroll step, against 1.8 to 2.0. The busiest 5% of 1/60 s slices in a fling took 2.0 ms, against 1.2. That's under the 4 ms I'd set as too much.

**What it doesn't show**
- **Real graphics cards or phones.** There's no graphics card here. The stand-in did about half as much for B when scrolling, deleting and filtering, and about 1.4 to 1.9 times as much for typing, hovering and ticking one. Some of its work may also be in the graphics process numbers above.
- **The real shader.** I used one without round corners and shadows, the same in both, or the stand-in would have dropped frames.
- **The main reason for B.** Scrolling while the app is busy or frozen, missed frames, a slower processor, memory, starting, and how many frames later something shows are all still to come. That could change the answer.
- **That both look the same.** After the same TodoMVC actions, 831 pixels differ, and I haven't looked into why. The feed stopped one pixel apart in one of the three runs, which was one of A2's own two, so that isn't down to the design.

**Was it fair?**
- **Same everything else:** I built both myself from their commits with the same script. The examples' code is identical, and so were the input, window size and machine. The order was mixed, and no run was disturbed by other programs.
- **B's supplied build was older than its commit**, so I used my own.
- **B really does run the app in a worker** and sends real frames as data. I saw nothing prepared in advance.
- **B is unfinished:** the page only scrolls the largest list by itself, and recovering a lost graphics device is bare-bones.
- **The tests can tell good from bad:** extra work, waste, memory and dropped frames that I added on purpose all showed up.

**If I had to pick on these numbers alone: A2, weakly.** I wouldn't decide until the frozen and busy app is measured, and B's graphics process time is explained.

The other rounds are still running and should take about 8 more minutes. Please build nothing until then. Results go to `SCRATCH/perf/one.jsonl`, and the rules are in `SCRATCH/perf/plan.md`.