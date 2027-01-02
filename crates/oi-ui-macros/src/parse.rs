//! A cursor over tokens. Newlines end statements, the way they do in most scripting languages.
use proc_macro2::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};
use syn::Type;

pub fn fail(span: Span, message: &str) -> syn::Error {
    syn::Error::new(span, message)
}

/// `|name| <text>..</>`, or with a block around that. `<i32 as From<u8>>::from(1)` isn't one.
pub fn gives_markup(function: TokenStream) -> bool {
    let mut t = Tokens::new(function);
    if !t.eat("|") {
        return false;
    }
    t.until(|t| t.punct("|"));
    t.eat("|");
    let mut inside = t.group('{');
    let t = inside.as_mut().unwrap_or(&mut t);
    let is_type = matches!(t.peek(2), Some(TokenTree::Ident(i)) if i == "as");
    t.punct("<") && matches!(t.peek(1), Some(TokenTree::Ident(_))) && !is_type || t.punct("</")
}

pub struct Tokens {
    all: Vec<TokenTree>,
    at: usize,
    end: Span,
}

impl Tokens {
    pub fn new(t: TokenStream) -> Self {
        Tokens {
            all: t.into_iter().collect(),
            at: 0,
            end: Span::call_site(),
        }
    }
    pub fn of(g: Group) -> Self {
        Tokens {
            end: g.span_close(),
            ..Self::new(g.stream())
        }
    }
    pub fn empty(end: Span) -> Self {
        Tokens {
            all: Vec::new(),
            at: 0,
            end,
        }
    }
    pub fn push(&mut self, t: TokenTree) {
        self.end = t.span();
        self.all.push(t)
    }
    pub fn done(&self) -> bool {
        self.at >= self.all.len()
    }
    pub fn peek(&self, n: usize) -> Option<&TokenTree> {
        self.all.get(self.at + n)
    }
    pub fn next(&mut self) -> Option<TokenTree> {
        let t = self.all.get(self.at).cloned();
        self.at += 1;
        t
    }
    pub fn span(&self) -> Span {
        self.peek(0).map_or(self.end, TokenTree::span)
    }
    pub fn rest(&mut self) -> TokenStream {
        let r = self.all[self.at.min(self.all.len())..].iter().cloned().collect();
        self.at = self.all.len();
        r
    }

