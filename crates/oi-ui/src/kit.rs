//! The default components, written with the same `ui!` apps use. Copy one to change it.
use crate::prelude::*;
use alloc::{format, string::String, vec::Vec};

/// How loud a button is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Filled, Soft, Plain, Danger }

/// 1 to however many lines there are, against the right.
fn numbers(text: &str) -> Str { let n = text.matches('\n').count() + 1; let wide = format!("{n}").len().max(2); (1..n + 1).map(|i| format!("{i:>wide$}\n")).collect::<String>().trim_end().into() }

const CHECK: &str = "M5 12.5 L10 17.5 L19 7.5";

ui! {
    /// A whole screen: scrolls, stays clear of notches, and holds a centred column no wider than `width`.
    Page(width = 150, gap = 6) =
        safe := Window::signal().it().insets()
        <v scroll h=fill bg=background ink=on_surface pl={4.0 + safe[0]} pt={12.0 + safe[1]} pr={4.0 + safe[2]} pb={16.0 + safe[3]}>
            <v w=fill max_w={width} place=center gap={gap}>{children}</>
        </>

    /// A hairline between things in a column.
    Divider() = <v h=hairline bg=edge />

    /// A button. Its label is whatever goes inside.
    Btn(on_click: On = || {}, look: Look = Look::Filled, disabled = false) =
        pal := use_ctx(Palette)
        hovered := false
        pressed := false
        ring := false
        face := match look { Look::Filled => pal.primary, Look::Soft => pal.primary_soft, _ => Color::CLEAR }
        ink := match look { Look::Filled => pal.on_primary, Look::Soft => pal.on_primary_soft, Look::Plain => pal.on_surface_dim, Look::Danger => pal.danger }
        // A filled face mixes towards its ink; a clear one takes a faint wash of it.
        wash := use_ease(if disabled { 0.0 } else if pressed { 0.16 } else if hovered { 0.08 } else { 0.0 }, 120)
        shown := if face.a == 0.0 { ink.alpha(wash) } else { face.mix(ink, wash) }

        <h r=full px=4 py=1 min_h=9 justify=center gap=2 bg={shown} ink={ink} style=label opacity={if disabled { 0.4 } else { 1.0 }}
            role=button disabled={disabled} onClick={on_click} hover={hovered} press={pressed} focusRing={ring}>
            {children}
            <FocusRing on={ring} />
        </>

    /// A square button holding one icon. `label` is what screen readers say.
    IconBtn(path: Str, label: Str, on_click: On = || {}, size = 10, ink: Color = Color::CLEAR) =
        pal := use_ctx(Palette)
        hovered := false
        pressed := false
        ring := false
        color := if ink.a == 0.0 { pal.on_surface_dim } else { ink }
        wash := use_ease(if pressed { 0.16 } else if hovered { 0.08 } else { 0.0 }, 120)

        <h w={size} h={size} r=full justify=center bg={color.alpha(wash)} role=button label={label}
            onClick={on_click} hover={hovered} press={pressed} focusRing={ring}>
            <icon path={path} stroke=2 color={color} />
            <FocusRing on={ring} />
        </>

    /// A round checkbox. Writes through to the signal it's given.
    Check(value: bool, label: Str = "", on_change: On = || {}) =
        pal := use_ctx(Palette)
        hovered := false
        pressed := false
        ring := false
        on := use_ease(if value { 1.0 } else { 0.0 }, 180)
        wash := use_ease(if pressed { 0.16 } else if hovered { 0.08 } else { 0.0 }, 120)
        accent := if value { pal.primary } else { pal.on_surface_dim }

        <h w=10 h=10 r=full justify=center bg={accent.alpha(wash)} role=checkbox checked={value} label={label}
            onClick={|| { value = !value; on_change() }} hover={hovered} press={pressed} focusRing={ring}>
            <h w=6 h=6 r=full justify=center bg={pal.primary.alpha(on)}>
                <icon path={CHECK} size=4 stroke=3 color={pal.on_primary.alpha(on)} dy={(1.0 - on) * 0.75} />
                <stroke w=0.5 color={pal.edge_strong.mix(pal.primary, on)} />
            </>
            <FocusRing on={ring} />
        </>

    /// A few choices in a row, one of them on. Writes through to the signal it's given.
    Tabs(names: Vec<Str>, value: Str, on_change: On = || {}) =
        <h role=list gap=0.5 pad=0.5 r=full bg=surface_high>
            for name in names key name { <Tab name={name} on={name == value} onClick={|| { value = name; on_change() }} /> }
        </>
    Tab(name: Str, on: bool, on_click: On) =
        pal := use_ctx(Palette)
        hovered := false
        ring := false
        <h role=radio checked={on} label={name} px=3 h=7 r=full justify=center onClick={on_click} hover={hovered} focusRing={ring}
            bg={if on { pal.surface } else { Color::CLEAR }} shadow={if on { 0.5 } else { 0.0 }} ink={if on || hovered { pal.on_surface } else { pal.on_surface_dim }}>
            <text style=label nowrap>{name}</>
            <FocusRing on={ring} />
        </>

    /// Code to edit, its lines numbered and scrolling sideways rather than wrapping. `inks` colours it and
    /// `marks` underlines it.
    CodeEditor(value: Str, label: Str = "Code", selection: (usize, usize) = (0, 0), focused = false, inks: Inks = Inks::default(), marks: Marks = Marks::default(), on_enter: On = || {}) =
        room := space.h
        <v scroll h=fill bg=surface ink=on_surface style=code>
            <h align=start min_h={room} py=3 gap=3>
                <text pl=3 color=on_surface_faint nowrap>{numbers(&value)}</>
                <textarea value={value} selection={selection} label={label} w=fill min_h={room - 6} nowrap indent="    " inks={inks} marks={marks} focus={focused} onEnter={on_enter} />
            </>
        </>

    /// Shows which control the keyboard is on. Takes its container's shape.
    FocusRing(on: bool) =
        if on { <stroke w=0.5 align=outside color=primary /> }
}
