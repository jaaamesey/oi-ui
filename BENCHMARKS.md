# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- Times are ms of the processor: everything the page's own process does for it, on all its threads. That's script, style, layout and working out what to draw, and for oi-ui its worker and what it makes ready ahead of time.
- **Waiting for the screen isn't in it, nor is drawing.** All three leave drawing to the GPU process, and there was no GPU, only software that pretends to be one. Nothing here says how fast any of them draw on a real one.
- Each app was measured twice, in a browser of its own each time. It's the median of it all, with the least and the most in brackets.
- **page process** and **GPU process** are all their private memory, so DOM, wasm, JS and pictures are counted alike.
- **oi before** is 3b4eb5f, from before the app had a worker and lists scrolled by themselves, measured the same day.
- Measured 2027-01-01 on 4 cores of a Xeon at 2.8GHz. No phone has been measured yet.

## In short

- **At 1000 todos it does less than they do for most things:** a tenth for toggling all, half for deleting one, and about two thirds for scrolling and switching the filter, or less. Adding one is about even, toggling one takes a third more, and typing 1.6 to 2 times theirs.
- **At 100 todos it does more for most things:** 1.4 to 2.1 times theirs for typing, adding, toggling or filtering, and 15 to 40% more for deleting one and scrolling. Toggling all takes half.
- What it does hardly grows with the list, as it only builds the rows near the screen. The DOM apps use TodoMVC's official stylesheet, with no list virtualisation.
- **It downloads 757 KiB gzipped, against 11 (Solid) and 71 (React).** That includes the English font. The first Arabic adds about 570 KB.
- **Starting takes more:** 118 to 134 ms, against 37 to 102. Before it shows anything it also draws with every shader once, which isn't in that.
- **Page and GPU process together take more memory:** 2.3 times theirs at 100 todos, and 1.6 times at 1000.
- **Without a GPU it's slow.** In the software one here, filling the screen with a plain box took 49 ms with our shader, which handles everything there is, and 1.4 ms with one that only does a colour.

## What the worker costs

A busy app no longer stops scrolling. In return, against how it was before:

- Toggling one takes 15 to 25% more, typing about 15%, and starting 30 to 40%. Deleting one takes 10 to 15% more, and the rest is about even or less.
- What's done shows about a frame later, as it comes back from the worker as a picture.
- The GPU process takes twice the memory, as the list is a picture of its own that reaches a screen further on either side. The page's takes 41 MB instead of 31 to 33.
- It downloads 51 KiB more.

## 1000 todos

| 1000 todos | oi | oi before | solid | react |
|---|---:|---:|---:|---:|
| start | 134.4 (104–218) | 98.0 (74–198) | 102.3 (80–127) | 94.0 (87–141) |
| type a letter | 8.4 (6–13) | 7.2 (5–18) | 4.3 (4–8) | 5.2 (4–9) |
| add a todo | 15.8 (12–26) | 16.7 (12–52) | 17.8 (13–69) | 14.0 (9–17) |
| toggle one | 45.3 (41–58) | 36.2 (30–43) | 34.4 (31–39) | 33.3 (28–39) |
| switch filter | 14.9 (11–19) | 14.1 (9–24) | 25.0 (19–36) | 41.4 (22–67) |
| toggle all | 22.0 (15–36) | 32.6 (18–39) | 191.8 (138–221) | 223.0 (158–253) |
| delete one | 12.8 (9–18) | 11.1 (8–22) | 24.1 (21–31) | 21.5 (19–22) |
| scroll 30 frames | 116.9 (105–129) | 122.3 (116–133) | 166.3 (156–170) | 184.3 (178–190) |
| wasm memory MB | 3.1 | 2.7 | – | – |
| page process MB | 41.4 | 30.9 | 80.0 | 72.8 |
| GPU process MB | 182.6 | 86.7 | 63.9 | 63.1 |

## 100 todos

| 100 todos | oi | oi before | solid | react |
|---|---:|---:|---:|---:|
| start | 118.2 (94–193) | 90.8 (67–185) | 37.0 (36–61) | 46.9 (44–88) |
| type a letter | 7.7 (7–11) | 6.8 (5–12) | 3.6 (3–4) | 4.9 (4–5) |
| add a todo | 12.7 (11–23) | 15.4 (11–45) | 8.2 (7–9) | 9.4 (8–10) |
| toggle one | 42.0 (39–51) | 36.6 (30–43) | 22.0 (19–25) | 25.6 (21–29) |
| switch filter | 14.0 (8–19) | 12.9 (8–25) | 9.0 (7–11) | 9.3 (8–11) |
| toggle all | 25.3 (18–32) | 28.7 (18–35) | 46.6 (42–54) | 53.0 (48–59) |
| delete one | 12.1 (9–15) | 10.9 (8–27) | 9.0 (8–14) | 9.7 (8–11) |
| scroll 30 frames | 114.5 (103–121) | 118.6 (110–139) | 83.4 (75–93) | 97.5 (84–107) |
| wasm memory MB | 2.9 | 2.5 | – | – |
| page process MB | 41.1 | 33.2 | 33.7 | 34.7 |
| GPU process MB | 180.7 | 83.9 | 63.7 | 63.8 |

## Without a browser

`cargo run --release -p todomvc --features headless --bin bench`, 1000 todos:

```
1000 todos
                  a frame ms    all ms  computations   allocations  ahead ms  computations   allocations
start                  1.581     1.655           798         10047     0.615           470          2644
type a letter          0.019     0.022             6            31     0.000             0             0
move the mouse         0.003     0.008             0             7     0.000             0             0
toggle one             0.061     0.549           162          2530     0.000             0             0
scroll one frame       0.031     0.045             7            98     0.027            15           106
resize                 0.332     0.370           333           921     0.000             0             0
toggle all             0.124     2.121          1967          7654     0.000             0             0
filter                 0.132     0.253           172           302     0.000             0             0
memory                1134.7 KiB, 1.1 a row
```

Computations are the same with 100 todos as with 1000.

## Catching regressions

Wall-clock times on shared CI machines swing too much to fail a build on. The usual answer is to gate on numbers that don't: `bench check` compares computations, allocations, bytes of memory and wasm size with [`bench/baseline.txt`](bench/baseline.txt), and fails when one is over 5% worse. If a cost is worth it, `bench save` accepts it and the diff shows what it was. CI runs this on every push. The browser table is for people, before a release.

## The DOM mirror

It's off until a screen reader's user presses "Enable accessibility". What describing the interface to them costs, with 1000 todos and 96 elements mirrored. Main-thread CPU with it on and off, from `node tools/mirror-cost.mjs`, in a slow virtual machine, and from before the app had a worker:

| | on | off |
|---|---:|---:|
| type a letter | 5.0 ms | 4.8 ms |
| toggle one | 16.3 ms | 16.5 ms |
| switch filter | 3.5 ms | 0.7 ms |
| scroll for a second | 61 ms | 63 ms |

While things move it's brought up to date seven times a second rather than every frame, and while something scrolls, not until it stops: at 120 frames a second even that often could be seen.
