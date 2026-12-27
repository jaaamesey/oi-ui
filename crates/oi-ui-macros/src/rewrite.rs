//! Turns plain reads and writes of signals into tracked ones.
use crate::parse::{Tokens, fail};
use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use syn::{
    Expr, ExprLit, Lit, LitStr, Member, Pat, Type, parse_quote, parse_quote_spanned,
    spanned::Spanned,
    visit_mut::{self, VisitMut},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Signal,
    Callback,
    Ui,
    Space,
    /** A row's item, by reference. */
    Item,
}
impl Kind {
    pub fn of(ty: &Type) -> Self {
        let Type::Path(p) = ty else { return Kind::Signal };
        match p.path.segments.last().map(|s| s.ident.to_string()).as_deref() {
            Some("On") => Kind::Callback,
            Some("Ui") => Kind::Ui,
            _ => Kind::Signal,
        }
    }
}

/// A name in scope.
#[derive(Clone, Copy)]
struct Known {
    kind: Kind,
    /** How many loops it's in. */
    depth: usize,
    /** Whether it was declared `mut`. */
    written: bool,
}

/// What a definition says about what it writes to.
#[derive(Default)]
struct Writes {
    /** Whether there's a `mut` anywhere in it. If there isn't, it's from before there was one, and may write to anything. */
    marked: bool,
    /** What's written to without one. */
    broken: Vec<syn::Error>,
}

/// Names in scope that stand for something reactive.
#[derive(Clone, Default)]
pub struct Scope {
    names: HashMap<String, Known>,
    /** How many loops this is in. */
    depth: usize,
    /** What goes ahead of each of them: the lists of loops inside that don't depend on the row. */
    ahead: Rc<RefCell<Vec<Vec<TokenStream>>>>,
    writes: Rc<RefCell<Writes>>,
}
impl Scope {
    pub fn add(&mut self, name: &Ident, kind: Kind) {
        self.add_among(name, kind, &[])
    }
    /// One that may be written to.
    pub fn add_written(&mut self, name: &Ident, kind: Kind) {
        self.add_among(name, kind, core::slice::from_ref(name))
    }
    /// One that may be written to if it's one of `written`.
    pub fn add_among(&mut self, name: &Ident, kind: Kind, written: &[Ident]) {
        let known = Known {
            kind,
            depth: self.depth,
            written: written.contains(name),
        };
        self.names.insert(name.to_string(), known);
    }
    /// Notes that there's a `mut`, so whatever's written to needs one.
    pub fn marks(&self) {
        self.writes.borrow_mut().marked = true
    }
    /// What's wrong with what's written to, once all of the definition has been gone through.
    pub fn broken(&self) -> TokenStream {
        let writes = self.writes.borrow();
        let broken = writes.broken.iter().filter(|_| writes.marked);
        broken.map(syn::Error::to_compile_error).collect()
    }
    fn breaks(&self, e: syn::Error) {
        self.writes.borrow_mut().broken.push(e)
    }
    pub fn forget(&mut self, names: &[Ident]) {
        for n in names {
            self.names.remove(&n.to_string());
        }
    }
    pub fn get(&self, name: &Ident) -> Option<Kind> {
        self.names.get(&name.to_string()).map(|n| n.kind)
    }

