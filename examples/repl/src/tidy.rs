//! Lays out code, `ui!` included, which rustfmt leaves alone. Like gofmt it keeps the lines as they were broken, and sees to
//! indents, spaces and blank lines.
use crate::rust::{character, string};
use alloc::{string::String, vec::Vec};
use core::ops::Range;
use oi_ui::Str;

const STEP: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    /** `ui! {` */
    Ui,
    /** A component's own lines, until the next one's name. */
    Body,
    Bracket(char),
    /** `<v ..` until its `>`. */
    Tag,
    /** What's between that and `</>`. */
    Kids,
}
/// `line` is how deep the line it opened on is.
#[derive(Clone, Copy)]
struct Frame {
    open: Open,
    line: usize,
    ui: bool,
}

/// The same code laid out properly, and where `caret` ended up. Nothing if its brackets or tags don't match.
pub fn tidy(source: &str, caret: usize) -> Option<(Str, usize)> {
    let tokens = lex(source);
    let text = |i: usize| tokens.get(i).map_or("", |t: &Range<usize>| &source[t.clone()]);
    let comment = |i: usize| text(i).starts_with("//") || text(i).starts_with("/*");
    let touch = |i: usize| i > 0 && tokens.get(i).is_some_and(|t| t.start == tokens[i - 1].end);
    // `=` with nothing on either side that'd make it part of something longer.
    let lone = |i: usize, c: &str| {
        text(i) == c && !(touch(i) && sign(text(i - 1))) && !(touch(i + 1) && matches!(text(i + 1), "=" | ">" | ":"))
    };
    let pair = |i: usize| {
        touch(i + 1)
            && matches!((text(i), text(i + 1)), (":" | "=" | "!", "=") | ("=" | "-", ">"))
            && !(touch(i) && matches!(text(i - 1), "=" | "." | "<" | ">"))
    };

    let (mut out, mut open, mut cur, mut closing) = (String::new(), Vec::<Frame>::new(), 0, false);
    // The last thing that wasn't a comment.
    let mut last = None::<usize>;
    for i in 0..tokens.len() {
        let (t, top) = (text(i), open.last().copied());
        let lines = source[if i == 0 { 0 } else { tokens[i - 1].end }..tokens[i].start]
            .matches('\n')
            .count();
        let kind = top.map(|f| f.open);
        let before = last.map_or("", text);

        let tag = !closing
            && t == "<"
            && touch(i + 1)
            && top.is_some_and(|f| f.ui)
            && kind != Some(Open::Tag)
            && (text(i + 1) == "/"
                || (word(text(i + 1))
                    && (lines > 0
                        || kind == Some(Open::Kids)
                        || before.ends_with(['{', '=', '>', '(', ',', ';', '|'])
                        || before == "else")));
        let ends = tag && text(i + 1) == "/";
        let void = kind == Some(Open::Tag) && t == "/" && text(i + 1) == ">" && touch(i + 1);
        let shuts = ends || matches!(t, "}" | ")" | "]") || kind == Some(Open::Tag) && (void || t == ">");

        if i == 0 || lines > 0 {
            // Comments go with what they're about.
            let about = (i..tokens.len()).find(|&i| !comment(i)).unwrap_or(i);
            let is_type = types(about, &text);
            if matches!(kind, Some(Open::Ui | Open::Body)) && (is_type || names(about, &text)) {
                if kind == Some(Open::Body) {
                    open.pop();
                }
                cur = open.last()?.line + STEP;
                if about == i && !is_type {
                    open.push(Frame {
                        open: Open::Body,
                        line: cur,
                        ui: true,
                    })
                }
            } else if shuts {
                cur = open.iter().rev().find(|f| f.open != Open::Body)?.line;
            } else {
                let fresh = last.is_none()
                    || matches!(kind, Some(Open::Kids | Open::Tag))
                    || matches!(before, "{" | "(" | "[" | "}" | "," | ";");
                let goes_on = t == "." && !touch(i + 1).then(|| text(i + 1)).is_some_and(|n| n == ".")
                    || t == "?"
                    || t == "else" && before != "}"
                    || !fresh && matches!(t, "&" | "|") && touch(i + 1) && text(i + 1) == t
                    || !fresh
                        && last.is_some_and(|l| {
                            before == "=" && !header_end(l, &open, &tokens, source)
                                || matches!(before, "+" | "&" | "|")
                                || before == ">" && l > 0 && text(l - 1) == "="
                        });
                cur = top.map_or(0, |f| f.line + STEP) + if goes_on && !comment(i) { STEP } else { 0 };
            }
            if i > 0 {
                let opened = last == Some(i - 1) && (matches!(text(i - 1), "{" | "(" | "["));
                out.push('\n');
                if lines > 1 && !opened && !shuts {
                    out.push('\n')
                }
            }
            out.extend(core::iter::repeat_n(' ', cur));
        } else {
            let p = i - 1;
            let space = if closing {
                false
            } else if comment(i) || comment(p) {
                true
            } else if kind == Some(Open::Tag) {
                void || t != "=" && t != ">" && text(p) != "=" && text(p) != "<" && !touch(i)
            } else if matches!(t, "," | ";") {
                false
            } else if matches!(text(p), "," | ";") {
                !shuts || !touch(i)
            } else if pair(i) || p > 0 && pair(p - 1) || lone(i, "=") || lone(p, "=") || lone(p, ":") && !lone(i, ":") {
                true
            } else if lone(i, ":") {
                false
            } else if t == "{" && (word(text(p)) || text(p) == ")" || text(p) == "!" && p > 0 && word(text(p - 1)))
                || t == "else"
            {
                true
            } else {
                !touch(i)
            };
            if space {
                out.push(' ')
            }
        }
        out.push_str(t);

        if closing {
            if t == ">" {
                closing = false
            }
        } else if ends {
            (open.pop()?.open == Open::Kids).then_some(())?;
            closing = true
        } else if tag {
            open.push(Frame {
                open: Open::Tag,
                line: cur,
                ui: true,
            })
        } else if kind == Some(Open::Tag) && t == ">" {
            let f = open.pop()?;
            // `/>` has nothing in it to wait for.
            if !(touch(i) && text(i - 1) == "/") {
                open.push(Frame { open: Open::Kids, ..f })
            }
        } else if let "{" | "(" | "[" = t {
            let ui = t == "{" && i > 1 && text(i - 1) == "!" && text(i - 2) == "ui";
            open.push(Frame {
                open: if ui { Open::Ui } else { Open::Bracket(t.chars().next()?) },
                line: cur,
                ui: ui || top.is_some_and(|f| f.ui),
            })
        } else if let "}" | ")" | "]" = t {
            if open.last()?.open == Open::Body {
                open.pop();
            }
            (matches!(
                (open.pop()?.open, t),
                (Open::Ui | Open::Bracket('{'), "}") | (Open::Bracket('('), ")") | (Open::Bracket('['), "]")
            ))
            .then_some(())?
        }
        if !comment(i) {
            last = Some(i)
        }
    }
    if !open.is_empty() || closing {
        return None;
    }
    if !out.is_empty() {
        out.push('\n')
    }
    // Whatever else goes wrong, it only ever moves things.
    if !out
        .chars()
        .filter(|c| !c.is_whitespace())
        .eq(source.chars().filter(|c| !c.is_whitespace()))
    {
        return None;
    }
    let caret = moved(source, caret, &out);
    Some((out.into(), caret))
}

