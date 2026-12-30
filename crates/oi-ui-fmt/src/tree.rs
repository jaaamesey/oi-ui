//! What `ui!` says, with the comments that go along with it. The Rust in it isn't looked into: see `rust.rs`.
use crate::rust::{Code, Shape};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::{cell::RefCell, collections::HashSet, ops::Range};

/// One of several things in a row, or a comment between them.
pub struct Entry<T> {
    /// Whether there's an empty line ahead of it.
    pub blank: bool,
    pub what: What<T>,
}
pub enum What<T> {
    Comment { text: String, trailing: bool },
    Node(T),
}
pub type List<T> = Vec<Entry<T>>;

pub struct Definition {
    /// Doc comments and `#[..]`.
    pub attributes: Vec<String>,
    pub name: String,
    pub params: Option<List<Param>>,
    pub returns: Option<Code>,
    pub body: Block<Statement>,
    /// All of it, if it's an `enum` or a `struct`.
    pub own_type: Option<Code>,
}
pub struct Param {
    pub name: String,
    pub ty: Option<Code>,
    pub default: Option<Value>,
}
/// `spread` is whether it began on a new line, which it then goes on doing, as objects do in Prettier.
pub struct Block<T> {
    pub items: List<T>,
    pub spread: bool,
}
pub enum Statement {
    /// `name := value`. The name comes with its type, and with `await`.
    Declare(String, Code),
    DeclareMarkup(String, Box<Node>),
    Run(Code),
    Markup(Node),
}
pub enum Node {
    Element(Element),
    Text(String),
    /// `{value}`
    Value(Code),
    /// `{<a /> <b />}`
    Braces(Block<Node>),
    If(Vec<Branch>),
    For(Code, List<Attribute>, Block<Node>),
    Match(Code, List<Arm>),
}
pub struct Element {
    pub name: String,
    pub attributes: List<Attribute>,
    /// None if it ends in `/>`.
    pub kids: Option<List<Node>>,
}
pub struct Attribute {
    /// Empty for what `provide` is given.
    pub name: String,
    pub value: Option<Value>,
}
pub enum Value {
    /// A word, a number or a text.
    Plain(String),
    Code(Code),
    /// `{mut value}`
    Mut(Code),
    /// Rust with no braces around it.
    Bare(Code),
    /// Markup, and the `|names|` it's given if there are any.
    Markup(String, Block<Node>),
}
pub struct Branch {
    /// None for the last `else`.
    pub test: Option<Code>,
    pub then: Block<Node>,
}
pub struct Arm {
    pub pattern: Code,
    pub body: Node,
}

pub type Result<T> = std::result::Result<T, Error>;
/// What's wrong, and where in the source.
#[derive(Debug)]
pub struct Error(pub usize, pub String);

/// Tokens still to be read. Lines matter to it as they do to the macro: see `parse.rs` in `oi-ui-macros`, which this follows.
struct Cursor<'a> {
    source: &'a str,
    tokens: Vec<TokenTree>,
    at: usize,
    /// Where what's been read ends.
    read: usize,
    /// Where the last of it ends, before any closing bracket.
    end: usize,
    /// How deep it's indented, if nothing goes on the same line.
    depth: usize,
    /// Takes down all the Rust there is.
    codes: &'a RefCell<HashSet<Code>>,
}

/// Everything in a `ui!` whose definitions are `depth` deep.
///
/// The Rust in there is added to `codes`.
pub fn parse(
    source: &str,
    inside: TokenStream,
    within: Range<usize>,
    depth: usize,
    codes: &RefCell<HashSet<Code>>,
) -> Result<List<Definition>> {
    let mut cursor = Cursor {
        source,
        tokens: inside.into_iter().collect(),
        at: 0,
        read: within.start,
        end: within.end,
        depth,
        codes,
    };
    cursor.list(|_| false, Cursor::definition)
}

/// Where a token is. One that opens a doc comment is all of it.
pub fn range(token: &TokenTree) -> Range<usize> {
    token.span().byte_range()
}

