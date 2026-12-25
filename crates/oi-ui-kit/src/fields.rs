//! What's typed or set.
use crate::{DOWN, TICK, buttons::*, overlays::*, sizes::*};
use alloc::{format, string::String, vec::Vec};
use oi_ui::prelude::*;

/// 1 to however many lines there are, against the right.
fn numbers(text: &str) -> Str {
    let n = text.matches('\n').count() + 1;
    let wide = format!("{n}").len().max(2);
    (1..n + 1)
        .map(|i| format!("{i:>wide$}\n"))
        .collect::<String>()
        .trim_end()
        .into()
}

/// The nearest value there's a step for.
fn stepped(v: f32, min: f32, max: f32, step: f32) -> f32 {
    let v = if step > 0.0 {
        min + ((v - min) / step + 0.5) as i64 as f32 * step
    } else {
        v
    };
    v.clamp(min, max.max(min))
}

ui! {
    /// A value between two others, set by dragging, tapping or arrow keys. Writes through to the signal it's given.
    Slider(value: f32, min = 0.0, max = 100.0, step = 0.0, label: Str = "", disabled = false, on_change: On = || {}) =
        motion := ctx(Motions)
        (hovered, pressed, ring, _wash) := use_feel(disabled)
        part := ((value - min) / (max - min).max(1e-6)).clamp(0.0, 1.0)
        t := ease(part, if pressed { at_once() } else { motion.quick })
        thumb := ease(if pressed { 0.5 } else { 1.0 }, motion.quick)
        by := if step > 0.0 { step } else { (max - min) / 20.0 }
        go := |to: f32| {
            let to = stepped(to, min, max, step);
            if to != value {
                value = to;
                on_change()
            }
        }

        <h
            w=fill
            h=11
            r=md
            role=slider
            focusable
            label={label}
            range={(value, min, max)}
            disabled={disabled}
            opacity={if disabled { 0.4 } else { 1.0 }}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            cursor=pointer
            axis=x
            onDrag={|d| {
                if !d.lost && (d.moved || d.done) {
                    go(min + ((d.x - 2) / (d.w - 4).max(0.1)).clamp(0, 1).0 * (max - min))
                }
            }}
            onKey={|k| {
                let to = match &*k.key {
                    "ArrowRight" | "ArrowUp" => value + by,
                    "ArrowLeft" | "ArrowDown" => value - by,
                    "PageUp" => value + by * 5.0,
                    "PageDown" => value - by * 5.0,
                    "Home" => min,
                    "End" => max,
                    _ => return,
                };
                k.take();
                go(to)
            }}
        >
            <v w={fr(t)} min_w=1 h=4 r=sm bg={filled(&ctx(Palette), 90.0, 0.0)} />
            <h w=4 h=fill justify=center>
                <v
                    w={thumb}
                    h={if ring { 11.0 } else { 9.0 + thumb * 1.0 }}
                    r=full
                    bg=primary
                    outline={halo(ring)}
                    outlineColor=primary
                />
            </>
            <v w={fr(1.0 - t)} min_w=1 h=4 r=sm bg=primary_soft />
        </>

    /// A line to type in, with its label, and `hint` or `error` under it. Writes through to the signal it's given.
    Field(
        value: Str,
        label: Str = "",
        placeholder: Str = "",
        hint: Str = "",
        error: Str = "",
        disabled = false,
        focused = false,
        on_enter: On = || {},
    ) =
        pal := ctx(Palette)
        hovered := false
        sizes := ctx(Sizes)
        wrong := !error.is_empty()
        t := ease(focused, 180)
        accent := if wrong { pal.danger } else { pal.primary }
        <v gap=1.5 opacity={if disabled { 0.4 } else { 1.0 }}>
            <v
                r=md
                px={sizes.pad - 0.5}
                py={sizes.gap}
                bg={pal.surface_high.mix(pal.on_surface, ease(hovered, 150) * 0.05)}
                hover={hovered}
                role=decoration
                focusable=false
                onClick={|| {
                    if !disabled {
                        focused = true
                    }
                }}
            >
                if !label.is_empty() {
                    <text style=caption color={if wrong { pal.danger } else { pal.on_surface_dim.mix(pal.primary, t) }}>
                        {label}
                    </>
                }
                <input
                    value={value}
                    label={if label.is_empty() { placeholder } else { label }}
                    placeholder={placeholder}
                    h=6
                    w=fill
                    disabled={disabled}
                    focus={focused}
                    onEnter={on_enter}
                />
                <stroke w=0.5 color={if wrong { accent } else { accent.alpha(t) }} />
            </>
            if wrong {
                <text role=status px={sizes.pad - 0.5} style=caption color=danger>{error}</>
            } else if !hint.is_empty() {
                <text px={sizes.pad - 0.5} style=caption color=on_surface_dim>{hint}</>
            }
        </>

    /// One of several, from a menu. Writes through to the signal it's given.
    Select(
        options: Vec<Str>,
        value: Str,
        label: Str = "",
        placeholder: Str = "Choose",
        disabled = false,
        on_change: On = || {},
    ) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        open := false
        sizes := ctx(Sizes)
        <h
            r=md
            px={sizes.pad - 0.5}
            py={sizes.gap}
            gap={sizes.gap}
            bg={pal.surface_high.mix(pal.on_surface, wash * 0.6)}
            role=button
            label="{label} {value}"
            expanded={open}
            disabled={disabled}
            opacity={if disabled { 0.4 } else { 1.0 }}
            onClick={|| open = true}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
        >
            <v w=fill>
                if !label.is_empty() { <text style=caption color=on_surface_dim>{label}</> }
                <text nowrap h=6 color={if value.is_empty() { pal.on_surface_faint } else { pal.on_surface }}>
                    {if value.is_empty() { placeholder } else { value }}
                </>
            </>
            <icon path={DOWN} size={sizes.icon} stroke=2 color=on_surface_dim dy={ease(open, motion.lively) * 0.5} />
            <Menu open={open} label={label} wide>
                for o in options key=o {
                    <MenuItem
                        on={o == value}
                        onClick={|| {
                            value = o;
                            on_change()
                        }}
                    >
                        <text w=fill>{o}</>
                        if o == value { <icon path={TICK} size=4.5 stroke=2.5 color=primary /> }
                    </>
                }
            </>
        </>

    /// Code to edit, its lines numbered and scrolling sideways rather than wrapping. `inks` colours it and
    /// `marks` underlines it.
    CodeEditor(
        value: Str,
        label: Str = "Code",
        selection: (usize, usize) = (0, 0),
        focused = false,
        inks: Inks = Inks::default(),
        marks: Marks = Marks::default(),
        on_enter: On = || {},
    ) =
        <v scroll h=fill style=code>
            <h h=fill align=start py=3 gap=3>
                <text role=decoration pl=3 color=on_surface_faint nowrap>{numbers(&value)}</>
                <textarea
                    value={value}
                    selection={selection}
                    label={label}
                    w=fill
                    h=fill
                    nowrap
                    indent="    "
                    inks={inks}
                    marks={marks}
                    focus={focused}
                    onEnter={on_enter}
                />
            </>
        </>
}
