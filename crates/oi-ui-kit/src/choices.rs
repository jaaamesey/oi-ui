//! What's on, and which of several.
use crate::{TICK, buttons::*, sizes::*};
use alloc::vec::Vec;
use oi_ui::prelude::*;

ui! {
    /// A round checkbox. Writes through to the signal it's given.
    Check(value: bool, label: Str = "", disabled = false, on_change: On = || {}) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        on := ease(value, motion.quick)
        accent := if value { pal.primary } else { pal.on_surface_dim }

        <h
            w=10
            h=10
            r=full
            justify=center
            bg={accent.alpha(wash)}
            role=checkbox
            checked={value}
            label={label}
            disabled={disabled}
            opacity={if disabled { 0.4 } else { 1.0 }}
            onClick={|| {
                value = !value;
                on_change()
            }}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
        >
            <h w=6 h=6 r=full justify=center bg={pal.primary.alpha(on)}>
                <icon path={TICK} size=4 stroke=3 color={pal.on_primary.alpha(on)} dy={(1.0 - on) * 0.75} />
                <stroke w=0.5 color={pal.edge_strong.mix(pal.primary, on)} />
            </>
        </>

    /// On or off, by tapping or by dragging. Writes through to the signal it's given.
    Switch(value: bool, label: Str = "", disabled = false, on_change: On = || {}) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        held := false
        under: f32 := 0.0
        t := ease(
            if held {
                under
            } else if value {
                1.0
            } else {
                0.0
            },
            if held { at_once() } else { motion.lively },
        )
        made := ctx(Material)
        // Held, it turns into a drop of glass, unless nothing's made of that here.
        glass := if made.depth > 0.0 { ease(pressed, motion.quick) } else { 0.0 }
        size := ease(
            if pressed {
                7.5
            } else if value {
                6.0
            } else {
                4.5
            },
            motion.quick,
        )
        on := t.clamp(0.0, 1.0)

        <h
            w=13
            h=8
            r=full
            bg={linear(
                115,
                [
                    pal.surface_high.mix(pal.primary, on),
                    pal.surface_high.mix(pal.accent, on),
                ],
            )}
            opacity={if disabled { 0.4 } else { 1.0 }}
            role=switch
            label={label}
            checked={value}
            disabled={disabled}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
            onClick={|| {
                value = !value;
                on_change()
            }}
            axis=x
            onDrag={|d| {
                if d.moved {
                    under = (d.dx / 5.0 + if value { 1.0 } else { 0.0 }).clamp(0, 1).0;
                    held = !d.done;
                    // A flick decides it, or else which side it was let go on.
                    let to = if d.vx.abs() > 30.0 { d.vx > 0.0 } else { under > 0.5 };
                    if d.done && to != value {
                        value = to;
                        on_change()
                    }
                }
            }}
        >
            <stroke w=0.5 color={pal.edge_strong.alpha(1.0 - on)} />
            <h
                w={size}
                h={size}
                r=full
                justify=center
                dx={4.0 + 5.0 * t - size / 2.0}
                glass={glass * made.depth * 0.5}
                bg={pal.edge_strong.mix(pal.on_primary, on).alpha(1.0 - glass * 0.8)}
            >
                <icon path={TICK} size=4 stroke=3 color={pal.primary.alpha(on * (1.0 - glass))} />
                <fill color={if value { pal.primary.alpha(wash) } else { pal.surface.alpha(wash) }} />
            </>
        </>

    /// One of several, with its label. `Radios` holds a set of them.
    Radio(label: Str, on: bool, disabled = false, on_click: On = || {}) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        t := ease(on, motion.lively)
        <h
            gap={ctx(Sizes).gap + 0.5}
            min_h={ctx(Sizes).control}
            pr=2
            r=md
            opacity={if disabled { 0.4 } else { 1.0 }}
            role=radio
            label={label}
            checked={on}
            disabled={disabled}
            onClick={on_click}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
        >
            <h
                w=9
                h=9
                r=full
                justify=center
                bg={if on { pal.primary.alpha(wash) } else { pal.on_surface_dim.alpha(wash) }}
            >
                <h w=5 h=5 r=full justify=center>
                    <v w={(2.5 * t).max(0.0)} h={(2.5 * t).max(0.0)} r=full bg=primary />
                    <stroke w=0.5 color={pal.edge_strong.mix(pal.primary, t.clamp(0.0, 1.0))} />
                </>
            </>
            <text>{label}</>
        </>
    /// Choices under each other, one of them on. Arrow keys go through them. Writes through to the signal it's given.
    Radios(options: Vec<Str>, value: Str, label: Str = "", disabled = false, on_change: On = || {}) =
        <v role=list label={label} arrows align=start>
            for o in options key=o {
                <Radio
                    label={o}
                    on={o == value}
                    disabled={disabled}
                    onClick={|| {
                        value = o;
                        on_change()
                    }}
                />
            }
        </>

    /// A few choices next to each other, all as wide, with what marks the one that's on sliding between them. It can be dragged along. Writes through to the signal it's given.
    Segments(names: Vec<Str>, value: Str, label: Str = "", on_change: On = || {}) =
        motion := ctx(Motions)
        which := names.iter().position(|n| *n == value).unwrap_or(0) as f32
        // Where a finger or the pointer has it, counted in choices.
        under: f32 := 0.0
        held := false
        at := ease(
            if held { under } else { which },
            if held { Motion::from(60) } else { motion.quick },
        )
        late := ease(
            if held { under } else { which },
            if held { Motion::from(120) } else { motion.lively },
        )
        near := if held { libm::roundf(under) } else { which } as usize
        <grid
            h={ctx(Sizes).control + 1.0}
            pad=1
            r=full
            bg=surface_high
            role=list
            label={label}
            arrows
            cols={names.len()}
            rows=1
            axis=x
            onDrag={|d| {
                if d.moved && !names.is_empty() {
                    under = ((d.x.0 - 1.0) / (d.w.0 - 2.0).max(0.1) * names.len() as f32 - 0.5)
                        .clamp(0.0, names.len() as f32 - 1.0);
                    held = !d.done;
                    let i = libm::roundf(under) as usize;
                    if d.done && !d.lost && names[i] != value {
                        value = names[i];
                        on_change()
                    }
                }
            }}
        >
            <Mark at={at} late={late} of={names.len()} />
            for i in 0..names.len() {
                <Segment
                    i={i}
                    name={names[i]}
                    on={names[i] == value}
                    lit={i == near}
                    onClick={|| {
                        value = names[i];
                        on_change()
                    }}
                />
            }
        </>
    /// Its back follows its front, so it stretches on the way like something wet.
    Mark(at: f32, late: f32, of: usize) =
        one := space.w.0 / of.max(1) as f32
        <v col=0 row=0 r=full bg=surface shadow=0.75 dx={at.min(late) * one} w={(1.0 + (at - late).abs()) * one} />
    Segment(i: usize, name: Str, on: bool, lit: bool, on_click: On) =
        (hovered, _pressed, ring, _wash) := use_feel(false)
        <h
            col={i}
            row=0
            px=3
            r=full
            justify=center
            role=radio
            label={name}
            checked={on}
            onClick={on_click}
            hover={hovered}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
            ink={if lit || hovered { on_surface } else { on_surface_dim }}
        >
            <text style=label nowrap>{name}</>
        </>

    /// A few choices in a row, one of them on, each as wide as it needs. Writes through to the signal it's given.
    Tabs(names: Vec<Str>, value: Str, on_change: On = || {}) =
        <h role=list gap=0.5 pad=0.5 r=lg bg=surface_high wrap arrows>
            for name in names key=name {
                <Tab
                    name={name}
                    on={name == value}
                    onClick={|| {
                        value = name;
                        on_change()
                    }}
                />
            }
        </>
    Tab(name: Str, on: bool, on_click: On) =
        pal := ctx(Palette)
        (hovered, _pressed, ring, _wash) := use_feel(false)
        <h
            role=radio
            checked={on}
            label={name}
            px={ctx(Sizes).pad - 1.0}
            h={ctx(Sizes).control - 2.0}
            r=full
            justify=center
            onClick={on_click}
            hover={hovered}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
            bg={if on { pal.surface } else { Color::CLEAR }}
            shadow={if on { 0.5 } else { 0.0 }}
            ink={if on || hovered { on_surface } else { on_surface_dim }}
        >
            <text style=label nowrap>{name}</>
        </>

    /// A value on a ring, by dragging round it: the top is 0 and all the way round is `max`. It doesn't go past either end.
    /// What's inside goes in the middle.
    Knob(
        value: f32,
        label: Str = "",
        min: f32 = 0.0,
        max: f32 = 1.0,
        step: f32 = 0.0,
        size: f32 = 60.0,
        on_change: On = || {},
    ) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, _wash) := use_feel(false)
        band := size * 0.2
        held := false
        under: f32 := 0.0
        t := ease(
            if held { under } else { value / max },
            if held { Motion::from(70) } else { motion.lively },
        )
        angle := (t - 0.25) * core::f32::consts::TAU
        knob := ease(
            if pressed {
                band * 0.82
            } else if hovered {
                band * 0.76
            } else {
                band * 0.68
            },
            motion.lively,
        )
        far := (size - band) / 2.0
        steps := if step > 0.0 { (libm::roundf(max / step) as usize).min(60) } else { 0 }
        set := |to: f32| {
            let to = if step > 0.0 { libm::roundf(to / step) * step } else { to }.clamp(min, max);
            if to != value {
                value = to;
                on_change()
            }
        }
        <v
            w={size}
            h={size}
            r=full
            focusable
            role=slider
            label={label}
            range={(value, min, max)}
            focusRing={ring}
            hover={hovered}
            press={pressed}
            onKey={|k| {
                let by = if step > 0.0 { step } else { max / 20.0 };
                match &*k.key {
                    "ArrowRight" | "ArrowUp" => {
                        set(value + by);
                        k.take()
                    }
                    "ArrowLeft" | "ArrowDown" => {
                        set(value - by);
                        k.take()
                    }
                    "Home" => {
                        set(min);
                        k.take()
                    }
                    "End" => {
                        set(max);
                        k.take()
                    }
                    _ => {}
                }
            }}
            onDrag={|d| {
                let (x, y) = (d.x.0 - size / 2.0, d.y.0 - size / 2.0);
                let at = libm::atan2f(y, x) / core::f32::consts::TAU + 0.25;
                if !held {
                    under = value / max;
                    // Away from the handle it goes to what was pressed, wherever that is. The top is the end, unless it can be at 0.
                    let off = at + libm::roundf(under - at) - under;
                    if off.abs() * core::f32::consts::TAU * far > band / 2.0 {
                        under = if at < 0.0 {
                            at + 1.0
                        } else if at * max < min / 2.0 {
                            1.0
                        } else {
                            at
                        }
                    }
                }
                // From there on the way round that's nearest to where it was, so that it can't jump from one end to the other.
                under = (at + libm::roundf(under - at)).clamp(min / max, 1.0);
                held = !d.done;
                set(under * max)
            }}
        >
            <v pin=stretch r=full>
                <stroke
                    w={band}
                    color={linear(
                        180,
                        [
                            pal.surface_high.mix(pal.on_surface, 0.12),
                            pal.surface_high.mix(pal.surface, 0.5),
                        ],
                    )}
                />
            </>
            // Its light stays in the groove.
            <v pin=stretch r=full>
                <mask>
                    <v w=fill h=fill r=full>
                        <stroke w={band} color="#ffffff" />
                    </>
                </>
                <v w=fill h=fill r=full blur={band * 0.3}>
                    <stroke w={band} from=0 sweep={t.clamp(0.0, 1.0)} color={pal.primary.alpha(0.8)} />
                </>
            </>
            <v pin=stretch r=full pad={band * 0.05}>
                <v w=fill h=fill r=full>
                    <stroke
                        w={band * 0.9}
                        from=0
                        sweep={t.clamp(0.0, 1.0)}
                        color={linear(150, [pal.accent, pal.primary])}
                    />
                </>
            </>
            for i in 0..steps {
                <v
                    pin=start
                    w={band * 0.1}
                    h={band * 0.1}
                    r=full
                    bg={if (i as f32) < t * steps as f32 {
                        pal.on_primary.alpha(0.5)
                    } else {
                        pal.on_surface.alpha(0.35)
                    }}
                    dx={around(size, far, i as f32 / steps as f32).0 - band * 0.05}
                    dy={around(size, far, i as f32 / steps as f32).1 - band * 0.05}
                />
            }
            <h pin=stretch justify=center>{children}</>
            <v
                pin=start
                w={knob}
                h={knob}
                r=full
                shadow=2
                bg={linear(180, ["#ffffff", "#e4e1ea"])}
                dx={size / 2.0 + far * libm::cosf(angle) - knob / 2.0}
                dy={size / 2.0 + far * libm::sinf(angle) - knob / 2.0}
                outline={halo(ring)}
                outlineColor=primary
            />
        </>
}
/// Where something is that's part of the way round, from the top.
fn around(size: f32, far: f32, t: f32) -> (f32, f32) {
    let a = (t - 0.25) * core::f32::consts::TAU;
    (size / 2.0 + far * libm::cosf(a), size / 2.0 + far * libm::sinf(a))
}
