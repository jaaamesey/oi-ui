//! What holds things and says how they are.
use crate::{DOWN, UP, buttons::*, kit, sizes::*};
use alloc::vec::Vec;
use oi_ui::{
    grid::{Arrange, Ask, Axis, Cell, Kid, Room},
    prelude::*,
};

/// Which of the things around is the open one, if there can only be one.
#[derive(Clone, PartialEq, Default)]
struct Folds {
    one: bool,
    at: Str,
}

/// How a card stands out from what it's on.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Frame {
    Raised,
    Flat,
    Outline,
}

/// As much of what's inside as `part` says, from the top.
struct Part(f32);
impl Arrange for Part {
    fn place(&self, ask: &Ask) -> Vec<Cell> {
        let size = |k: &Kid| match (ask.axis, ask.room) {
            (Axis::X, Room::Of(w)) => w,
            (Axis::X, _) => k.most(),
            _ => k.most() * self.0.max(0.0),
        };
        ask.kids.iter().map(|k| Cell::new(0.0, size(k))).collect()
    }
}

/// Columns no narrower than `min`, each child going where there's least above it: `<layout by={masonry(60)} gap=4>`.
pub fn masonry(min: impl Into<Num>) -> Masonry {
    Masonry(min.into().0)
}
#[derive(Clone, Copy, PartialEq)]
pub struct Masonry(f32);
impl Arrange for Masonry {
    fn settled(&self, axis: Axis, room: bool) -> bool {
        axis == Axis::X && room
    }
    fn place(&self, ask: &Ask) -> Vec<Cell> {
        let x = ask.axis == Axis::X;
        let (n, w) = if x { ask.room } else { Room::Of(ask.width) }.columns(self.0, ask.gap, ask.kids);
        if x {
            return (0..ask.kids.len())
                .map(|i| Cell::new((i % n) as f32 * (w + ask.gap), w))
                .collect();
        }
        let mut ends = alloc::vec![0.0; n];
        ask.kids
            .iter()
            .map(|k| {
                let c = (1..n).fold(0, |c, i| if ends[i] < ends[c] { i } else { c });
                let cell = Cell::new(ends[c], k.most()).across(c as f32 * (w + ask.gap));
                ends[c] += cell.size + ask.gap;
                cell
            })
            .collect()
    }
}

