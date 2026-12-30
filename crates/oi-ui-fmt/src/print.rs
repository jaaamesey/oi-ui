//! Lays `ui!` out the way Prettier does JSX. What fits on a line goes on one, unless it holds several tags. A tag that doesn't
//! fit gives each of its props a line.
use crate::{
    rust::{Code, Style},
    tree::*,
};
use std::collections::HashMap;

pub struct Printer {
    pub style: Style,
    /// What rustfmt made of the Rust in there.
    pub codes: HashMap<Code, String>,
}

/// Each `flat_..` gives something on one line, if it can be, and the others give it on as many as it takes. Those leave out the
/// indents of the first line, on which `used` characters come ahead of it.
impl Printer {
    fn fits(&self, depth: usize, used: usize, text: &str) -> bool {
        self.style.indent * depth + used + text.chars().count() <= self.style.width
    }
    fn new_line(&self, depth: usize) -> String {
        format!("\n{}", self.style.indents(depth))
    }
    fn code<'a>(&'a self, code: &'a Code) -> &'a str {
        self.codes.get(code).map_or(&code.source, |s| s)
    }
    fn flat_code<'a>(&'a self, code: &'a Code) -> Option<&'a str> {
        Some(self.code(code)).filter(|s| !s.contains('\n'))
    }

    /// Everything between the braces of a `ui!`, and those. The line it's on takes `used` characters besides.
    pub fn whole(&self, all: &List<Definition>, spread: bool, depth: usize, used: usize) -> String {
        let bare = |d: &Definition| self.flat_definition(d).filter(|_| d.attributes.is_empty());
        let one = if spread { None } else { self.flat_list(all, "", bare) };
        match one.map(|s| {
            if s.is_empty() {
                "{}".into()
            } else {
                format!("{{ {s} }}")
            }
        }) {
            Some(s) if all.len() <= 1 && self.fits(0, used, &s) => s,
            _ => format!(
                "{{{}{}}}",
                self.lines(all, depth + 1, |d| self.definition(d, depth + 1)),
                self.new_line(depth)
            ),
        }
    }

    fn flat_list<T>(&self, list: &List<T>, between: &str, one: impl Fn(&T) -> Option<String>) -> Option<String> {
        let each = list.iter().map(|e| match &e.what {
            What::Node(node) => one(node),
            What::Comment { .. } => None,
        });
        Some(each.collect::<Option<Vec<_>>>()?.join(between))
    }
    /// A line for each, starting with a new one.
    fn lines<T>(&self, list: &List<T>, depth: usize, one: impl Fn(&T) -> String) -> String {
        let mut out = String::new();
        for (i, entry) in list.iter().enumerate() {
            if let What::Comment { text, trailing: true } = &entry.what {
                out += &format!(" {text}");
                continue;
            }
            if entry.blank && i > 0 {
                out.push('\n')
            }
            out += &self.new_line(depth);
            match &entry.what {
                What::Node(node) => out += &one(node),
                What::Comment { text, .. } => out += text,
            }
        }
        out
    }

