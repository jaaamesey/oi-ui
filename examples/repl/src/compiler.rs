//! The way to the compiler. The real one is in the browser; a window only has a stand-in, for working on the rest.
use alloc::{string::String, vec::Vec};
use core::ops::Range;
use oi_ui_kit::prelude::*;

/// Something the compiler had to say about a stretch of the source.
#[derive(Clone, PartialEq, Debug)]
pub struct Problem {
    pub at: Range<usize>,
    pub line: usize,
    pub message: Str,
    pub error: bool,
}

/// What there is to know about a program without running it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Found {
    /// The program itself, as none of it goes for another.
    pub of: Str,
    pub problems: Vec<Problem>,
    /// What each name in it is.
    pub names: Vec<(Range<usize>, About)>,
}
impl Found {
    /// What to say about whatever is there. What's wrong with it goes first.
    pub fn about(&self, at: usize) -> Option<About> {
        let name = self.names.iter().find(|n| n.0.contains(&at)).map(|n| n.1.clone());
        let Some(p) = self.problems.iter().find(|p| p.at.contains(&at)) else {
            return name;
        };
        Some(About {
            text: p.message.clone(),
            ..name.unwrap_or_default()
        })
    }
}

/// What could be written somewhere.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Offered {
    /// The program it's for, and where in it, as there's no telling for any other.
    pub of: Str,
    pub at: usize,
    pub all: Vec<Suggestion>,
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

#[cfg(target_family = "wasm")]
mod bridge {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(raw_module = "./bridge.js")]
    extern "C" {
        pub fn build(source: &str, tell: &JsValue) -> js_sys::Promise;
        pub fn check(source: &str, tell: &JsValue) -> js_sys::Promise;
        pub fn show(changes: bool);
        pub fn complete(source: &str, at: u32, by_hand: bool, tell: &JsValue) -> js_sys::Promise;
    }
}
#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::Closure;

/// Has the program that's running show what each of its frames draws, or not any more.
pub fn show_changes(on: bool) {
    #[cfg(target_family = "wasm")]
    bridge::show(on);
    #[cfg(not(target_family = "wasm"))]
    let _ = on;
}

/// Finds out what there is to know about `source`. It's told once, unless something else is looked at by then.
#[cfg(target_family = "wasm")]
pub fn check(source: Str, on_found: impl Fn(Found) + 'static) {
    let found = core::cell::RefCell::new(Found {
        of: source.clone(),
        ..Found::default()
    });
    let of = source.clone();
    let tell = Closure::<dyn Fn(String, String, Vec<f64>)>::new(move |news: String, text: String, n: Vec<f64>| {
        let at = |i: usize| n[i] as usize;
        match &*news {
            "problem" => {
                let p = problem(&of, &text, [at(0), at(1), at(2), at(3)], n[4] == 1.0);
                found.borrow_mut().problems.push(p)
            }
            "name" => {
                let mut parts = text.split('\0').map(Str::from);
                let mut next = || parts.next().unwrap_or_default();
                let about = About {
                    title: next(),
                    text: next(),
                    from: next(),
                };
                found
                    .borrow_mut()
                    .names
                    .push((offset(&of, at(0), at(1))..offset(&of, at(2), at(3)), about))
            }
            _ => batch(|| on_found(found.take())),
        }
    });
    let _ = bridge::check(&source, &tell.into_js_value());
}

/// Finds out what could be written at `asked`. It's told once, unless something else is asked by then.
#[cfg(target_family = "wasm")]
pub fn complete(asked: Asked, on_offered: impl Fn(Offered) + 'static) {
    let source = asked.of;
    // JavaScript counts in halves of an emoji.
    let units = |s: &str| s.encode_utf16().count() as u32;
    let before = source.get(..asked.at).unwrap_or_default();
    let at = units(before);
    let offered = core::cell::RefCell::new(Offered {
        of: source.clone(),
        at: asked.at,
        all: Vec::new(),
    });
    let tell = Closure::<dyn Fn(String, Vec<f64>)>::new(move |text: String, n: Vec<f64>| {
        let mut parts = text.split('\0').map(Str::from);
        let mut next = || parts.next().unwrap_or_default();
        // How much of a word there is to replace, and where in what's put there the caret goes.
        let [back, caret] = n[..] else {
            return batch(|| on_offered(offered.take()));
        };
        let (name, put) = (next(), next());
        let about = About {
            title: next(),
            text: next(),
            from: next(),
        };
        let mut o = offered.borrow_mut();
        let at = o.at.saturating_sub(back as usize)..o.at;
        o.all.push(Suggestion {
            name,
            about,
            at,
            put,
            caret: caret as usize,
        })
    });
    let _ = bridge::complete(&source, at, asked.by_hand, &tell.into_js_value());
}

/// Builds and runs `source`, and says how it's going until something else is built.
#[cfg(target_family = "wasm")]
pub fn build(source: Str, on_status: impl Fn(Status) + 'static) {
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
    let _ = bridge::build(&source, &tell.into_js_value());
}

/// The stand-in knows of brackets, and of what's named with `:=`.
#[cfg(not(target_family = "wasm"))]
pub fn check(source: Str, on_found: impl Fn(Found) + 'static) {
    let names = source.match_indices(" :=").map(|(end, _)| {
        let from = source[..end]
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map_or(0, |i| i + 1);
        let line = source[..end].matches('\n').count() + 1;
        let about = About {
            title: source[from..].lines().next().unwrap_or_default().into(),
            from: alloc::format!("line {line}").into(),
            ..About::default()
        };
        (from..end, about)
    });
    let (names, problems) = (names.collect(), unmatched(&source));
    on_found(Found {
        of: source.clone(),
        problems,
        names,
    })
}
/// It only offers those same names.
#[cfg(not(target_family = "wasm"))]
pub fn complete(asked: Asked, on_offered: impl Fn(Offered) + 'static) {
    let source = asked.of;
    let start = source[..asked.at]
        .rfind(|c: char| !c.is_alphanumeric() && c != '_')
        .map_or(0, |i| i + 1);
    let word: Str = source[start..asked.at].into();
    let (of, at) = (source.clone(), asked.at);
    check(source, move |found| {
        let all = found
            .names
            .into_iter()
            .map(|(range, about)| (Str::from(&of[range]), about))
            .filter(|(name, _)| name.starts_with(&*word) && (!word.is_empty() || asked.by_hand))
            .map(|(name, about)| Suggestion {
                caret: name.len(),
                put: name.clone(),
                at: start..at,
                name,
                about,
            })
            .collect();
        on_offered(Offered {
            of: of.clone(),
            at,
            all,
        })
    })
}
#[cfg(not(target_family = "wasm"))]
pub fn build(source: Str, on_status: impl Fn(Status) + 'static) {
    let problems = unmatched(&source);
    on_status(if problems.is_empty() {
        Status::Running
    } else {
        Status::Failed(problems)
    })
}
/// Brackets that don't match.
#[cfg(not(target_family = "wasm"))]
fn unmatched(source: &str) -> Vec<Problem> {
    let (mut open, mut problems) = (Vec::new(), Vec::new());
    let mut wrong = |at: usize, message: String| {
        let (line, col) = (
            source[..at].matches('\n').count() + 1,
            source[..at].rsplit('\n').next().unwrap_or_default().chars().count() + 1,
        );
        problems.push(problem(source, &message, [line, col, line, col + 1], true))
    };
    let brackets = crate::rust::tokens(source)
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
    problems
}
