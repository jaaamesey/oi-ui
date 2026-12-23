//! What the interface means, derived from the same tree that gets drawn. Always on: hosts mirror it to
//! assistive tech, and agents use it to find things by name.
use crate::{Str, element::*, layout::val, paint::Rect, stage::Stage};
use alloc::{rc::Rc, string::String, vec::Vec};

#[derive(Clone, PartialEq, Debug)]
pub struct Node { pub id: u32, pub role: Role, pub label: Str, pub value: Option<Str>, pub checked: Option<bool>, pub disabled: bool, pub focused: bool, pub rect: Rect, pub selection: (usize, usize) }

fn role(el: &El) -> Role {
    match &el.style.role {
        Some(r) => r.get(),
        None if el.kind == Kind::Text => Role::Text,
        None if el.kind == Kind::Input => Role::TextField,
        None if el.style.on.on_click.is_some() => Role::Button,
        None => Role::None,
    }
}
fn text_in(el: &Rc<El>, out: &mut String) {
    if el.kind == Kind::Text {
        if !out.is_empty() { out.push(' ') }
        out.push_str(&val(&el.style.label, "".into()));
    }
    el.children().0.iter().for_each(|c| text_in(c, out))
}

pub fn semantics(stage: &Stage) -> Vec<Node> {
    let mut out = Vec::new();
    crate::reactive::untrack(|| visit(stage, stage.root(), stage.locate(stage.root()), &mut out));
    out
}

fn visit(stage: &Stage, el: &Rc<El>, rect: Rect, out: &mut Vec<Node>) {
    let role = role(el);
    if val(&el.style.opacity, Num(1.0)).0 <= 0.0 && role == Role::None { return }
    if role != Role::None {
        let label = match &el.style.label { Some(l) => l.get(), None if role == Role::TextField => val(&el.style.placeholder, "".into()), None if matches!(role, Role::List | Role::ListItem) => "".into(), None => { let mut s = String::new(); text_in(el, &mut s); s.into() } };
        let edit = el.edit.as_ref().map_or((0, 0), |e| (*e.anchor.peek(), *e.focus.peek()));
        out.push(Node {
            id: el.id, role, label, value: el.style.on.value.map(|v| v.get()), checked: el.style.checked.as_ref().map(Val::get),
            disabled: val(&el.style.disabled, false), focused: stage.focused().is_some_and(|f| f.id == el.id), rect, selection: edit,
        });
        // These speak for everything inside them.
        if matches!(role, Role::Button | Role::Checkbox | Role::Radio | Role::Text | Role::Heading) { return }
    }
    let up = crate::input::scroll_offset(el);
    let kids = el.children().0;
    for (k, (x, y)) in kids.iter().zip(el.positions()) {
        if k.in_flow() { visit(stage, k, Rect::new(rect.x + x, rect.y + y - up, k.w(), k.h()), out) }
    }
}
