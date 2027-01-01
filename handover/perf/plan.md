# Plan, written 2027-01-01 before any number of B was seen

**Compared:** A2 (1b52392) and B (5d262e0), which differ only in who draws. Both built by me from `git archive`, same script, same toolchain. OLD (3b4eb5f) and A on main (3080e0b) for reference, fewer runs of main. A2 also runs a second time under another name ("a2x"). Whatever differs between a2 and a2x is noise.

**How:** each run in a new browser and profile, same 900x700 screen, same real input events. Every round has all of them, in a new random order. A run is thrown away and done again if other programs used more than 0.15 of a core meanwhile.

**Measured, all from outside:**
1. Work, in processor ms (Linux's count for each thread, so no waiting in it), split into page thread, worker, rest of the page's process, graphics process, browser. What the software that stands in for a GPU uses is kept apart and not in the sum. For: a scroll step, a frame of a fling, a letter, adding, ticking, hovering, deleting, filtering, ticking all, a second of a blinking caret, a second of nothing, a first and a second visit.
2. Scrolling as it looks, from the pixels on the screen: frames missed while the list moves by itself, longest stand-still, blank. With the app idle, 80% busy, and frozen, and with the page's process 4 times slower.
3. How many frames later something shows. A count, apart from the times.
4. Memory (PSS) of page and graphics process.

**Shader:** work is measured with a shader that leaves out round corners and shadows, the same replacement in all of them, as the software GPU would otherwise drop frames and so hide work. A few runs with the real shader check that the order stays the same.

**Runs:** 6 rounds for a2, a2x, b, old. 2 for main. Each gives means over 4 to 40 actions.

**Counts as real:** B against A2 by the median of rounds, if (a) the difference is over 10%, (b) it's more than twice the one between a2 and a2x, and (c) B is on the same side of a2 in at least 5 of 6 rounds. For frames missed: a difference of 5 or more, and (c). Otherwise it's "no difference shown".

**What decides:** work for scrolling, typing, ticking and idle first; frames missed and blank while the app is busy or frozen second; memory and start third. B's main risk, the page thread's time for a frame, counts against it if the busiest 5% take over 4 ms here (16 ms on a phone 4 times slower).
Fri Jan  1 19:38:36 UTC 2027

## Changed after writing it, still before any number of B
- At the owner's wish item 1 goes first, for a2, a2x and b. The rest is a second report.
- A fling's work is divided by all new pictures seen on the screen from the first touch on, and its total is reported too, as the two needn't show equally many.
- The caret is watched for 4 s instead of 5.

## Changed before the rerun, Fri Jan  1 19:51:46 UTC 2027, with no number of the new B seen
- **The first table had two threads in the wrong place.** Threads of the graphics process were told apart by name. Two of the software GPU's own are just called "chrome", so they were counted as real graphics process work. Now it goes by the library a thread was started in (the outermost code on its stack), the same way for every version. Checked by stopping the threads while they work (pc.c): those two were only ever in libvk_swiftshader.so or the C library.
- What those two take is noted by itself ("queue"), and isn't in the sum. So the old sum is the new one plus that.
- From one run of 40 scroll steps: about 5.6 of A2's 8.6 ms and 4.9 of old B's 9.8 ms a step, that the first table called graphics process, was the software GPU. For the other actions the first runs didn't note it.
- Everything else stays: same actions, 6 rounds, a2, a2x and b mixed, and the same bar for what's real.
- A2 stays at 1b52392. The new B also has two small things on press and release that A2 doesn't (an empty frame and a class on the page's body), which aren't about who draws. To be named in the report.

## Fri Jan  1 19:59:51 UTC 2027, two rounds of the new B seen by nobody yet (say.py had only failed for lack of rounds)
- OLD joins the rounds at the owner's wish. The three-way rounds so far stay in one.jsonl and aren't used for the verdict. The verdict comes from 6 fresh rounds of old, a2, a2x and b in four.jsonl, by the same bar. OLD has no worker, so it's compared by page + worker and by everything without the software GPU.