    /// Without what describes it.
    fn flat_definition(&self, d: &Definition) -> Option<String> {
        if d.body.spread || d.body.items.len() != 1 {
            return None;
        }
        let body = self.flat_list(&d.body.items, "", |s| self.flat_statement(s))?;
        Some(format!("{} {body}", self.flat_head(d)?))
    }
    /// All that comes before the body.
    fn flat_head(&self, d: &Definition) -> Option<String> {
        let mut out = d.name.clone();
        if let Some(params) = &d.params {
            out += &format!("({})", self.flat_list(params, ", ", |p| self.flat_param(p))?)
        }
        if let Some(ty) = &d.returns {
            out += &format!(" -> {}", self.flat_code(ty)?)
        }
        Some(out + " =")
    }
    fn definition(&self, d: &Definition, depth: usize) -> String {
        let new_line = self.new_line(depth);
        let mut out: String = d.attributes.iter().flat_map(|a| [a, &new_line]).cloned().collect();
        if let Some(all) = &d.own_type {
            return out + self.code(all);
        }
        if let Some(s) = self.flat_definition(d).filter(|s| self.fits(depth, 0, s)) {
            return out + &s;
        }
        match self.flat_head(d).filter(|s| self.fits(depth, 0, s)) {
            Some(head) => out += &head,
            None => {
                out += &d.name;
                if let Some(params) = &d.params {
                    out += &format!("({}{new_line})", self.lines(params, depth + 1, |p| self.param(p) + ","))
                }
                if let Some(ty) = &d.returns {
                    out += &format!(" -> {}", self.code(ty))
                }
                out += " ="
            }
        }
        out + &self.lines(&d.body.items, depth + 1, |s| self.statement(s, depth + 1))
    }
    fn flat_param(&self, p: &Param) -> Option<String> {
        Some(self.param(p)).filter(|s| !s.contains('\n'))
    }
    fn param(&self, p: &Param) -> String {
        let mut out = p.name.clone();
        if let Some(ty) = &p.ty {
            out += &format!(": {}", self.code(ty))
        }
        match &p.default {
            Some(Value::Bare(code)) => out += &format!(" = {}", self.code(code)),
            Some(Value::Markup(_, kids)) => {
                let kids = self.flat_list(&kids.items, " ", |k| {
                    Some(self.flat_node(k).unwrap_or_else(|| self.node(k, 2, 0)))
                });
                out += &format!(" = {}", kids.unwrap_or_default())
            }
            _ => {}
        }
        out
    }

    fn flat_statement(&self, s: &Statement) -> Option<String> {
        match s {
            Statement::Declare(name, code) => Some(format!("{name} {}", self.flat_code(code)?)),
            Statement::DeclareMarkup(name, node) => Some(format!("{name} := {}", self.flat_node(node)?)),
            Statement::Run(code) => self.flat_code(code).map(Into::into),
            Statement::Markup(node) => self.flat_node(node),
        }
    }
    fn statement(&self, s: &Statement, depth: usize) -> String {
        match s {
            Statement::Declare(name, code) => {
                let code = self.code(code);
                format!("{name}{}{code}", if code.starts_with('\n') { "" } else { " " })
            }
            Statement::DeclareMarkup(name, node) => {
                let used = name.chars().count() + 4;
                format!("{name} := {}", self.node(node, depth, used))
            }
            Statement::Run(code) => self.code(code).into(),
            Statement::Markup(node) => self.node(node, depth, 0),
        }
    }

