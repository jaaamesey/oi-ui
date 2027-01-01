**Every hardcoded time, frame count and delay in origin/main (3080e0b)**

I searched all of `crates/`, `examples/` and the shaders by text, and read each hit in place. This was by reading only: nothing was built or run, and no replacement below is tested.
- "New" means added after 3b4eb5f. "Old" means it was there before. Git names Claude as the author of both.
- The shaders have no times in them.
- Paths are under `crates/oi-ui/src/` unless they say otherwise.

**In short:** the 15 ms rule wasn't the only one. I count 13 groups that are made up and should go. Four are new (items 1 to 4), and the rest are old. Several are "one frame at 60 Hz" in disguise, and the worst of those is in how every throw starts.

## (a) Made up, goes

**1. 15 ms: `web/app.rs:721`, new (fbc7ffe).** "Rested", so draw at once.
- At 60 Hz frames are 16.7 ms apart, so nearly every frame counts as rested.
- **Instead:** draw at once if no picture is on its way, otherwise when the page says it has shown the last one. `Took` is now sent when a picture arrives (`web/page.rs:459`), so it would have to move to the page's own frame.

**2. `LATEST` 300 and `RESTED` 500: `stage/apart.rs:125` and `:128`, new (b17433e, 2a1116f).** They decide for how long what's past the view may stay out of date.
- "Most transitions are over by then" is a guess. `RESTED` is a second guess, there to fix the first on slow machines.
- **Instead:** take the postponing out and measure. If it's worth keeping, the real event is already there: `make_margin` fills the rest in once nothing is due.

**3. `THROWN_MS` 40: `web/app.rs:30`, new (5555b3b).** While the app is busy, only two places of a finger are kept.
- It's a bug as well (TRACED, not run). Once the older place is over 40 ms old it's dropped, so the two that are left are a single move apart.
- `scroll.rs:1238` counts anything under 8 ms as no speed at all. So on a 144 Hz touch screen (6.9 ms apart), a list let go of just then stops dead. That needs an app busy for about 80 ms, and something the app scrolls itself.
- **Instead:** keep all the places and give them to the trail. There are few of them.

**4. 5000 ms: `web/page.rs:1074`, new (24c2668).** An event's own time counts only if it's under 5 s old, as "some browsers have got that wrong".
- It doesn't say which browsers.
- **Instead:** use the event's time, but no later than now. If some browser that has WebGPU really gets it wrong, name it there.

**5. 16 ms: `scroll.rs:1216` (`Trail::end`), old.** This is the same mistake as the 15. A throw starts from the finger's last move, but at most "one frame at 60 Hz" back. Both scrolling engines use it.
- **Instead:** go by the gap between that finger's own last two moves.

**6. 8 ms minimum: `scroll.rs:1238` and `stage.rs:1874`, old.** Any shorter path counts as not moving. That's half a 60 Hz frame, and a 120 Hz screen only just passes at 8.3 ms.
- **Instead:** any time above 0. `FASTEST` already limits the result.
- The 80 ms look-back is also written out three times (`scroll.rs:1172`, `stage.rs:160`, `stage.rs:1871`), with three different rules for the speed: two with 8 ms, and one with more than 1 ms (`stage.rs:1946`). One `Trail` should do all three.

**7. 120, 130 and 140 ms: three numbers for "the wheel has stopped", old.** They are `RESTS` (`web/app.rs:811`), `after(130)` (`web/app.rs:771`) and `ROLLED` (`stage.rs:2336`).
- Browsers don't say when a wheel stops, so one number is needed: `ROLLED`.
- **Instead:** the host asks the stage, and the other two go. Lists that the page scrolls by itself don't set that in the stage yet, so they'd have to.

**8. 150 ms: `web/app.rs:759`, old.** How often the page's hidden copy for screen readers is updated while something moves.
- **Instead:** send the next once the page has taken the last, and only if something changed. The comment says each costs a frame at 120 Hz, so measure that first.

**9. At least 10 ms (`web/app.rs:784`) and at least 5 ms (`wayland.rs:174`), old.** These are the shortest waits for what's due. On the web it also covers up that `as i32` rounds down, so timers go off early.
- **Instead:** round up and wait exactly that long.

**10. `KEEP` 60 frames: `gpu.rs:129`, old.** How long an unused texture is kept. That's 1 s at 60 Hz and half a second at 120. An app at rest draws no frames, so it never lets go of them.
- **Instead:** a memory limit, with the longest unused going first. Pictures already work that way (`image.rs:141`).

**11. 1000 ms: `slow.rs:532`, old, Linux only.** After a second, screen readers are told of everything, even though something is still being measured. The web has no such limit, so the two differ.
- **Instead:** tell of everything else straight away, and hold back only that part.

**12. `LATE` 5000 and `MORE` 1/32: `slow.rs:47` and `:49`, old.** When `deferred` with `keepOld` gives up, and how its slices grow after that.
- Whether half the work was in vain is already a real measure. These two are guesses on top of it.
- **Instead:** one default for `deadline`, and a slice that doubles each time. README:297 promises the 5 s, so that has to change too.

