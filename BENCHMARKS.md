# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- Times are ms of the processor: everything the page's own process does for it, on all its threads. That's script, style, layout and working out what to draw, and for oi-ui its worker and what it makes ready ahead of time.
- **Waiting for the screen isn't in it, nor is drawing.** All three leave drawing to the GPU process, and there was no GPU, only software that pretends to be one. Nothing here says how fast any of them draw on a real one.
- **oi was timed with a shader that only does a colour.** With its own, that software is so slow that it leaves out most frames of toggling all, which then looks twice as good.
- **until it shows** is how long the first visit takes until the app is on the screen. It's the only one that's not about the processor, and it's with the real shader.
- Each app was measured three times, in a browser of its own each time. It's the median of it all, with the least and the most in brackets.
- **page process** and **GPU process** are all their private memory, so DOM, wasm, JS and pictures are counted alike.
- **oi before** is 3b4eb5f, from before the app had a worker and lists scrolled by themselves, measured the same day.
- Measured 2027-01-01 on 4 cores of a Xeon at 2.8GHz. No phone has been measured yet.

## In short

- **At 1000 todos it does less than they do for most things:** a quarter for toggling all, half for switching the filter, and 60% for deleting one and scrolling. Adding one is about even, toggling one takes 30 to 40% more, and typing 1.4 to 1.9 times theirs.
- **At 100 todos it does more for nearly everything:** about twice theirs for typing and toggling one, and 30 to 75% more for adding, deleting, filtering and scrolling. Only toggling all is even.
- What it does hardly grows with the list, as it only builds the rows near the screen. The DOM apps use TodoMVC's official stylesheet, with no list virtualisation.
- **It starts slower:** the first visit takes about 750 ms until it shows, against 80 to 150. Part of that is drawing with every shader once, in software here. Later visits took 0.5 to 1.2 s, against 0.03 to 0.12, and swing a lot, as that software may still be busy with the one before.
- Starting takes more of the processor too: 2.7 to 3.8 times theirs on a first visit with 100 todos, and 1.5 to 2.2 times with 1000. Later visits take 2.7 to 3.2 and 1.2 to 1.4 times.
- **With nothing going on but a caret that blinks it does 3 to 4 times as much:** about 13 ms a second, against 3 to 4.
- **What's done shows one to two frames later than theirs,** as it comes back from the worker as a picture. That's from a run of its own.
- **It downloads 757 KiB gzipped, against 11 (Solid) and 71 (React).** That includes the English font. The first Arabic adds about 570 KB.
- **Page and GPU process together take more memory:** 2.2 to 2.5 times theirs at 100 todos, and 1.5 to 1.6 times at 1000.
- **There's far more to draw, and without a GPU that's slow.** In another run, with the real shader, the GPU process did 12 to 16 times what it did for them when one was deleted or the filter switched: the list's picture is up to three screens high, and all of it changes. Part of that is shadows that are drawn under what hides them. The shader handles everything there is, and the software here goes through all of it for every pixel.

## What the worker costs

A busy app no longer stops scrolling. In return, against how it was before:

- Toggling one takes 1.8 times as much, starting 1.5 to 1.7 times, and deleting one 1.5 to 1.6 times. Typing, adding one, switching the filter, toggling all and the caret take 8 to 35% more. Scrolling is about even.
- It shows after about 750 ms instead of 585, and what's done shows one to two frames later.
- The GPU process takes more than twice the memory, as the list is a picture of its own that reaches a screen further on either side. The page's takes 37 MB instead of 28.
- It downloads 51 KiB more.

## 1000 todos

| 1000 todos | oi | oi before | solid | react |
|---|---:|---:|---:|---:|
| until it shows | 756.3 (732–1051) | 582.8 (557–599) | 120.6 (118–126) | 147.3 (138–149) |
| first visit | 244.9 (239–282) | 160.9 (159–167) | 113.2 (111–121) | 161.3 (137–162) |
| next visit | 140.6 (119–204) | 83.3 (68–101) | 113.8 (74–141) | 101.9 (92–126) |
| blink the caret for 2.5 s | 31.4 (25–37) | 24.5 (19–30) | 8.7 (5–13) | 10.2 (7–13) |
| type a letter | 8.6 (7–21) | 7.2 (5–19) | 4.6 (4–8) | 6.0 (4–10) |
| add a todo | 15.8 (13–29) | 13.6 (10–39) | 21.5 (13–78) | 15.0 (10–21) |
| toggle one | 56.6 (46–74) | 32.2 (30–49) | 40.7 (33–48) | 42.8 (33–51) |
| switch filter | 15.6 (13–19) | 12.9 (8–16) | 29.6 (22–40) | 34.0 (25–51) |
| toggle all | 61.3 (51–75) | 45.4 (40–56) | 229.9 (150–268) | 249.0 (218–345) |
| delete one | 14.9 (10–22) | 10.2 (8–22) | 25.8 (21–33) | 25.4 (20–33) |
| turn the wheel 30 times | 132.8 (119–188) | 141.6 (106–174) | 212.5 (199–245) | 218.4 (178–336) |
| wasm memory MB | 3.1 | 2.7 | – | – |
| page process MB | 37.7 | 28.7 | 78.1 | 70.1 |
| GPU process MB | 180.3 | 80.6 | 63.3 | 63.5 |

## 100 todos

| 100 todos | oi | oi before | solid | react |
|---|---:|---:|---:|---:|
| until it shows | 741.2 (703–750) | 586.8 (584–604) | 78.6 (73–89) | 102.3 (95–108) |
| first visit | 262.3 (225–281) | 158.3 (152–171) | 68.7 (53–75) | 96.5 (88–99) |
| next visit | 131.0 (122–178) | 77.5 (63–92) | 40.6 (39–48) | 49.2 (43–55) |
| blink the caret for 2.5 s | 33.0 (24–37) | 26.0 (19–32) | 7.9 (7–10) | 8.5 (7–10) |
| type a letter | 9.0 (7–10) | 7.4 (6–21) | 4.4 (3–5) | 5.0 (4–6) |
| add a todo | 15.7 (12–19) | 12.7 (9–46) | 9.0 (7–11) | 9.9 (9–11) |
| toggle one | 56.7 (46–81) | 30.4 (27–45) | 28.5 (23–32) | 28.2 (26–36) |
| switch filter | 15.6 (10–21) | 14.5 (7–20) | 10.5 (7–12) | 11.3 (8–13) |
| toggle all | 58.2 (53–70) | 45.7 (37–62) | 55.3 (47–64) | 58.8 (56–69) |
| delete one | 15.6 (10–22) | 9.7 (7–22) | 10.6 (9–13) | 10.8 (9–13) |
| turn the wheel 30 times | 140.1 (120–178) | 126.9 (108–192) | 104.7 (87–186) | 107.9 (93–129) |
| wasm memory MB | 2.9 | 2.5 | – | – |
| page process MB | 37.2 | 28.1 | 24.1 | 34.8 |
| GPU process MB | 179.8 | 78.0 | 63.6 | 62.1 |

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