    fn node(&self, node: &Node, depth: usize, used: usize) -> String {
        if let Some(s) = self.flat_node(node).filter(|s| self.fits(depth, used, s)) {
            return s;
        }
        match node {
            Node::Element(e) => self.element(e, depth, used),
            Node::Text(s) => s.clone(),
            Node::Value(code) => format!("{{{}}}", self.code(code)),
            Node::Braces(kids) => self.block(kids, depth),
            Node::If(branches) => {
                let one = |b: &Branch| {
                    // It ends in the `{` that the block starts with.
                    let test = b.test.as_ref().map(|t| format!("if {}", self.code(t)));
                    let test = test.map_or(String::new(), |t| t.trim_end_matches('{').into());
                    test + &self.block(&b.then, depth)
                };
                branches.iter().map(one).collect::<Vec<_>>().join(" else ")
            }
            Node::For(of, options, kids) => self.for_head(of, options, depth) + &self.block(kids, depth),
            Node::Match(of, arms) => {
                let arms = self.lines(arms, depth + 1, |a| self.arm(a, depth + 1));
                format!("match {}{arms}{}}}", self.code(of), self.new_line(depth))
            }
        }
    }
    fn flat_node(&self, node: &Node) -> Option<String> {
        match node {
            Node::Element(e) => self.flat_element(e),
            Node::Text(s) => Some(s.clone()).filter(|s| !s.contains('\n')),
            Node::Value(code) => Some(format!("{{{}}}", self.flat_code(code)?)),
            Node::Braces(kids) => {
                if kids.spread {
                    return None;
                }
                Some(format!(
                    "{{{}}}",
                    self.flat_list(&kids.items, " ", |k| self.flat_node(k))?
                ))
            }
            Node::If(branches) => {
                let one = |b: &Branch| {
                    let test = match &b.test {
                        Some(t) => format!("if {}", self.flat_code(t)?.trim_end_matches('{')),
                        None => String::new(),
                    };
                    Some(test + &self.flat_block(&b.then)?)
                };
                Some(branches.iter().map(one).collect::<Option<Vec<_>>>()?.join(" else "))
            }
            Node::For(of, options, kids) => Some(self.flat_for_head(of, options)? + &self.flat_block(kids)?),
            Node::Match(..) => None,
        }
    }
    fn block(&self, block: &Block<Node>, depth: usize) -> String {
        if block.items.is_empty() {
            return "{}".into();
        }
        let kids = self.lines(&block.items, depth + 1, |k| self.node(k, depth + 1, 0));
        format!("{{{kids}{}}}", self.new_line(depth))
    }
    fn flat_block(&self, block: &Block<Node>) -> Option<String> {
        if block.items.is_empty() {
            return Some("{}".into());
        }
        if block.spread || block.items.len() > 1 {
            return None;
        }
        Some(format!(
            "{{ {} }}",
            self.flat_list(&block.items, " ", |k| self.flat_node(k))?
        ))
    }
    /// Up to its `{`.
    fn flat_for_head(&self, of: &Code, options: &List<Attribute>) -> Option<String> {
        let of = self.flat_code(of)?.trim_end_matches('{');
        let options = self.flat_list(options, " ", |o| self.flat_attribute(o))?;
        Some(format!(
            "for {of}{options}{}",
            if options.is_empty() { "" } else { " " }
        ))
    }
    fn for_head(&self, of: &Code, options: &List<Attribute>, depth: usize) -> String {
        if let Some(s) = self.flat_for_head(of, options).filter(|s| self.fits(depth, 1, s)) {
            return s;
        }
        let of = self.code(of).trim_end_matches('{');
        if options.is_empty() {
            return format!("for {of}");
        }
        let options = self.lines(options, depth + 1, |o| self.attribute(o, depth + 1));
        format!("for {}{options}{}", of.trim_end(), self.new_line(depth))
    }
    fn arm(&self, arm: &Arm, depth: usize) -> String {
        let pattern = format!("{} => ", self.code(&arm.pattern));
        let used = pattern.lines().last().map_or(0, |l| l.trim_start().chars().count()) + 1;
        let (body, comma) = match &arm.body {
            Node::Braces(kids) => {
                let flat = self.flat_block(kids).filter(|s| self.fits(depth, used, s));
                (flat.unwrap_or_else(|| self.block(kids, depth)), "")
            }
            node => (self.node(node, depth, used), ","),
        };
        format!("{pattern}{body}{comma}")
    }

