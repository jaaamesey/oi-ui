//! What the interface means, derived from the same tree that gets drawn. Always on: hosts mirror it to
//! assistive tech, and agents use it to find things by name.
use crate::{
    Str,
    element::*,
    layout::{Axis::*, val},
    paint::Rect,
    scroll::offset,
    stage::Stage,
    stage::is_focusable,
};
use alloc::{rc::Rc, string::String, vec::Vec};

#[derive(Clone, PartialEq, Debug)]
pub struct Node {
    pub id: u32,
    pub role: Role,
    pub label: Str,
    pub value: Option<Str>,
    pub checked: Option<bool>,
    pub expanded: Option<bool>,
    pub range: Option<Range>,
    /** Whether Tab stops here. */
    pub stop: bool,
    pub disabled: bool,
    pub focused: bool,
    pub rect: Rect,
    pub selection: (usize, usize),
    pub field: Option<Field>,
}
/// How a text field's text is set, in units, so a native one can lie exactly over it.
#[derive(Clone, PartialEq, Debug)]
pub struct Field {
    pub size: f32,
    pub weight: f32,
    pub tracking: f32,
    pub font: &'static str,
    /** Of a line. */
    pub height: f32,
    pub pad: [f32; 4],
    pub multiline: bool,
    pub wraps: bool,
    /** Whether it's for code, which nobody should correct. */
    pub code: bool,
    /** How far it has moved left. */
    pub shift: f32,
}

fn role(el: &El) -> Role {
    match el.style.role() {
        Some(r) => r.get(),
        None if el.kind == Kind::Part => {
            if el.style.on_click().is_some() {
                Role::Link
            } else {
                Role::Text
            }
        }
        None if el.kind == Kind::Text => Role::Text,
        None if el.kind == Kind::Input => Role::TextField,
        // One with nothing said about it is decoration.
        None if el.kind == Kind::Img && el.style.label().is_some() => Role::Image,
        None if el.style.on_click().is_some() => Role::Button,
        None => Role::None,
    }
}
fn text_in(el: &Rc<El>, out: &mut String) {
    if matches!(el.kind, Kind::Text | Kind::Img) && el.style.label().is_some() {
        if !out.is_empty() {
            out.push(' ')
        }
        out.push_str(&val(el.style.label(), "".into()));
    }
    el.shown()
        .0
        .iter()
        .filter(|c| !c.layer && !c.mask)
        .for_each(|c| text_in(c, out))
}

/// Everything that's built, on screen or not.
pub fn semantics(stage: &Stage) -> Vec<Node> {
    collect(
        stage,
        View {
            rect: None,
            fields: false,
        },
    )
}

/// What to look at: where, and whether only at text fields.
#[derive(Clone, Copy)]
struct View {
    rect: Option<Rect>,
    fields: bool,
}

/// What's on screen and one screen either side, and whatever has focus. Moving focus scrolls, so
/// stepping through a long list keeps bringing in more of it.
pub fn nearby(stage: &Stage) -> Vec<Node> {
    near(stage, false)
}
/// Only the text fields of those.
#[cfg(target_family = "wasm")]
pub(crate) fn fields(stage: &Stage) -> Vec<Node> {
    near(stage, true)
}
fn near(stage: &Stage, fields: bool) -> Vec<Node> {
    let window = stage.window.peek();
    let mut out = collect(
        stage,
        View {
            rect: Some(Rect::new(-window.w, -window.h, window.w * 3.0, window.h * 3.0)),
            fields,
        },
    );
    if let Some(f) = stage.focused().filter(|f| !fields || f.edit.is_some())
        && !out.iter().any(|n| n.id == f.id)
    {
        out.push(crate::reactive::untrack(|| {
            describe(stage, f, role(f), stage.locate(f))
        }))
    }
    out
}

