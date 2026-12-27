//! What lies over the rest. `open` is lent to them with `mut`: they're there while it's true, and set it to false themselves.
use crate::{buttons::*, kit, sizes::*};
use oi_ui::prelude::*;

/// Whether the menu around something is open.
#[derive(Clone, PartialEq, Default)]
struct Opened(bool);

/// How many tips are up, or were just now.
#[derive(Clone, PartialEq, Default)]
struct Tips(i32);

/// After pointing at something for a moment, it comes up. Moving off is quicker.
fn lingering() -> Motion {
    Motion::new(|ms| (ms < 600.0).then(|| ((ms - 450.0) / 150.0).max(0.0)))
}

// How things come, and go again once they're gone.
fn fades(t: Num) -> Pose {
    Pose::new().fade(t)
}
fn grows(t: Num) -> Pose {
    Pose::new().fade(t).scale(t.between(0.94, 1)).shift(0, t.between(4, 0))
}
fn drops(t: Num) -> Pose {
    Pose::new()
        .fade(t)
        .scale(t.between(0.94, 1))
        .origin(0.5, 0)
        .shift(0, t - 1)
}
fn rises(t: Num) -> Pose {
    Pose::new().fade(t).shift(0, t.between(8, 0))
}

ui! {
    /// A question in the middle of the window, that has to be answered first.
    Dialog(mut open: bool, title: Str = "", width = 100) =
        motion := ctx(Motions)
        made := ctx(Material)
        pal := ctx(Palette)
        if open {
            <layer
                align=center
                justify=center
                pad=4
                bg={pal.scrim}
                ink=on_surface
                motion={motion.smooth}
                enter={fades}
                leave={fades}
                onDismiss={|| open = false}
            >
                <v
                    motion={motion.smooth}
                    enter={grows}
                    leave={grows}
                    role=dialog
                    squircle
                    glass={made.depth}
                    label={title}
                    w=fill
                    max_w={width}
                    pad={ctx(Sizes).card + 1.0}
                    gap={ctx(Sizes).card_gap + 1.0}
                    r=xl
                    backdropBlur={made.blur * 3.0}
                    bg={pal.surface.alpha(made.tint * 1.25)}
                    shadow=4
                >
                    if !title.is_empty() { <text role=heading style=title>{title}</> }
                    {children}
                </>
            </>
        }

    /// Goes inside what opens it, and next to that on the screen. `wide` makes it as wide, at least.
    Menu(mut open: bool, label: Str = "", wide = false) =
        motion := ctx(Motions)
        made := ctx(Material)
        // Its items close it through this.
        mut opened := Opened(open)
        effect(|| {
            if !opened.0 {
                open = false
            }
        })
        if open {
            <layer
                at=below
                align={if wide { stretch } else { start }}
                min_w=36
                motion={motion.quick}
                enter={drops}
                leave={drops}
                r=lg
                squircle
                glass={made.depth}
                backdropBlur={made.blur}
                bg={ctx(Palette).surface.alpha(made.tint)}
                ink=on_surface
                shadow=3
                onDismiss={|| open = false}
            >
                <v scroll w=fill pad=1.5 role=menu label={label} arrows>
                    <provide {mut opened}>{children}</>
                </>
            </>
        }
    MenuItem(on_click: On = || {}, on = false, danger = false, disabled = false) =
        pal := ctx(Palette)
        mut opened := ctx(Opened)
        (mut hover, mut press, mut focus_ring, wash) := use_feel(disabled)
        ink := if danger { pal.danger } else { pal.on_surface }
        <h
            px={ctx(Sizes).pad - 1.0}
            min_h={ctx(Sizes).control + 1.0}
            gap={ctx(Sizes).gap + 1.0}
            r=md
            style=label
            bg={if on {
                pal.primary_soft.mix(ink, wash)
            } else {
                ink.alpha(if focus_ring { 0.1 } else { wash })
            }}
            ink={ink}
            opacity={if disabled { 0.4 } else { 1.0 }}
            role=menuitem
            disabled={disabled}
            onClick={|| {
                opened = Opened(false);
                on_click()
            }}
            mut hover
            mut press
            mut focusRing
        >
            {children}
        </>

    /// What a right click brings up where it was, or staying on it with a finger, or the keyboard's menu key: `<context menu={<menuItem>"Copy"</>}>`.
    /// A finger that slides on from there picks what it's lifted on.
    Context(menu: Ui, label: Str = "") =
        mut open := false
        // What the menu opens next to: a point, or under a finger all of it.
        mut by := (0.0, 0.0, 0.0, 0.0)
        <v
            onMenu={|s| {
                by = if s.touch { (0.0, 0.0, s.w.0, s.h.0) } else { (s.x.0, s.y.0, 0.0, 0.0) };
                open = true
            }}
        >
            <v pin=start dx={by.0} dy={by.1} w={by.2} h={by.3} inert>
                <menu mut open label={label}>{menu}</>
            </>
            {children}
        </>

    /// Says more about what's inside: once a mouse has been on it for a while, or straight away right after another one,
    /// when the keyboard gets to it, or when a finger stays on it.
    Tip(text: Str) =
        mut tips := ctx(Tips)
        mut hover := false
        mut press := false
        mut focus_ring := false
        mut held := false
        // Pressing it or Escape puts it away until next time.
        mut hushed := false
        up := held || (hover || focus_ring) && !hushed
        mut soon := false
        shown := ease(
            up,
            if !up {
                Motion::from(120)
            } else if held || focus_ring || soon {
                Motion::from(90)
            } else {
                lingering()
            },
        )
        effect(|| {
            if hover {
                soon = tips.peek().0 > 0
            }
        })
        effect(|| {
            if !hover && !focus_ring {
                hushed = false
            }
        })
        effect(|| {
            if press && !*held.peek() {
                hushed = true
            }
        })
        effect(|| {
            if held && !press {
                after(1500, || held = false)
            }
        })
        // It counts for a little longer than it shows, to get to the next one.
        seen := shown > 0.5
        lately := ease(
            seen,
            if seen { at_once() } else { Motion::new(|ms| (ms < 350.0).then_some(0.0)) },
        )
        counts := lately > 0.0
        effect(|| {
            if counts {
                tips = Tips(tips.peek().0 + 1);
                on_cleanup(|| tips = Tips(tips.peek().0 - 1))
            }
        })
        <v
            align=start
            mut hover
            mut press
            mut focusRing
            onHold={|| held = true}
            onKey={|k| {
                if &*k.key == "Escape" && up {
                    hushed = true;
                    k.take()
                }
            }}
        >
            {children}
            if up || shown > 0.0 {
                <layer
                    at=above
                    align=center
                    inert
                    max_w=70
                    px=2.5
                    py=1.5
                    r=sm
                    bg=inverse
                    ink=on_inverse
                    opacity={shown}
                >
                    <text role=tooltip style=caption>{text}</>
                </>
            }
        </>

    /// Says something for a while without getting in the way. What's inside goes next to it, such as a button to undo.
    Toast(mut open: bool, text: Str, ms = 4000) =
        motion := ctx(Motions)
        safe := ctx(Window).safe
        // The last time it opened, so that opening again starts the wait over.
        untracked mut time := 0
        effect(|| {
            if open {
                let now = time + 1;
                time = now;
                after(ms, || {
                    if time == now {
                        open = false
                    }
                })
            }
        })
        if open {
            <layer align=center justify=end pad=4 pb={6.0 + safe[3]}>
                <h
                    max_w=140
                    min_h=12
                    px=4.5
                    py=2
                    gap=3
                    r=md
                    bg=inverse
                    ink=on_inverse
                    shadow=3
                    motion={motion.lively}
                    enter={rises}
                    leave={rises}
                >
                    <text role=status style=label>{text}</>
                    {children}
                </>
            </>
        }
}