ui! {
    /// A whole screen: scrolls, stays clear of notches, and holds a centred column no wider than `width`.
    /// With a `title` that stays on top, what goes under it blurs more the further up it is. `actions` go at the end of that.
    Page(width = 150, gap = 6, title: Str = "", actions: Ui = Ui::new(|| ()), on_near_end: On = || {}) =
        safe := ctx(Window).safe
        made := ctx(Material)
        pal := ctx(Palette)
        bar := ctx(Sizes).control + 6.0
        <v h=fill bg=background ink=on_surface>
            <v
                h=fill
                scroll
                onNearEnd={on_near_end}
                pl={4.0 + safe[0]}
                pt={if title.is_empty() { 12.0 } else { bar + 4.0 } + safe[1]}
                pr={4.0 + safe[2]}
                pb={16.0 + safe[3]}
            >
                <v w=fill max_w={width} place=center gap={gap}>{children}</>
            </>
            if !title.is_empty() {
                <v
                    pin={(stretch, start)}
                    pl={4.0 + safe[0]}
                    pr={4.0 + safe[2]}
                    pt={safe[1]}
                    pb=4
                    inert
                    backdropBlur={fade(180, made.blur * 2.0, 0)}
                    bg={linear(180, [pal.background.alpha(0.8), pal.background.alpha(0.0)])}
                >
                    <h w=fill max_w={width} place=center h={bar}>
                        <text role=heading style=title w=fill lines=1>{title}</>
                        {actions}
                    </>
                </>
            }
        </>

    /// A hairline between things in a column.
    Divider() = <v h=hairline bg=edge />

    /// Two things side by side, and a handle between them to share the width out by: `<split at={mut part} aside={<Preview />}><Code /></split>`.
    /// `at` is the first one's part of it, and neither gets less than `min`. The arrow keys move it too, and a double click puts it in the middle.
    Split(mut at: f32 = 0.5, aside: Ui, label: Str = "Resize", min: f32 = 0.2) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (mut hover, mut press, mut focus_ring, _wash) := use_feel(false)
        room := (space.w.0 - 2.0).max(1.0)
        // Where on the handle it was taken hold of, which stays under the pointer.
        untracked mut from: Option<f32> := None
        // Whatever it's given, neither side goes away.
        least := if min.is_finite() { min.clamp(0.0, 0.5) } else { 0.2f32 }
        part := if at.is_finite() { at.clamp(least, 1.0 - least) } else { 0.5f32 }
        set := |to: f32| at = to.clamp(least, 1.0 - least)
        <h w=fill h=fill align=stretch>
            <v w={room * part}>{children}</>
            <h
                w=2
                justify=center
                align=center
                focusable
                role=slider
                label={label}
                range={(part, least, 1.0 - least)}
                cursor=columns
                mut hover
                mut press
                mut focusRing
                axis=x
                onDoubleClick={|| at = 0.5}
                onKey={|k| match &*k.key {
                    "ArrowLeft" => {
                        set(part - 0.05f32);
                        k.take()
                    }
                    "ArrowRight" => {
                        set(part + 0.05f32);
                        k.take()
                    }
                    "Home" => {
                        set(least);
                        k.take()
                    }
                    "End" => {
                        set(1.0 - least);
                        k.take()
                    }
                    _ => {}
                }}
                onDrag={|d| {
                    let was = from.unwrap_or(d.x.0);
                    if d.moved {
                        set(part + (d.x.0 - was) / room)
                    }
                    from = if d.done { None } else { Some(was) }
                }}
            >
                <v
                    w=1
                    h={ease(if press { 14.0 } else { 8.0 }, motion.quick)}
                    r=full
                    bg={if press || focus_ring {
                        pal.primary
                    } else if hover {
                        pal.on_surface_dim
                    } else {
                        pal.edge_strong
                    }}
                />
            </>
            <v w=fill>{aside}</>
        </>

    /// Things that belong together.
    Card(look: Frame = Frame::Raised, pad: f32 = ctx(Sizes).card, gap: f32 = ctx(Sizes).card_gap) =
        pal := ctx(Palette)
        <v
            r=xl
            squircle
            pad={pad}
            gap={gap}
            bg={match look {
                Frame::Flat => pal.surface_high,
                Frame::Outline => Color::CLEAR,
                _ => pal.surface,
            }}
            shadow={if look == Frame::Raised { 1.0 } else { 0.0 }}
        >
            if look != Frame::Flat { <stroke color=edge w={ctx(Sizes).line} /> }
            {children}
        </>

    /// A word or number about something.
    Badge(text: Str, look: Look = Look::Soft) =
        pal := ctx(Palette)
        <h
            h=5
            min_w=5
            px=1.75
            r=full
            justify=center
            place=center
            bg={match look {
                Look::Filled => pal.primary,
                Look::Danger => pal.danger,
                Look::Soft => pal.primary_soft,
                _ => pal.surface_high,
            }}
            ink={match look {
                Look::Filled => pal.on_primary,
                Look::Danger => pal.on_danger,
                Look::Soft => pal.on_primary_soft,
                _ => pal.on_surface_dim,
            }}
        >
            <text style=caption nowrap>{text}</>
        </>

    /// How far along something is, from 0 to 1.
    Progress(value: f32, label: Str = "Progress") =
        motion := ctx(Motions)
        t := ease(value.clamp(0.0, 1.0), motion.smooth)
        <h gap=1 h=1.5 w=fill role=progress label={label} range={(value, 0, 1)}>
            <v w={fr(t)} min_w=1.5 h=fill r=full bg={filled(&ctx(Palette), 90.0, 0.0)} />
            <v w={fr((1.0 - t).max(0.0))} h=fill r=full bg=primary_soft />
        </>
    /// The same, round.
    Dial(value: f32, label: Str = "Progress", size = 12) =
        motion := ctx(Motions)
        pal := ctx(Palette)
        t := ease(value.clamp(0.0, 1.0), motion.smooth)
        // What the round ends take up, so they don't touch.
        gap := if t > 0.0 && t < 1.0 { 0.06 } else { 0.0 }
        <v w={size} h={size} role=progress label={label} range={(value, 0, 1)}>
            <stroke w=1 from={t + gap} sweep={(1.0 - t - gap * 2.0).max(0.0)} color={pal.primary_soft} />
            <stroke w=1 from=0 sweep={t} color={pal.primary} />
            <h w=fill h=fill justify=center>{children}</>
        </>
    /// For when nobody knows how far along it is.
    Spinner(size = 8, label: Str = "Loading") =
        turn := ease_from(0.0, 1.0, turning(1100))
        breath := ease_from(0.0, 1.0, turning(1571))
        long := 0.45 + 0.3 * (0.5 - f32::abs(breath - 0.5))
        <v w={size} h={size} role=progress label={label}>
            <stroke w={size as f32 * 0.1} from={turn} sweep={long} color=primary />
        </>

    /// A row that does something, with a title and maybe more under it. What's inside goes at its end.
    Entry(title: Str, detail: Str = "", on = false, on_click: On = || {}) =
        pal := ctx(Palette)
        (mut hover, mut press, mut focus_ring, wash) := use_feel(false)
        <h
            px={ctx(Sizes).pad}
            py={ctx(Sizes).gap + 0.5}
            min_h={ctx(Sizes).control + 5.0}
            gap={ctx(Sizes).pad}
            r=lg
            bg={if on {
                pal.primary_soft.mix(pal.on_surface, wash * 0.6)
            } else {
                pal.on_surface.alpha(wash * 0.6)
            }}
            role=button
            label="{title} {detail}"
            onClick={on_click}
            mut hover
            mut press
            mut focusRing
            outline={halo(focus_ring)}
            outlineColor=primary
        >
            <v w=fill>
                <text>{title}</>
                if !detail.is_empty() { <text style=label color=on_surface_dim>{detail}</> }
            </>
            {children}
        </>

    /// Things to `<expand>`, only one of which is open at a time: the one whose title `at` is.
    Accordion(mut at: Str = "") =
        mut folds := Folds { one: true, at }
        effect(|| at = folds.at)
        <card pad=1 gap=0>
            <provide {mut folds}>{children}</>
        </>

    /// A title that shows and hides what's inside.
    Expand(title: Str, mut open = false) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (mut hover, mut press, mut focus_ring, wash) := use_feel(false)
        t := ease(open, motion.smooth)
        // In an accordion, the last to open is the one that is.
        mut around := ctx(Folds)
        effect(|| {
            if around.one {
                open = around.at == title
            }
        })
        toggle := || {
            open = !open;
            if around.one {
                around = Folds {
                    one: true,
                    at: if open { title } else { "".into() },
                }
            }
        }
        <v>
            <h
                min_h={ctx(Sizes).control + 3.0}
                px={ctx(Sizes).pad}
                gap={ctx(Sizes).gap}
                r=md
                bg={pal.on_surface.alpha(wash * 0.6)}
                role=button
                label={title}
                expanded={open}
                onClick={toggle}
                mut hover
                mut press
                mut focusRing
                outline={halo(focus_ring)}
                outlineColor=primary
            >
                <text w=fill style=label>{title}</>
                <icon path={if open { UP } else { DOWN }} size={ctx(Sizes).icon} stroke=2 color=on_surface_dim />
            </>
            if open || t > 0.0 {
                <layout by={Part(t)} clip opacity={t.clamp(0.0, 1.0)}>
                    <v place=start px={ctx(Sizes).pad} pt=1 pb={ctx(Sizes).pad} gap={ctx(Sizes).gap + 1.0}>{children}</>
                </>
            }
        </>
}
