//! Text views of a running interface, written for agents: short, greppable, stable ids.
use crate::{
    element::*,
    layout::{Skip, val},
    reactive,
    stage::Stage,
};
use alloc::{format, rc::Rc, string::String};
use core::fmt::Write;

/// To a hundredth of a unit, which is finer than any screen.
fn short(v: f32) -> f32 {
    libm::roundf(v * 100.0) / 100.0
}

/// The element tree: id, kind, absolute position, size, and what it says.
pub fn tree(stage: &Stage) -> String {
    fn go(stage: &Stage, el: &Rc<El>, depth: usize, out: &mut String) {
        let r = stage.locate(el);
        let _ = write!(
            out,
            "{:depth$}#{} {:?} {},{} {}x{}",
            "",
            el.id,
            el.kind,
            short(r.x),
            short(r.y),
            short(r.w),
            short(r.h),
            depth = depth * 2
        );
        if let Some(l) = el.style.label() {
            let _ = write!(out, " {:?}", l.get());
        }
        if let Some(v) = el.style.value() {
            let _ = write!(out, " value={:?}", v.get());
        }
        if val(el.style.opacity(), Num(1.0)).0 < 1.0 {
            out.push_str(" faded")
        }
        out.push('\n');
        let kids = el.shown();
        let mut skips = kids.skips().iter().peekable();
        let more = |s: &Skip, out: &mut String| {
            let _ = writeln!(out, "{:depth$}… {} more rows", "", s.rows.len(), depth = depth * 2 + 2);
        };
        for (i, c) in kids.0.iter().enumerate() {
            while let Some(s) = skips.next_if(|s| s.before <= i) {
                more(s, out)
            }
            go(stage, c, depth + 1, out)
        }
        skips.for_each(|s| more(s, out));
    }
    let mut out = String::new();
    reactive::untrack(|| go(stage, stage.root(), 0, &mut out));
    out
}

/// What can be read or acted on, one line each.
pub fn semantics(stage: &Stage) -> String {
    let mut out = String::new();
    for n in crate::semantics::semantics(stage) {
        let _ = write!(
            out,
            "#{} {:?} {:?} at {},{} {}x{}",
            n.id,
            n.role,
            &*n.label,
            short(n.rect.x),
            short(n.rect.y),
            short(n.rect.w),
            short(n.rect.h)
        );
        if let Some(v) = n.value {
            let _ = write!(out, " value={v:?} selection={:?}", n.selection);
        }
        if let Some(c) = n.checked {
            let _ = write!(out, " checked={c}");
        }
        if let Some(e) = n.expanded {
            let _ = write!(out, " expanded={e}");
        }
        if let Some(r) = n.range {
            let _ = write!(out, " {} of {}..{}", r.at, r.from, r.to);
        }
        if n.focused {
            out.push_str(" focused")
        }
        if n.disabled {
            out.push_str(" disabled")
        }
        out.push('\n');
    }
    out
}

/// Where a layout property's value came from: the nodes it read, and theirs.
pub fn why(stage: &Stage, id: u32, prop: &str) -> String {
    let Some(el) = stage.by_id(id) else {
        return format!("no element #{id}\n");
    };
    match el.property_id(prop) {
        Some(p) => reactive::explain(p, 4),
        None => {
            format!("#{id} has no evaluated property `{prop}`; try w, h, min_w, max_w, nat_h, offer_w, offer_h, main\n")
        }
    }
}
