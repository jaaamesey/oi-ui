# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- **cpu** is main-thread work: script, style, layout, paint. Raster happens in the GPU process and isn't in it.
- The time without "cpu" runs from the input event to the next finished frame. Each is a median of 3 to 7, and the tables have the mean of two runs.
- **page process** is all private memory of the tab, so DOM, wasm and JS are counted alike.
- Measured 2026-12-28 on 4 cores of a Xeon at 2.8GHz with **no GPU**. WebGPU ran in software, so `start`, `scroll` and `GPU process` say little about real devices. No phone has been measured yet.
- `bench.mjs` measures differently since: it counts processor time on all threads. None of these numbers are from that yet.
- **oi, 23 Dec** is commit `d837378`, measured again on the same machine. It still built every row and mirrored the interface to the DOM.

## In short

- **It downloads 667 KB gzipped, against 11 KB (Solid) and 71 KB (React).** That includes the English font. It was down to about 380 KB later on 23 December, and has grown since. The first Arabic adds about 570 KB.
- **It starts slower: about 750 ms until something shows, against 50 to 150.** Around 700 of that is drawing with every shader once before the first frame, so none holds up a later one. That ran in software here, and hasn't been measured on a GPU. Its CPU time is less than theirs at 1000 todos, and twice theirs at 100.
- At 1000 todos it takes the least CPU for everything but typing a letter, which is close. Scrolling takes about 40% of theirs, and toggling all about 6%.
- At 100 todos it's about even. Typing takes about 2 ms more, and scrolling 10 to 20% more.
- **Toggling one takes about 4 times the CPU it did**, as the tick is animated now: about 22 frames rather than 1.
- Memory hardly grows with the list: page and GPU process together take 15% less than theirs at 1000 todos, and 17% more at 100.
- The DOM apps use TodoMVC's official stylesheet, with no list virtualisation. oi-ui only builds the rows near the screen.

## 1000 todos

| 1000 todos | oi | oi, 23 Dec | solid | react |
|---|---:|---:|---:|---:|
| start ms | 754.1 | 170.7 | 98.4 | 145.7 |
| start cpu ms | 69.4 | 141.1 | 89.1 | 74.2 |
| type a letter ms | 3.6 | 5.1 | 3.1 | 3.5 |
| type a letter cpu ms | 5.4 | 6.6 | 4.5 | 5.1 |
| add a todo ms | 14.2 | 9.9 | 12.6 | 11.2 |
| add a todo cpu ms | 9.7 | 13.6 | 14.1 | 12.6 |
| toggle one ms | 11.4 | 7.2 | 14.8 | 14.0 |
| toggle one cpu ms | 26.6 | 7.4 | 44.2 | 44.5 |
| toggle all ms | 20.9 | 17.2 | 63.2 | 98.2 |
| toggle all cpu ms | 17.2 | 11.5 | 303.2 | 316.8 |
| delete one ms | 12.8 | 16.6 | 25.1 | 22.9 |
| delete one cpu ms | 7.9 | 14.9 | 28.8 | 27.9 |
| switch filter ms | 2.1 | 5.7 | 8.2 | 8.9 |
| switch filter cpu ms | 3.1 | 6.7 | 11.8 | 12.1 |
| scroll 30 frames ms | 30.2 | 96.5 | 45.6 | 47.2 |
| scroll 30 frames cpu ms | 100.7 | 243.1 | 252.2 | 268.3 |
| JS heap MB | 3.4 | 4.0 | 8.1 | 7.9 |
| wasm memory MB | 2.7 | 21.8 | – | – |
| page process MB | 33.0 | 58.1 | 73.1 | 71.0 |
| GPU process MB | 82.7 | 68.5 | 63.2 | 63.7 |

## 100 todos

| 100 todos | oi | oi, 23 Dec | solid | react |
|---|---:|---:|---:|---:|
| start ms | 736.7 | 120.0 | 52.7 | 86.2 |
| start cpu ms | 66.3 | 67.5 | 30.6 | 33.7 |
| type a letter ms | 4.0 | 5.4 | 2.5 | 2.9 |
| type a letter cpu ms | 5.8 | 6.0 | 3.2 | 3.8 |
| add a todo ms | 10.3 | 6.3 | 8.5 | 10.9 |
| add a todo cpu ms | 8.6 | 9.4 | 6.9 | 7.6 |
| toggle one ms | 10.8 | 4.8 | 8.4 | 10.7 |
| toggle one cpu ms | 26.4 | 5.6 | 19.9 | 21.2 |
| toggle all ms | 19.6 | 9.2 | 14.4 | 23.2 |
| toggle all cpu ms | 15.4 | 6.2 | 54.6 | 58.7 |
| delete one ms | 16.4 | 10.3 | 13.8 | 9.2 |
| delete one cpu ms | 7.3 | 11.1 | 8.8 | 9.6 |
| switch filter ms | 2.0 | 2.8 | 1.9 | 2.1 |
| switch filter cpu ms | 2.9 | 4.0 | 3.5 | 3.8 |
| scroll 30 frames ms | 33.2 | 137.4 | 41.8 | 43.2 |
| scroll 30 frames cpu ms | 93.7 | 226.2 | 76.9 | 83.8 |
| JS heap MB | 3.4 | 4.0 | 4.2 | 4.8 |
| wasm memory MB | 2.4 | 4.2 | – | – |
| page process MB | 32.4 | 38.0 | 34.5 | 35.5 |
| GPU process MB | 83.3 | 71.9 | 63.6 | 63.1 |

## Without a browser

`cargo run --release -p todomvc --features headless --bin bench`, 1000 todos:

```
1000 todos
                          ms  computations   allocations
start                  2.730           994         11926
type a letter          0.024             6            31
move the mouse         0.008             0             7
toggle one             0.646           162          2530
scroll one frame       0.099            28           216
resize                 0.542           387           996
toggle all             3.933          2490          7992
filter                 0.520           209           321
memory                1045.6 KiB, 1.0 a row
```

Computations are the same with 100 todos as with 1000.

## Catching regressions

Wall-clock times on shared CI machines swing too much to fail a build on. The usual answer is to gate on numbers that don't: `bench check` compares computations, allocations, bytes of memory and wasm size with [`bench/baseline.txt`](bench/baseline.txt), and fails when one is over 5% worse. If a cost is worth it, `bench save` accepts it and the diff shows what it was. CI runs this on every push. The browser table is for people, before a release.

## The DOM mirror

It's off until a screen reader's user presses "Enable accessibility". What describing the interface to them costs, with 1000 todos and 96 elements mirrored. Main-thread CPU with it on and off, from `node tools/mirror-cost.mjs`, in a slow virtual machine:

| | on | off |
|---|---:|---:|
| type a letter | 5.0 ms | 4.8 ms |
| toggle one | 16.3 ms | 16.5 ms |
| switch filter | 3.5 ms | 0.7 ms |
| scroll for a second | 61 ms | 63 ms |

While things move it's brought up to date seven times a second rather than every frame, and while something scrolls, not until it stops: at 120 frames a second even that often could be seen.
