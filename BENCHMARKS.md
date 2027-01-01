# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- **cpu** is script, style, layout and paint, in the page and in the app's worker. Raster happens in the GPU process and isn't in it. Nor is what oi-ui does ahead of time, which nobody waits for: up to 9 ms after starting or scrolling.
- The time without "cpu" runs from the input event to the next finished frame, which for oi-ui has to be one with a new picture from the app. Each is a median of 3 to 7, and the tables have the mean of two runs.
- **page process** is all private memory of the tab, so DOM, wasm and JS are counted alike.
- Measured 2027-01-01 on 4 cores of a Xeon at 2.8GHz with **no GPU**. WebGPU ran in software, so all times without "cpu" and `GPU process` say little about real devices. No phone has been measured yet.
- **oi, 28 Dec** is from before the app had a worker and lists scrolled by themselves. The machine was slower that day: Solid and React took up to twice as long as now, so it can't be compared with the rest directly.

## In short

- **It downloads 780 KB gzipped, against 11 KB (Solid) and 71 KB (React).** That includes the English font. The first Arabic adds about 570 KB.
- **It starts slower: 630 to 740 ms until something shows, against 40 to 90.** Most of that is drawing with every shader once before the first frame, so none holds up a later one.
- At 1000 todos toggling all takes 8% of their CPU, switching the filter half, and scrolling 70%. Adding a todo and toggling one are about even, and typing takes 2 to 3 ms more.
- At 100 todos it takes more CPU for most things: 40 to 65% more for scrolling, 70 to 80% more for toggling one. Only toggling all takes less.
- **What's typed shows 17 to 24 ms later, against 2 to 3.** It goes to the worker and comes back as a picture, which is about a frame more than without one. In return a busy app no longer stops scrolling.
- **Page and GPU process together take more memory:** 2.3 times theirs at 100 todos, and 1.6 times at 1000. The GPU process takes twice what it did, as the list is a picture of its own that reaches a screen further on either side.
- The DOM apps use TodoMVC's official stylesheet, with no list virtualisation. oi-ui only builds the rows near the screen.

## 1000 todos

| 1000 todos | oi | oi, 28 Dec | solid | react |
|---|---:|---:|---:|---:|
| start ms | 633.2 | 754.1 | 72.8 | 90.8 |
| start cpu ms | 59.6 | 69.4 | 55.0 | 48.5 |
| type a letter ms | 23.9 | 3.6 | 3.0 | 3.0 |
| type a letter cpu ms | 6.7 | 5.4 | 3.8 | 4.7 |
| add a todo ms | 30.3 | 14.2 | 11.1 | 7.8 |
| add a todo cpu ms | 11.3 | 9.7 | 11.9 | 9.8 |
| toggle one ms | 26.4 | 11.4 | 11.6 | 10.9 |
| toggle one cpu ms | 22.6 | 26.6 | 27.3 | 23.7 |
| toggle all ms | 31.6 | 20.9 | 38.5 | 57.8 |
| toggle all cpu ms | 14.7 | 17.2 | 180.2 | 193.9 |
| delete one ms | 56.5 | 12.8 | 14.9 | 13.5 |
| delete one cpu ms | 10.1 | 7.9 | 18.1 | 16.9 |
| switch filter ms | 14.4 | 2.1 | 7.0 | 6.6 |
| switch filter cpu ms | 4.6 | 3.1 | 9.3 | 9.1 |
| scroll 30 frames ms | 64.8 | 30.2 | 41.7 | 44.1 |
| scroll 30 frames cpu ms | 93.8 | 100.7 | 135.1 | 131.1 |
| JS heap MB | 3.3 | 3.4 | 8.2 | 7.9 |
| wasm memory MB | 3.1 | 2.7 | – | – |
| page process MB | 45.0 | 33.0 | 74.2 | 73.3 |
| GPU process MB | 173.9 | 82.7 | 64.0 | 64.6 |

## 100 todos

| 100 todos | oi | oi, 28 Dec | solid | react |
|---|---:|---:|---:|---:|
| start ms | 735.2 | 736.7 | 37.5 | 59.1 |
| start cpu ms | 43.9 | 66.3 | 23.5 | 23.8 |
| type a letter ms | 17.4 | 4.0 | 2.2 | 2.5 |
| type a letter cpu ms | 6.2 | 5.8 | 2.8 | 3.2 |
| add a todo ms | 25.6 | 10.3 | 9.1 | 8.9 |
| add a todo cpu ms | 9.7 | 8.6 | 5.5 | 5.7 |
| toggle one ms | 17.2 | 10.8 | 7.4 | 8.8 |
| toggle one cpu ms | 20.8 | 26.4 | 11.6 | 12.2 |
| toggle all ms | 18.0 | 19.6 | 9.7 | 12.9 |
| toggle all cpu ms | 13.9 | 15.4 | 33.0 | 38.1 |
| delete one ms | 42.0 | 16.4 | 10.4 | 11.4 |
| delete one cpu ms | 9.1 | 7.3 | 6.2 | 7.2 |
| switch filter ms | 14.5 | 2.0 | 1.5 | 2.0 |
| switch filter cpu ms | 4.7 | 2.9 | 3.0 | 3.8 |
| scroll 30 frames ms | 53.2 | 33.2 | 42.1 | 40.9 |
| scroll 30 frames cpu ms | 87.2 | 93.7 | 52.6 | 61.7 |
| JS heap MB | 3.3 | 3.4 | 4.2 | 4.9 |
| wasm memory MB | 2.8 | 2.4 | – | – |
| page process MB | 46.7 | 32.4 | 35.7 | 36.2 |
| GPU process MB | 186.6 | 83.3 | 64.7 | 64.7 |

## Without a browser

`cargo run --release -p todomvc --features headless --bin bench`, 1000 todos:

```
1000 todos
                  a frame ms    all ms  computations   allocations  ahead ms  computations   allocations
start                  1.390     1.490           798         10045     0.532           470          2644
type a letter          0.016     0.019             6            31     0.000             0             0
move the mouse         0.004     0.008             0             7     0.000             0             0
toggle one             0.053     0.488           162          2530     0.000             0             0
scroll one frame       0.028     0.040             7            98     0.024            15           106
resize                 0.313     0.349           333           921     0.000             0             0
toggle all             0.114     2.135          1967          7654     0.000             0             0
filter                 0.139     0.267           172           302     0.000             0             0
memory                1134.6 KiB, 1.1 a row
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