    /// Whether the tokens from here spell `p`, one character per token.
    pub fn punct_at(&self, n: usize, p: &str) -> bool {
        p.chars()
            .enumerate()
            .all(|(i, c)| matches!(self.peek(n + i), Some(TokenTree::Punct(q)) if q.as_char() == c))
    }
    pub fn punct(&self, p: &str) -> bool {
        self.punct_at(0, p)
    }
    pub fn eat(&mut self, p: &str) -> bool {
        let yes = self.punct(p);
        if yes {
            self.at += p.len()
        }
        yes
    }
    pub fn expect(&mut self, p: &str) -> syn::Result<()> {
        if self.eat(p) {
            Ok(())
        } else {
            Err(fail(self.span(), &format!("expected `{p}`")))
        }
    }
    pub fn word(&self, w: &str) -> bool {
        matches!(self.peek(0), Some(TokenTree::Ident(i)) if i == w)
    }
    pub fn eat_word(&mut self, w: &str) -> bool {
        let yes = self.word(w);
        if yes {
            self.at += 1
        }
        yes
    }
    pub fn eat_mut(&mut self) -> Option<syn::Token![mut]> {
        let span = self.span();
        self.eat_word("mut").then(|| syn::Token![mut](span))
    }
    /// The word in `untracked mut x := ..`, which isn't one anywhere else.
    pub fn untracked(&mut self) -> Option<Span> {
        let span = self.span();
        let ahead = self.word("untracked") && !self.punct_at(1, ":");
        (ahead && self.eat_word("untracked")).then_some(span)
    }
    pub fn ident(&mut self) -> syn::Result<Ident> {
        match self.peek(0) {
            Some(TokenTree::Ident(i)) => {
                let i = i.clone();
                self.at += 1;
                Ok(i)
            }
            _ => Err(fail(self.span(), "expected a name")),
        }
    }
    pub fn group(&mut self, open: char) -> Option<Tokens> {
        let d = match open {
            '(' => Delimiter::Parenthesis,
            '{' => Delimiter::Brace,
            _ => Delimiter::Bracket,
        };
        match self.peek(0) {
            Some(TokenTree::Group(g)) if g.delimiter() == d => {
                let g = g.clone();
                self.at += 1;
                Some(Tokens::of(g))
            }
            _ => None,
        }
    }
    /// `a::b::c`, stopping before the first prop.
    pub fn path(&mut self) -> TokenStream {
        let mut out = Vec::new();
        for _ in 0..2 {
            if self.punct("::") {
                out.extend(self.next())
            }
        }
        while let Some(TokenTree::Ident(_)) = self.peek(0) {
            out.extend(self.next());
            if !self.punct("::") {
                break;
            }
            out.extend([self.next(), self.next()].into_iter().flatten());
        }
        out.into_iter().collect()
    }
    /// Whether what's just been taken could be a whole expression.
    pub fn after_value(&self) -> bool {
        match self.at.checked_sub(1).and_then(|i| self.all.get(i)) {
            Some(TokenTree::Punct(p)) => p.as_char() == '?',
            Some(TokenTree::Ident(i)) => {
                !["in", "as", "if", "else", "match", "move", "mut", "return"].contains(&i.to_string().as_str())
            }
            Some(_) => true,
            None => false,
        }
    }
    pub fn at_brace(&self) -> bool {
        matches!(self.peek(0), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace)
    }
    pub fn until(&mut self, stop: impl Fn(&Self) -> bool) -> TokenStream {
        let mut out = Vec::new();
        while !self.done() && !stop(self) {
            out.extend(self.next())
        }
        out.into_iter().collect()
    }
    /// A type in a parameter list, whose generics may contain commas.
    pub fn until_type_end(&mut self) -> TokenStream {
        let (mut depth, mut out) = (0, Vec::new());
        while !self.done() && !(depth == 0 && (self.punct(",") || self.punct("="))) {
            if self.punct("->") {
                out.extend(self.next())
            } else if self.punct("<") {
                depth += 1
            } else if self.punct(">") {
                depth -= 1
            }
            out.extend(self.next());
        }
        out.into_iter().collect()
    }
    /// Whether the name is used anywhere. A field or a method that's called the same is something else.
    pub fn mentions(&self, name: &str) -> bool {
        /// Whether a text has the name between braces, as in `{name}`, `{name.len()}`, `{first + name}` or `{name:?}`.
        fn in_braces(text: &str, name: &str) -> bool {
            let is_part = |c: char| c.is_alphanumeric() || c == '_';
            text.split('{').skip(1).any(|t| {
                let t = t.split('}').next().unwrap_or(t);
                t.match_indices(name).any(|(at, _)| {
                    let (before, after) = (&t[..at], &t[at + name.len()..]);
                    // In `{x:.digits$}` it's a name after all.
                    let is_field = before.ends_with('.') && !after.starts_with('$');
                    !is_field && !before.ends_with(is_part) && !after.starts_with(is_part)
                })
            })
        }
        fn any(all: &[TokenTree], name: &str) -> bool {
            let is = |at: Option<usize>, c: char| matches!(at.and_then(|n| all.get(n)), Some(TokenTree::Punct(p)) if p.as_char() == c);
            all.iter().enumerate().any(|(n, t)| match t {
                TokenTree::Ident(i) => {
                    let (one, two) = (n.checked_sub(1), n.checked_sub(2));
                    let of_something = is(one, '.') && !is(two, '.') || is(one, ':') && is(two, ':');
                    // As in `Todo { title: .. }`.
                    let is_field = is(Some(n + 1), ':') && !is(Some(n + 2), ':');
                    i == name && !of_something && !is_field
                }
                TokenTree::Group(g) => any(&g.stream().into_iter().collect::<Vec<_>>(), name),
                TokenTree::Literal(l) => in_braces(&l.to_string(), name),
                _ => false,
            })
        }
        any(&self.all, name)
    }