    fn flat_element(&self, e: &Element) -> Option<String> {
        let open = self.flat_open(e)?;
        let Some(kids) = &e.kids else {
            return Some(open);
        };
        let holds = |k: &&Entry<Node>| !matches!(k.what, What::Node(Node::Text(_) | Node::Value(_)));
        let holds = if e.name == "text" {
            0
        } else {
            kids.iter().filter(holds).count()
        };
        if holds > 1 || holds == 1 && (kids.len() > 1 || e.attributes.len() > 1) {
            return None;
        }
        Some(format!(
            "{open}{}</>",
            self.flat_list(kids, " ", |k| self.flat_node(k))?
        ))
    }
    /// Up to its `>`.
    fn flat_open(&self, e: &Element) -> Option<String> {
        let props = self.flat_list(&e.attributes, " ", |a| self.flat_attribute(a))?;
        let space = if props.is_empty() { "" } else { " " };
        let end = if e.kids.is_some() { ">" } else { " />" };
        Some(format!("<{}{space}{props}{end}", e.name))
    }
    fn element(&self, e: &Element, depth: usize, used: usize) -> String {
        let new_line = self.new_line(depth);
        let mut out = self
            .flat_open(e)
            .filter(|s| self.fits(depth, used, s))
            .unwrap_or_else(|| {
                let props = self.lines(&e.attributes, depth + 1, |a| self.attribute(a, depth + 1));
                let end = if e.kids.is_some() { ">" } else { "/>" };
                format!("<{}{props}{new_line}{end}", e.name)
            });
        let Some(kids) = &e.kids else {
            return out;
        };
        if kids.is_empty() {
            return out + "</>";
        }
        out += &if e.name == "text" {
            self.filled(kids, depth + 1)
        } else {
            self.lines(kids, depth + 1, |k| self.node(k, depth + 1, 0))
        };
        out + &new_line + "</>"
    }
    /// As many to a line as there's room for, the way words are.
    fn filled(&self, kids: &List<Node>, depth: usize) -> String {
        if kids.iter().any(|k| matches!(k.what, What::Comment { .. })) {
            return self.lines(kids, depth, |k| self.node(k, depth, 0));
        }
        let (mut out, mut line) = (String::new(), String::new());
        for kid in kids {
            let What::Node(kid) = &kid.what else { continue };
            let kid = self.node(kid, depth, 0);
            let goes_on = format!("{line} {kid}");
            if !line.is_empty() && !goes_on.contains('\n') && self.fits(depth, 0, &goes_on) {
                line = goes_on;
                continue;
            }
            if !line.is_empty() {
                out += &(self.new_line(depth) + &line)
            }
            line = kid
        }
        out + &self.new_line(depth) + &line
    }

    fn flat_attribute(&self, a: &Attribute) -> Option<String> {
        let value = match &a.value {
            None => return Some(a.name.clone()),
            Some(Value::Plain(s)) => Some(s.as_str()).filter(|s| !s.contains('\n'))?.into(),
            Some(Value::Bare(code)) => self.flat_code(code)?.into(),
            Some(Value::Code(code)) => format!("{{{}}}", self.flat_code(code)?),
            Some(Value::Mut(code)) => format!("{{mut {}}}", self.flat_code(code)?),
            Some(Value::Markup(given, kids)) => {
                let kids = if kids.spread {
                    None
                } else {
                    self.flat_list(&kids.items, " ", |k| self.flat_node(k))
                }?;
                format!("{{{given}{}{kids}}}", if given.is_empty() { "" } else { " " })
            }
        };
        Some(if a.name.is_empty() {
            value
        } else {
            format!("{}={value}", a.name)
        })
    }
    fn attribute(&self, a: &Attribute, depth: usize) -> String {
        if let Some(s) = self.flat_attribute(a).filter(|s| self.fits(depth, 0, s)) {
            return s;
        }
        let value = match &a.value {
            None => return a.name.clone(),
            Some(Value::Plain(s)) => s.clone(),
            Some(Value::Bare(code)) => self.code(code).into(),
            Some(Value::Code(code)) => format!("{{{}}}", self.code(code)),
            Some(Value::Mut(code)) => {
                let code = self.code(code);
                let gap = if code.starts_with('\n') { "" } else { " " };
                format!("{{mut{gap}{code}}}")
            }
            Some(Value::Markup(given, kids)) => {
                format!("{{{given}{}", self.block(kids, depth).trim_start_matches('{'))
            }
        };
        if a.name.is_empty() {
            value
        } else {
            format!("{}={value}", a.name)
        }
    }
}
