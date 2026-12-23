//! A component library as someone else would have written it for the first oi-ui, using everything COMPONENTS.md promises.
//! If a change to oi-ui breaks this, it's the change that has to give. So never edit it: see COMPONENTS.md.
#![no_std]
extern crate alloc;
use alloc::vec::Vec;
use oi_ui::{grid::{Arrange, Ask, Axis, Cell, Room}, prelude::*};

/// Tags in lowercase look in whatever's called `kit`.
pub mod kit { pub use crate::{Knob, Pill, Pop, Pick, Shelf, Turns, Wall}; }

/// Its own words, and its own tokens.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone { Loud, Quiet }
#[derive(Clone, PartialEq, Debug)]
pub struct Brand { pub glow: Color, pub height: f32 }
impl Default for Brand { fn default() -> Self { Brand { glow: Color::hex(0xff8800ff), height: 10.0 } } }

/// Each half as wide as the one before.
pub struct Halves;
impl Arrange for Halves {
    fn settled(&self, axis: Axis, room: bool) -> bool { axis == Axis::X && room }
    fn place(&self, ask: &Ask) -> Vec<Cell> {
        if ask.axis == Axis::Y { return ask.kids.iter().map(|k| Cell::new(0.0, k.most())).collect() }
        let mut left = match ask.room { Room::Of(w) => w, _ => ask.kids.iter().map(|k| k.most()).sum() };
        let mut at = 0.0;
        ask.kids.iter().map(|_| { left /= 2.0; at += left; Cell::new(at - left, left) }).collect()
    }
}
/// A plain function that chooses a column by height.
pub fn two(ask: &Ask) -> Vec<Cell> {
    let w = (ask.width - ask.gap) / 2.0;
    if ask.axis == Axis::X { return ask.kids.iter().map(|_| Cell::new(0.0, w)).collect() }
    let mut ends = [0.0f32; 2];
    ask.kids.iter().map(|k| { let c = (ends[1] < ends[0]) as usize; let cell = Cell::new(ends[c], k.most()).across(c as f32 * (w + ask.gap)); ends[c] += cell.size + ask.gap; cell }).collect()
}

ui! {
    use_glow(on: bool) -> (Signal<bool>, Signal<f32>) =
        over := false
        t := ease(on || over, 120)
        (over, t)

    /// Props with and without defaults, a handler, its own words, children, and every kind of token.
    Pill(on_click: On = || {}, tone: Tone = Tone::Loud, disabled = false) =
        pal := ctx(Palette)
        brand := ctx(Brand)
        motions := ctx(Motions)
        (over, t) := use_glow(false)
        press := false
        ring := false
        r := ease(if press { 1.0 } else { 4.0 }, motions.lively)
        <h r={r} px=4 h={brand.height} gap=1 justify=center style=label ink=on_primary
            bg={if tone == Tone::Loud { pal.primary.mix(brand.glow, t) } else { pal.surface_high }}
            role=button disabled={disabled} onClick={on_click} hover={over} press={press} focusRing={ring}>
            {children}
            if ring { <stroke w=0.5 align=outside color=primary /> }
        </>

    /// Dragging, keys and a range, writing to the signal it's given.
    Knob(value: f32, label: Str, on_change: On = || {}) =
        <h w=fill h=8 r=full bg=surface_high role=slider focusable label={label} range={(value, 0, 1)} axis=x
            onDrag={|d| { value = (d.x / d.w).clamp(0, 1).0; if d.done { on_change() } }}
            onKey={|k| if &*k.key == "ArrowRight" { k.take(); value = (value + 0.1).min(1.0); on_change() }}>
            <v w={fr(value)} h=fill bg={linear(90, ["#ff8800", "#ff0088"])} />
            <v w={fr(1.0 - value)} />
        </>

    /// Goes over everything, and away by itself.
    Pop(open: bool, ms = 500) =
        shown := ease(open, Motion::new(|ms| (ms < 200.0).then(|| ms / 200.0)))
        effect(|| if open { after(ms, || open = false) })
        if open || shown > 0.0 {
            <layer align=center justify=center inert={!open} bg={Color::rgb(0).alpha(shown * 0.4)} onDismiss={|| open = false}>
                <v role=dialog label="Pop" pad=4 r=lg bg=surface opacity={shown} backdropBlur=1>{children}</>
            </>
        }

    Pick(options: Vec<Str>, value: Str) =
        open := false
        <pill onClick={|| open = true} tone=quiet>
            <text color=on_surface>{value}</>
            if open {
                <layer at=below align=stretch bg=surface shadow=2 onDismiss={|| open = false}>
                    <v role=menu arrows>for o in options key=o { <h role=menuitem h=8 onClick={|| { value = o; open = false }}><text>{o}</></> }</>
                </>
            }
        </>

    /// Goes away for real, and still fades. What's named turns into what else is.
    Turns(open: bool, t = 1.0) =
        <v on={open} t={t} keep motion={spring(300, 0)} flight={arc} enter={|t| Pose::new().fade(t)} leave={|t| Pose::new().fade(t).slide(1 - t, 0)}>
            if open { <v shared="it" h=20 r=md role=listitem label="large" pose={Pose::new().scale(0.5)} /> }
            else { <v shared="it" w=10 h=10 role=listitem label="small" /> }
        </>

    Shelf() = <layout by={Halves} gap=0 role=list label="shelf">{children}</>
    Wall(n = 4) = <layout by={two} gap=2 role=list label="wall">for i in 0..n { <v h={2 + i * 2} role=listitem label="brick {i}" /> }</>
}