**13. 400 and 1 ms: `examples/repl/src/lib.rs:152`, old.** How long to wait after typing before checking the code. The 1 just means "now".
- **Instead:** check at once, one check at a time, and the latest text next. If errors that flash while typing are the worry, then it's about people and should say so.

**A hidden one: `set_timeout(.., 0)` in `idle()`, `web/app.rs:807`, old.** By the HTML standard, browsers wait at least 4 ms once timeouts are nested more than five deep, and this one nests itself. So work ahead probably rests 4 ms for every 4 ms it works (TRACED, not measured).
- **Instead:** a `MessageChannel`, or `scheduler.postTask`.
- The other two zeros (`:461`, `:727`) aren't nested. They only let waiting messages go first. `:727` goes along with the 15 ms.

**A count that stands in for "until it's there": `rows.rs:911`, old.** It scrolls to a row three times, as "the first go can miss". It should go on until nothing moves, with a limit only as a safeguard.

## (b) About people

None of these says where its number comes from, apart from `FASTEST`, which isn't a time. The likeness to other systems is from my memory.

| Where | Number | For | Likeness |
|---|---|---|---|
| `stage.rs:2331` `TWICE` | 400 | double tap (named now, same number as before) | GTK's default |
| `stage.rs:2335` `HOLD` | 450 | long press | between Android's 400 and iOS's 500 |
| `stage.rs:2338` `BAR_HOLD` | 120 | finger rests on a scroll bar | none I know of, a guess |
| `stage.rs:2340` `BLINK` | 530 | caret | Windows' default |
| `scroll.rs:786`, `:865`, `:833` | 900, 250, 120 | bar stays, fades, thickens | about Flutter's 600 + 300 |
| `scroll.rs:1172` | 80 | how far back a finger's speed goes | a guess |
| `slow.rs:53` `QUIET` | 200 | no spinner for less | usual advice |
| `slow.rs:44` `PATIENCE` | 500 | default of `deadline` | a guess |
| kit `overlays.rs:15`, `:174`, `:176`, `:198`, `:205` | 450 to 600, 120, 90, 1500, 350 | tips | guesses |
| kit `overlays.rs:247` | 4000 | toast, can be set | Material's |
| kit `fields.rs:353` | 350 | pointing at a word | a guess |
| `examples/gameboy/src/gba.rs`, main loop | 400, 120 | held arrows repeat | ordinary key repeat |

- **Animation lengths** are looks: `theme.rs:392`; the kit's `choices.rs:190`, `:194` and `:316`, `fields.rs:175` and `:182`, `sheets.rs:79` and `:197`, and `shows.rs:250`; and the examples. But the kit's 60, 70, 120, 150, 180, 360 and 420 are written inline, and AGENTS.md says looks come from tokens.
- **Sheets** look 0.18 s ahead in one place and 0.2 s in another for the same idea (kit `sheets.rs:16` and `:78`). Make that one.
- **How springs and glides feel** (`scroll.rs:1178` to `:1193`) is the same kind of thing.

## (c) Needs a number

- **`SLICE` 8 ms (`slow.rs:40`), old:** work has to stop somewhere. But 8 ms is half a frame at 60 Hz and all of one at 120. It should be a part of the screen's real frame.
- **`ROWS` 4 ms (`slow.rs:42`), old:** it could go, if `idle` did one piece and then returned to the host, which asks again anyway. On the web that needs the hidden 4 ms fixed first.
- **`ROLLED` 140:** see 7.
- **`LONG` 1000 (`stage.rs:2342`), old:** the most time that's gone through after sleep, a millisecond at a time. It limits work.
- **`LEG` 16 (`animate.rs:454`) and six legs, old:** how finely an ease follows something that moves. Some step is needed, but 16 looks like 60 Hz again and nothing explains it.
- **`AT_ONCE` 2 (`web/app.rs:99`), new, and `desired_maximum_frame_latency` 1 in `wayland/front.rs`:** pictures in flight, which are counts of real things.
- **Retries after 500 and 3000 ms (`web/system.rs:16`, `native.rs:246`), old:** a server can't say when it's back. The web also retries a plain "not found", which Linux doesn't.
- **15 s to connect (`native.rs:238`), old:** fine, but nothing ends a download that stalls after that, and the web has no limit at all.
- **3000 ms (`tools/repl-kit/web/isolate.js:11`), old:** it races a real event, so it's only the way out.
- **Limits that stop endless loops:** `fail.rs:170` (10), `reactive.rs:1348` (16), `reactive.rs:1464` (1000 and 100), `scroll.rs:542` (16) and `:574` (8).
- **The Game Boy page's 59.7275 Hz** is the real console's rate. Its limit of four frames after a pause is fine.

## What I'd do first

Take out 1 to 4, as this change added them. Then 5 and 6, as they affect every throw on a fast screen. Then 7 and 9, which are simple. 8, 10 and 12 need measuring first.

I let 1 and 2 through in earlier reviews, and 3 and 4 should have been caught there too.