    pub fn first_on_line(&self) -> bool {
        self.at == 0
            || self.at >= self.all.len()
            || self.all[self.at].span().start().line > self.all[self.at - 1].span().end().line
    }
    /// How many words come ahead of the name in `enum Name` or `pub struct Name`, at the start of a line.
    pub fn at_type(&self) -> Option<usize> {
        let is = |n: usize, w: &str| matches!(self.peek(n), Some(TokenTree::Ident(i)) if i == w);
        let mut n = is(0, "pub") as usize;
        if n == 1 && matches!(self.peek(1), Some(TokenTree::Group(_))) {
            n = 2
        }
        (self.first_on_line() && (is(n, "enum") || is(n, "struct"))).then_some(n + 1)
    }
    /// `Name =`, `Name(..) =` or `name(..) [-> Type] =` at the start of a line, or a type of the app's own.
    pub fn at_definition(&self) -> bool {
        if self.at_type().is_some() {
            return true;
        }
        let Some(TokenTree::Ident(name)) = self.peek(0) else {
            return false;
        };
        if !self.first_on_line() {
            return false;
        }
        let args = matches!(self.peek(1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis);
        let n = if args { 2 } else { 1 };
        let assigns = self.punct_at(n, "=") && !self.punct_at(n, "==") && !self.punct_at(n, "=>");
        if name.to_string().starts_with(char::is_uppercase) {
            assigns
        } else {
            args && (assigns || self.punct_at(n, "->"))
        }
    }
    /// `name :=`, `name: Type :=` or `(a, b) :=`, where any name may have a `mut` ahead of it, and that an `untracked`.
    pub fn declares(&self) -> bool {
        let is = |n: usize, w: &str| matches!(self.peek(n), Some(TokenTree::Ident(i)) if i == w);
        let n = (is(0, "untracked") && !self.punct_at(1, ":")) as usize;
        let n = n + is(n, "mut") as usize;
        match self.peek(n) {
            Some(TokenTree::Ident(_)) if self.punct_at(n + 1, ":") && !self.punct_at(n + 1, "::") => true,
            Some(TokenTree::Group(g)) => g.delimiter() == Delimiter::Parenthesis && self.punct_at(n + 1, ":="),
            _ => false,
        }
    }
    /// The declaration that comes next, without taking it, and whether it calls a hook or is markup.
    pub fn declaration(&mut self) -> Option<(Tokens, bool)> {
        if !self.declares() {
            return None;
        }
        let start = self.at;
        let mut all = Tokens::new(self.until(|t| t.punct(":=")));
        self.expect(":=").ok();
        let markup = self.punct("<");
        all.all.extend(self.expression());
        self.at = start;
        fn calls_hook(s: TokenStream) -> bool {
            let mut named = false;
            s.into_iter().any(|t| {
                let after = core::mem::replace(&mut named, matches!(&t, TokenTree::Ident(i) if crate::rewrite::is_hook(&i.to_string())));
                matches!(t, TokenTree::Group(g) if after && g.delimiter() == Delimiter::Parenthesis || calls_hook(g.stream()))
            })
        }
        let hook = calls_hook(all.all.iter().cloned().collect());
        Some((all, markup || hook))
    }
    /// Takes one expression: up to a line break that neither side continues across.
    pub fn expression(&mut self) -> TokenStream {
        let mut out: Vec<TokenTree> = Vec::new();
        while let Some(next) = self.peek(0) {
            if let Some(last) = out.last()
                && self.first_on_line()
            {
                let open = matches!(last, TokenTree::Punct(p) if !matches!(p.as_char(), '?' | '>'))
                    || matches!(last, TokenTree::Ident(i) if i == "else" || i == "in" || i == "as");
                let carries = match next {
                    TokenTree::Punct(p) => !matches!(p.as_char(), '<' | '#' | '!'),
                    TokenTree::Ident(i) => i == "else" || i == "as",
                    _ => false,
                };
                if !open && !carries {
                    break;
                }
            }
            out.extend(self.next());
        }
        out.into_iter().collect()
    }
    /// The type of a prop that only has a default.
    pub fn literal_type(&self) -> Option<Type> {
        let t = self.peek(if self.punct("-") { 1 } else { 0 })?.to_string();
        let name = if t == "true" || t == "false" {
            "bool"
        } else if t.starts_with('"') {
            "::oi_ui::Str"
        } else if t.starts_with(|c: char| c.is_ascii_digit()) {
            if t.contains('.') { "f32" } else { "i32" }
        } else {
            return None;
        };
        syn::parse_str(name).ok()
    }
}
