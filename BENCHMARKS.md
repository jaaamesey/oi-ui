# Benchmarks

TodoMVC in oi-ui, Solid 1.9 and React 19. Same saved todos, same real input events, real Chromium.

- Run them: `./build-web.sh && (cd bench && npm ci && node build.mjs) && node bench/bench.mjs 100,1000`
- **cpu** is script, style, layout and paint, in the page and in the app's worker. Raster isn't in it, nor is what oi-ui does ahead of time, which nobody waits for: up to 24 ms after starting, and 11 after scrolling.
- **GPU process** is how long all its threads ran. With a real GPU most of that work isn't the processor's, so it only says how much there is to draw.
- The time without either runs from the input event to the next finished frame, which for oi-ui has to be one with a new picture from the app.
- Each app was measured twice, in a browser of its own each time. It's the median of it all, with the least and the most in brackets. A minus in `start cpu` is from the last app's worker, which still counted when that began, so take it as rough.
- **page process** is all private memory of the tab, so DOM, wasm and JS are counted alike.
- **oi before** is 3b4eb5f, from before the app had a worker and lists scrolled by themselves, measured the same day.
- Measured 2027-01-01 on 4 cores of a Xeon at 2.8GHz with **no GPU**. WebGPU ran in software, so neither times without "cpu" nor `GPU process` say much about real devices. No phone has been measured yet.

## In short

- **It downloads 757 KiB gzipped, against 11 (Solid) and 71 (React).** It was 706 before. That includes the English font. The first Arabic adds about 570 KB.
- **It starts slower: about 520 ms until something shows, against 20 to 70.** When that was last looked into, most of it was drawing with every shader once before the first frame, so none holds up a later one.
- At 1000 todos, toggling all takes 8% of their CPU, switching the filter a third, deleting one half, and scrolling 55%. Adding one is about even. Toggling one takes 30% more, and typing 1.5 times theirs.
- At 100 todos it takes more CPU for nearly everything: about twice theirs for typing and adding one, 2.5 times for toggling one, and 20 to 50% more for scrolling. Only toggling all takes less.
- **What's done shows later:** 22 to 30 ms after typing a letter, against 2 to 3, and 23 to 31 ms after adding, toggling or deleting one, against 7 to 16. Toggling all took 48 to 96, and swung a lot. Only scrolling shows sooner.
- **There's far more for the GPU process to do:** 12 to 16 times theirs for deleting one or switching the filter, 3.2 times for scrolling and 2.3 times for toggling one. That's in software: nobody has measured it with a GPU yet.
- **Page and GPU process together take more memory:** 2.3 times theirs at 100 todos, and 1.5 times at 1000.
- The DOM apps use TodoMVC's official stylesheet, with no list virtualisation. oi-ui only builds the rows near the screen.

## What the worker costs

A busy app no longer stops scrolling. In return, against how it was before:

- **Most things show 10 to 25 ms later.** They go to the worker and come back as a picture, which mostly waits for the browser's next frame. Toggling all takes 48 to 96 ms instead of 8 to 15.
- **It takes more CPU:** 35 to 50% for typing, adding one and switching the filter, 40 to 60% for scrolling and deleting one, and 75 to 85% for toggling one. Toggling all is about even.
- **Deleting one or switching the filter has the GPU process do 2.3 times as much,** as the list's picture reaches a screen further on either side and all of it changes. Scrolling is about 10% more here, and was up to 31% in other runs. Adding one was 35% more at 100 todos, and about even at 1000. Typing and toggling one are less.
- **The GPU process takes twice the memory,** for that same picture, and the page's own takes 45 MB instead of 36.
- **The first visit shows after about 660 ms instead of 560,** and later ones after 505 instead of 495. That's when a picture was first on the screen, with 100 todos. The two don't tell the script above that they've started in the same way, so there's no number for it in the tables.

## 1000 todos

