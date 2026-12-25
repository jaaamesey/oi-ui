//! Formats Rust with `ui!` in it.
//!
//! rustfmt does the Rust, in `ui!` as well as around it. Markup is laid out as Prettier does JSX. Only blanks ever change, along
//! with the brackets and commas that rustfmt adds and removes. If anything else would, the `ui!` stays as it was.
mod print;
mod rust;
mod tree;

use print::Printer;
use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use rust::Style;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs, io,
    ops::Range,
    path::Path,
    str::FromStr,
};
use tree::{Definition, List, Statement, What};

/// What came of a file, and which of its `ui!`s were left alone: the line, and why.
pub struct Formatted {
    pub text: String,
    pub left: Vec<(usize, String)>,
}

/// Formats a file's worth of Rust. The `rustfmt.toml` nearest to the folder `near` says how.
pub fn format(source: &str, near: &Path) -> io::Result<Formatted> {
    markup(rust::rustfmt(source, None, near)?, near)
}

/// Formats only what's in `ui!`.
pub fn markup(source: String, near: &Path) -> io::Result<Formatted> {
    let mut left = Vec::new();
    let mut found = Vec::new();
    if source.contains("ui!") {
        let tokens = TokenStream::from_str(&source).map_err(|e| io::Error::other(e.to_string()))?;
        find(tokens, &mut found)
    }
    if found.is_empty() {
        return Ok(Formatted { text: source, left });
    }

    let config = Config::near(near);
    let codes = RefCell::new(HashSet::new());
    let mut parsed: Vec<(Range<usize>, usize, List<Definition>)> = Vec::new();
    for group in found {
        let at = group.span().byte_range();
        let depth = depth_at(&source, at.start, config.style);
        let inside = at.start + 1..at.end - 1;
        match tree::parse(&source, group.stream(), inside, depth + 1, &codes) {
            Ok(all) => parsed.push((at, depth, all)),
            Err(e) => left.push((line_at(&source, e.0), e.1)),
        }
    }
    let printer = Printer {
        style: config.style,
        codes: rust::format(&codes.take(), config.style, near)?,
    };

    let mut text = String::new();
    let mut done = 0;
    for (at, depth, all) in parsed {
        let before = &source[at.clone()];
        let spread = before[1..].trim_start_matches([' ', '\t']).starts_with(['\n', '\r']);
        let line = source[..at.start].rfind('\n').map_or(0, |i| i + 1);
        let rest = source[at.end..].lines().next().map_or(0, |l| l.chars().count());
        let used = source[line..at.start].chars().count() + rest;
        let after = printer.whole(&all, spread, depth, used);
        text += &source[done..at.start];
        if same(before, &after, &all) {
            text += &after
        } else {
            left.push((
                line_at(&source, at.start),
                "formatting it would have changed what it says".into(),
            ));
            text += before
        }
        done = at.end
    }
    text += &source[done..];
    Ok(Formatted { text, left })
}

/// The braces of every `ui! { .. }`, wherever it is.
fn find(tokens: TokenStream, out: &mut Vec<Group>) {
    let mut last = [false; 2];
    for token in tokens {
        let is_macro = last == [true, true];
        last = [last[1], matches!(&token, TokenTree::Punct(p) if p.as_char() == '!')];
        match token {
            TokenTree::Ident(i) => last[1] = i == "ui",
            TokenTree::Group(g) if is_macro && g.delimiter() == Delimiter::Brace => out.push(g),
            TokenTree::Group(g) => find(g.stream(), out),
            _ => {}
        }
    }
}

fn line_at(source: &str, at: usize) -> usize {
    source[..at].matches('\n').count() + 1
}
fn depth_at(source: &str, at: usize, style: Style) -> usize {
    let line = &source[source[..at].rfind('\n').map_or(0, |i| i + 1)..at];
    (line.len() - line.trim_start().len()) / style.indent
}

/// Whether two `ui!`s say the same: the same characters, and the same statements, as those depend on where lines end.
fn same(before: &str, after: &str, was: &List<Definition>) -> bool {
    if says(before) != says(after) {
        return false;
    }
    let Ok(tokens) = TokenStream::from_str(after) else {
        return false;
    };
    let Some(TokenTree::Group(all)) = tokens.into_iter().next() else {
        return false;
    };
    let now = tree::parse(after, all.stream(), 1..after.len() - 1, 1, &RefCell::default());
    now.is_ok_and(|now| outline(&now) == outline(was))
}
/// What's left without blanks, and without what rustfmt adds and removes.
fn says(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !"{}(),;".contains(*c))
        .collect()
}
/// The name of everything in there, and where each of its statements ends.
fn outline(all: &List<Definition>) -> Vec<String> {
    let mut out = Vec::new();
    for entry in all {
        let What::Node(definition) = &entry.what else { continue };
        out.push(definition.name.clone());
        for entry in &definition.body.items {
            let What::Node(statement) = &entry.what else { continue };
            out.push(match statement {
                Statement::Declare(name, code) => says(&format!("{name}{}", code.source)),
                Statement::DeclareMarkup(name, _) => says(name),
                Statement::Run(code) => says(&code.source),
                Statement::Markup(_) => "<>".into(),
            })
        }
    }
    out
}

/// What a `rustfmt.toml` says, as far as it matters here.
pub struct Config {
    style: Style,
    /// Whether nothing is to be formatted.
    pub off: bool,
}
impl Config {
    /// The one that rustfmt would use in a folder.
    pub fn near(folder: &Path) -> Self {
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.into());
        let files = folder
            .ancestors()
            .flat_map(|f| [f.join("rustfmt.toml"), f.join(".rustfmt.toml")]);
        let text = files
            .into_iter()
            .find_map(|f| fs::read_to_string(f).ok())
            .unwrap_or_default();
        let lines = text.lines().filter_map(|l| l.split('#').next()?.split_once('='));
        let says: HashMap<&str, &str> = lines.map(|(name, value)| (name.trim(), value.trim())).collect();
        let number = |name: &str, usual: usize| says.get(name).and_then(|v| v.parse().ok()).unwrap_or(usual);
        Config {
            style: Style {
                width: number("max_width", 100),
                indent: number("tab_spaces", 4).max(1),
            },
            off: says.get("disable_all_formatting") == Some(&"true"),
        }
    }
}