/// Whether an `enum` or a `struct` starts here.
fn types<'a>(i: usize, text: &impl Fn(usize) -> &'a str) -> bool {
    matches!(text(if text(i) == "pub" { i + 1 } else { i }), "enum" | "struct")
}
/// Whether a component starts here: `Name(..) =`.
fn names<'a>(i: usize, text: &impl Fn(usize) -> &'a str) -> bool {
    let i = if text(i) == "pub" { i + 1 } else { i };
    if !text(i).starts_with(char::is_uppercase) || text(i + 1) != "(" {
        return false;
    }
    let (mut deep, mut at) = (0, i + 1);
    loop {
        match text(at) {
            "" => return false,
            "(" | "[" | "{" => deep += 1,
            ")" | "]" | "}" => deep -= 1,
            _ => {}
        }
        at += 1;
        if deep == 0 {
            return text(at) == "=" && !matches!(text(at + 1), "=" | ">");
        }
    }
}
/// Whether the `=` at `l` is the one after a component's name, which has lines of its own rather than a value that goes on.
fn header_end(l: usize, open: &[Frame], tokens: &[Range<usize>], source: &str) -> bool {
    open.last().is_some_and(|f| f.open == Open::Body) && l > 0 && &source[tokens[l - 1].clone()] == ")"
}

fn word(t: &str) -> bool {
    t.starts_with(|c: char| c.is_alphanumeric() || c == '_')
}
fn sign(t: &str) -> bool {
    matches!(
        t,
        "=" | "!" | "<" | ">" | "+" | "-" | "*" | "/" | "%" | "^" | "&" | "|" | ":" | "."
    )
}

/// Everything but the blanks: words, texts, comments, and other characters one by one.
fn lex(source: &str) -> Vec<Range<usize>> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(first) = source[at..].chars().next() {
        let rest = &source[at..];
        if first.is_whitespace() {
            at += first.len_utf8();
            continue;
        }
        let len = if rest.starts_with("//") {
            rest.lines().next().map_or(0, |l| l.trim_end().len())
        } else if rest.starts_with("/*") {
            rest.find("*/").map_or(rest.len(), |i| i + 2)
        } else if let Some(n) = raw(rest) {
            n
        } else if first == '"' {
            string(rest)
        } else if first == '\''
            && let Some(n) = character(rest)
        {
            n
        } else if word(rest) {
            rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        out.push(at..at + len);
        at += len;
    }
    out
}
/// How long a text like `r#".."#` is.
fn raw(s: &str) -> Option<usize> {
    let s2 = s.strip_prefix('b').unwrap_or(s).strip_prefix('r')?;
    let marks = s2.len() - s2.trim_start_matches('#').len();
    let start = s.len() - s2.len() + marks + 1;
    if !s2[marks..].starts_with('"') {
        return None;
    }
    let end = alloc::format!("\"{}", &s2[..marks]);
    Some(s[start..].find(&end).map_or(s.len(), |i| start + i + end.len()))
}

/// Where a place in the old text is in the new, which has the same letters and other blanks.
fn moved(old: &str, at: usize, new: &str) -> usize {
    let at = old.floor_char_boundary(at);
    let n = old[..at].chars().filter(|c| !c.is_whitespace()).count();
    let mut letters = new.char_indices().filter(|c| !c.1.is_whitespace());
    // Next to the letter it was next to, and before it if there's one on either side.
    if old[at..].starts_with(|c: char| !c.is_whitespace()) {
        letters.nth(n).map_or(new.len(), |c| c.0)
    } else if n == 0 {
        0
    } else {
        letters.nth(n - 1).map_or(new.len(), |c| c.0 + c.1.len_utf8())
    }
}
