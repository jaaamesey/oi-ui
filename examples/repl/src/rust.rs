//! Just enough Rust, and `ui!`, to colour it in.
use alloc::vec::Vec;
use core::ops::Range;
use oi_ui::{Color, Inks, Str};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Other,
    Comment,
    Text,
    Number,
    Keyword,
    Type,
    Tag,
    Prop,
    Call,
}

const KEYWORDS: &str = " as async await break const continue crate else enum extern false fn for if impl in key let loop match mod move mut pub ref return self Self static struct super trait true type unsafe untracked use where while ";

/// Every stretch of the source and what it is, with nothing left out.
pub fn tokens(source: &str) -> Vec<(Range<usize>, Kind)> {
    let mut out: Vec<(Range<usize>, Kind)> = Vec::new();
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let first = rest.chars().next().expect("it stops before the end");
        let (len, kind) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), Kind::Comment)
        } else if rest.starts_with("/*") {
            (rest.find("*/").map_or(rest.len(), |i| i + 2), Kind::Comment)
        } else if first == '"' {
            (string(rest), Kind::Text)
        } else if first == '\''
            && let Some(n) = character(rest)
        {
            (n, Kind::Text)
        } else if word(first) {
            let n = rest.find(|c| !word(c)).unwrap_or(rest.len());
            let (name, after, before) = (&rest[..n], &rest[n..], &source[..at]);
            let tag = before.ends_with('<')
                && before[..before.len() - 1]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !word(c) && c != ':');
            (
                n,
                if first.is_ascii_digit() {
                    Kind::Number
                } else if KEYWORDS.split(' ').any(|k| k == name) {
                    Kind::Keyword
                } else if first.is_uppercase() {
                    Kind::Type
                } else if tag {
                    Kind::Tag
                } else if after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>") {
                    Kind::Prop
                } else if after.starts_with(['(', '!']) && !after.starts_with("!=") {
                    Kind::Call
                } else {
                    Kind::Other
                },
            )
        } else {
            (first.len_utf8(), Kind::Other)
        };
        match out.last_mut() {
            Some(l) if l.1 == kind => l.0.end = at + len,
            _ => out.push((at..at + len, kind)),
        }
        at += len;
    }
    out
}
pub(crate) fn string(s: &str) -> usize {
    let mut escaped = false;
    s.char_indices()
        .skip(1)
        .find(|(_, c)| {
            let end = *c == '"' && !escaped;
            escaped = *c == '\\' && !escaped;
            end
        })
        .map_or(s.len(), |c| c.0 + 1)
}
/// A letter in quotes, rather than a lifetime.
pub(crate) fn character(s: &str) -> Option<usize> {
    let mut cs = s.char_indices().skip(1);
    if cs.next()?.1 == '\\' {
        return s.char_indices().skip(3).find(|c| c.1 == '\'').map(|c| c.0 + 1);
    }
    cs.next().filter(|c| c.1 == '\'').map(|c| c.0 + 1)
}

pub fn colours(source: Str, dark: bool) -> Inks {
    let colour = |k| {
        let (day, night) = match k {
            Kind::Other => (0x2b2b36, 0xdcdae6),
            Kind::Comment => (0x74737f, 0x8a8898),
            Kind::Text => (0x1a7040, 0x9ad8a2),
            Kind::Number => (0xa8480a, 0xf5b080),
            Kind::Keyword => (0x8a2fb5, 0xd9a8f5),
            Kind::Type => (0x0a6a80, 0x86d3e6),
            Kind::Tag => (0x4048c8, 0xb3b9ff),
            Kind::Prop => (0x8a5a00, 0xe8c67c),
            Kind::Call => (0x2a5cc0, 0x9cc2ff),
        };
        Color::hex(if dark { night } else { day } << 8 | 255)
    };
    tokens(&source).into_iter().map(|(r, k)| (r.start, colour(k))).collect()
}
