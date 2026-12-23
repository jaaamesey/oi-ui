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

        <h w=10 h=10 r=full justify=center bg={accent.alpha(wash)} role=checkbox checked={value} label={label} disabled={disabled} opacity={if disabled { 0.4 } else { 1.0 }}
            onClick={|| { value = !value; on_change() }} hover={hovered} press={pressed} focusRing={ring}>
            <h w=6 h=6 r=full justify=center bg={pal.primary.alpha(on)}>
                <icon path={TICK} size=4 stroke=3 color={pal.on_primary.alpha(on)} dy={(1.0 - on) * 0.75} />
                <stroke w=0.5 color={pal.edge_strong.mix(pal.primary, on)} />
            </>
            <FocusRing on={ring} />
        </>

    /// On or off, by tapping or by dragging. Writes through to the signal it's given.
    Switch(value: bool, label: Str = "", disabled = false, on_change: On = || {}) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        held := false
        under: f32 := 0.0
        t := ease(if held { under } else if value { 1.0 } else { 0.0 }, if held { at_once() } else { motion.lively })
        made := ctx(Material)
        // Held, it turns into a drop of glass, unless nothing's made of that here.
        glass := if made.depth > 0.0 { ease(pressed, motion.quick) } else { 0.0 }
        size := ease(if pressed { 7.5 } else if value { 6.0 } else { 4.5 }, motion.quick)
        on := t.clamp(0.0, 1.0)

        <h w=13 h=8 r=full bg={linear(115, [pal.surface_high.mix(pal.primary, on), pal.surface_high.mix(pal.accent, on)])} opacity={if disabled { 0.4 } else { 1.0 }}
            role=switch label={label} checked={value} disabled={disabled} hover={hovered} press={pressed} focusRing={ring}
            onClick={|| { value = !value; on_change() }}
            axis=x onDrag={|d| if d.moved {
                under = (d.dx / 5.0 + if value { 1.0 } else { 0.0 }).clamp(0, 1).0;
                held = !d.done;
                // A flick decides it, or else which side it was let go on.
                let to = if d.vx.abs() > 30.0 { d.vx > 0.0 } else { under > 0.5 };
                if d.done && to != value { value = to; on_change() }
            }}>
            <stroke w=0.5 color={pal.edge_strong.alpha(1.0 - on)} />
            <h w={size} h={size} r=full justify=center dx={4.0 + 5.0 * t - size / 2.0} glass={glass * made.depth * 0.5} bg={pal.edge_strong.mix(pal.on_primary, on).alpha(1.0 - glass * 0.8)}>
                <icon path={TICK} size=4 stroke=3 color={pal.primary.alpha(on * (1.0 - glass))} />
                <fill color={if value { pal.primary.alpha(wash) } else { pal.surface.alpha(wash) }} />
            </>
            <FocusRing on={ring} />
        </>

    /// One of several, with its label. `Radios` holds a set of them.
    Radio(label: Str, on: bool, disabled = false, on_click: On = || {}) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        t := ease(on, motion.lively)
        <h gap={ctx(Sizes).gap + 0.5} min_h={ctx(Sizes).control} pr=2 r=md opacity={if disabled { 0.4 } else { 1.0 }}
            role=radio label={label} checked={on} disabled={disabled} onClick={on_click} hover={hovered} press={pressed} focusRing={ring}>
            <h w=9 h=9 r=full justify=center bg={if on { pal.primary.alpha(wash) } else { pal.on_surface_dim.alpha(wash) }}>
                <h w=5 h=5 r=full justify=center>
                    <v w={(2.5 * t).max(0.0)} h={(2.5 * t).max(0.0)} r=full bg=primary />
                    <stroke w=0.5 color={pal.edge_strong.mix(pal.primary, t.clamp(0.0, 1.0))} />
                </>
            </>
            <text>{label}</>
            <FocusRing on={ring} />
        </>
    /// Choices under each other, one of them on. Arrow keys go through them. Writes through to the signal it's given.
    Radios(options: Vec<Str>, value: Str, label: Str = "", disabled = false, on_change: On = || {}) =
        <v role=list label={label} arrows align=start>
            for o in options key=o { <Radio label={o} on={o == value} disabled={disabled} onClick={|| { value = o; on_change() }} /> }
        </>

    /// A few choices next to each other, all as wide, with what marks the one that's on sliding between them. Writes through to the signal it's given.
    Segments(names: Vec<Str>, value: Str, label: Str = "", on_change: On = || {}) =
        motion := ctx(Motions)
        at := ease(names.iter().position(|n| *n == value).unwrap_or(0) as f32, motion.lively)
        <grid h={ctx(Sizes).control + 1.0} pad=1 r=full bg=surface_high role=list label={label} arrows cols={names.len()} rows=1>
            <Mark at={at} of={names.len()} />
            for i in 0..names.len() { <Segment i={i} name={names[i]} on={names[i] == value} onClick={|| { value = names[i]; on_change() }} /> }
        </>
    Mark(at: f32, of: usize) = <v col=0 row=0 r=full bg=surface shadow=0.75 dx={space.w * Num(at) / Num::from(of.max(1))} />
    Segment(i: usize, name: Str, on: bool, on_click: On) =
        (hovered, _pressed, ring, _wash) := use_feel(false)
        <h col={i} row=0 px=3 r=full justify=center role=radio label={name} checked={on} onClick={on_click} hover={hovered} focusRing={ring}
            ink={if on || hovered { on_surface } else { on_surface_dim }}>
            <text style=label nowrap>{name}</>
            <FocusRing on={ring} />
        </>

    /// A few choices in a row, one of them on, each as wide as it needs. Writes through to the signal it's given.
    Tabs(names: Vec<Str>, value: Str, on_change: On = || {}) =
        <h role=list gap=0.5 pad=0.5 r=lg bg=surface_high wrap arrows>
            for name in names key=name { <Tab name={name} on={name == value} onClick={|| { value = name; on_change() }} /> }
        </>
    Tab(name: Str, on: bool, on_click: On) =
        pal := ctx(Palette)
        (hovered, _pressed, ring, _wash) := use_feel(false)
        <h role=radio checked={on} label={name} px={ctx(Sizes).pad - 1.0} h={ctx(Sizes).control - 2.0} r=full justify=center onClick={on_click} hover={hovered} focusRing={ring}
            bg={if on { pal.surface } else { Color::CLEAR }} shadow={if on { 0.5 } else { 0.0 }} ink={if on || hovered { on_surface } else { on_surface_dim }}>
            <text style=label nowrap>{name}</>
            <FocusRing on={ring} />
        </>
}
