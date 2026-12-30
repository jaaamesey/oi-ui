//! Has rustfmt lay out the bits of Rust in `ui!`, each as deep as it will be, and all in one go.
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    io::{self, Write as _},
    path::Path,
    process::{Command, Stdio},
};

/// A bit of Rust, and where it goes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Code {
    pub source: String,
    pub shape: Shape,
    pub depth: usize,
}
/// What's around it, as that decides how it's laid out. Numbers are how many characters come first on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// After a name and a space.
    Value(usize),
    /// After a name and a `{`, with a `}` to follow.
    Braces(usize),
    /// On its own.
    Statement,
    Type,
    /// An `enum` or a `struct`.
    Item,
    /// These come with the `{` that follows.
    If,
    ElseIf,
    For,
    Match,
    /// The pattern of an arm, one deeper than the rest.
    Arm,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub width: usize,
    pub indent: usize,
}
impl Style {
    pub fn indents(self, depth: usize) -> String {
        " ".repeat(self.indent * depth)
    }
}

/// What each comes out as. One that rustfmt can't make sense of stays as it was.
pub fn format(codes: &HashSet<Code>, style: Style, near: &Path) -> io::Result<HashMap<Code, String>> {
    let codes: Vec<&Code> = codes.iter().collect();
    let mut all = String::new();
    for (i, code) in codes.iter().enumerate() {
        let (before, after) = code.around();
        let block = format!("{before}{}\n{after}", code.source);
        if syn::parse_str::<syn::Block>(&format!("{{{block}}}")).is_err() {
            continue;
        }
        let deep = code.depth.saturating_sub(1);
        all += &"mod m {".repeat(deep);
        _ = writeln!(all, "fn {}() {{ {block} }}", name(i));
        all += &"}".repeat(deep);
        all.push('\n')
    }
    let all = rustfmt(&all, Some(style), near)?;
    let found = codes.iter().enumerate().map(|(i, code)| {
        let out = body_of(&all, &name(i)).and_then(|b| code.taken_out(b, style));
        ((*code).clone(), out.unwrap_or_else(|| code.untouched()))
    });
    Ok(found.collect())
}

/// Formats a whole file, or anything else that's Rust by itself. What decides how is the `rustfmt.toml` nearest to `near`.
pub fn rustfmt(source: &str, style: Option<Style>, near: &Path) -> io::Result<String> {
    let mut command = Command::new("rustfmt");
    command
        .args(["--edition", "2024", "--emit", "stdout"])
        .current_dir(near);
    if let Some(style) = style {
        // A short choice between two values stays on one line, as `a ? b : c` would.
        let choice = style.width * 2 / 3;
        let config = format!(
            "max_width={},tab_spaces={},single_line_if_else_max_width={choice}",
            style.width, style.indent
        );
        command.args(["--config", &config]);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // From another thread, as it may start to answer before it's read everything.
    let (mut to, source) = (child.stdin.take().expect("it's piped"), source.to_string());
    let writing = std::thread::spawn(move || to.write_all(source.as_bytes()));
    let output = child.wait_with_output()?;
    _ = writing.join();
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

fn name(i: usize) -> String {
    format!("code_{i}")
}
/// What's in the function of that name, without the indents of its first line.
fn body_of<'a>(all: &'a str, name: &str) -> Option<&'a str> {
    let head = format!("fn {name}() {{\n");
    let at = all.find(&head)?;
    let line = all[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = format!("\n{}}}\n", &all[line..at]);
    let body = &all[at + head.len()..];
    Some(body[..body.find(&end)?].trim_start())
}

impl Code {
    /// Rust to put on either side, which takes as much room as what will be there.
    fn around(&self) -> (String, String) {
        let stand_in = |len: usize| "a".repeat(len.max(1));
        let (before, after) = match self.shape {
            Shape::Value(first) => (format!("{} = ", stand_in(first.saturating_sub(2))), ";"),
            Shape::Braces(first) => (format!("{}(", stand_in(first)), ");"),
            Shape::Statement => (String::new(), ";"),
            Shape::Type => ("type A = ".into(), ";"),
            Shape::Item => (String::new(), ""),
            Shape::If => ("if ".into(), "{ a; }"),
            Shape::ElseIf => ("if a { a; } else if ".into(), "{ a; }"),
            Shape::For => ("for ".into(), "{ a; }"),
            Shape::Match => ("match ".into(), "{ _ => a }"),
            Shape::Arm => ("match a { ".into(), "=> a }"),
        };
        (before, after.into())
    }
    /// Takes that off again.
    fn taken_out(&self, formatted: &str, style: Style) -> Option<String> {
        let (outer, inner) = (style.indents(self.depth), style.indents(self.depth + 1));
        let block = format!("{inner}a;\n{outer}}}");
        let (before, after) = match self.shape {
            Shape::Value(_) => (self.around().0.trim_end().to_string(), ";".into()),
            Shape::Braces(_) => (self.around().0, ");".into()),
            Shape::Statement | Shape::Item => (String::new(), String::new()),
            Shape::Type => ("type A =".into(), ";".into()),
            Shape::If => ("if ".into(), format!("\n{block}")),
            Shape::ElseIf => (format!("if a {{\n{block} else if "), format!("\n{block}")),
            Shape::For => ("for ".into(), format!("\n{block}")),
            Shape::Match => ("match ".into(), format!("\n{inner}_ => a,\n{outer}}}")),
            Shape::Arm => (format!("match a {{\n{inner}"), format!(" => a,\n{outer}}}")),
        };
        let out = formatted.strip_prefix(&before)?.strip_suffix(&after)?;
        Some(match self.shape {
            Shape::Value(_) | Shape::Type => out.strip_prefix(' ').unwrap_or(out).into(),
            Shape::Statement => out.strip_suffix(';').unwrap_or(out).into(),
            // On lines of its own it's given a comma.
            Shape::Braces(_) if out.starts_with('\n') => {
                let value = out.trim_end();
                format!("{}\n{outer}", value.strip_suffix(',').unwrap_or(value))
            }
            _ => out.into(),
        })
    }
    fn untouched(&self) -> String {
        match self.shape {
            Shape::If | Shape::ElseIf | Shape::For | Shape::Match => format!("{} {{", self.source),
            _ => self.source.clone(),
        }
    }
}
