//! What's pressed, and how everything that can be feels.
use crate::sizes::*;
use oi_ui::prelude::*;

/// How loud a button is.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Look {
    Filled,
    Soft,
    Outline,
    Plain,
    Danger,
}

ui! {
    /// Whether something is pointed at, pressed, and focused by keyboard, to bind to `hover`, `press` and `focusRing`.
    /// And how much of its ink to wash over it for that.
    use_feel(disabled: bool) -> (Signal<bool>, Signal<bool>, Signal<bool>, Signal<f32>) =
        hovered := false
        pressed := false
        ring := false
        wash := ease(
            if disabled {
                0.0
            } else if pressed {
                0.16
            } else if hovered {
                0.08
            } else {
                0.0
            },
            150,
        )
        (hovered, pressed, ring, wash)

    /// Shows which control the keyboard is on. Takes its container's shape.
    FocusRing(on: bool) =
        if on { <stroke w=0.5 align=outside color=primary /> }

    /// A button. Its label is whatever goes inside.
    Btn(on_click: On = || {}, look: Look = Look::Filled, disabled = false) =
        pal := ctx(Palette)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        face := match look {
            Look::Filled => pal.primary,
            Look::Soft => pal.primary_soft,
            _ => Color::CLEAR,
        }
        ink := match look {
            Look::Filled => pal.on_primary,
            Look::Soft => pal.on_primary_soft,
            Look::Danger => pal.danger,
            Look::Outline => pal.on_surface,
            _ => pal.on_surface_dim,
        }
        // A filled face mixes towards its ink; a clear one takes a faint wash of it.
        shown := if look == Look::Filled {
            filled(&pal, 115.0, wash)
        } else if face.a == 0.0 {
            ink.alpha(wash).into()
        } else {
            face.mix(ink, wash).into()
        }
        sizes := ctx(Sizes)

        <h
            r=full
            px={sizes.pad}
            py=1
            min_h={sizes.control}
            justify=center
            gap={sizes.gap}
            bg={shown}
            ink={ink}
            style=label
            opacity={if disabled { 0.4 } else { 1.0 }}
            shadow={if look == Look::Filled && !disabled { 0.5 + wash * 2.0 } else { 0.0 }}
            shadowColor={pal.primary.alpha(0.55)}
            role=button
            disabled={disabled}
            onClick={on_click}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
        >
            {children}
            if look == Look::Filled { <stroke color={Color::rgb(0xffffff).alpha(0.16)} w={sizes.line} /> }
            if look == Look::Outline { <stroke color={pal.edge_strong.alpha(0.6)} w={sizes.line} /> }
        </>

    /// A square button holding one icon. `label` is what screen readers say.
    IconBtn(
        path: Str,
        label: Str,
        on_click: On = || {},
        size: f32 = ctx(Sizes).control + 1.0,
        ink: Color = Color::CLEAR,
        disabled = false,
    ) =
        pal := ctx(Palette)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        color := if ink.a == 0.0 { pal.on_surface_dim } else { ink }
        sizes := ctx(Sizes)

        <h
            w={size}
            h={size}
            r=full
            justify=center
            bg={color.alpha(wash)}
            opacity={if disabled { 0.4 } else { 1.0 }}
            role=button
            label={label}
            disabled={disabled}
            onClick={on_click}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
        >
            <icon path={path} size={sizes.icon.min(size * 0.625)} stroke=2 color={color} />
        </>

    /// Something short to turn on and off, such as a filter. Writes through to the signal it's given.
    Chip(label: Str, on: bool, disabled = false, on_change: On = || {}) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (hovered, pressed, ring, wash) := use_feel(disabled)
        sizes := ctx(Sizes)
        radii := ctx(Radii)
        t := ease(on, motion.lively)
        h := sizes.control - 1.0
        round := ease(corner(if on { radii.sm } else { radii.full }, h), motion.lively)
        ink := if on { pal.on_primary_soft } else { pal.on_surface_dim }

        <h
            h={h}
            px={sizes.pad - 1.0}
            r={round}
            bg={pal.surface.mix(pal.primary_soft, t.clamp(0.0, 1.0)).mix(ink, wash)}
            ink={ink}
            style=label
            opacity={if disabled { 0.4 } else { 1.0 }}
            role=checkbox
            label={label}
            checked={on}
            disabled={disabled}
            onClick={|| {
                on = !on;
                on_change()
            }}
            hover={hovered}
            press={pressed}
            focusRing={ring}
            outline={halo(ring)}
            outlineColor=primary
        >
            <h w={(t * 5.0).max(0.0)} clip>
                <icon path={crate::TICK} size=4 stroke=2.5 />
            </>
            <text nowrap>{label}</>
            <stroke w={sizes.line} color={pal.edge_strong.alpha(0.5 * (1.0 - t.clamp(0.0, 1.0)))} />
        </>
}
