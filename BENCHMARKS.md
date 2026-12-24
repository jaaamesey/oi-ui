# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- **cpu** is main-thread work: script, style, layout, paint. Raster happens in the GPU process and isn't in it.
- The time without "cpu" runs from the input event to the next finished frame, median of 3 to 7.
- **page process** is all private memory of the tab, so DOM, wasm and JS are counted alike.
- Measured 2026-12-23 on a 4-core Xeon at 2.1GHz with **no GPU**. WebGPU ran in software, so `start`, `scroll` and `GPU process` say little about real devices. No phone has been measured yet.

## In short

- **It downloads about 380 KB gzipped, against 11 KB (Solid) and 71 KB (React).** Some 40 of that is the English font. The first Arabic adds about 570 KB, the first Japanese sentence a few hundred.
- Toggling takes the least work at either size. At 1000 todos deleting and filtering do too, and typing and adding are close.
- **At 100 todos typing and deleting take about 1.5 to 2× the DOM apps' CPU**, a few milliseconds more.
- **Scrolling costs more**: nearly 3× their main-thread work at 100 todos, 30 to 40% more at 1000. That's roughly 6 ms a frame here, and frames also arrived 2 to 4× later, on a software GPU.
- **It starts slower**: about 2× their CPU, and 2 to 3× as long until something shows. The adapter request alone took 150 ms here, in software.
- Memory, page and GPU process together: 3 to 5% less than theirs at 1000 todos, 12% more at 100.
- The DOM apps use TodoMVC's official stylesheet, with no list virtualisation. oi-ui only builds the rows near the screen. The figures below are from before it did, when it built and laid out every row.

## 1000 todos

| 1000 todos | oi | solid | react |
|---|---:|---:|---:|
| start ms | 263.3 | 88.0 | 140.3 |
| start cpu ms | 120.2 | 65.2 | 58.9 |
| type a letter ms | 5.9 | 3.7 | 3.3 |
| type a letter cpu ms | 5.9 | 4.1 | 5.2 |
| add a todo ms | 9.4 | 16.3 | 8.0 |
| add a todo cpu ms | 12.4 | 12.9 | 10.1 |
| toggle one ms | 6.5 | 13.8 | 11.7 |
| toggle one cpu ms | 6.2 | 26.3 | 27.5 |
| toggle all ms | 14.4 | 42.3 | 74.2 |
| toggle all cpu ms | 9.4 | 167.8 | 190.3 |
| delete one ms | 14.7 | 19.5 | 14.9 |
| delete one cpu ms | 12.2 | 22.2 | 18.1 |
| switch filter ms | 5.4 | 8.2 | 7.3 |
| switch filter cpu ms | 6.2 | 11.7 | 10.7 |
| scroll 30 frames ms | 104.4 | 34.6 | 44.5 |
| scroll 30 frames cpu ms | 186.9 | 131.3 | 144.3 |
| JS heap MB | 4.1 | 8.2 | 7.9 |
| wasm memory MB | 21.8 | – | – |
| page process MB | 57.5 | 72.6 | 70.3 |
| GPU process MB | 71.3 | 63.4 | 62.8 |

## 100 todos

| 100 todos | oi | solid | react |
|---|---:|---:|---:|
| start ms | 222.9 | 65.8 | 93.9 |
| start cpu ms | 56.9 | 28.6 | 25.7 |
| type a letter ms | 6.0 | 2.5 | 3.1 |
| type a letter cpu ms | 6.0 | 3.2 | 3.7 |
| add a todo ms | 5.5 | 9.5 | 4.4 |
| add a todo cpu ms | 8.9 | 6.2 | 7.3 |
| toggle one ms | 5.1 | 10.6 | 8.8 |
| toggle one cpu ms | 4.8 | 15.4 | 13.8 |
| toggle all ms | 7.1 | 16.9 | 16.4 |
| toggle all cpu ms | 5.5 | 32.8 | 38.8 |
| delete one ms | 15.3 | 11.4 | 11.0 |
| delete one cpu ms | 10.8 | 7.7 | 7.0 |
| switch filter ms | 3.4 | 1.9 | 1.9 |
| switch filter cpu ms | 3.5 | 3.7 | 3.6 |
| scroll 30 frames ms | 93.7 | 41.1 | 24.7 |
| scroll 30 frames cpu ms | 177.2 | 60.0 | 67.1 |
| JS heap MB | 4.1 | 4.2 | 4.8 |
| wasm memory MB | 4.2 | – | – |
| page process MB | 39.2 | 34.9 | 35.5 |
| GPU process MB | 71.4 | 63.6 | 63.5 |

## Without a browser

`cargo run --release -p todomvc --features headless --bin bench`, 1000 todos:

```
1000 todos
                          ms  computations   allocations
start                 22.025         16668        167500
type a letter          0.068             5            64
move the mouse         0.003             0             6
toggle one             1.171           113          3180
scroll one frame       0.105            15           149
resize                 3.353          5152         14715
toggle all             2.890          2671          9744
filter                 1.300            13          2481
memory               19249.4 KiB, 19.2 a row
```

Typing, hovering and scrolling cost the same with 100 todos as with 1000.

## Catching regressions

Wall-clock times on shared CI machines swing too much to fail a build on. The usual answer is to gate on numbers that don't: `bench check` compares computations, allocations, bytes of memory and wasm size with [`bench/baseline.txt`](bench/baseline.txt), and fails when one is over 5% worse. If a cost is worth it, `bench save` accepts it and the diff shows what it was. CI runs this on every push. The browser table is for people, before a release.

## The DOM mirror

It's off until a screen reader's user presses "Enable accessibility". What describing the interface to them costs, with 1000 todos and 96 elements mirrored. Main-thread CPU with it on and off, from `node tools/mirror-cost.mjs`, in a slow virtual machine:

| | on | off |
|---|---:|---:|
| type a letter | 5.1 ms | 4.8 ms |
| toggle one | 17.6 ms | 17.2 ms |
| switch filter | 7.0 ms | 0.5 ms |
| scroll for a second | 88 ms | 49 ms |

While things move it's brought up to date seven times a second rather than every frame, and while something scrolls, not until it stops: at 120 frames a second even that often could be seen. The scrolling figure is from before that.