/// Names, with the usual blanks between them.
fn on_one_line(names: &str) -> String {
    let spaced = names
        .replace(',', ", ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    spaced.replace("( ", "(").replace(" )", ")").replace(" ,", ",")
}

impl Cursor<'_> {
    fn done(&self) -> bool {
        self.at >= self.tokens.len()
    }
    fn peek(&self, ahead: usize) -> Option<&TokenTree> {
        self.tokens.get(self.at + ahead)
    }
    fn next(&mut self) -> Option<Range<usize>> {
        let r = range(self.tokens.get(self.at)?);
        self.at += 1;
        self.read = r.end;
        Some(r)
    }
    fn error<T>(&self, what: &str) -> Result<T> {
        let at = self.peek(0).map_or(self.end, |t| range(t).start);
        Err(Error(at, what.into()))
    }
    fn signs_at(&self, ahead: usize, signs: &str) -> bool {
        let is = |(i, c)| matches!(self.peek(ahead + i), Some(TokenTree::Punct(p)) if p.as_char() == c);
        signs.chars().enumerate().all(is)
    }
    fn signs(&self, signs: &str) -> bool {
        self.signs_at(0, signs)
    }
    fn eat(&mut self, signs: &str) -> bool {
        let there = self.signs(signs);
        if there {
            signs.chars().for_each(|_| _ = self.next())
        }
        there
    }
    fn expect(&mut self, signs: &str) -> Result<()> {
        if self.eat(signs) {
            Ok(())
        } else {
            self.error(&format!("expected `{signs}`"))
        }
    }
    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(0), Some(TokenTree::Ident(i)) if i == word)
    }
    fn eat_word(&mut self, word: &str) -> bool {
        let there = self.is_word(word);
        if there {
            self.next();
        }
        there
    }
    fn name(&mut self) -> Result<String> {
        let Some(TokenTree::Ident(name)) = self.peek(0) else {
            return self.error("expected a name");
        };
        let name = name.to_string();
        self.next();
        Ok(name)
    }
    fn is_group(&self, ahead: usize, delimiter: Delimiter) -> bool {
        matches!(self.peek(ahead), Some(TokenTree::Group(g)) if g.delimiter() == delimiter)
    }
    fn is_brace(&self) -> bool {
        self.is_group(0, Delimiter::Brace)
    }
    /// What's in the brackets that come next.
    fn group(&mut self, delimiter: Delimiter, depth: usize) -> Option<Self> {
        if !self.is_group(0, delimiter) {
            return None;
        }
        let Some(TokenTree::Group(g)) = self.peek(0) else {
            return None;
        };
        let tokens = g.stream().into_iter().collect();
        let r = self.next()?;
        Some(Cursor {
            source: self.source,
            tokens,
            at: 0,
            read: r.start + 1,
            end: r.end - 1,
            depth,
            codes: self.codes,
        })
    }
    /// Whether a new line starts between what's been read and what's next.
    fn on_new_line(&self) -> bool {
        self.peek(0)
            .is_some_and(|t| self.source[self.read..range(t).start].contains('\n'))
    }
    fn starts_line(&self) -> bool {
        self.at == 0 || self.on_new_line()
    }
    /// Whether an `enum` or a `struct` starts here, whatever `pub` it has.
    fn is_type(&self) -> bool {
        let is = |n: usize, w: &str| matches!(self.peek(n), Some(TokenTree::Ident(i)) if i == w);
        let n = is(0, "pub") as usize;
        let n = n + (n == 1 && self.is_group(1, Delimiter::Parenthesis)) as usize;
        self.starts_line() && (is(n, "enum") || is(n, "struct"))
    }
    fn is_definition(&self) -> bool {
        if self.is_type() {
            return true;
        }
        let Some(TokenTree::Ident(name)) = self.peek(0) else {
            return false;
        };
        if !self.starts_line() {
            return false;
        }
        let has_params = self.is_group(1, Delimiter::Parenthesis);
        let after = if has_params { 2 } else { 1 };
        let assigns = self.signs_at(after, "=") && !self.signs_at(after, "==") && !self.signs_at(after, "=>");
        if name.to_string().starts_with(char::is_uppercase) {
            assigns
        } else {
            has_params && (assigns || self.signs_at(after, "->"))
        }
    }
    fn is_declaration(&self) -> bool {
        let is = |n: usize, w: &str| matches!(self.peek(n), Some(TokenTree::Ident(i)) if i == w);
        let n = (is(0, "untracked") && !self.signs_at(1, ":")) as usize;
        let n = n + is(n, "mut") as usize;
        match self.peek(n) {
            Some(TokenTree::Ident(_)) => self.signs_at(n + 1, ":") && !self.signs_at(n + 1, "::"),
            _ => self.is_group(n, Delimiter::Parenthesis) && self.signs_at(n + 1, ":="),
        }
    }

    /// The source of everything up to where `stop` says so.
    fn until(&mut self, stop: impl Fn(&Self) -> bool) -> Result<Range<usize>> {
        let Some(first) = self.peek(0).filter(|_| !stop(self)).map(range) else {
            return self.error("expected something here");
        };
        while !self.done() && !stop(self) {
            self.next();
        }
        Ok(first.start..self.read)
    }
    fn code(&mut self, shape: Shape, stop: impl Fn(&Self) -> bool) -> Result<Code> {
        let r = self.until(stop)?;
        Ok(self.note(&self.source[r], shape))
    }
    fn note(&self, source: &str, shape: Shape) -> Code {
        let code = Code {
            source: source.into(),
            shape,
            depth: self.depth,
        };
        self.codes.borrow_mut().insert(code.clone());
        code
    }
    /// The same on one line, for what's never long.
    fn short(&mut self, stop: impl Fn(&Self) -> bool) -> Result<String> {
        let r = self.until(stop)?;
        Ok(on_one_line(&self.source[r]))
    }
    /// One expression, which ends where a line does unless either side of that goes on.
    fn expression(&mut self, shape: Shape) -> Result<Code> {
        let start = self.at;
        self.code(shape, |c| {
            if c.at == start || !c.on_new_line() {
                return false;
            }
            let open = match &c.tokens[c.at - 1] {
                TokenTree::Punct(p) => !matches!(p.as_char(), '?' | '>'),
                TokenTree::Ident(i) => i == "else" || i == "in" || i == "as",
                _ => false,
            };
            let goes_on = match c.peek(0) {
                Some(TokenTree::Punct(p)) => !matches!(p.as_char(), '<' | '#' | '!'),
                Some(TokenTree::Ident(i)) => i == "else" || i == "as",
                _ => false,
            };
            !open && !goes_on
        })
    }

    /// Everything up to `stop` or the end, with the comments in between.
    fn list<T>(
        &mut self,
        stop: impl Fn(&Self) -> bool,
        mut one: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<List<T>> {
        let mut out = List::new();
        loop {
            let ended = self.done() || stop(self);
            let next = self.peek(0).map_or(self.end, |t| range(t).start);
            let blank = self.comments(next, &mut out);
            if ended {
                return Ok(out);
            }
            let node = one(self)?;
            out.push(Entry {
                blank,
                what: What::Node(node),
            })
        }
    }
    /// Takes the comments between what's been read and `next`, and says whether an empty line follows them.
    fn comments<T>(&mut self, next: usize, out: &mut List<T>) -> bool {
        loop {
            let gap = &self.source[self.read..next];
            let text = gap.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
            let lines = gap[..gap.len() - text.len()].matches('\n').count();
            let len = if text.starts_with("//") {
                text.find('\n').unwrap_or(text.len())
            } else if text.starts_with("/*") {
                text.find("*/").map_or(text.len(), |i| i + 2)
            } else {
                return lines > 1;
            };
            out.push(Entry {
                blank: lines > 1,
                what: What::Comment {
                    text: text[..len].trim_end().into(),
                    trailing: lines == 0 && !out.is_empty(),
                },
            });
            self.read = next - text.len() + len;
        }
    }
    fn block<T>(mut self, stop: impl Fn(&Self) -> bool, one: impl FnMut(&mut Self) -> Result<T>) -> Result<Block<T>> {
        let spread = self.on_new_line();
        Ok(Block {
            items: self.list(stop, one)?,
            spread,
        })
    }

    fn definition(&mut self) -> Result<Definition> {
        let mut attributes = Vec::new();
        while self.signs("#") {
            let start = self.next().map_or(0, |r| r.start);
            let end = self.next().map_or(start, |r| r.end);
            attributes.push(self.source[start..end].trim_end().into());
            if let Some(next) = self.peek(0)
                && self.source[self.read..range(next).start].contains("//")
            {
                return self.error("a comment can't go between a component and what describes it");
            }
        }
        if !self.is_definition() {
            return self
                .error("expected a component (`Name =`), a hook (`use_name(..) -> Type =`), an `enum` or a `struct`");
        }
        if self.is_type() {
            let start = self.at;
            let ends = |t: &TokenTree| {
                matches!(t, TokenTree::Punct(p) if p.as_char() == ';')
                    || matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
            };
            let all = self.code(Shape::Item, |c| c.at > start && ends(&c.tokens[c.at - 1]))?;
            return Ok(Definition {
                attributes,
                name: on_one_line(&all.source),
                params: None,
                returns: None,
                body: Block {
                    items: List::new(),
                    spread: true,
                },
                own_type: Some(all),
            });
        }
        let name = self.name()?;
        let is_component = name.starts_with(char::is_uppercase);
        let params = match self.group(Delimiter::Parenthesis, self.depth + 1) {
            Some(mut g) => Some(g.list(|_| false, Self::param)?),
            None => None,
        };
        let returns = if self.eat("->") {
            Some(self.code(Shape::Type, |c| c.signs("="))?)
        } else {
            None
        };
        self.expect("=")?;
        let from = self.at;
        while !self.done() && !self.is_definition() && !(self.on_new_line() && self.signs("#")) {
            self.at += 1;
            self.read = range(&self.tokens[self.at - 1]).end
        }
        if from == self.at {
            return self.error("expected what this is made of");
        }
        let body = Cursor {
            source: self.source,
            tokens: self.tokens[from..self.at].to_vec(),
            at: 0,
            read: range(&self.tokens[from - 1]).end,
            end: self.read,
            depth: self.depth + 1,
            codes: self.codes,
        };
        Ok(Definition {
            attributes,
            name,
            params,
            returns,
            body: body.block(|_| false, |c| c.statement(is_component))?,
            own_type: None,
        })
    }
    /// A name that may have a `mut` ahead of it.
    fn mut_name(&mut self) -> Result<String> {
        let is_mut = self.eat_word("mut");
        Ok(if is_mut { "mut " } else { "" }.to_string() + &self.name()?)
    }
    fn param(&mut self) -> Result<Param> {
        let name = self.mut_name()?;
        let ty = if self.eat(":") { Some(self.param_type()?) } else { None };
        let default = if !self.eat("=") {
            None
        } else if self.signs("<") {
            // It's taken up to the comma, whatever is in it.
            Some(Value::Markup(
                String::new(),
                Block {
                    items: self.list(|c| c.signs(","), Self::node)?,
                    spread: false,
                },
            ))
        } else {
            Some(Value::Bare(self.code(Shape::Value(0), |c| c.signs(","))?))
        };
        self.eat(",");
        Ok(Param { name, ty, default })
    }
    /// Commas and `=` between `<` and `>` are the type's own.
    fn param_type(&mut self) -> Result<Code> {
        let (mut open, mut end) = (0, self.at);
        while let Some(token) = self.tokens.get(end) {
            let is_arrow = end > self.at && matches!(&self.tokens[end - 1], TokenTree::Punct(p) if p.as_char() == '-');
            if let TokenTree::Punct(p) = token {
                match p.as_char() {
                    ',' | '=' if open == 0 => break,
                    '<' => open += 1,
                    '>' if !is_arrow => open -= 1,
                    _ => {}
                }
            }
            end += 1
        }
        self.code(Shape::Type, |c| c.at >= end)
    }

    fn statement(&mut self, is_component: bool) -> Result<Statement> {
        if self.is_declaration() {
            let mut name = self.short(|c| c.signs(":"))?;
            if !self.signs(":=") {
                self.expect(":")?;
                name = format!("{name}: {}", self.short(|c| c.signs(":="))?)
            }
            self.expect(":=")?;
            if self.signs("<") {
                return Ok(Statement::DeclareMarkup(name, Box::new(self.node()?)));
            }
            name += " :=";
            if self.eat_word("await") {
                name += " await"
            }
            let shape = Shape::Value(name.chars().count());
            return Ok(Statement::Declare(name, self.expression(shape)?));
        }
        let is_flow = self.is_word("if") || self.is_word("for") || self.is_word("match") || self.is_brace();
        if self.signs("<") || is_component && is_flow {
            return Ok(Statement::Markup(self.node()?));
        }
        Ok(Statement::Run(self.expression(Shape::Statement)?))
    }

    fn node(&mut self) -> Result<Node> {
        if self.signs("<") {
            return Ok(Node::Element(self.element()?));
        }
        if self.is_word("if") {
            return self.branches();
        }
        if self.eat_word("for") {
            return self.each();
        }
        if self.eat_word("match") {
            let of = self.code(Shape::Match, Self::is_brace)?;
            let Some(mut arms) = self.group(Delimiter::Brace, self.depth) else {
                return self.error("expected `{`");
            };
            return Ok(Node::Match(of, arms.list(|_| false, Self::arm)?));
        }
        if let Some(inside) = self.group(Delimiter::Brace, self.depth) {
            if inside.signs("<") {
                return Ok(Node::Braces(inside.kids()?));
            }
            return Ok(Node::Value(inside.all(Shape::Braces(0))?));
        }
        if let Some(TokenTree::Literal(_)) = self.peek(0) {
            let r = self.next().unwrap_or_default();
            return Ok(Node::Text(self.source[r].into()));
        }
        self.error("expected a tag, a string, `{value}`, `if`, `match` or `for`")
    }
    /// The whole of a pair of brackets, along with comments at either end.
    fn all(self, shape: Shape) -> Result<Code> {
        if self.done() {
            return self.error("expected a value");
        }
        Ok(self.note(self.source[self.read..self.end].trim(), shape))
    }
    /// The same for the value of `of`, which may be lent with `mut`.
    fn braced(mut self, of: &str) -> Result<Value> {
        let first = if of.is_empty() { 0 } else { of.len() + 1 };
        if self.eat_word("mut") {
            return Ok(Value::Mut(self.all(Shape::Braces(first + 4))?));
        }
        Ok(Value::Code(self.all(Shape::Braces(first))?))
    }
    /// The whole of a pair of brackets as markup, one deeper than what they're in.
    fn kids(mut self) -> Result<Block<Node>> {
        self.depth += 1;
        self.block(|_| false, Self::node)
    }
    fn braces(&mut self) -> Result<Block<Node>> {
        match self.group(Delimiter::Brace, self.depth) {
            Some(inside) => inside.kids(),
            None => self.error("expected `{`"),
        }
    }

    fn element(&mut self) -> Result<Element> {
        self.expect("<")?;
        let start = self.at;
        let follows_path = |c: &Self| {
            let after_name = c.at > start && matches!(c.tokens[c.at - 1], TokenTree::Ident(_));
            c.at > start
                && !c.signs("::")
                && (after_name || !matches!(c.peek(0), Some(TokenTree::Ident(_) | TokenTree::Punct(_))))
        };
        let name = self.short(follows_path)?.replace(' ', "");
        self.depth += 1;
        let is_end = |c: &Self| c.signs(">") || c.signs("/>");
        let attributes = if name == "provide" {
            self.list(is_end, Self::provided)?
        } else {
            self.list(is_end, Self::attribute)?
        };
        let kids = if self.eat("/>") {
            None
        } else {
            self.expect(">")?;
            let kids = self.list(|c| c.signs("</"), Self::node)?;
            self.expect("</>")?;
            Some(kids)
        };
        self.depth -= 1;
        Ok(Element { name, attributes, kids })
    }
    fn provided(&mut self) -> Result<Attribute> {
        let value = match self.group(Delimiter::Brace, self.depth) {
            Some(inside) => inside.braced("")?,
            None => Value::Bare(self.code(Shape::Value(0), |c| c.signs(">"))?),
        };
        Ok(Attribute {
            name: String::new(),
            value: Some(value),
        })
    }
    fn attribute(&mut self) -> Result<Attribute> {
        let name = self.mut_name()?;
        let value = if self.eat("=") { Some(self.value(&name)?) } else { None };
        Ok(Attribute { name, value })
    }
    fn value(&mut self, of: &str) -> Result<Value> {
        let Some(mut inside) = self.group(Delimiter::Brace, self.depth) else {
            let start = self.peek(0).map_or(self.end, |t| range(t).start);
            self.eat("-");
            if !matches!(self.peek(0), Some(TokenTree::Literal(_) | TokenTree::Ident(_))) {
                return self.error("expected a value; wrap expressions in `{}`");
            }
            self.next();
            if self.signs("/") && matches!(self.peek(1), Some(TokenTree::Literal(_))) {
                self.next();
                self.next();
            }
            self.eat("%");
            return Ok(Value::Plain(self.source[start..self.read].into()));
        };
        let mut given = String::new();
        if of == "failed" && inside.signs("|") {
            let start = inside.peek(0).map_or(0, |t| range(t).start);
            inside.eat("|");
            while !inside.done() && !inside.eat("|") {
                inside.next();
            }
            given = on_one_line(&self.source[start..inside.read]);
        }
        if inside.signs("<") || !given.is_empty() {
            return Ok(Value::Markup(given, inside.kids()?));
        }
        inside.braced(of)
    }

    fn branches(&mut self) -> Result<Node> {
        let mut out = Vec::new();
        loop {
            let test = if self.eat_word("if") {
                let shape = if out.is_empty() { Shape::If } else { Shape::ElseIf };
                Some(self.code(shape, Self::is_brace)?)
            } else {
                None
            };
            let is_last = test.is_none();
            let then = self.braces()?;
            out.push(Branch { test, then });
            if is_last || !self.eat_word("else") {
                return Ok(Node::If(out));
            }
        }
    }
    fn each(&mut self) -> Result<Node> {
        let start = self.at;
        // A name right after a whole expression can only be an option.
        let is_option = move |c: &Self| {
            let after_value = match &c.tokens[c.at - 1] {
                _ if c.at == start => false,
                TokenTree::Punct(p) => p.as_char() == '?',
                TokenTree::Ident(i) => {
                    !["in", "as", "if", "else", "match", "move", "mut", "return"].contains(&i.to_string().as_str())
                }
                _ => true,
            };
            after_value && !c.is_word("as") && !c.is_word("in") && matches!(c.peek(0), Some(TokenTree::Ident(_)))
        };
        let of = self.code(Shape::For, move |c| c.is_brace() || is_option(c))?;
        self.depth += 1;
        let options = self.list(Self::is_brace, |c| {
            let name = c.name()?;
            let value = if !c.eat("=") {
                None
            } else if let Some(inside) = c.group(Delimiter::Brace, c.depth) {
                Some(inside.braced(&name)?)
            } else {
                let from = c.at;
                let shape = Shape::Value(name.len());
                Some(Value::Bare(
                    c.code(shape, move |c| c.is_brace() || c.at > from && is_option(c))?,
                ))
            };
            Ok(Attribute { name, value })
        })?;
        self.depth -= 1;
        Ok(Node::For(of, options, self.braces()?))
    }
    fn arm(&mut self) -> Result<Arm> {
        let pattern = self.code(Shape::Arm, |c| c.signs("=>"))?;
        self.expect("=>")?;
        self.depth += 1;
        let body = if self.is_brace() {
            Node::Braces(self.braces()?)
        } else {
            self.node()?
        };
        self.depth -= 1;
        self.eat(",");
        Ok(Arm { pattern, body })
    }
}
