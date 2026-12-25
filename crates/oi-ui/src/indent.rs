//! What Enter, Tab and Backspace do to lines of code. Plain functions from text to a change in it.
use alloc::{format, string::String, vec::Vec};
use core::ops::Range;

/// Text to put in place of a stretch, and what's selected afterwards.
#[derive(PartialEq, Debug)]
pub(crate) struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub select: (usize, usize),
}

pub(crate) fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}
/// The blanks a line starts with.
pub(crate) fn lead(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// A new line as deep as the last, or a `step` deeper after something that opens.
pub(crate) fn enter(text: &str, range: Range<usize>, step: Option<&str>) -> Change {
    let (before, after) = (&text[..range.start], &text[range.end..]);
    let outer = lead(&before[line_start(text, range.start)..]);
    let opens = before.ends_with(['{', '(', '[', '>', '=']) && !before.ends_with("/>");
    let closes = after.starts_with(['}', ')', ']']) || after.starts_with("</");

    let mut new = format!("\n{outer}");
    if opens {
        new.push_str(step.unwrap_or_default())
    }
    let caret = range.start + new.len();
    // What closes goes on a line of its own.
    if step.is_some() && opens && closes {
        new += &format!("\n{outer}")
    }
    Change {
        range,
        text: new,
        select: (caret, caret),
    }
}

/// A `step` at the caret, or one more or less for every line that's selected.
pub(crate) fn tab(text: &str, range: Range<usize>, step: &str, less: bool) -> Change {
    if !less && !text[range.clone()].contains('\n') {
        let caret = range.start + step.len();
        return Change {
            range,
            text: step.into(),
            select: (caret, caret),
        };
    }
    let start = line_start(text, range.start);
    // A line that's only touched at its start isn't part of it.
    let last = if !range.is_empty() && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        range.end
    };
    let end = text[last..].find('\n').map_or(text.len(), |i| last + i);

    let shifted = |line: &str| match (less, line) {
        (true, _) => line[lead(line).len().min(step.len())..].into(),
        (false, "") => String::new(),
        (false, _) => format!("{step}{line}"),
    };
    let new = text[start..end].split('\n').map(shifted).collect::<Vec<_>>().join("\n");
    let caret = (range.start + new.len()).saturating_sub(end - start).max(start);
    let select = if range.is_empty() {
        (caret, caret)
    } else {
        (start, start + new.len())
    };
    Change {
        range: start..end,
        text: new,
        select,
    }
}

/// Whether there's nothing but whole steps before the caret, so that Backspace can take one at once.
pub(crate) fn on_a_step(text: &str, at: usize, step: &str) -> bool {
    let before = &text[line_start(text, at)..at];
    !step.is_empty()
        && !before.is_empty()
        && before.len().is_multiple_of(step.len())
        && before.ends_with(step)
        && lead(before) == before
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` has `|` where the caret is, or at both ends of the selection. So does the answer.
    fn check(text: &str, change: impl Fn(&str, Range<usize>) -> Change, want: &str) {
        let plain = text.replace('|', "");
        let (from, to) = (text.find('|').unwrap(), text.rfind('|').unwrap());
        let c = change(&plain, from..to.saturating_sub(1).max(from));
        let mut got = format!("{}{}{}", &plain[..c.range.start], c.text, &plain[c.range.end..]);
        got.insert(c.select.1, '|');
        if c.select.0 != c.select.1 {
            got.insert(c.select.0, '|')
        }
        assert_eq!(got, want, "from {text:?}");
    }

    #[test]
    fn enter_keeps_deepens_and_splits() {
        let code = |t: &str, r| enter(t, r, Some("  "));
        check("  a|", code, "  a\n  |");
        check("  a {|", code, "  a {\n    |");
        check("  a {|}", code, "  a {\n    |\n  }");
        check("<v>|</>", code, "<v>\n  |\n</>");
        check("<v />|", code, "<v />\n|");
        check("a|bc|d", code, "a\n|d");
        check("  a {|}", |t, r| enter(t, r, None), "  a {\n  |}");
    }

    #[test]
    fn tab_moves_a_caret_or_whole_lines() {
        let (more, less) = (|t: &str, r| tab(t, r, "  ", false), |t: &str, r| tab(t, r, "  ", true));
        check("a|b", more, "a  |b");
        check("a|a\n\nb|b\nc", more, "|  aa\n\n  bb|\nc");
        check("|a\n|b", more, "|  a|\nb");
        check("    a|", less, "  a|");
        check(" |a", less, "|a");
        check("|  a\n b|", less, "|a\nb|");
        check("é|é\nb|", more, "|  éé\n  b|");
    }

    #[test]
    fn backspace_takes_whole_steps_only() {
        for (text, whole) in [
            ("    ", true),
            ("a\n  ", true),
            ("   ", false),
            ("a   ", false),
            ("", false),
            ("\t\t", false),
        ] {
            assert_eq!(on_a_step(text, text.len(), "  "), whole, "{text:?}")
        }
    }
}
