//! The way to the compiler. The real one is in the browser; a window only has a stand-in, for working on the rest.
use alloc::{string::String, vec::Vec};
use core::ops::Range;
use oi_ui::prelude::*;

/// Something the compiler had to say about a stretch of the source.
#[derive(Clone, PartialEq, Debug)]
pub struct Problem {
    pub at: Range<usize>,
    pub line: usize,
    pub message: Str,
    pub error: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Idle,
    /// What's going on, and how much of it is done, from 0 to 1.
    Building(Str, f32),
    Starting,
    Running,
    /// It didn't get as far as running.
    Failed(Vec<Problem>),
    /// It ran, or the compiler did, until this.
    Stopped(Str),
}
impl Status {
    pub fn is_building(&self) -> bool {
        matches!(self, Status::Building(..))
    }
    pub fn problems(&self) -> Vec<Problem> {
        if let Status::Failed(p) = self {
            p.clone()
        } else {
            Vec::new()
        }
    }
    /// What there is to wait for, or nothing.
    pub fn doing(&self) -> Str {
        match self {
            Status::Building(stage, 0.0) => stage.clone(),
            Status::Building(stage, done) => alloc::format!("{stage} {:.0}%", done * 100.0).into(),
            Status::Starting => "Starting".into(),
            _ => Str::default(),
        }
    }
}

/// Where a line and column are, both counted from 1.
fn offset(source: &str, line: usize, col: usize) -> usize {
    let start: usize = source.split_inclusive('\n').take(line.max(1) - 1).map(str::len).sum();
    let line = source[start..].lines().next().unwrap_or_default();
    start + line.char_indices().nth(col.max(1) - 1).map_or(line.len(), |c| c.0)
}
/// `at` is the first line and column, then the last.
fn problem(source: &str, message: &str, at: [usize; 4], error: bool) -> Problem {
    Problem {
        at: offset(source, at[0], at[1])..offset(source, at[2], at[3]),
        line: at[0],
        message: message.into(),
        error,
    }
}

/// Builds and runs `source`, and says how it's going until something else is built.
#[cfg(target_family = "wasm")]
pub fn build(source: Str, on_status: impl Fn(Status) + 'static) {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(raw_module = "./bridge.js")]
    extern "C" {
        fn build(source: &str, tell: &JsValue) -> js_sys::Promise;
    }

    let problems = core::cell::RefCell::new(Vec::new());
    let of = source.clone();
    let tell = Closure::<dyn Fn(String, String, Vec<f64>)>::new(move |news: String, text: String, n: Vec<f64>| {
        let status = match &*news {
            "problem" => {
                problems
                    .borrow_mut()
                    .push(problem(&of, &text, [0, 1, 2, 3].map(|i| n[i] as usize), n[4] == 1.0));
                return;
            }
            "building" => Status::Building(text.into(), if n[1] > 0.0 { (n[0] / n[1]) as f32 } else { 0.0 }),
            "starting" => Status::Starting,
            "running" => Status::Running,
            "failed" => Status::Failed(problems.take()),
            _ => Status::Stopped(text.into()),
        };
        batch(|| on_status(status))
    });
    let _ = build(&source, &tell.into_js_value());
}

/// Finds brackets that don't match, which is all the stand-in can do.
#[cfg(not(target_family = "wasm"))]
pub fn build(source: Str, on_status: impl Fn(Status) + 'static) {
    let (mut open, mut problems) = (Vec::new(), Vec::new());
    let mut wrong = |at: usize, message: String| {
        let (line, col) = (
            source[..at].matches('\n').count() + 1,
            source[..at].rsplit('\n').next().unwrap_or_default().chars().count() + 1,
        );
        problems.push(problem(&source, &message, [line, col, line, col + 1], true))
    };
    let brackets = crate::rust::tokens(&source)
        .into_iter()
        .filter(|t| t.1 == crate::rust::Kind::Other)
        .flat_map(|t| source[t.0.clone()].char_indices().map(move |(i, c)| (t.0.start + i, c)));
    for (at, c) in brackets {
        if matches!(c, '(' | '[' | '{') {
            open.push((at, c))
        }
        if matches!(c, ')' | ']' | '}')
            && !open
                .pop()
                .is_some_and(|(_, o)| matches!((o, c), ('(', ')') | ('[', ']') | ('{', '}')))
        {
            wrong(at, alloc::format!("unexpected closing delimiter: `{c}`"));
            open.clear();
            break;
        }
    }
    if let Some((at, _)) = open.pop() {
        wrong(at, "this file contains an unclosed delimiter".into())
    }
    on_status(if problems.is_empty() {
        Status::Running
    } else {
        Status::Failed(problems)
    })
}