    /// The scope inside a loop.
    pub fn row(&self, item: &Ident, written: &[Ident]) -> Self {
        let mut s = self.clone();
        s.depth += 1;
        s.ahead.borrow_mut().push(Vec::new());
        s.add_among(item, Kind::Signal, written);
        s
    }
    /// What has to go ahead of the loop whose rows this is the scope of.
    pub fn leave(&self) -> Vec<TokenStream> {
        self.ahead.borrow_mut().pop().unwrap()
    }
    /// Moves a list out of as many loops as don't matter to it, and returns the name it has there. `None` if it's fine where it is.
    pub fn hoist(&self, uses: &Tokens, made: &TokenStream) -> Option<Ident> {
        let needs = self
            .names
            .iter()
            .filter(|(n, _)| uses.mentions(n))
            .map(|(_, known)| known.depth)
            .max()
            .unwrap_or(0);
        if needs >= self.depth {
            return None;
        }
        let mut ahead = self.ahead.borrow_mut();
        let name = quote::format_ident!("__list_{needs}_{}", ahead[needs].len());
        ahead[needs].push(quote!(let #name = #made;));
        Some(name)
    }
}

struct Rewriter {
    scope: Scope,
    /** Inside an `async` block. */
    waits: bool,
    reads: bool,
    calls: bool,
    error: Option<syn::Error>,
}

/// The names a pattern introduces.
pub fn bindings(pat: &Pat) -> Vec<Ident> {
    struct Find(Vec<Ident>);
    impl VisitMut for Find {
        fn visit_pat_ident_mut(&mut self, p: &mut syn::PatIdent) {
            // A bare capitalized name is a constant or variant, not a binding.
            if !p.ident.to_string().starts_with(char::is_uppercase) {
                self.0.push(p.ident.clone())
            }
            visit_mut::visit_pat_ident_mut(self, p)
        }
    }
    let mut f = Find(Vec::new());
    f.visit_pat_mut(&mut pat.clone());
    f.0
}

/// Takes the `mut`s out of a pattern, and says which names had one.
pub fn written(pat: &mut Pat, scope: &Scope) -> Vec<Ident> {
    struct Find(Vec<Ident>);
    impl VisitMut for Find {
        fn visit_pat_ident_mut(&mut self, p: &mut syn::PatIdent) {
            if p.by_ref.is_none() && p.mutability.take().is_some() {
                self.0.push(p.ident.clone())
            }
            visit_mut::visit_pat_ident_mut(self, p)
        }
    }
    let mut f = Find(Vec::new());
    f.visit_pat_mut(pat);
    if !f.0.is_empty() {
        scope.marks()
    }
    f.0
}

/// What's taken out of a list is a copy: `names[i]`.
pub fn item(e: Expr) -> Expr {
    if matches!(&e, Expr::Index(i) if !matches!(*i.index, Expr::Range(_))) {
        parse_quote_spanned!(e.span()=> ::core::clone::Clone::clone(&#e))
    } else {
        e
    }
}

fn name(e: &Expr) -> Option<&Ident> {
    if let Expr::Path(p) = e {
        p.path.get_ident()
    } else {
        None
    }
}

/// The `x` in `x.a.b`.
fn root(e: &Expr) -> Option<&Ident> {
    match e {
        Expr::Field(f) => root(&f.base),
        Expr::Paren(p) => root(&p.expr),
        _ => name(e),
    }
}

/// Methods that write to what they're called on: a signal's own, and those of a `List`. Macros can't tell what has them.
const WRITES: [&str; 8] = [
    "update", "push", "insert", "extend", "splice", "remove", "retain", "each",
];

impl Rewriter {
    fn new(scope: &Scope) -> Self {
        Rewriter {
            scope: scope.clone(),
            waits: false,
            reads: false,
            calls: false,
            error: None,
        }
    }

    /// The signal behind `x` or `x.a.b`, if `x` is one.
    fn place(&self, e: &Expr) -> Option<TokenStream> {
        let mut path = Vec::new();
        let mut at = e;
        loop {
            match at {
                Expr::Field(f) => {
                    path.push(&f.member);
                    at = &f.base
                }
                Expr::Paren(p) => at = &p.expr,
                _ => break,
            }
        }
        let root = name(at)?;
        if self.scope.get(root)? != Kind::Signal {
            return None;
        }
        if path.is_empty() {
            return Some(quote!(#root));
        }
        path.reverse();
        let key = path
            .iter()
            .map(|m| match m {
                Member::Named(i) => i.to_string(),
                Member::Unnamed(i) => i.index.to_string(),
            })
            .collect::<Vec<_>>()
            .join(".");
        let span = e.span();
        Some(quote_spanned!(span=> #root.at(#key, |v| &v #(.#path)*, |v| &mut v #(.#path)*)))
    }
    /// Notes that `x` or `x.a.b` is written to, which takes a `mut` where `x` is declared.
    fn writes(&self, e: &Expr) {
        if let Some(n) = root(e)
            && let Some(known) = self.scope.names.get(&n.to_string())
            && known.kind == Kind::Signal
            && !known.written
        {
            self.scope.breaks(fail(
                e.span(),
                &format!("`{n}` is written to here, so it has to be declared as `mut {n}`"),
            ))
        }
    }
    /// `x` or `x.a.b`, if `x` is a row's item.
    fn part(&self, e: &Expr) -> Option<TokenStream> {
        match e {
            Expr::Field(f) => {
                let (base, m) = (self.part(&f.base)?, &f.member);
                Some(quote_spanned!(e.span()=> #base.#m))
            }
            Expr::Paren(p) => self.part(&p.expr),
            _ => name(e)
                .filter(|n| self.scope.get(n) == Some(Kind::Item))
                .map(|n| quote!((*#n))),
        }
    }
    fn shadowed(&mut self, names: Vec<Ident>, f: impl FnOnce(&mut Self)) {
        let saved = self.scope.clone();
        self.scope.forget(&names);
        f(self);
        self.scope = saved;
    }
}

impl VisitMut for Rewriter {
    fn visit_expr_mut(&mut self, e: &mut Expr) {
        if let Some(s) = self.place(e) {
            self.reads = true;
            let span = e.span();
            *e = parse_quote_spanned!(span=> #s.get());
            return;
        }
        if let Some(p) = self.part(e) {
            *e = parse_quote!(::core::clone::Clone::clone(&#p));
            return;
        }
        // What comes out whole stays a whole number, for counting with.
        if let Expr::Binary(b) = &*e
            && let (
                Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Int(x), ..
                }),
                Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Int(y), ..
                }),
            ) = (&*b.left, &*b.right)
            && let (Ok(x), Ok(y)) = (x.base10_parse::<u64>(), y.base10_parse::<u64>())
            && x.checked_rem(y).is_some_and(|r| r != 0)
            && let Some(f) = fraction(e)
        {
            *e = f;
            return;
        }
        match e {
            Expr::Field(f) if name(&f.base).is_some_and(|n| self.scope.get(n) == Some(Kind::Space)) => {
                self.reads = true;
                let (base, member) = (&f.base, &f.member);
                *e = parse_quote!(#base.#member());
            }
            Expr::Assign(a) => {
                self.writes(&a.left);
                strings(&mut a.right);
                let typed = is_typed(&a.right);
                self.visit_expr_mut(&mut a.right);
                let right = item((*a.right).clone());
                let right = if typed {
                    quote!(::core::convert::Into::into(#right))
                } else {
                    quote!(#right)
                };
                match self.place(&a.left) {
                    Some(s) => *e = parse_quote_spanned!(a.left.span()=> { let __v = #right; #s.set(__v) }),
                    None => self.visit_expr_mut(&mut a.left),
                }
            }
            Expr::Binary(b) if is_assign(&b.op) => {
                self.writes(&b.left);
                self.visit_expr_mut(&mut b.right);
                let (op, right) = (&b.op, &b.right);
                match self.place(&b.left) {
                    Some(s) => {
                        *e = parse_quote_spanned!(b.left.span()=> { let __r = #right; #s.update(|__v| *__v #op __r) })
                    }
                    None => self.visit_expr_mut(&mut b.left),
                }
            }
            Expr::MethodCall(m) => {
                self.calls = true;
                if WRITES.contains(&m.method.to_string().as_str()) {
                    self.writes(&m.receiver)
                }
                // Lists take out the item itself, not whatever equals it.
                let whole = m.method == "remove"
                    && self.place(&m.receiver).is_some()
                    && m.args.len() == 1
                    && name(&m.args[0]).is_some_and(|n| self.scope.get(n) == Some(Kind::Signal));
                if !whole {
                    m.args.iter_mut().for_each(|a| {
                        filled(a);
                        self.visit_expr_mut(a)
                    })
                }
                match self.place(&m.receiver) {
                    Some(s) => {
                        self.reads = true;
                        let direct = m.method == "peek" || m.method == "update";
                        *m.receiver = if direct {
                            parse_quote!(#s)
                        } else {
                            parse_quote_spanned!(m.receiver.span()=> { #[allow(unused_imports)] use ::oi_ui::reactive::Look as _; #s.look() })
                        };
                    }
                    None => match self.part(&m.receiver) {
                        Some(p) => *m.receiver = parse_quote!(#p),
                        None => self.visit_expr_mut(&mut m.receiver),
                    },
                }
            }
            // About the signal, not what it is now.
            Expr::Call(c)
                if c.args.len() == 1
                    && name(&c.func).is_some_and(|n| n == "loading" && self.scope.get(n).is_none())
                    && self.place(&c.args[0]).is_some() =>
            {
                self.reads = true;
                let of = self.place(&c.args[0]).unwrap();
                *e = parse_quote_spanned!(c.span()=> ::oi_ui::task::loading(#of));
            }
            Expr::Call(c) => {
                self.calls = true;
                c.args.iter_mut().for_each(|a| {
                    filled(a);
                    self.visit_expr_mut(a)
                });
                match name(&c.func).filter(|n| self.scope.get(n) == Some(Kind::Callback)) {
                    Some(f) => {
                        let args = &c.args;
                        *e = if args.is_empty() {
                            parse_quote!(#f.call())
                        } else {
                            parse_quote!(#f.call_with(#args))
                        };
                    }
                    None => self.visit_expr_mut(&mut c.func),
                }
            }
            Expr::Closure(c) => {
                // Handles are Copy, so capturing by value is always right.
                c.capture = Some(Default::default());
                let names = c.inputs.iter().flat_map(bindings).collect();
                let calls = self.calls;
                self.shadowed(names, |s| s.visit_expr_mut(&mut c.body));
                self.calls = calls;
            }
            Expr::If(i) => {
                let names = lets(&i.cond);
                self.visit_expr_mut(&mut i.cond);
                self.shadowed(names, |s| s.visit_block_mut(&mut i.then_branch));
                if let Some((_, other)) = &mut i.else_branch {
                    self.visit_expr_mut(other)
                }
            }
            Expr::ForLoop(l) => {
                self.visit_expr_mut(&mut l.expr);
                self.shadowed(bindings(&l.pat), |s| s.visit_block_mut(&mut l.body));
            }
            Expr::Struct(s) => {
                for f in &mut s.fields {
                    f.colon_token = Some(Default::default());
                    strings(&mut f.expr)
                }
                visit_mut::visit_expr_struct_mut(self, s)
            }
            Expr::Async(a) => {
                a.capture = Some(Default::default());
                let outer = core::mem::replace(&mut self.waits, true);
                self.visit_block_mut(&mut a.block);
                self.waits = outer;
            }
            Expr::Await(a) if !self.waits => {
                self.error = Some(fail(a.span(), "give it a name first: `value := await ..`"))
            }
            _ => visit_mut::visit_expr_mut(self, e),
        }
    }
    /// Both `format!(..)` as a value and `println!(..);` on its own.
    fn visit_macro_mut(&mut self, m: &mut syn::Macro) {
        self.calls = true;
        let inside = m.parse_body_with(syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated);
        if let Ok(mut args) = inside {
            args.iter_mut().for_each(|a| self.visit_expr_mut(a));
            m.tokens = args.into_token_stream();
        }
    }
    fn visit_arm_mut(&mut self, a: &mut syn::Arm) {
        self.shadowed(bindings(&a.pat), |s| visit_mut::visit_arm_mut(s, a))
    }
    fn visit_block_mut(&mut self, b: &mut syn::Block) {
        self.shadowed(Vec::new(), |s| {
            for stmt in &mut b.stmts {
                s.visit_stmt_mut(stmt);
                if let syn::Stmt::Local(l) = stmt {
                    s.scope.forget(&bindings(&l.pat))
                }
            }
        })
    }
}

fn lets(cond: &Expr) -> Vec<Ident> {
    match cond {
        Expr::Let(l) => bindings(&l.pat),
        Expr::Binary(b) => {
            let mut v = lets(&b.left);
            v.extend(lets(&b.right));
            v
        }
        _ => Vec::new(),
    }
}
fn is_assign(op: &syn::BinOp) -> bool {
    use syn::BinOp::*;
    matches!(
        op,
        AddAssign(_)
            | SubAssign(_)
            | MulAssign(_)
            | DivAssign(_)
            | RemAssign(_)
            | BitXorAssign(_)
            | BitAndAssign(_)
            | BitOrAssign(_)
            | ShlAssign(_)
            | ShrAssign(_)
    )
}

/// String literals in value position become `Str`, with `{}` filled in.
fn strings(e: &mut Expr) {
    match e {
        Expr::Lit(ExprLit { lit: Lit::Str(s), .. }) => {
            if let Ok(t) = interpolate(&[Part::Text(s.clone())]) {
                *e = t
            }
        }
        Expr::If(i) => {
            if let Some(syn::Stmt::Expr(e, None)) = i.then_branch.stmts.last_mut() {
                strings(e)
            }
            if let Some((_, e)) = &mut i.else_branch {
                strings(e)
            }
        }
        Expr::Block(b) => {
            if let Some(syn::Stmt::Expr(e, None)) = b.block.stmts.last_mut() {
                strings(e)
            }
        }
        Expr::Match(m) => m.arms.iter_mut().for_each(|a| strings(&mut a.body)),
        Expr::Paren(p) => strings(&mut p.expr),
        Expr::Array(a) => a.elems.iter_mut().for_each(strings),
        Expr::Tuple(t) => t.elems.iter_mut().for_each(strings),
        _ => {}
    }
}

/// Whether something has a type of its own, so it can be turned into the one that's wanted: a constant, a
/// variable, or what a plain function returns. Not `None` or `Vec::new()`, which wait to be told.
fn is_typed(e: &Expr) -> bool {
    let path = match e {
        Expr::Path(p) => p,
        Expr::Call(c) => match &*c.func {
            Expr::Path(p) => p,
            _ => return false,
        },
        _ => return false,
    };
    let names: Vec<_> = path.path.segments.iter().map(|s| s.ident.to_string()).collect();
    let constant = names
        .last()
        .is_some_and(|n| n.len() > 1 && !n.contains(char::is_lowercase));
    constant && matches!(e, Expr::Path(_)) || names.iter().all(|n| n.starts_with(char::is_lowercase))
}

/// Among a call's arguments, only text with `{values}` in it. The rest may be wanted as it is, like the
/// brace in `text.find("{")`, or anything in a raw string.
fn filled(e: &mut Expr) {
    match e {
        Expr::Lit(ExprLit { lit: Lit::Str(s), .. }) => {
            let raw = s.token().to_string().starts_with('r');
            if !raw
                && interpolate(&[Part::Text(s.clone())])
                    .is_ok_and(|e| matches!(e, Expr::Call(c) if matches!(c.args[0], Expr::Macro(_))))
            {
                strings(e)
            }
        }
        Expr::Reference(r) => filled(&mut r.expr),
        _ => {}
    }
}

/// Bare words at the ends of an `if` or `match`, and in tuples: `look={if on { soft } else { plain }}`, `cols={(fill, fit)}`.
pub fn words(e: &mut Expr, scope: &Scope, word: &dyn Fn(&Ident) -> Expr) {
    let last = |b: &mut syn::Block, scope: &Scope| {
        if let [syn::Stmt::Expr(e, None)] = &mut b.stmts[..] {
            ends(e, scope, word)
        }
    };
    fn ends(e: &mut Expr, scope: &Scope, word: &dyn Fn(&Ident) -> Expr) {
        match name(e) {
            Some(n) => {
                if scope.get(n).is_none() && n.to_string().starts_with(char::is_lowercase) {
                    *e = word(n)
                }
            }
            None => words(e, scope, word),
        }
    }
    let without = |names: Vec<Ident>| {
        let mut s = scope.clone();
        names.iter().for_each(|n| s.add(n, Kind::Signal));
        s
    };
    match e {
        Expr::If(i) => {
            last(&mut i.then_branch, &without(lets(&i.cond)));
            match i.else_branch.as_mut().map(|e| &mut *e.1) {
                Some(Expr::Block(b)) => last(&mut b.block, scope),
                Some(e) => words(e, scope, word),
                None => {}
            }
        }
        Expr::Match(m) => m
            .arms
            .iter_mut()
            .for_each(|a| ends(&mut a.body, &without(bindings(&a.pat)), word)),
        Expr::Tuple(t) => t.elems.iter_mut().for_each(|e| ends(e, scope, word)),
        _ => {}
    }
}

/// `#rrggbb` or `#rrggbbaa` as a number.
pub fn hex(s: &LitStr) -> Option<u32> {
    let s = s.value();
    let d = s.strip_prefix('#').filter(|d| matches!(d.len(), 6 | 8))?;
    u32::from_str_radix(d, 16)
        .ok()
        .map(|v| if d.len() == 6 { v << 8 | 255 } else { v })
}
/// Makes colours of all strings that look like one: `linear(90, ["#ff0000", "#0000ff"])`.
pub fn hexes(e: &mut Expr) {
    struct Hexes;
    impl VisitMut for Hexes {
        fn visit_expr_mut(&mut self, e: &mut Expr) {
            if let Expr::Lit(ExprLit { lit: Lit::Str(s), .. }) = e
                && let Some(v) = hex(s)
            {
                *e = parse_quote_spanned!(s.span()=> ::oi_ui::Color::hex(#v))
            }
            visit_mut::visit_expr_mut(self, e);
        }
    }
    Hexes.visit_expr_mut(e);
}

pub enum Part {
    Text(LitStr),
    Expr(Expr),
}

/// Joins text and `{expressions}` into one `Str` expression, before signals are rewritten.
pub fn interpolate(parts: &[Part]) -> syn::Result<Expr> {
    let (mut format, mut args) = (String::new(), Vec::new());
    let mut span = None;
    for p in parts {
        match p {
            Part::Expr(e) => {
                let mut e = e.clone();
                strings(&mut e);
                format.push_str("{}");
                args.push(e)
            }
            Part::Text(lit) => {
                span.get_or_insert(lit.span());
                let text = lit.value();
                let mut chars = text.chars().peekable();
                while let Some(c) = chars.next() {
                    match c {
                        '{' if chars.next_if_eq(&'{').is_some() => format.push_str("{{"),
                        '}' => {
                            chars.next_if_eq(&'}');
                            format.push_str("}}")
                        }
                        '{' => {
                            let (mut depth, mut code) = (1, String::new());
                            for c in chars.by_ref() {
                                depth += match c {
                                    '{' => 1,
                                    '}' => -1,
                                    _ => 0,
                                };
                                if depth == 0 {
                                    break;
                                }
                                code.push(c);
                            }
                            if depth != 0 {
                                return Err(fail(
                                    lit.span(),
                                    "this `{` is never closed; write `{{` for a plain brace",
                                ));
                            }
                            // `{size:.1}` says how to write it, as in `format!`.
                            let how = code.rfind(':').filter(|i| {
                                !code[..*i].ends_with(':')
                                    && code.len() > i + 1
                                    && code[i + 1..]
                                        .chars()
                                        .all(|c| c.is_ascii_digit() || ".<>^+#?xX".contains(c))
                            });
                            let (code, how) = how.map_or((&*code, ""), |i| code.split_at(i));
                            format.push_str(&format!("{{{how}}}"));
                            args.push(LitStr::new(code, lit.span()).parse()?);
                        }
                        c => format.push(c),
                    }
                }
            }
        }
    }
    let span = span.unwrap_or_else(proc_macro2::Span::call_site);
    if args.is_empty() {
        let text = LitStr::new(&format.replace("{{", "{").replace("}}", "}"), span);
        return Ok(parse_quote_spanned!(span=> ::oi_ui::Str::from(#text)));
    }
    let format = LitStr::new(&format, span);
    Ok(parse_quote_spanned!(span=> ::oi_ui::Str::from(::core::format_args!(#format, #(#args),*))))
}

/// Whether calling this makes something that lasts, and takes signals rather than their values. Macros can't
/// look a function up, so other people's say so in their names.
pub fn is_hook(name: &str) -> bool {
    matches!(name, "ease" | "ease_from" | "storage" | "ctx") || name.starts_with("use_")
}

/// The call to a hook, if that's what `e` is.
fn hook(e: &Expr, scope: &Scope) -> Option<TokenStream> {
    let Expr::Call(c) = e else { return None };
    let Expr::Path(p) = &*c.func else { return None };
    let last = &p.path.segments.last()?.ident;
    // Ours have plain names, so an app's own `ease(t)` is told apart by what it takes.
    let ours = p.path.get_ident().is_some_and(|n| scope.get(n).is_none())
        && match &*last.to_string() {
            "ease" | "storage" => c.args.len() == 2,
            "ease_from" => c.args.len() == 3,
            "ctx" => {
                c.args.len() == 1
                    && matches!(&c.args[0], Expr::Path(p) if p.path.segments.last().is_some_and(|s| s.ident.to_string().starts_with(char::is_uppercase)))
            }
            _ => false,
        };
    if !ours && !last.to_string().starts_with("use_") {
        return None;
    }
    if last == "ctx" {
        let ty = &c.args;
        return Some(quote_spanned!(last.span()=> ::oi_ui::reactive::ctx::<#ty>()));
    }
    // How to move is the last thing they take. What's ahead of that may be fixed, but still has to be a signal.
    let values = if last.to_string().starts_with("ease") {
        c.args.len() - 1
    } else {
        0
    };
    let (f, args) = (
        &c.func,
        c.args
            .iter()
            .enumerate()
            .map(|(i, a)| pass(a.clone(), scope, i < values)),
    );
    Some(quote_spanned!(f.span()=> #f(#(#args),*)))
}

/// Takes the hooks out of an expression, which may run many times, to be called once ahead of it.
struct Hoist {
    scope: Scope,
    /** Names that only exist inside the expression. */
    inner: Vec<Ident>,
    /** Inside a closure or `async`. */
    later: bool,
    hooks: TokenStream,
    error: Option<syn::Error>,
}
impl Hoist {
    fn within(&mut self, names: Vec<Ident>, f: impl FnOnce(&mut Self)) {
        let had = self.inner.len();
        self.inner.extend(names);
        f(self);
        self.inner.truncate(had);
    }
    fn later(&mut self, f: impl FnOnce(&mut Self)) {
        let outer = core::mem::replace(&mut self.later, true);
        f(self);
        self.later = outer;
    }
}
impl VisitMut for Hoist {
    fn visit_expr_mut(&mut self, e: &mut Expr) {
        // `on.ease(0, 60, 300)` is short for `ease(on, 300).between(0, 60)`.
        if let Expr::MethodCall(m) = e
            && m.method == "ease"
            && m.args.len() == 3
        {
            let on = if let Expr::Paren(p) = &*m.receiver {
                &p.expr
            } else {
                &m.receiver
            };
            let (name, from, to, motion) = (&m.method, &m.args[0], &m.args[1], &m.args[2]);
            *e = parse_quote_spanned!(name.span()=> #name(#on, #motion).between(#from, #to))
        }
        if let Some(call) = hook(e, &self.scope) {
            let args = crate::parse::Tokens::new(e.to_token_stream());
            if let Some(n) = self.inner.iter().find(|n| args.mentions(&n.to_string())) {
                self.error = Some(fail(
                    e.span(),
                    &format!(
                        "hooks are called once, before the rest of the expression, so this one can't use `{n}`; put it in a component that takes `{n}`"
                    ),
                ))
            } else if self.later {
                self.error = Some(fail(
                    e.span(),
                    "hooks can't be called in here, because it runs later; give it a name first: `x := ..`",
                ))
            }
            thread_local!(static MADE: core::cell::Cell<usize> = const { core::cell::Cell::new(0) });
            let n = MADE.with(|m| m.replace(m.get() + 1));
            let name = Ident::new(&format!("__hook{n}"), e.span());
            self.hooks.extend(quote!(let #name = #call;));
            self.scope.add(&name, Kind::Signal);
            *e = parse_quote!(#name);
            return;
        }
        match e {
            Expr::Closure(c) => {
                let names = c.inputs.iter().flat_map(bindings).collect();
                self.within(names, |s| s.later(|s| s.visit_expr_mut(&mut c.body)))
            }
            Expr::Async(a) => self.later(|s| s.visit_block_mut(&mut a.block)),
            Expr::If(i) => {
                self.visit_expr_mut(&mut i.cond);
                self.within(lets(&i.cond), |s| s.visit_block_mut(&mut i.then_branch));
                if let Some((_, other)) = &mut i.else_branch {
                    self.visit_expr_mut(other)
                }
            }
            Expr::ForLoop(l) => {
                self.visit_expr_mut(&mut l.expr);
                self.within(bindings(&l.pat), |s| s.visit_block_mut(&mut l.body));
            }
            Expr::Macro(m) => {
                if let Ok(mut args) = m
                    .mac
                    .parse_body_with(syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated)
                {
                    args.iter_mut().for_each(|a| self.visit_expr_mut(a));
                    m.mac.tokens = args.into_token_stream();
                }
            }
            _ => {
                match e {
                    Expr::Call(c) => c.args.iter_mut().for_each(filled),
                    Expr::MethodCall(m) => m.args.iter_mut().for_each(filled),
                    Expr::Struct(s) => s.fields.iter_mut().for_each(|f| {
                        f.colon_token = Some(Default::default());
                        strings(&mut f.expr)
                    }),
                    _ => {}
                }
                visit_mut::visit_expr_mut(self, e)
            }
        }
    }
    fn visit_arm_mut(&mut self, a: &mut syn::Arm) {
        self.within(bindings(&a.pat), |s| visit_mut::visit_arm_mut(s, a))
    }
    fn visit_block_mut(&mut self, b: &mut syn::Block) {
        self.within(Vec::new(), |s| {
            for stmt in &mut b.stmts {
                s.visit_stmt_mut(stmt);
                if let syn::Stmt::Local(l) = stmt {
                    s.inner.extend(bindings(&l.pat))
                }
            }
        })
    }
}

pub struct Uses {
    pub reads: bool,
    pub calls: bool,
    /** Hooks it needs, to go ahead of whatever holds it. */
    pub hooks: TokenStream,
}
impl Uses {
    /// Puts the hooks ahead of `v`.
    pub fn before(&self, v: TokenStream) -> TokenStream {
        let h = &self.hooks;
        if h.is_empty() { v } else { quote!({ #h #v }) }
    }
}

pub fn expression(mut e: Expr, scope: &Scope) -> (Expr, Uses) {
    strings(&mut e);
    let mut h = Hoist {
        scope: scope.clone(),
        inner: Vec::new(),
        later: false,
        hooks: TokenStream::new(),
        error: None,
    };
    h.visit_expr_mut(&mut e);
    let mut r = Rewriter::new(&h.scope);
    r.visit_expr_mut(&mut e);
    if let Some(err) = h.error.or(r.error) {
        e = Expr::Verbatim(err.to_compile_error())
    }
    (
        e,
        Uses {
            reads: r.reads,
            calls: r.calls,
            hooks: h.hooks,
        },
    )
}

/// `1 / 3` is a third. Rust would make it 0, which nobody writing that means.
pub fn fraction(e: &Expr) -> Option<Expr> {
    let Expr::Binary(syn::ExprBinary {
        left,
        op: syn::BinOp::Div(_),
        right,
        ..
    }) = e
    else {
        return None;
    };
    let number = |e: &Expr| match e {
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Int(i), ..
        }) if i.suffix().is_empty() => i.base10_parse::<f64>().ok(),
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Float(f),
            ..
        }) if f.suffix().is_empty() => f.base10_parse::<f64>().ok(),
        _ => None,
    };
    let (a, b) = (number(left)?, number(right).filter(|b| *b != 0.0)?);
    // As whatever kind of number is needed there.
    let [a, b] = [a, b].map(proc_macro2::Literal::f64_unsuffixed);
    Some(parse_quote_spanned!(e.span()=> #a / #b))
}

/// An expression with nowhere ahead of it for hooks to go.
pub fn alone(e: Expr, scope: &Scope) -> Expr {
    let span = e.span();
    let (e, uses) = expression(e, scope);
    if uses.hooks.is_empty() {
        e
    } else {
        Expr::Verbatim(fail(span, "hooks can't be called in here; give it a name first: `x := ..`").to_compile_error())
    }
}

/// Something done once, for its own sake.
pub fn statement(e: Expr, scope: &Scope) -> TokenStream {
    if let Some(h) = hook(&e, scope) {
        return h;
    }
    let (e, uses) = expression(e, scope);
    uses.before(e.into_token_stream())
}

/// A hook's result: names stay handles.
pub fn returned(e: Expr, scope: &Scope) -> TokenStream {
    match e {
        Expr::Tuple(t) => {
            let parts = t.elems.into_iter().map(|e| returned(e, scope));
            quote!((#(#parts),*))
        }
        e if name(&e).is_some_and(|n| scope.get(n).is_some()) => e.into_token_stream(),
        e => statement(e, scope),
    }
}

/// Something to hand to a component or hook: an existing signal by reference, or a derived one.
pub fn handle(e: Expr, scope: &Scope) -> TokenStream {
    pass(e, scope, false)
}
/// Like `handle`, but fixed values are wrapped in a signal too.
pub fn signal(e: Expr, scope: &Scope) -> TokenStream {
    pass(e, scope, true)
}
/// `mut x` or `mut x.y`: a signal for something else to write to. What's given comes without the `mut`.
pub fn lent(e: Expr, scope: &Scope) -> syn::Result<TokenStream> {
    scope.marks();
    let r = Rewriter::new(scope);
    let place = r.place(&e).ok_or_else(|| {
        fail(
            e.span(),
            "only a signal can be `mut`, or part of one: `{mut x}` or `{mut x.y}`",
        )
    })?;
    r.writes(&e);
    Ok(place)
}
/// Something for the library to write to as well as read: `{mut x}`, or a fixed value.
/// Fixed ones are wrapped in a signal if `wrap` says so.
pub fn bound(mut t: Tokens, scope: &Scope, wrap: bool) -> syn::Result<TokenStream> {
    if t.eat_word("mut") {
        return lent(syn::parse2(t.rest())?, scope);
    }
    let e: Expr = syn::parse2(t.rest())?;
    let span = e.span();
    let reads =
        Rewriter::new(scope).place(&e).is_some() || hook(&e, scope).is_some() || expression(e.clone(), scope).1.reads;
    if reads {
        scope.breaks(fail(
            span,
            "this is written to as well as read, so it takes a signal: `{mut x}`",
        ))
    }
    Ok(pass(e, scope, wrap))
}
fn pass(e: Expr, scope: &Scope, wrap: bool) -> TokenStream {
    let r = Rewriter::new(scope);
    if let Some(s) = r.place(&e) {
        return s;
    }
    if name(&e).is_some_and(|n| scope.get(n).is_some()) {
        return e.into_token_stream();
    }
    if let Some(h) = hook(&e, scope) {
        return h;
    }
    if let Expr::Closure(c) = &e {
        let (make, c) = (
            if c.inputs.is_empty() { quote!(new) } else { quote!(with) },
            expression(e.clone(), scope).0,
        );
        return quote!(::oi_ui::element::On::#make(#c));
    }
    let (e, uses) = expression(e, scope);
    let e = item(e);
    uses.before(if uses.reads {
        quote_spanned!(e.span()=> ::oi_ui::Signal::derive(move || #e))
    } else if wrap {
        quote!(::oi_ui::Signal::new(#e))
    } else {
        e.into_token_stream()
    })
}

/// Like `handle`, for a prop of `of` by the name that hashes to `prop`. A closure learns what it's given from that.
pub fn prop(e: Expr, scope: &Scope, of: &TokenStream, prop: u64) -> TokenStream {
    if !matches!(&e, Expr::Closure(c) if c.inputs.len() == 1) {
        return handle(e, scope);
    }
    let c = expression(e, scope).0;
    quote!(<<#of as ::oi_ui::element::Takes<#prop, _>>::Prop>::with(#c))
}

/// The right side of `:=`.
pub fn declaration(e: Expr, scope: &Scope) -> TokenStream {
    if let Some(h) = hook(&e, scope) {
        return h;
    }
    let list = matches!(e, Expr::Array(_));
    let (e, uses) = expression(e, scope);
    let e = item(e);
    let e = if list {
        quote!(::oi_ui::List::from(#e))
    } else {
        e.into_token_stream()
    };
    uses.before(if uses.reads {
        quote_spanned!(e.span()=> ::oi_ui::Signal::derive(move || #e))
    } else {
        quote_spanned!(e.span()=> ::oi_ui::Signal::new(#e))
    })
}
