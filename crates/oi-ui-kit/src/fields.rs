//! What's typed or set.
use crate::{DOWN, TICK, buttons::*, overlays::*, sizes::*};
use alloc::{format, string::String, vec::Vec};
use core::ops::Range;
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

/// What there is to say about something: how it's written, what it's for, and where it's from.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct About {
    pub title: Str,
    pub text: Str,
    pub from: Str,
}

/// Something that could be written in a field: `put` in place of what's in `at`, with the caret at the byte `caret` of that.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Suggestion {
    pub name: Str,
    pub about: About,
    pub at: Range<usize>,
    pub put: Str,
    pub caret: usize,
}
impl Suggestion {
    /// How it's written, after its name.
    fn rest(&self) -> Str {
        self.about.title.split_once(&*self.name).map_or("", |t| t.1).into()
    }
}
/// Where in which text someone could do with suggestions, and whether they asked for them rather than only typed.
#[derive(Clone, PartialEq, Debug)]
pub struct Asked {
    pub of: Str,
    pub at: usize,
    pub by_hand: bool,
}

/// How many suggestions show at a time.
const FEW: usize = 8;

/// Whether `new` is `old` with a little more typed right before `at`, or, if there's something suggested already, a little less.
fn typed(old: &str, new: &str, at: usize, open: bool) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (more, less) = (new.len().saturating_sub(old.len()), old.len().saturating_sub(new.len()));
    let (Some(before), Some(after)) = (new.get(..at), new.get(at..)) else {
        return false;
    };
    if less > 0 {
        return open && old.starts_with(before) && old.ends_with(after) && before.ends_with(|c| word(c) || c == '.');
    }
    let Some(start) = at.checked_sub(more).filter(|_| more > 0) else {
        return false;
    };
    let (Some(kept), Some(put)) = (new.get(..start), new.get(start..at)) else {
        return false;
    };
    old.starts_with(kept) && old.ends_with(after) && (put.chars().all(word) || matches!(put, "." | "<" | ":" | "="))
}

