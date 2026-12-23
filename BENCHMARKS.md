# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- **cpu** is main-thread work: script, style, layout, paint. Raster happens in the GPU process and isn't in it.
- The time without "cpu" runs from the input event to the next finished frame, median of 3 to 7.
- **page process** is all private memory of the tab, so DOM, wasm and JS are counted alike.
- Measured 2026-12-23 on a 4-core Xeon at 2.1GHz with **no GPU**. WebGPU ran in software, so `start`, `scroll` and `GPU process` say little about real devices. No phone has been measured yet.

## In short

- **It downloads about 1 MB gzipped, against 11 KB (Solid) and 71 KB (React).** 150 of that is fonts; most of the rest is text shaping and font parsing.
- Toggling takes the least work at either size. Typing, adding and deleting are close between all three, and at 100 todos the DOM apps are a little ahead.
- **Scrolling costs more**: about 3× their main-thread work at 100 todos, 15% more at 1000. That's roughly 6 ms a frame here.
- **It starts slower**: about 2× their CPU. The adapter request alone took 150 ms here, in software.
- Memory, page and GPU process together: 3 to 6% less than theirs at 1000 todos, 18% more at 100.
- The DOM apps use TodoMVC's official stylesheet, with no list virtualisation. oi-ui builds and lays out every row too, but only paints and describes those near the screen.

## 1000 todos
| 1000 todos | oi | solid | react |
|---|---:|---:|---:|
| start ms | 173.1 | 83.8 | 125.4 |
| start cpu ms | 136.1 | 67.5 | 55.3 |
| type a letter ms | 3.8 | 3.3 | 3.9 |
| type a letter cpu ms | 5.8 | 4.6 | 5.2 |
| add a todo ms | 15.7 | 10.5 | 11.6 |
| add a todo cpu ms | 12.9 | 13.7 | 9.9 |
| toggle one ms | 6.8 | 9.6 | 13.3 |
| toggle one cpu ms | 7.0 | 29.4 | 30.0 |
| toggle all ms | 15.9 | 48.5 | 79.7 |
| toggle all cpu ms | 12.4 | 193.4 | 218.3 |
| delete one ms | 11.8 | 24.1 | 18.3 |
| delete one cpu ms | 13.2 | 28.0 | 20.3 |
| switch filter ms | 5.4 | 8.6 | 8.5 |
| switch filter cpu ms | 6.6 | 13.4 | 12.6 |
| scroll 30 frames ms | 74.5 | 44.9 | 46.9 |
| scroll 30 frames cpu ms | 204.4 | 177.0 | 174.2 |
| JS heap MB | 4.0 | 8.1 | 7.9 |
| wasm memory MB | 21.4 | – | – |
| page process MB | 57.3 | 77.2 | 72.0 |
| GPU process MB | 74.3 | 62.6 | 63.0 |

## 100 todos
| 100 todos | oi | solid | react |
|---|---:|---:|---:|
| start ms | 198.6 | 53.8 | 68.5 |
| start cpu ms | 58.0 | 30.0 | 26.0 |
| type a letter ms | 3.9 | 2.8 | 3.1 |
| type a letter cpu ms | 6.3 | 3.5 | 3.8 |
| add a todo ms | 10.3 | 8.9 | 9.8 |
| add a todo cpu ms | 9.8 | 6.6 | 7.7 |
| toggle one ms | 3.4 | 6.3 | 7.9 |
| toggle one cpu ms | 4.1 | 15.0 | 13.4 |
| toggle all ms | 7.9 | 21.3 | 17.1 |
| toggle all cpu ms | 5.2 | 40.3 | 43.0 |
| delete one ms | 13.0 | 12.3 | 8.5 |
| delete one cpu ms | 10.5 | 8.0 | 8.7 |
| switch filter ms | 2.0 | 1.8 | 2.6 |
| switch filter cpu ms | 3.0 | 3.5 | 4.4 |
| scroll 30 frames ms | 78.0 | 42.1 | 42.2 |
| scroll 30 frames cpu ms | 181.2 | 64.0 | 75.5 |
| JS heap MB | 4.0 | 4.2 | 4.9 |
| wasm memory MB | 4.2 | – | – |
| page process MB | 38.9 | 34.5 | 35.5 |
| GPU process MB | 77.1 | 63.5 | 63.4 |

## Without a browser

`cargo run --release -p todomvc --features headless --bin bench`, 1000 todos:

```
1000 todos
                          ms  computations   allocations
start                 37.049         16652        213285
type a letter          0.056             3            66
move the mouse         0.003             0             6
toggle one             1.410           115          3195
scroll one frame       0.110            15           139
resize                 3.531          5133         14773
toggle all             6.850          4329         16041
filter                 1.186            12          2479
memory               25269.1 KiB, 25.3 a row
```

Typing, hovering and scrolling cost the same with 100 todos as with 1000.

## Catching regressions

Wall-clock times on shared CI machines swing too much to fail a build on. The usual answer is to gate on numbers that don't: `bench check` compares computations, allocations, bytes of memory and wasm size with [`bench/baseline.txt`](bench/baseline.txt), and fails when one is over 5% worse. If a cost is worth it, `bench save` accepts it and the diff shows what it was. CI runs this on every push. The browser table is for people, before a release.