fn collect(stage: &Stage, view: View) -> Vec<Node> {
    stage.ask(|| all(stage, view))
}
fn all(stage: &Stage, view: View) -> Vec<Node> {
    let mut out = Vec::new();
    // It can be the first to need what's in something, and effects in there wait until it's been through.
    crate::reactive::batch(|| {
        crate::reactive::untrack(|| {
            // While something has to be dealt with first, there's nothing behind it.
            let (layers, top) = (stage.layers(), stage.trap());
            let from = top.and_then(|t| layers.iter().position(|l| Rc::ptr_eq(l, t)));
            if from.is_none() {
                visit(stage, stage.root(), (0.0, 0.0), view, &mut out)
            }
            // One may have been in what broke since.
            for l in layers[from.unwrap_or(0)..].iter().filter(|l| l.scope.is_live()) {
                let (r, by) = (stage.locate(l), l.moved());
                visit(stage, l, (r.x as f64 - by.0, r.y as f64 - by.1), view, &mut out)
            }
        });
        crate::reactive::settle()
    });
    out
}

fn describe(stage: &Stage, el: &Rc<El>, role: Role, rect: Rect) -> Node {
    let label = match el.style.label() {
        Some(l) => l.get(),
        None if el.kind == Kind::Part => el.said().map(|s| s.0).unwrap_or_default(),
        None if role == Role::TextField => val(el.style.placeholder(), "".into()),
        None if matches!(role, Role::List | Role::ListItem | Role::Menu | Role::Dialog) => "".into(),
        None => {
            let mut s = String::new();
            text_in(el, &mut s);
            s.into()
        }
    };
    Node {
        id: el.id,
        role,
        label,
        value: el.style.value().map(|v| v.get()),
        checked: el.style.checked().map(Val::get),
        expanded: el.style.expanded().map(Val::get),
        range: el.style.range().map(Val::get),
        stop: is_focusable(el) && stage.is_stop(el),
        disabled: val(el.style.disabled(), false),
        focused: stage.focused().is_some_and(|f| f.id == el.id),
        rect,
        selection: el.edit.as_ref().map_or((0, 0), |e| *e.at.peek()),
        field: el.edit.as_ref().map(|_| {
            let (style, scale) = (el.text_style(), crate::text::scale());
            Field {
                size: style.size * scale,
                weight: style.weight,
                tracking: style.tracking * scale,
                font: style.font,
                height: style.line * scale,
                pad: el.pad(),
                multiline: el.multiline(),
                wraps: el.wraps_text(),
                code: el.style.indent().is_some(),
                shift: el.shift(),
            }
        }),
    }
}

fn visit(stage: &Stage, el: &Rc<El>, at: (f64, f64), view: View, out: &mut Vec<Node>) {
    let by = el.moved();
    let at = (at.0 + by.0, at.1 + by.1);
    let role = role(el);
    let mut say = |role| {
        if !view.fields || role == Role::TextField {
            out.push(describe(
                stage,
                el,
                role,
                Rect::new(at.0 as f32, at.1 as f32, el.w(), el.h()),
            ))
        }
    };
    if val(el.style.opacity(), Num(1.0)).0 <= 0.0 && role == Role::None {
        return;
    }
    // A text with links in it is read bit by bit. A heading is one thing, and then what's in it.
    let parts = el.kind == Kind::Text && !el.children().0.is_empty();
    if parts && role != Role::Text {
        say(role)
    } else if role != Role::None && !parts {
        say(role);
        if role.is_whole() {
            return;
        }
    }
    if el.is_covered() {
        return if let Some(c) = el.cover() {
            visit(stage, &c, at, view, out)
        };
    }
    // Where this element's own corner would be if what's in it hadn't moved.
    let (left, top) = (at.0 - offset(el, X), at.1 - offset(el, Y));
    let (kids, placed) = (el.children().0, el.positions());
    const ALL: Rect = Rect::new(-1e30, -1e30, 2e30, 2e30);
    let v = view.rect.unwrap_or(ALL);
    let part = (
        (v.x as f64 - left, v.y as f64 - top),
        (v.right() as f64 - left, v.bottom() as f64 - top),
    );
    for i in crate::paint::near(el, &kids, &placed.at, part) {
        let (k, (x, y)) = (&kids[i], placed.at[i]);
        if parts && role != Role::Text && k.style.on_click().is_none() {
            continue;
        }
        if k.in_flow() || k.pinned() {
            visit(stage, k, (left + x, top + y), view, out)
        }
    }
}