/// Where next to a word something starts that's at least so wide, if there's that much space. It stays in there, as what's next to
/// that may be something of the platform's, which nothing can be drawn over.
fn beside(word: Word, space: Num, least: f32) -> f32 {
    word.x.0.min(space.0 - least).max(0.0)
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
    /// A value between two others, set by dragging, tapping or arrow keys.
    Slider(
        mut value: f32,
        min = 0.0,
        max = 100.0,
        step = 0.0,
        label: Str = "",
        disabled = false,
        on_change: On = || {},
    ) =
        motion := ctx(Motions)
        (mut hover, mut press, mut focus_ring, _wash) := use_feel(disabled)
        part := ((value - min) / (max - min).max(1e-6)).clamp(0.0, 1.0)
        t := ease(part, if press { at_once() } else { motion.quick })
        thumb := ease(if press { 0.5 } else { 1.0 }, motion.quick)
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
            mut hover
            mut press
            mut focusRing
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
                    h={if focus_ring { 11.0 } else { 9.0 + thumb * 1.0 }}
                    r=full
                    bg=primary
                    outline={halo(focus_ring)}
                    outlineColor=primary
                />
            </>
            <v w={fr(1.0 - t)} min_w=1 h=4 r=sm bg=primary_soft />
        </>

    /// A line to type in, with its label, and `hint` or `error` under it.
    Field(
        mut value: Str,
        label: Str = "",
        placeholder: Str = "",
        hint: Str = "",
        error: Str = "",
        disabled = false,
        mut focused = false,
        on_enter: On = || {},
    ) =
        pal := ctx(Palette)
        mut hover := false
        sizes := ctx(Sizes)
        wrong := !error.is_empty()
        t := ease(focused, 180)
        accent := if wrong { pal.danger } else { pal.primary }
        <v gap=1.5 opacity={if disabled { 0.4 } else { 1.0 }}>
            <v
                r=md
                px={sizes.pad - 0.5}
                py={sizes.gap}
                bg={pal.surface_high.mix(pal.on_surface, ease(hover, 150) * 0.05)}
                mut hover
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
                    mut value
                    label={if label.is_empty() { placeholder } else { label }}
                    placeholder={placeholder}
                    h=6
                    w=fill
                    disabled={disabled}
                    focus={mut focused}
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

    /// One of several, from a menu.
    Select(
        options: Vec<Str>,
        mut value: Str,
        label: Str = "",
        placeholder: Str = "Choose",
        disabled = false,
        on_change: On = || {},
    ) =
        pal := ctx(Palette)
        motion := ctx(Motions)
        (mut hover, mut press, mut focus_ring, wash) := use_feel(disabled)
        mut open := false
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
            mut hover
            mut press
            mut focusRing
            outline={halo(focus_ring)}
            outlineColor=primary
        >
            <v w=fill>
                if !label.is_empty() { <text style=caption color=on_surface_dim>{label}</> }
                <text nowrap h=6 color={if value.is_empty() { pal.on_surface_faint } else { pal.on_surface }}>
                    {if value.is_empty() { placeholder } else { value }}
                </>
            </>
            <icon path={DOWN} size={sizes.icon} stroke=2 color=on_surface_dim dy={ease(open, motion.lively) * 0.5} />
            <Menu mut open label={label} wide>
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
    /// `marks` underlines it. When a mouse stays on a word, what `about` has to say of the byte that starts at shows next to it.
    ///
    /// `asked` is set while someone types, or presses Ctrl and Space, and `suggestions` are what's offered for that then. Arrow keys
    /// go through them, and Enter or Tab takes one. Those for an earlier `asked` are up to whoever gives them to leave out.
    CodeEditor(
        mut value: Str,
        label: Str = "Code",
        mut selection: (usize, usize) = (0, 0),
        mut focused = false,
        inks: Inks = Inks::default(),
        marks: Marks = Marks::default(),
        about: Fn(usize) -> Option<About> = |_| None,
        suggestions: Vec<Suggestion> = Vec::new(),
        mut asked: Option<Asked> = None,
        on_enter: On = || {},
    ) =
        mut writing: Option<Word> := None
        // What was there before, and whether what's there now was picked.
        untracked mut was := Str::default()
        untracked mut picked := false
        mut chosen := 0
        effect(|| {
            let (from, at) = selection;
            let old = was.clone();
            if value != old {
                let open = asked.peek().is_some();
                // What takes a value goes on to that.
                let more = if picked {
                    value.get(..at).is_some_and(|b| b.ends_with('='))
                } else {
                    typed(&old, &value, at, open)
                };
                was = value;
                picked = false;
                asked = (from == at && more).then(|| Asked {
                    of: value,
                    at,
                    by_hand: false,
                })
            } else if from != at || asked.peek().iter().any(|a| a.at != at) {
                asked = None
            }
        })
        effect(|| {
            if !focused {
                asked = None
            }
        })
        effect(|| {
            let _ = suggestions.len();
            chosen = 0
        })
        // Whatever can't be seen takes no keys either.
        offers := if asked.is_some_and(|a| a.of == value) && writing.is_some() {
            suggestions
        } else {
            Vec::new()
        }
        pick := |s: Suggestion| {
            // It was for what's there now, but whoever offers it may be wrong.
            if let (Some(before), Some(after)) = (value.get(..s.at.start), value.get(s.at.end..)) {
                let new = format!("{before}{}{after}", s.put);
                if new == *value {
                    asked = None
                } else {
                    picked = true;
                    rewrite(new, s.at.start + s.caret)
                }
            }
        }
        mut pointed: Option<Word> := None
        // The same once it has been there for a while.
        mut word: Option<Word> := None
        effect(|| {
            // It's about something else by now.
            let _ = value.len();
            pointed = None
        })
        effect(|| {
            word = None;
            if let Some(w) = pointed {
                after(350, || word = Some(w))
            }
        })
        <v
            scroll
            h=fill
            style=code
            onKey={|k| {
                let all = offers.len();
                match &*k.key {
                    " " if k.word && selection.0 == selection.1 => {
                        asked = Some(Asked {
                            of: value,
                            at: selection.1,
                            by_hand: true,
                        });
                        k.take()
                    }
                    _ if all == 0 || k.word || k.shift => {}
                    "ArrowDown" => {
                        chosen = (chosen + 1) % all;
                        k.take()
                    }
                    "ArrowUp" => {
                        chosen = (chosen + all - 1) % all;
                        k.take()
                    }
                    "Escape" => {
                        asked = None;
                        k.take()
                    }
                    "Enter" | "Tab" => {
                        // What's written out already is no reason to keep someone from the next line.
                        if let Some(s) = offers.get(chosen)
                            && value.get(s.at.clone()) != Some(&*s.put)
                        {
                            pick(s.clone());
                            k.take()
                        }
                    }
                    _ => {}
                }
            }}
        >
            <h h=fill align=start py=3 gap=3>
                <text role=decoration pl=3 color=on_surface_faint nowrap>{numbers(&value)}</>
                <v w=fill h=fill>
                    <textarea
                        mut value
                        mut selection
                        mut pointed
                        mut writing
                        label={label}
                        w=fill
                        h=fill
                        nowrap
                        indent="    "
                        inks={inks}
                        marks={marks}
                        focus={mut focused}
                        onEnter={on_enter}
                    />
                    if let Some(w) = word {
                        if let Some(a) = about(w.from) {
                            <Says a word={w} />
                        }
                    }
                    if let Some(w) = writing {
                        if !offers.is_empty() { <Offers all={offers} chosen word={w} onPick={pick} /> }
                    }
                </>
            </>
        </>

    // What there is to pick from, and what there is to know about the one that's chosen.
    Offers(all: Vec<Suggestion>, chosen: usize, word: Word, on_pick: On<Suggestion>) =
        x := beside(word, space.w, 100.0)
        // Only so many are in view, and the chosen one always is.
        mut first := 0
        effect(|| first = (*first.peek()).clamp((chosen + 1).saturating_sub(FEW), chosen))
        now := all.get(chosen).cloned().unwrap_or_default()
        <v pin=start dx={x} dy={word.y} w={word.w} h={word.h} inert>
            <layer
                at=below
                w={(space.w - x).min(100.0)}
                r=sm
                clip
                bg=surface_high
                ink=on_surface
                shadow=2
                border=hairline
                border_color=edge
            >
                <v
                    scroll
                    snap=start
                    snapped={mut first}
                    motion={at_once()}
                    max_h={FEW as f32 * 7.0}
                    role=menu
                    label="Suggestions"
                >
                    for s in all {
                        <h
                            h=7
                            px=2.5
                            gap=2
                            align=center
                            role=menuitem
                            label={s.name}
                            focusable=false
                            bg={if s.name == now.name { primary_soft } else { surface_high }}
                            onClick={|| on_pick(s)}
                        >
                            <text style=code nowrap>{s.name}</>
                            <text style=code w=fill lines=1 color=on_surface_dim>{s.rest()}</>
                        </>
                    }
                </>
                if !now.about.text.is_empty() || !now.about.from.is_empty() {
                    <v px=2.5 py=2 gap=1 border=hairline border_color=edge>
                        if !now.about.text.is_empty() { <text style=label lines=3>{now.about.text}</> }
                        if !now.about.from.is_empty() {
                            <text style=caption color=on_surface_dim lines=1>{now.about.from}</>
                        }
                    </>
                }
            </>
        </>

    Says(a: About, word: Word) =
        x := beside(word, space.w, 60.0)
        <v pin=start dx={x} dy={word.y} w={word.w} h={word.h} inert>
            <layer
                at=above
                inert
                max_w={(space.w - x).min(110.0)}
                px=3
                py=2
                gap=1
                r=sm
                bg=surface_high
                ink=on_surface
                shadow=2
                border=hairline
                border_color=edge
            >
                if !a.title.is_empty() { <text role=tooltip style=code>{a.title}</> }
                if !a.text.is_empty() { <text style=label>{a.text}</> }
                if !a.from.is_empty() { <text style=caption color=on_surface_dim lines=1>{a.from}</> }
            </>
        </>
}
