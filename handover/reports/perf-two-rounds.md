**Provisional, after 2 whole mixed rounds: no threading (OLD) does the least work for nearly everything. Pictures (A2) and instructions (B) do about the same work in the app, but B adds more in the graphics process.** My rule asks for 6 rounds, so nothing here is proven yet.

Processor ms for each action, with no waiting in it. Medians, with 1000 todos.

| | OLD, all | A2, all | B, all | OLD, page | A2, page + worker | B, page + worker |
|---|---:|---:|---:|---:|---:|---:|
| scroll step | 12.5 | 12.2 | 14.1 | 3.7 | 4.1 | 4.6 |
| fling, each frame | 5.9 | 6.3 | 7.6 | 1.6 | 2.4 | 2.5 |
| type a letter | 15.7 | 18.4 | 19.8 | 5.1 | 7.5 | 7.0 |
| add a todo | 34 | 36 | 40 | 11 | 13 | 15 |
| tick one (about 21 frames of fading) | 137 | 141 | 163 | 33 | 59 | 58 |
| hover a row | 11.8 | 13.4 | 13.2 | 3.0 | 5.2 | 4.8 |
| delete one | 18.0 | 21.6 | 22.1 | 7.4 | 9.7 | 10.6 |
| switch filter | 29.6 | 32.9 | 31.8 | 9.0 | 11.7 | 11.7 |
| tick all | 135 | 131 | 168 | 37 | 61 | 70 |
| a second of blinking caret | 22 | 23 | 27 | 5.4 | 7.3 | 7.3 |
| a second of nothing | 0.6 | 2.2 | 2.1 | 0.0 | 0.1 | 0.1 |

"All" is the whole browser without the software that stands in for a graphics card. A2 ran twice each round, to show the noise. Its "all" varied by 5 to 20% for most things.

**What it suggests**
- **What the worker costs:** page and worker together take 1.1 to 1.9 times OLD's page thread. Ticking one is the worst: 33 ms becomes 58 or 59. Scroll steps are the cheapest.
- **What it buys the page's own thread:** for a scroll step it takes 3.7 ms in OLD, 1.8 in A2 and 2.9 in B. For a tick it's 33, 22 and 34, so B saves nothing there.
- **The stand-in graphics card** did about twice as much for A2 as for B when scrolling, deleting and filtering, and about half to three quarters as much for typing, ticking one, hovering and the caret. B was within about a sixth of OLD for all but adding a todo, where it did about half as much again.

**What it doesn't show**
- **Why there's a worker at all:** scrolling while the app is busy or frozen. That's the third report, along with missed frames, a slower processor, memory and starting.
- **The real shader.** I left out round corners and shadows, the same way in all of them.

**What differs besides threading**
- **OLD is an older commit.** Its scrolling engine is an earlier one: the same throw went 1523 to 1595 pixels, against 1309 to 1439 in the other two. So compare its flings by frame, not by total.
- **OLD had an async scrolling switch of its own,** done by the browser without a worker. It was off by default and is off here. I haven't measured it on.
- **A2 and B differ only in who draws,** and in when B's two halves draw and send, apart from two small things on press and release that only B has.
- **They look the same:** the feed is the same in every pixel in A2 and B. In TodoMVC, B is the same as OLD in every pixel, and A2 differs from both in 831, mostly one line at the bottom edge. That's with my simpler shader.

**My last table was wrong in one place:** it counted some of the software graphics card as real work. This one doesn't, so don't compare the two.

**Still running by themselves:** the rest of the 6 rounds, about 11 minutes. Then the busy and frozen scrolling, and B and A2 with the app's async scrolling switch off. Please keep the machine free. Wake me in about 12 minutes for the final table and a verdict.
