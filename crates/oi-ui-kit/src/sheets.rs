//! What slides: sheets from an edge, and things side by side.
use crate::{buttons::*, kit, sizes::*};
use alloc::vec::Vec;
use oi_ui::prelude::*;

const CLOSE: &str = "M6 6 L18 18 M18 6 L6 18";
const BACK: &str = "M15 5 L8 12 L15 19";
const ON: &str = "M9 5 L16 12 L9 19";

/// How wide each slide of a carousel is.
#[derive(Clone, PartialEq, Default)]
struct Slides(f32);

/// Where a sheet that's let go comes to rest: the nearest of `stops` to where it was going, each a distance from the top.
fn landing(at: f32, speed: f32, stops: &[f32]) -> usize {
    let to = at + speed * 0.18;
    (0..stops.len())
        .min_by(|a, b| (stops[*a] - to).abs().total_cmp(&(stops[*b] - to).abs()))
        .unwrap_or(0)
}

// A page that comes from the side, and the one it covers, which goes a third as far and darkens.
fn aside(t: Num) -> Pose {
    Pose::new().slide(1 - t, 0).over()
}
fn under(t: Num) -> Pose {
    Pose::new().slide((t - 1) * 0.3, 0).fade(t.between(0.7, 1))
}

ui! {
    /// Pages one on top of the other, of which `at` is how many the one that shows is on: `<pages at={mut deep}>match deep { .. }</>`.
    /// Set it to go further in or back. A finger from the left edge goes back too, as far as it's dragged, and those below are kept as they were.
    Pages(mut at: usize) =
        motion := ctx(Motions)
        mut deeper := true
        untracked mut last := at
        effect(|| {
            if at != last {
                deeper = at > last;
                last = at
            }
        })
        mut held := false
        // Where it's to go, and how: 1 is there. Nothing but a finger ever takes it below that.
        mut to: f32 := 1.0
        mut go := motion.smooth
        t := ease(to, if held { at_once() } else { go })
        // Let go of too early, it goes back to how it was, and only then is it that again.
        effect(|| {
            if !held && to == 0.0 && t <= 0.001 {
                at = at + 1;
                go = at_once();
                to = 1.0
            }
        })
        <v
            w=fill
            h=fill
            clip
            on={at}
            t={t}
            keep
            motion={motion.smooth}
            axis=x
            enter={|t| if deeper { aside(t) } else { under(t) }}
            leave={|t| if deeper { under(t).fade(1) } else { aside(t) }}
            onDrag={|d| {
                if !held && d.moved && !d.done && at > 0 && d.x > d.down.0 && d.down.0 < 6 {
                    held = true;
                    to = 0.0;
                    at = at - 1
                }
                if held {
                    let by = (d.dx / d.w).clamp(0, 0.999).0;
                    to = by;
                    if d.done {
                        let speed = d.vx.0 / d.w.0;
                        let on = by + speed * 0.2 > 0.5;
                        go = thrown(360, if on { speed / (1.0 - by) } else { -speed / by.max(0.05) });
                        to = if on { 1.0 } else { 0.0 };
                        held = false
                    }
                }
            }}
        >
            {children}
        </>

    /// Comes up from the bottom, or in from the side where there's room. It stops at each of `stops`, which are parts of the
    /// window's height, and is dragged between them by anything in it. What's inside scrolls once the sheet has gone as far as it goes.
    Sheet(mut open: bool, title: Str = "", stops: Vec<f32> = alloc::vec![0.5, 0.94], width: Num = 95) =
        motion := ctx(Motions)
        mut there := false
        pal := ctx(Palette)
        wide := ctx(Window).w >= 150.0
        // How far in it is.
        mut t: f32 := 0.0
        if open || there {
            <layer
                align={if wide { end } else { stretch }}
                justify=end
                pad={if wide { 3 } else { 0 }}
                bg={pal.scrim.alpha(t * if wide { 0.5 } else { 1.0 })}
                inert={!open}
                ink=on_surface
                onDismiss={|| open = false}
            >
                if wide {
                    <SideSheet mut open there={mut there} t={mut t} title={title} width={width}>{children}</>
                } else {
                    <BottomSheet mut open there={mut there} t={mut t} title={title} stops={stops}>{children}</>
                }
            </>
        }

    SideSheet(mut open: bool, mut there: bool, mut t: f32, title: Str, width: Num) =
        motion := ctx(Motions)
        made := ctx(Material)
        pal := ctx(Palette)
        shown: f32 := ease_from(0.0, if open { 1.0 } else { 0.0 }, motion.smooth)
        effect(|| {
            there = open || shown > 0.0;
            t = shown.clamp(0.0, 1.0)
        })
        <v
            role=dialog
            label={title}
            w={width}
            h=fill
            dx={(1.0 - shown) * (width.0 + 6.0)}
            r=xl
            squircle
            clip
            glass={made.depth}
            backdropBlur={made.blur * 3.0}
            bg={pal.surface.alpha(made.tint * 1.25)}
            shadow=4
        >
            <Heading title={title}><iconBtn path={CLOSE} label="Close" onClick={|| open = false} /></>
            <v scroll h=fill px={ctx(Sizes).card + 1.0} pb={ctx(Sizes).card + 1.0} gap={ctx(Sizes).card_gap}>
                {children}
            </>
        </>
    Heading(title: Str) =
        <h pl={ctx(Sizes).card + 1.0} pr=2 h={ctx(Sizes).control + 5.0}>
            <text role=heading style=title w=fill lines=1>{title}</>
            {children}
        </>

    BottomSheet(mut open: bool, mut there: bool, mut t: f32, title: Str, stops: Vec<f32>) =
        motion := ctx(Motions)
        made := ctx(Material)
        pal := ctx(Palette)
        safe := ctx(Window).safe
        most := stops.iter().copied().fold(0.1, f32::max)
        tall := space.h.0 * most
        // How far below its highest it is at each stop, lowest first, and out of sight.
        gone: f32 := tall + 4.0
        spots: Vec<f32> := {
            let mut s: Vec<f32> = stops.iter().map(|s| tall - space.h.0 * s).collect();
            s.sort_by(|a, b| b.total_cmp(a));
            s
        }
        mut at: usize := 0
        mut held := false
        mut under: f32 := 0.0
        mut go := motion.smooth
        y: f32 := ease_from(
            gone,
            if held {
                under
            } else if open {
                spots[at.min(spots.len() - 1)]
            } else {
                gone
            },
            if held { at_once() } else { go },
        )
        effect(|| {
            there = open || y < gone - 0.05;
            t = (1.0 - y / gone).clamp(0.0, 1.0)
        })
        // By a finger anywhere in it, or by the handle. Past its highest it gives a little.
        pulled := |by: f32| {
            let from = *y.peek();
            under = if from + by < 0.0 { from + by * 0.15 } else { from + by };
            held = true
        }
        let_go := |speed: f32| {
            let (from, mut all) = (*y.peek(), (*spots.peek()).clone());
            all.push(tall);
            let to = landing(from, speed, &all);
            let end = if to == spots.len() { gone } else { spots[to] };
            go = if (end - from).abs() < 0.5 {
                motion.quick
            } else {
                thrown(420, speed / (end - from))
            };
            if to == spots.len() {
                open = false
            } else {
                at = to
            }
            held = false
        }
        untracked mut last: f32 := 0.0
        lowest := spots[0]
        // Lower down it floats, and at its highest it fills the width.
        float := (y / lowest.max(1.0)).clamp(0.0, 1.0) * 2.0
        <v
            role=dialog
            label={title}
            place=stretch
            h={(tall - y.min(lowest) - float).max(0.0)}
            dy={(y - lowest).max(0.0) - float}
            r=xl
            squircle
            clip
            bg={pal
                .surface
                .alpha(made.tint * 1.25 + (1.0 - made.tint * 1.25) * (1.0 - float / 2.0))}
            glass={made.depth * float / 2.0}
            backdropBlur={made.blur * 3.0}
            shadow=4
            onPull={|p| {
                let (by, room, from) = (p.by.0, p.room.0, *y.peek());
                if p.done {
                    if held {
                        p.take(1);
                        let_go(p.speed.0)
                    }
                } else {
                    // Down once the list is at its top, and up until the sheet is at its own.
                    let mine = if by > 0.0 {
                        (by - room).max(0.0)
                    } else if room > 0.0 {
                        by.max(-from.max(0.0))
                    } else {
                        by
                    };
                    if mine != 0.0 {
                        pulled(mine);
                        p.take(mine)
                    }
                }
            }}
        >
            <h
                h=6
                justify=center
                role=button
                label="Resize"
                onClick={|| at = (at + 1) % spots.len()}
                onDrag={|d| {
                    if d.moved {
                        if d.done {
                            let_go(d.vy.0);
                            last = 0.0
                        } else {
                            pulled(d.dy.0 - last);
                            last = d.dy.0
                        }
                    }
                }}
            >
                <v w=10 h=1 r=full bg={pal.edge_strong} />
            </>
            if !title.is_empty() { <Heading title={title} /> }
            <v scroll h=fill px={ctx(Sizes).card} pb={ctx(Sizes).card + safe[3]} gap={ctx(Sizes).card_gap}>{children}</>
        </>

    /// Things side by side, `of` them, each in a `<slide>`, that come to rest one at a time. `at` is which, to read or to set.
    /// `show` of them fit, so 1.2 lets the next one peek out.
    Carousel(of: usize, mut at: usize = 0, label: Str = "", gap: f32 = 3.0, show: f32 = 1.0) =
        motion := ctx(Motions)
        touch := ctx(Window).touch
        wide := Slides(((space.w.0 - gap * (libm::ceilf(show) - 1.0)) / show).max(1.0))
        (mut hover, _press, mut focus_ring, _wash) := use_feel(false)
        <v gap=2.5 mut hover role=list label={label}>
            <v h=fit>
                <h
                    scroll
                    snap=start
                    snapped={mut at}
                    gap={gap}
                    align=stretch
                    focusable
                    mut focusRing
                    outline={halo(focus_ring)}
                    outlineColor=primary
                    r=lg
                    onKey={|k| match &*k.key {
                        "ArrowRight" if at + 1 < of => {
                            at = at + 1;
                            k.take()
                        }
                        "ArrowLeft" if at > 0 => {
                            at = at - 1;
                            k.take()
                        }
                        "Home" => {
                            at = 0;
                            k.take()
                        }
                        "End" => {
                            at = of.max(1) - 1;
                            k.take()
                        }
                        _ => {}
                    }}
                >
                    <provide {wide}>{children}</>
                </>
            </>
            <h justify=center gap=1.5 h=6>
                if !touch {
                    <iconBtn path={BACK} label="Previous" size=8 disabled={at == 0} onClick={|| at = at - 1} />
                }
                for i in 0..of { <Dot on={at == i} label="{i + 1} of {of}" onClick={|| at = i} /> }
                if !touch { <iconBtn path={ON} label="Next" size=8 disabled={at + 1 >= of} onClick={|| at = at + 1} /> }
            </>
        </>
    Slide() = <v w={ctx(Slides).0}>{children}</>
    /// The one that's on is a drop that has stretched.
    Dot(on: bool, label: Str, on_click: On) =
        pal := ctx(Palette)
        t: f32 := ease(on, ctx(Motions).lively)
        <h role=radio label={label} checked={on} onClick={on_click} h=6 px=0.25 focusable=false>
            <v h=1.5 w={t.between(1.5, 5)} r=full bg={pal.edge_strong.mix(pal.primary, t.clamp(0.0, 1.0))} />
        </>
}