| 1000 todos | oi | oi before | solid | react |
|---|---:|---:|---:|---:|
| start ms | 515.2 (501–647) | – | 57.1 (47–86) | 69.8 (65–123) |
| start cpu ms | 65.6 (-10–116) | 37.3 (31–91) | 47.8 (39–75) | 50.7 (37–96) |
| type a letter ms | 22.2 (8–33) | 3.0 (2–4) | 2.6 (2–4) | 3.1 (2–4) |
| type a letter cpu ms | 5.8 (4–7) | 4.3 (3–6) | 3.5 (2–5) | 4.0 (3–5) |
| type a letter GPU process ms | 26.6 (24–31) | 30.4 (29–34) | 4.5 (3–6) | 4.1 (3–5) |
| add a todo ms | 29.8 (19–33) | 5.7 (3–22) | 11.3 (6–17) | 11.7 (6–19) |
| add a todo cpu ms | 9.7 (9–11) | 7.2 (6–9) | 11.6 (8–13) | 9.1 (7–10) |
| add a todo GPU process ms | 79.5 (58–94) | 86.6 (68–93) | 95.2 (66–104) | 89.0 (61–105) |
| toggle one ms | 22.7 (7–31) | 8.6 (3–15) | 11.0 (7–18) | 11.3 (5–18) |
| toggle one cpu ms | 26.9 (25–34) | 15.5 (15–20) | 21.3 (19–25) | 19.7 (17–25) |
| toggle one GPU process ms | 581.7 (525–662) | 741.5 (724–783) | 244.9 (107–408) | 245.6 (106–365) |
| toggle all ms | 48.1 (14–243) | 7.9 (4–18) | 33.0 (27–39) | 66.0 (44–82) |
| toggle all cpu ms | 14.0 (12–17) | 13.4 (12–23) | 167.2 (121–178) | 180.8 (131–205) |
| toggle all GPU process ms | 1363.6 (1351–1378) | 1318.4 (1289–1364) | 1095.4 (443–1190) | 1080.2 (431–1157) |
| delete one ms | 31.5 (8–128) | 16.3 (8–29) | 15.9 (14–17) | 14.3 (13–22) |
| delete one cpu ms | 8.4 (8–10) | 5.9 (5–7) | 18.8 (17–20) | 17.9 (16–39) |
| delete one GPU process ms | 1259.0 (1203–1535) | 534.6 (502–720) | 88.5 (67–111) | 92.0 (68–101) |
| switch filter ms | 14.4 (5–24) | 11.3 (4–14) | 9.9 (8–19) | 13.1 (8–17) |
| switch filter cpu ms | 6.8 (3–10) | 5.0 (4–7) | 20.7 (17–23) | 25.4 (16–45) |
| switch filter GPU process ms | 1308.0 (1273–1329) | 567.6 (540–595) | 108.1 (84–116) | 111.2 (88–127) |
| scroll 30 frames ms | 28.4 (24–29) | 34.3 (19–35) | 44.3 (44–46) | 45.0 (41–46) |
| scroll 30 frames cpu ms | 68.9 (61–76) | 49.5 (42–54) | 124.9 (121–148) | 129.7 (126–165) |
| scroll 30 frames GPU process ms | 3762.9 (3035–3864) | 3455.9 (3271–3532) | 1152.1 (1007–1262) | 1155.9 (995–1274) |
| JS heap MB | 3.3 | 3.5 | 8.2 | 7.9 |
| wasm memory MB | 3.1 | 2.7 | – | – |
| page process MB | 45.6 | 36.4 | 83.7 | 77.1 |
| GPU process MB | 162.3 | 83.7 | 63.1 | 63.3 |

## 100 todos

| 100 todos | oi | oi before | solid | react |
|---|---:|---:|---:|---:|
| start ms | 521.3 (495–1594) | – | 23.0 (21–52) | 51.1 (36–90) |
| start cpu ms | 59.5 (46–113) | 37.3 (26–88) | 20.5 (18–36) | 20.7 (18–60) |
| type a letter ms | 30.3 (11–34) | 3.1 (2–4) | 2.1 (2–2) | 2.3 (2–3) |
| type a letter cpu ms | 6.1 (5–7) | 4.3 (3–5) | 2.7 (2–3) | 3.0 (3–3) |
| type a letter GPU process ms | 27.3 (24–31) | 30.4 (27–33) | 5.2 (5–6) | 5.2 (4–6) |
| add a todo ms | 29.1 (20–36) | 12.2 (3–19) | 11.3 (4–17) | 13.7 (5–16) |
| add a todo cpu ms | 10.2 (9–17) | 6.7 (6–10) | 5.6 (4–7) | 5.1 (5–7) |
| add a todo GPU process ms | 117.8 (93–141) | 87.4 (72–110) | 86.9 (64–115) | 90.1 (71–113) |
| toggle one ms | 25.0 (16–32) | 7.6 (4–19) | 7.5 (2–14) | 6.5 (3–17) |
| toggle one cpu ms | 28.5 (25–37) | 15.3 (15–21) | 10.9 (9–13) | 12.0 (10–15) |
| toggle one GPU process ms | 568.1 (530–639) | 778.6 (749–879) | 251.7 (106–460) | 244.9 (107–412) |
| toggle all ms | 96.0 (19–121) | 15.2 (3–18) | 7.8 (6–16) | 13.1 (8–19) |
| toggle all cpu ms | 13.4 (11–17) | 15.1 (11–20) | 31.3 (30–38) | 34.5 (32–46) |
| toggle all GPU process ms | 1380.8 (1326–1393) | 1312.2 (1276–1333) | 1163.2 (451–1283) | 1160.9 (418–1297) |
| delete one ms | 30.6 (18–77) | 11.5 (8–41) | 13.2 (5–18) | 11.7 (5–20) |
| delete one cpu ms | 8.6 (2–9) | 5.4 (5–7) | 6.6 (5–8) | 6.4 (6–8) |
| delete one GPU process ms | 1326.1 (1290–1569) | 545.0 (515–808) | 98.2 (69–122) | 83.1 (66–120) |
| switch filter ms | 19.3 (8–28) | 7.9 (4–20) | 2.6 (2–9) | 2.3 (2–18) |
| switch filter cpu ms | 7.0 (5–10) | 4.7 (4–8) | 5.9 (5–7) | 6.4 (5–7) |
| switch filter GPU process ms | 1360.4 (1310–1391) | 587.6 (557–633) | 104.9 (94–117) | 107.0 (85–131) |
| scroll 30 frames ms | 27.6 (26–30) | 25.1 (23–36) | 41.9 (39–42) | 42.5 (37–43) |
| scroll 30 frames cpu ms | 71.6 (69–75) | 46.7 (44–53) | 47.8 (46–53) | 59.5 (42–66) |
| scroll 30 frames GPU process ms | 3843.7 (3250–3888) | 3387.9 (3325–3439) | 1171.0 (1032–1360) | 1215.1 (998–1345) |
| JS heap MB | 3.3 | 3.5 | 4.2 | 4.9 |
| wasm memory MB | 2.9 | 2.4 | – | – |
| page process MB | 44.6 | 35.4 | 36.7 | 36.7 |
| GPU process MB | 183.3 | 83.8 | 63.8 | 63.4 |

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
