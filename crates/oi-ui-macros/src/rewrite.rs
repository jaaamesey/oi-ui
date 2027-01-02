//! Turns plain reads and writes of signals into tracked ones.
use crate::parse::{Tokens, fail};
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use syn::{
    Expr, ExprLit, Lit, LitStr, Member, Pat, Type,
    parse::Parser,
    parse_quote, parse_quote_spanned,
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
    /** Something that's only remembered: `untracked mut x := ..`. */
    Untracked,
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

/// Where a name is written to. Whether that's allowed is for Rust to say: right after its declaration, which has a `mut` or not, it's
/// borrowed as `&mut` for every time. That goes there because Rust doesn't let the callbacks themselves borrow it.
pub struct Writes {
    name: Ident,
    at: RefCell<Vec<Span>>,
}
impl Writes {
    /// What goes right after the declaration, once everything that can write to it has been gone through.
    pub fn check(&self) -> TokenStream {
        let at = self.at.borrow();
        let named = |at: &Span| {
            let mut n = self.name.clone();
            n.set_span(*at);
            n
        };
        at.iter()
            .map(named)
            .map(|n| quote_spanned!(n.span()=> _ = &mut #n;))
            .collect()
    }
}

/// A name in scope.
#[derive(Clone)]
struct Known {
    kind: Kind,
    /** How many loops it's in. */
    depth: usize,
    /** Whether it was declared `mut`. */
    mutable: bool,
    writes: Rc<Writes>,
    /** The lists its items belong to, if it was filtered from others. */
    from: Vec<Rc<Writes>>,
}

/// Names in scope that stand for something reactive.
#[derive(Clone, Default)]
pub struct Scope {
    names: HashMap<String, Known>,
    /** How many loops this is in. */
    depth: usize,
    /** In a hook, what it was given that isn't `mut`. */
    pub given: Option<Vec<Ident>>,
    /** What goes ahead of each of them: the lists of loops inside that don't depend on the row. */
    ahead: Rc<RefCell<Vec<Vec<TokenStream>>>>,
}
impl Scope {
    pub fn add(&mut self, name: &Ident, kind: Kind) -> Rc<Writes> {
        self.add_among(name, kind, &[])
    }
    /// One that may be written to if it's one of `mutable`.
    pub fn add_among(&mut self, name: &Ident, kind: Kind, mutable: &[Ident]) -> Rc<Writes> {
        self.add_filtered(name, kind, mutable, Vec::new())
    }
    pub fn add_filtered(&mut self, name: &Ident, kind: Kind, mutable: &[Ident], from: Vec<Rc<Writes>>) -> Rc<Writes> {
        let writes = Rc::new(Writes {
            name: name.clone(),
            at: RefCell::default(),
        });
        let known = Known {
            kind,
            depth: self.depth,
            mutable: mutable.contains(name),
            writes: writes.clone(),
            from,
        };
        self.names.insert(name.to_string(), known);
        if let Some(given) = &mut self.given {
            given.retain(|n| n != name)
        }
        writes
    }
    pub fn forget(&mut self, names: &[Ident]) {
        for n in names {
            self.names.remove(&n.to_string());
        }
    }
    /// Those that are mentioned somewhere.
    fn mentioned(&self, uses: &Tokens, at: Span) -> Vec<Ident> {
        let mut all: Vec<_> = self.names.keys().filter(|n| uses.mentions(n)).collect();
        all.sort();
        all.into_iter().map(|n| Ident::new(n, at)).collect()
    }
    pub fn get(&self, name: &Ident) -> Option<Kind> {
        self.names.get(&name.to_string()).map(|n| n.kind)
    }

    /// The lists that the items of `e` belong to. Items that are filtered from one are still its own.
    pub fn lists(&self, e: &Expr) -> Vec<Rc<Writes>> {
        match e {
            Expr::MethodCall(m) if m.method == "filter" => self.lists(&m.receiver),
            Expr::Paren(p) => self.lists(&p.expr),
            Expr::Block(b) => match &b.block.stmts[..] {
                [syn::Stmt::Expr(e, None)] => self.lists(e),
                _ => Vec::new(),
            },
            Expr::Match(m) => m.arms.iter().flat_map(|a| self.lists(&a.body)).collect(),
            Expr::If(i) => {
                let Some((_, other)) = &i.else_branch else {
                    return Vec::new();
                };
                let (block, mut all) = (&i.then_branch, self.lists(other));
                all.extend(self.lists(&parse_quote!(#block)));
                all
            }
            _ => match root(e).and_then(|n| self.names.get(&n.to_string())) {
                Some(known) if !known.from.is_empty() && name(e).is_some() => known.from.clone(),
                Some(known) if known.kind == Kind::Signal => vec![known.writes.clone()],
                _ => Vec::new(),
            },
        }
    }
    /// Notes that the items of `e` are written to.
    pub fn writes_items(&self, e: &Expr) {
        for w in self.lists(e) {
            w.at.borrow_mut().push(e.span())
        }
    }

    /// The scope inside a loop.
    pub fn row(&self, item: &Ident, mutable: &[Ident]) -> (Self, Rc<Writes>) {
        let mut s = self.clone();
        s.depth += 1;
        s.ahead.borrow_mut().push(Vec::new());
        let writes = s.add_among(item, Kind::Signal, mutable);
        (s, writes)
    }
    /// What has to go ahead of the loop whose rows this is the scope of.
    pub fn leave(&self) -> Vec<TokenStream> {
        self.ahead.borrow_mut().pop().unwrap_or_default()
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

/// What only runs the closure it's given.
const RUN: [&str; 5] = ["effect", "after", "batch", "untrack", "on_cleanup"];

struct Rewriter {
    /// Whether a `?` in here goes to the nearest `failed`, and whether the closure that comes next has nowhere else for it to go.
    tries: bool,
    is_only_run: bool,
    scope: Scope,
    /** Whether this only runs when something happens, so that it may go by what's untracked. */
    once: bool,
    /** Inside an `async` block. */
    waits: bool,
    /** Inside something that's done in the background, where there are no signals. */
    aside: bool,
    reads: bool,
    calls: bool,
    /** What comes after something that may borrow, as in the arms of a `match`. */
    after: Option<Tokens>,
    /** What's borrowed for that, which gets a home ahead of it. */
    homes: Vec<Home>,
    /** What's still borrowed here. */
    borrowed: Vec<Home>,
    /** Variables that something borrowed may be put in. */
    locals: Vec<Ident>,
    /** What a closure writes to that's borrowed outside of it. */
    captured: Vec<Ident>,
    error: Option<syn::Error>,
}

/// Where something is kept while it's being changed, which is a `Hold`. That's for what may be borrowed for longer than a statement. From
/// ```ignore
/// if let Some(x) = xs.last_mut() { *x += 1; tell(); xs.push(2) }
/// ```
/// comes, with `h` for its home,
/// ```ignore
/// let mut h = Hold::new();
/// if let Some(x) = h.start(xs, |xs| xs.held()).last_mut() { *x += 1; h.finish(); tell(); { h.finish(); xs }.held().push(2) }
/// ```
/// - `held` makes one if whatever's in `Rewriter::after` may still need it, and leaves it in `homes`. Whoever set `after` declares it.
/// - `block` finishes it after the last statement that mentions what was borrowed (`Until`), or whatever that was put in.
/// - `over` finishes those in `borrowed` ahead of anything that overlaps them. If what was borrowed is used after that, Rust says so.
/// - In a closure they can't be finished, so `later` does that ahead of it.
#[derive(Clone)]
struct Home {
    /** The variable's name as Rust shows it, though it can't be mistaken for the signal. */
    name: Ident,
    of: TokenStream,
    path: Vec<String>,
    /** Whether it's surely changed. Of a method nobody knows, it's only sure that it may be. */
    surely: bool,
    /** Whether this is a closure in there, which can't end it. */
    outside: bool,
}
/// What's borrowed for as long as any of these names is used.
struct Until {
    names: Vec<Ident>,
    homes: Vec<Home>,
}
/// Puts them back, which `at` is why.
fn finish(homes: &[Home], at: Span) -> TokenStream {
    // Rust shows where these are when it says what's wrong.
    let names = homes
        .iter()
        .map(|h| Ident::new(&h.name.to_string(), h.name.span().located_at(at)));
    quote_spanned!(at=> #(#names.finish();)*)
}
/// The names on the way to `x.a.b`, as far as they're fixed.
fn path(e: &Expr) -> Vec<String> {
    match e {
        Expr::Paren(p) => path(&p.expr),
        Expr::Field(f) => {
            let mut path = path(&f.base);
            // After a `[0]` or a `*` it may be anything in there.
            if matches!(path.last(), Some(l) if l != "..") {
                path.push(f.member.to_token_stream().to_string())
            }
            path
        }
        Expr::Index(i) => within(&i.expr),
        Expr::Unary(u) => within(&u.expr),
        _ => name(e).iter().map(|n| n.to_string()).collect(),
    }
}
fn within(e: &Expr) -> Vec<String> {
    let mut path = path(e);
    path.push("..".into());
    path
}
/// Whether one of them is in the other.
fn overlap(a: &[String], b: &[String]) -> bool {
    a.iter()
        .zip(b)
        .take_while(|(a, b)| *a != ".." && *b != "..")
        .all(|(a, b)| a == b)
}
/// What `let` borrows for longer than itself: `&mut xs`, `xs.last_mut()` and `xs.last_mut().unwrap()`.
fn borrows(e: &Expr) -> bool {
    match e {
        Expr::Reference(r) => r.mutability.is_some(),
        Expr::Paren(p) => borrows(&p.expr),
        Expr::Cast(c) => borrows(&c.expr),
        Expr::Tuple(t) => t.elems.iter().any(borrows),
        Expr::Try(t) => borrows(&t.expr),
        Expr::MethodCall(m) if m.method == "unwrap" || m.method == "expect" => borrows(&m.receiver),
        Expr::MethodCall(m) => m.method.to_string().ends_with("_mut") && root(&m.receiver).is_some(),
        _ => false,
    }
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

/// The names in a pattern that have a `mut`.
pub fn mutable(pat: &Pat) -> Vec<Ident> {
    immutable(&mut pat.clone()).into_iter().map(|(_, n)| n).collect()
}
/// Takes the `mut`s out of a pattern, for where it only takes something apart. What it took and from which names comes back.
pub fn immutable(pat: &mut Pat) -> Vec<(syn::Token![mut], Ident)> {
    struct Take(Vec<(syn::Token![mut], Ident)>);
    impl VisitMut for Take {
        fn visit_pat_ident_mut(&mut self, p: &mut syn::PatIdent) {
            if p.by_ref.is_none()
                && let Some(m) = p.mutability.take()
            {
                self.0.push((m, p.ident.clone()))
            }
            visit_mut::visit_pat_ident_mut(self, p)
        }
    }
    let mut t = Take(Vec::new());
    t.visit_pat_mut(pat);
    t.0
}

/// What's taken out of a list is a copy, whichever way it gets there: `names[i]`, and `if a { names[0] } else { names[1] }`.
pub fn item(mut e: Expr) -> Expr {
    copied(&mut e);
    e
}
fn copied(e: &mut Expr) {
    let last = |b: &mut syn::Block| {
        if let Some(syn::Stmt::Expr(e, None)) = b.stmts.last_mut() {
            copied(e)
        }
    };
    match e {
        Expr::Index(i) if !matches!(*i.index, Expr::Range(_)) => {
            *e = parse_quote_spanned!(e.span()=> ::core::clone::Clone::clone(&#e))
        }
        Expr::Paren(p) => copied(&mut p.expr),
        Expr::Block(b) => last(&mut b.block),
        Expr::Match(m) => m.arms.iter_mut().for_each(|a| copied(&mut a.body)),
        Expr::If(i) => {
            last(&mut i.then_branch);
            if let Some((_, e)) = &mut i.else_branch {
                copied(e)
            }
        }
        _ => {}
    }
}

fn name(e: &Expr) -> Option<&Ident> {
    if let Expr::Path(p) = e {
        p.path.get_ident()
    } else {
        None
    }
}

/// The `x` in `x.a[0].b` and `*x`.
fn root(e: &Expr) -> Option<&Ident> {
    match e {
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => root(&u.expr),
        Expr::Field(f) => root(&f.base),
        Expr::Index(i) => root(&i.expr),
        Expr::Paren(p) => root(&p.expr),
        _ => name(e),
    }
}

/// Methods that change an option where it is. The rest use it up, so they're given a copy.
const IN_PLACE: [&str; 12] = [
    "take",
    "insert",
    "replace",
    "get_or_insert",
    "get_or_insert_default",
    "get_or_insert_with",
    "as_mut_slice",
    "clone_from",
    "as_mut",
    "iter_mut",
    "take_if",
    "as_deref_mut",
];
/// Methods and functions that give back what they took out, and so are done with where it was. What `if let` or `match` goes by lasts until
/// the end of it otherwise, and only then would it be written back, over anything else that's been written since.
const TAKES_OUT: [&str; 12] = [
    "pop",
    "pop_back",
    "pop_first",
    "pop_front",
    "pop_if",
    "pop_last",
    "remove",
    "replace",
    "split_off",
    "swap_remove",
    "take",
    "take_if",
];
/// Methods that don't write to what they're called on. Macros can't look the others up, so one of those is all it takes for a `mut` not to
/// get a warning. Whether it was needed is up to Rust all the same.
const READS: [&str; 21] = [
    "all",
    "any",
    "as_ref",
    "clone",
    "contains",
    "ease",
    "filter",
    "first",
    "get",
    "is_empty",
    "is_none",
    "is_some",
    "iter",
    "last",
    "len",
    "max",
    "min",
    "peek",
    "snapshot",
    "to_string",
    "trim",
];

/// `x.a.b[0].c` for a signal `x`: the signal behind `x.a.b`, and what's left of the path in there.
struct Spot {
    of: TokenStream,
    at: Span,
    rest: Vec<Step>,
}
enum Step {
    /** `.c` or `[0]`. */
    To(TokenStream),
    Deref,
}
impl Spot {
    fn whole(of: TokenStream, at: Span) -> Self {
        let rest = Vec::new();
        Spot { of, at, rest }
    }
    fn is_whole(&self) -> bool {
        self.rest.is_empty()
    }
    /// The same place in what `v` points to, which is the value or a copy of it.
    fn within(&self, v: TokenStream) -> TokenStream {
        let v = quote_spanned!(self.at=> (*#v));
        self.rest.iter().fold(v, |v, step| match step {
            Step::To(t) => quote!(#v #t),
            Step::Deref => quote_spanned!(self.at=> (*#v)),
        })
    }
}

impl Rewriter {
    fn new(scope: &Scope) -> Self {
        Rewriter {
            tries: true,
            is_only_run: false,
            scope: scope.clone(),
            once: false,
            waits: false,
            aside: false,
            reads: false,
            calls: false,
            after: None,
            homes: Vec::new(),
            borrowed: Vec::new(),
            locals: Vec::new(),
            captured: Vec::new(),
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
    /// Where in which signal `x.a[0].b` is, if `x` is one or is untracked. What's in the brackets is seen to as well.
    fn spot(&mut self, e: &Expr) -> Option<Spot> {
        if let Some(of) = self.place(e) {
            return Some(Spot::whole(of, e.span()));
        }
        let span = e.span();
        let (base, step) = match e {
            Expr::Paren(p) => return self.spot(&p.expr),
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => (&u.expr, Step::Deref),
            Expr::Field(f) => {
                let m = &f.member;
                (&f.base, Step::To(quote_spanned!(span=> .#m)))
            }
            Expr::Index(i) => {
                let mut at = i.index.clone();
                self.visit_expr_mut(&mut at);
                (&i.expr, Step::To(quote_spanned!(span=> [#at])))
            }
            _ => {
                let n = name(e).filter(|n| self.scope.get(n) == Some(Kind::Untracked))?;
                self.allowed(n);
                return Some(Spot::whole(quote!(#n), n.span()));
            }
        };
        let mut spot = self.spot(base)?;
        spot.rest.push(step);
        Some(spot)
    }
    /// What's untracked can only be used where that's all right.
    fn allowed(&mut self, n: &Ident) {
        if !self.once {
            self.error = Some(fail(
                n.span(),
                &format!(
                    "nothing can go by `{n}`, as it's untracked: this would be out of date as soon as it's written to. Only callbacks and effects can use it"
                ),
            ))
        }
    }
    fn known(&self, e: &Expr) -> Option<&Known> {
        self.scope.names.get(&root(e)?.to_string())
    }
    /// Notes that `x` or something in it is written to, which takes a `mut` where `x` is declared.
    fn writes(&self, e: &Expr) {
        if let Some(known) = self.known(e)
            && matches!(known.kind, Kind::Signal | Kind::Untracked)
            && let Some(root) = root(e)
        {
            known.writes.at.borrow_mut().push(root.span())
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
    /// What has to be over before `e` is read, or written to.
    fn over(&mut self, e: &Expr, writes: bool, of: TokenStream) -> TokenStream {
        if self.borrowed.is_empty() {
            return of;
        }
        let path = path(e);
        let (mut over, mut early) = (Vec::new(), Vec::new());
        for h in self.borrowed.iter().filter(|h| overlap(&h.path, &path)) {
            if !writes && !h.surely {
                early.push(h.of.clone())
            } else if h.outside {
                self.captured.push(h.name.clone())
            } else {
                over.push(h.clone())
            }
        }
        if over.is_empty() && early.is_empty() {
            return of;
        }
        let over = finish(&over, e.span());
        quote!({ #over #(#early.check();)* #of })
    }
    /// Something to change `e` through. It gets a home if what comes of it may be used for longer than that takes.
    fn held(&mut self, e: &Expr, of: &TokenStream, method: &str, surely: bool) -> TokenStream {
        let method = Ident::new(method, e.span());
        let made = |of: &TokenStream| quote_spanned!(e.span()=> { #[allow(unused_imports)] use ::oi_ui::reactive::Look as _; #of.#method() });
        let Some((root, after)) = root(e).zip(self.after.as_ref()) else {
            return made(of);
        };
        // A callback may be about the same thing.
        let callback = |(n, k): (&String, &Known)| k.kind == Kind::Callback && after.mentions(n);
        if !after.mentions(&root.to_string()) && !self.scope.names.iter().any(callback) {
            return made(of);
        }
        let taken = |n: &str| self.borrowed.iter().chain(&self.homes).any(|h| h.name == n);
        let mut name = root.to_string().replace("r#", "");
        while taken(&name) {
            name.push('_')
        }
        let name = Ident::new(&name, Span::mixed_site().located_at(e.span()));
        let made = made(&quote!(__of));
        let start = quote_spanned!(e.span()=> #name.start(#of, |__of| #made));
        self.homes.push(Home {
            name: name.clone(),
            of: of.clone(),
            path: path(e),
            surely,
            outside: false,
        });
        // An option's methods use it up, so those are called on a copy and not on what holds it.
        if method == "held" {
            quote_spanned!(e.span()=> (*#start))
        } else {
            start
        }
    }
    /// Sees to `e`, of which what comes may still be borrowed in `after`. The homes for that go ahead of all of it.
    fn borrowing(&mut self, e: &mut Expr, after: TokenStream) -> Vec<Home> {
        let after = self.after.replace(Tokens::new(after));
        let homes = core::mem::take(&mut self.homes);
        self.visit_expr_mut(e);
        self.after = after;
        core::mem::replace(&mut self.homes, homes)
    }
    /// Sees to what's only run while these are borrowed.
    fn while_borrowed(&mut self, homes: &[Home], f: impl FnOnce(&mut Self)) {
        let (after, before) = (self.after.take(), self.borrowed.len());
        self.borrowed.extend_from_slice(homes);
        f(self);
        self.borrowed.truncate(before);
        self.after = after;
    }
    /// Sees to the conditions of an `if` or `while`, with whatever is run after them.
    fn conditions(&mut self, e: &mut Expr, after: &TokenStream) -> Vec<Home> {
        match e {
            Expr::Let(l) => self.borrowing(&mut l.expr, after.clone()),
            Expr::Binary(b) if matches!(b.op, syn::BinOp::And(_)) => {
                let right = &b.right;
                let mut homes = self.conditions(&mut b.left, &quote!(#right #after));
                let mut more = Vec::new();
                let names = lets(&b.left);
                self.while_borrowed(&homes, |s| {
                    s.shadowed(names, |s| more = s.conditions(&mut b.right, after))
                });
                homes.extend(more);
                homes
            }
            _ => {
                let outer = self.after.take();
                self.visit_expr_mut(e);
                self.after = outer;
                Vec::new()
            }
        }
    }
    /// Sees to a closure, or something else that runs later. What's borrowed around it can't be ended in there, so that's done ahead of it.
    fn later(&mut self, e: &mut Expr, f: impl FnOnce(&mut Self, &mut Expr)) {
        let (after, borrowed, at) = (self.after.take(), self.borrowed.clone(), e.span());
        let captured = core::mem::take(&mut self.captured);
        self.borrowed.iter_mut().for_each(|h| h.outside = true);
        f(self, e);
        (self.after, self.borrowed) = (after, borrowed);
        let used = core::mem::replace(&mut self.captured, captured);
        let mut over: Vec<Home> = Vec::new();
        for h in self.borrowed.iter().filter(|h| used.contains(&h.name)) {
            if h.outside {
                self.captured.push(h.name.clone())
            } else {
                over.push(h.clone())
            }
        }
        if !over.is_empty() {
            let over = finish(&over, at);
            *e = parse_quote!({ #over #e })
        }
    }
    /// Sees to a block, in which what's borrowed is over once the names for it aren't used any more.
    fn block(&mut self, b: &mut syn::Block, mut until: Vec<Until>) {
        let (after, before) = (self.after.take(), self.borrowed.len());
        let (saved, locals) = (self.scope.clone(), self.locals.len());
        let stmts = core::mem::take(&mut b.stmts);
        // What each of them mentions, and which names mean something else from there on.
        let texts: Vec<_> = stmts
            .iter()
            .map(|s| match s {
                syn::Stmt::Local(l) => {
                    let init = l.init.as_ref().map(|i| &i.expr);
                    let other = l.init.as_ref().and_then(|i| i.diverge.as_ref()).map(|d| &d.1);
                    (Tokens::new(quote!(#init #other)), bindings(&l.pat))
                }
                s => (Tokens::new(s.to_token_stream()), Vec::new()),
            })
            .collect();
        let used = |n: &Ident, from: usize| {
            let mut rest = texts[from..].iter();
            rest.find_map(|(t, new)| {
                let used = t.mentions(&n.to_string());
                (used || new.contains(n)).then_some(used)
            }) == Some(true)
        };
        let over = |until: &mut Vec<Until>, from: usize, out: &mut Vec<syn::Stmt>| {
            until.retain(|u| {
                let over = from < texts.len() && !u.names.iter().any(|n| used(n, from));
                if over {
                    let over = finish(&u.homes, u.homes[0].name.span());
                    out.extend(
                        syn::Block::parse_within
                            .parse2(over)
                            .expect("what it writes itself is Rust"),
                    )
                }
                !over
            })
        };
        over(&mut until, 0, &mut b.stmts);
        for (i, mut stmt) in stmts.into_iter().enumerate() {
            // What's borrowed may go in something else from here on, as with `all.push(x)`.
            for u in &mut until {
                if u.names.iter().any(|n| texts[i].0.mentions(&n.to_string())) {
                    let new = self.locals.iter().filter(|l| texts[i].0.mentions(&l.to_string()));
                    u.names.extend(new.chain(&texts[i].1).cloned())
                }
            }
            let mut homes = Vec::new();
            match &mut stmt {
                syn::Stmt::Local(l) => {
                    // Nothing borrowed goes in a number.
                    let number = |e: &Expr| matches!(e, Expr::Lit(l) if !matches!(l.lit, Lit::Str(_) | Lit::ByteStr(_) | Lit::CStr(_)));
                    let counts = l.init.as_ref().is_some_and(|i| number(&i.expr));
                    let locals = if counts { Vec::new() } else { mutable(&l.pat) };
                    let names = bindings(&l.pat);
                    if let Some(init) = l.init.as_mut().filter(|i| borrows(&i.expr)) {
                        // It needs a home whatever comes next.
                        let all = init.expr.to_token_stream();
                        homes = self.borrowing(&mut init.expr, all);
                        if let Some((_, other)) = &mut init.diverge {
                            self.arm(other, Vec::new(), &homes)
                        }
                    } else {
                        self.visit_stmt_mut(&mut stmt)
                    }
                    self.scope.forget(&names);
                    self.locals.extend(locals);
                    if !homes.is_empty() {
                        let made = homes.iter().map(|h| &h.name);
                        b.stmts.extend(
                            made.map(|n| -> syn::Stmt { parse_quote!(let mut #n = ::oi_ui::reactive::Hold::new();) }),
                        );
                        self.borrowed.extend_from_slice(&homes);
                        until.push(Until { names, homes })
                    }
                }
                _ => self.visit_stmt_mut(&mut stmt),
            }
            b.stmts.push(stmt);
            over(&mut until, i + 1, &mut b.stmts)
        }
        self.scope = saved;
        self.locals.truncate(locals);
        self.borrowed.truncate(before);
        self.after = after;
    }
    /// The same for the arm of a `match`, or what's in an `if let` or its `else`.
    fn arm(&mut self, e: &mut Expr, names: Vec<Ident>, homes: &[Home]) {
        if homes.is_empty() {
            return self.shadowed(names, |s| s.visit_expr_mut(e));
        }
        if !matches!(e, Expr::Block(b) if b.label.is_none() && b.attrs.is_empty()) {
            *e = parse_quote!({ #e })
        }
        if let Expr::Block(b) = e {
            self.branch(&mut b.block, names, homes)
        }
    }
    fn branch(&mut self, b: &mut syn::Block, names: Vec<Ident>, homes: &[Home]) {
        self.while_borrowed(homes, |s| {
            s.shadowed(names.clone(), |s| {
                let homes = homes.to_vec();
                let until = if homes.is_empty() {
                    Vec::new()
                } else {
                    vec![Until { names, homes }]
                };
                s.block(b, until)
            })
        })
    }
    /// Gives a closure for the background what it mentions, as nothing is shared with that. From `background(|| found(notes, query))` comes
    /// `background(|(notes, (query, ()))| found(notes, query), (notes, (query, ())))`.
    fn hand_over(&mut self, c: &mut syn::ExprCall) {
        let (1, Some(Expr::Closure(f))) = (c.args.len(), c.args.first_mut()) else {
            return;
        };
        if !f.inputs.is_empty() {
            return;
        }
        strings(&mut f.body);
        let uses = Tokens::new(f.body.to_token_stream());
        let (names, body) = (self.scope.mentioned(&uses, c.func.span()), &f.body);
        let stays = |n: &&Ident| matches!(self.scope.get(n), Some(Kind::Callback | Kind::Ui | Kind::Space));
        if let Some(n) = names.iter().find(stays) {
            let why = format!("`{n}` can't go to the background; give what you need of it a name first: `x := ..`");
            self.error = Some(fail(c.func.span(), &why))
        }
        let all = names.iter().rfold(quote!(()), |rest, n| quote!((#n, #rest)));
        // Something in there may have taken over the name of one.
        f.body = parse_quote!({ #(let _ = &#names;)* #body });
        f.inputs.push(parse_quote!(#all));
        c.args.push(parse_quote!(#all))
    }
    fn shadowed(&mut self, names: Vec<Ident>, f: impl FnOnce(&mut Self)) {
        let saved = self.scope.clone();
        self.scope.forget(&names);
        f(self);
        self.scope = saved;
    }
}

/// `e` with homes for what's borrowed in it.
fn housed(e: &mut Expr, homes: &[Home]) {
    if !homes.is_empty() {
        let names = homes.iter().map(|h| &h.name);
        *e = parse_quote!({ #(let mut #names = ::oi_ui::reactive::Hold::new();)* #e })
    }
}

impl VisitMut for Rewriter {
    fn visit_expr_mut(&mut self, e: &mut Expr) {
        if let Some(s) = self.place(e) {
            let s = self.over(e, false, s);
            self.reads = true;
            let span = e.span();
            *e = parse_quote_spanned!(span=> #s.get());
            return;
        }
        if let Some(p) = self.part(e) {
            *e = parse_quote!(::core::clone::Clone::clone(&#p));
            return;
        }
        if self.known(e).is_some_and(|k| k.kind == Kind::Untracked)
            && let Some(spot) = self.spot(e)
        {
            let of = self.over(e, false, spot.of.clone());
            let at = spot.within(quote!(#of.peek()));
            *e = parse_quote_spanned!(e.span()=> ::core::clone::Clone::clone(&#at));
            return;
        }
        if let Expr::Reference(r) = e
            && r.mutability.is_some()
            && let Some(spot) = self.spot(&r.expr)
        {
            self.reads = true;
            self.writes(&r.expr);
            let of = self.over(&r.expr, true, spot.of.clone());
            let at = spot.within(self.held(&r.expr, &of, "held", true));
            *r.expr = parse_quote_spanned!(r.expr.span()=> #at);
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
                match self.spot(&a.left) {
                    Some(Spot { of, rest, .. }) if rest.is_empty() => {
                        let of = self.over(&a.left, true, of);
                        *e = parse_quote_spanned!(a.left.span()=> { let __v = #right; #of.set(__v) })
                    }
                    Some(spot) => {
                        let (of, at) = (self.over(&a.left, true, spot.of.clone()), spot.within(quote!(__v)));
                        *e = parse_quote_spanned!(a.left.span()=> { let __r = #right; #of.update(|__v| #at = __r) })
                    }
                    None => self.visit_expr_mut(&mut a.left),
                }
            }
            Expr::Binary(b) if is_assign(&b.op) => {
                self.writes(&b.left);
                self.visit_expr_mut(&mut b.right);
                let (op, right) = (&b.op, &b.right);
                match self.spot(&b.left) {
                    Some(spot) => {
                        let (of, at) = (self.over(&b.left, true, spot.of.clone()), spot.within(quote!(__v)));
                        *e = parse_quote_spanned!(b.left.span()=> { let __r = #right; #of.update(|__v| #at #op __r) })
                    }
                    None => self.visit_expr_mut(&mut b.left),
                }
            }
            Expr::MethodCall(m) => {
                self.calls = true;
                let method = m.method.to_string();
                let mutable = self.known(&m.receiver).is_some_and(|k| k.mutable);
                let writes = method == "update" || mutable && !READS.contains(&method.as_str());
                if writes {
                    self.writes(&m.receiver)
                }
                let mut spot = self.spot(&m.receiver);
                if let Some(spot) = &mut spot {
                    spot.of = self.over(&m.receiver, writes, spot.of.clone())
                }
                // With two, it's a map's, which gives back what was there. An option's gives what's there now.
                let puts = method == "insert" && m.args.len() == 2;
                let takes_out = mutable && (puts || TAKES_OUT.contains(&method.as_str()));
                let after = if takes_out { self.after.take() } else { None };
                // Lists take out the item itself, not whatever equals it.
                if let Some(spot) = &spot
                    && method == "remove"
                    && m.args.len() == 1
                    && let Some(item) = m.args.first_mut().filter(|a| name(a).is_some())
                    && let Some(signal) = self.place(item)
                {
                    let of = &spot.of;
                    let list = spot.within(quote!(#of.peek()));
                    *item = parse_quote_spanned!(item.span()=> {
                        #[allow(unused_imports)]
                        use ::oi_ui::list::{FromList as _, FromOther as _};
                        (&#list).which(#signal)
                    });
                } else {
                    m.args.iter_mut().for_each(|a| {
                        filled(a);
                        self.visit_expr_mut(a)
                    })
                }
                let surely = method.ends_with("_mut") || method == "next" || IN_PLACE.contains(&method.as_str());
                match spot {
                    Some(spot) => {
                        self.reads = true;
                        let (span, of) = (m.receiver.span(), &spot.of);
                        *m.receiver = if spot.is_whole() && (method == "peek" || method == "update") {
                            parse_quote!(#of)
                        } else if !spot.is_whole() || IN_PLACE.contains(&method.as_str()) {
                            let at = if writes {
                                spot.within(self.held(&m.receiver, of, "held", surely))
                            } else if mutable {
                                spot.within(quote_spanned!(span=> #of.held()))
                            } else {
                                spot.within(quote_spanned!(span=> #of.seen()))
                            };
                            parse_quote_spanned!(span=> #at)
                        } else {
                            let look = if mutable { "look_mut" } else { "look" };
                            let look = if writes {
                                self.held(&m.receiver, of, look, surely)
                            } else {
                                let look = Ident::new(look, span);
                                quote_spanned!(span=> { #[allow(unused_imports)] use ::oi_ui::reactive::Look as _; #of.#look() })
                            };
                            parse_quote_spanned!(span=> #look)
                        };
                        if takes_out {
                            *e = done(e);
                            self.after = after
                        }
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
                let of = self.place(&c.args[0]).expect("it has one, as was just seen");
                *e = parse_quote_spanned!(c.span()=> ::oi_ui::task::loading(#of));
            }
            Expr::Call(c) => {
                self.calls = true;
                let was_aside = self.aside;
                if name(&c.func).is_some_and(|n| n == "background" && self.scope.get(n).is_none()) {
                    self.hand_over(c);
                    self.aside = true
                }
                let lends = |a: &Expr| matches!(a, Expr::Reference(r) if r.mutability.is_some() && self.known(&r.expr).is_some());
                let takes_out = c.args.iter().any(lends)
                    && matches!(&*c.func, Expr::Path(p) if p.path.segments.last().is_some_and(|s| TAKES_OUT.contains(&s.ident.to_string().as_str())));
                // What takes something out is over by itself.
                let after = if takes_out { self.after.take() } else { None };
                let runs = name(&c.func).is_some_and(|n| RUN.contains(&n.to_string().as_str()));
                c.args.iter_mut().for_each(|a| {
                    filled(a);
                    self.is_only_run = runs && matches!(a, Expr::Closure(_));
                    self.visit_expr_mut(a)
                });
                self.aside = was_aside;
                self.after = self.after.take().or(after);
                match name(&c.func).filter(|n| self.scope.get(n) == Some(Kind::Callback)) {
                    Some(f) => {
                        // What it gives back may go by anything.
                        self.reads = true;
                        let args = c.args.iter().map(argument);
                        let args = quote!(#(#args),*);
                        let args = if c.args.len() == 1 { args } else { quote!((#args)) };
                        *e = if self.borrowed.iter().any(|h| !h.outside) {
                            parse_quote_spanned!(f.span()=> { #[allow(unused_imports)] use ::oi_ui::element::Gives as _; let __a = #args; ::oi_ui::reactive::called(|| #f.ask(__a)) })
                        } else {
                            parse_quote_spanned!(f.span()=> { #[allow(unused_imports)] use ::oi_ui::element::Gives as _; #f.ask(#args) })
                        }
                    }
                    None if takes_out => *e = done(e),
                    None => self.visit_expr_mut(&mut c.func),
                }
            }
            // A `?` goes to the nearest `failed`. But a closure inside of something may have one to return from.
            Expr::Try(t) => {
                self.visit_expr_mut(&mut t.expr);
                if self.tries {
                    let of = &t.expr;
                    *e = parse_quote_spanned!(t.question_token.span()=> ::oi_ui::fail::or_fail(#of))
                }
            }
            Expr::Closure(_) => self.later(e, |s, e| {
                let Expr::Closure(c) = e else { return };
                let tries = s.tries;
                s.tries &= core::mem::take(&mut s.is_only_run);
                // Handles are Copy, so capturing by value is always right. What's gone to the background isn't.
                if !s.aside {
                    c.capture = Some(Default::default())
                }
                let names = c.inputs.iter().flat_map(bindings).collect();
                let calls = s.calls;
                s.shadowed(names, |s| s.visit_expr_mut(&mut c.body));
                s.calls = calls;
                s.tries = tries;
            }),
            Expr::Async(_) => self.later(e, |s, e| {
                let Expr::Async(a) = e else { return };
                a.capture = Some(Default::default());
                let outer = core::mem::replace(&mut s.waits, true);
                let tries = core::mem::take(&mut s.tries);
                s.visit_block_mut(&mut a.block);
                (s.waits, s.tries) = (outer, tries);
            }),
            Expr::If(i) => {
                let names = lets(&i.cond);
                let (then, other) = (&i.then_branch, i.else_branch.as_ref().map(|e| &e.1));
                let homes = self.conditions(&mut i.cond, &quote!(#then #other));
                self.branch(&mut i.then_branch, names, &homes);
                if let Some((_, other)) = &mut i.else_branch {
                    self.arm(other, Vec::new(), &homes)
                }
                housed(e, &homes)
            }
            Expr::While(w) => {
                let homes = self.conditions(&mut w.cond, &w.body.to_token_stream());
                self.branch(&mut w.body, lets(&w.cond), &homes);
                housed(e, &homes)
            }
            Expr::Match(m) => {
                let arms = &m.arms;
                let homes = self.borrowing(&mut m.expr, quote!(#(#arms)*));
                for a in &mut m.arms {
                    let names = bindings(&a.pat);
                    if let Some((_, guard)) = &mut a.guard {
                        self.while_borrowed(&homes, |s| s.shadowed(names.clone(), |s| s.visit_expr_mut(guard)))
                    }
                    self.arm(&mut a.body, names, &homes)
                }
                housed(e, &homes)
            }
            Expr::ForLoop(l) => {
                let homes = self.borrowing(&mut l.expr, l.body.to_token_stream());
                // It's gone through until the end, so nothing is over sooner by itself.
                self.while_borrowed(&homes, |s| {
                    s.shadowed(bindings(&l.pat), |s| s.visit_block_mut(&mut l.body))
                });
                housed(e, &homes)
            }
            Expr::Struct(s) => {
                s.fields.iter_mut().for_each(|f| strings(&mut f.expr));
                visit_mut::visit_expr_struct_mut(self, s);
                colons(s)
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
            if m.path.is_ident("write") || m.path.is_ident("writeln") {
                let to = args.first_mut().filter(|a| {
                    self.known(a)
                        .is_some_and(|k| matches!(k.kind, Kind::Signal | Kind::Untracked))
                });
                if let Some(to) = to {
                    *to = parse_quote!(&mut #to)
                }
            }
            args.iter_mut().for_each(|a| self.visit_expr_mut(a));
            m.tokens = args.into_token_stream();
        }
    }
    fn visit_block_mut(&mut self, b: &mut syn::Block) {
        self.block(b, Vec::new())
    }
}

/// The same value, with everything that was only there to work it out gone by then.
fn done(e: &Expr) -> Expr {
    parse_quote_spanned!(e.span()=> { #[allow(clippy::let_unit_value)] let __r = #e; __r })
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
/// `Item { name }` says `name: ..` once that's no longer the name itself.
fn colons(s: &mut syn::ExprStruct) {
    for f in &mut s.fields {
        let same = matches!((&f.expr, &f.member), (Expr::Path(p), syn::Member::Named(n)) if p.path.is_ident(n));
        if !same {
            f.colon_token.get_or_insert_default();
        }
    }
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
        names.iter().for_each(|n| {
            s.add(n, Kind::Signal);
        });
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
    matches!(name, "ease" | "ease_from" | "every" | "storage" | "ctx") || name.starts_with("use_")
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
            "every" => c.args.len() == 1,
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
            .map(|(i, a)| pass(a.clone(), scope, if ours { To::Ours(i < values) } else { To::Hook })),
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
                    Expr::Struct(s) => s.fields.iter_mut().for_each(|f| strings(&mut f.expr)),
                    _ => {}
                }
                visit_mut::visit_expr_mut(self, e);
                if let Expr::Struct(s) = e {
                    colons(s)
                }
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

/// Something that's worked out again whenever what's in it changes.
pub fn expression(e: Expr, scope: &Scope) -> (Expr, Uses) {
    rewrite(e, scope, false)
}
/// Something that's done when it's called.
fn once(e: Expr, scope: &Scope) -> (Expr, Uses) {
    rewrite(e, scope, true)
}
fn rewrite(mut e: Expr, scope: &Scope, once: bool) -> (Expr, Uses) {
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
    r.once = once;
    r.is_only_run = matches!(e, Expr::Closure(_));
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
    let (e, uses) = once(e, scope);
    uses.before(e.into_token_stream())
}

/// A hook's result: names stay handles, but for what it was only given to look at. Whoever gets that back may write to it.
pub fn returned(e: Expr, scope: &Scope) -> TokenStream {
    match e {
        Expr::Tuple(t) => {
            let parts = t.elems.into_iter().map(|e| returned(e, scope));
            quote!((#(#parts),*))
        }
        e if name(&e).is_some_and(|n| scope.given.as_ref().is_some_and(|g| g.contains(n))) => {
            declaration(e, scope, true)
        }
        e if name(&e).is_some_and(|n| scope.get(n).is_some()) => handle(e, scope),
        e => statement(e, scope),
    }
}

/// Something to hand to a component or hook: an existing signal by reference, or a derived one.
pub fn handle(e: Expr, scope: &Scope) -> TokenStream {
    pass(e, scope, To::Prop(false))
}
/// Like `handle`, but fixed values are wrapped in a signal too.
pub fn signal(e: Expr, scope: &Scope) -> TokenStream {
    pass(e, scope, To::Prop(true))
}
/// What something is passed to, and whether it has to be a signal even if it's fixed.
#[derive(Clone, Copy, PartialEq)]
enum To {
    Prop(bool),
    Ours(bool),
    /** Which may be plain Rust, and write to it. */
    Hook,
}
/// How a row that's written to goes back in the list `e`, if that's something with a place of its own.
pub fn put_row(e: &Expr, scope: &Scope) -> Option<TokenStream> {
    let spot = Rewriter::new(scope).spot(e)?;
    let (of, list) = (&spot.of, spot.within(quote!(__v)));
    Some(quote!(move |__i, __r| {
        #[allow(unused_imports)]
        use ::oi_ui::list::{PutNoRow as _, PutRow as _};
        let mut __put = false;
        #of.update(|__v| __put = (&mut #list).put_row(__i, __r));
        __put
    }))
}
/// `mut x` or `mut x.y`: a signal for something else to write to.
pub fn lent(e: Expr, scope: &Scope) -> TokenStream {
    let mut r = Rewriter::new(scope);
    let Some(spot) = r
        .spot(&e)
        .filter(|_| root(&e).is_some_and(|r| scope.get(r) == Some(Kind::Signal)))
    else {
        let why = "only a signal can be `mut`, or part of one: `{mut x}` or `{mut x.y}`";
        return fail(e.span(), why).to_compile_error();
    };
    r.writes(&e);
    let (span, of) = (e.span(), &spot.of);
    if spot.is_whole() {
        return quote_spanned!(span=> ::oi_ui::reactive::Mut(#of));
    }
    // Which one it is can change, so it's found again every time.
    let (from, to) = (spot.within(quote!(#of.it())), spot.within(quote!(__v)));
    quote_spanned!(span=> ::oi_ui::reactive::Mut(::oi_ui::Signal::split(move || ::core::clone::Clone::clone(&#from), move |__r| #of.update(|__v| #to = __r))))
}
fn pass(e: Expr, scope: &Scope, to: To) -> TokenStream {
    // As Rust writes it, which is how hooks are called.
    if let Expr::Reference(r) = &e
        && r.mutability.is_some()
    {
        return lent((*r.expr).clone(), scope);
    }
    let r = Rewriter::new(scope);
    if let Some(s) = r.place(&e) {
        return if to == To::Hook && !r.known(&e).is_some_and(|k| k.mutable) {
            quote_spanned!(e.span()=> { #[allow(unused_imports)] use ::oi_ui::reactive::Apart as _; #s.apart() })
        } else {
            s
        };
    }
    if name(&e).is_some_and(|n| scope.get(n).is_some_and(|k| k != Kind::Untracked)) {
        return e.into_token_stream();
    }
    if let Some(h) = hook(&e, scope) {
        return h;
    }
    if let Expr::Closure(_) = &e {
        return function(e, scope, &quote!(::oi_ui::element::On));
    }
    let (e, uses) = expression(e, scope);
    let e = item(e);
    let only = (to != To::Hook).then(|| quote!(.read_only()));
    uses.before(if uses.reads {
        quote_spanned!(e.span()=> ::oi_ui::Signal::derive(move || #e) #only)
    } else if matches!(to, To::Prop(true) | To::Ours(true)) {
        quote!(::oi_ui::Signal::new(#e).read_only())
    } else {
        e.into_token_stream()
    })
}

/// What a `mut` prop is if it isn't given. One that goes by another prop is a copy that follows it, as that one isn't this one's to write to.
pub fn own(e: Expr, scope: &Scope) -> TokenStream {
    if hook(&e, scope).is_some() || expression(e.clone(), scope).1.reads {
        let own = declaration(e, scope, true);
        quote!(::oi_ui::reactive::Mut(#own))
    } else {
        handle(e, scope)
    }
}

/// Whether it's the same wherever and whenever it's asked for: text, numbers, constants and variants.
pub fn is_literal(e: &Expr) -> bool {
    match e {
        Expr::Lit(ExprLit { lit: Lit::Str(s), .. }) => !s.value().contains('{'),
        Expr::Lit(_) => true,
        Expr::Unary(u) => is_literal(&u.expr),
        Expr::Paren(p) => is_literal(&p.expr),
        Expr::Tuple(t) => t.elems.iter().all(is_literal),
        Expr::Path(p) => {
            let last = p.path.segments.last();
            last.is_some_and(|s| s.ident.to_string().starts_with(char::is_uppercase))
        }
        _ => false,
    }
}

/// Like `handle`, for a prop of `of` by the name that hashes to `prop`. A closure learns what it's given from that.
pub fn prop(e: Expr, scope: &Scope, of: &TokenStream, prop: u64) -> TokenStream {
    if !matches!(&e, Expr::Closure(c) if !c.inputs.is_empty()) {
        return handle(e, scope);
    }
    function(e, scope, &quote!(<<#of as ::oi_ui::element::Takes<#prop, _>>::Prop>))
}
/// A closure as the `On` that `of` is. That's given one thing, so several go in a tuple.
fn function(e: Expr, scope: &Scope, of: &TokenStream) -> TokenStream {
    let Expr::Closure(mut c) = e else {
        return handle(e, scope);
    };
    for p in &c.inputs {
        if let Pat::Type(t) = p
            && let syn::Type::Reference(r) = &*t.ty
            && r.lifetime.is_none()
        {
            let to = r.elem.to_token_stream().to_string().replace("str", "Str");
            return fail(
                r.span(),
                &format!("a function in `ui!` is given values of its own, so this is a `{to}`"),
            )
            .to_compile_error();
        }
    }
    if c.inputs.len() != 1 {
        let inputs = core::mem::take(&mut c.inputs);
        let (names, types): (Vec<Pat>, Vec<syn::Type>) = inputs
            .into_iter()
            .map(|p| match p {
                Pat::Type(t) => (*t.pat, *t.ty),
                p => (p, parse_quote!(_)),
            })
            .unzip();
        c.inputs.push(Pat::Type(parse_quote!((#(#names),*): (#(#types),*))))
    }
    strings(&mut c.body);
    let mut c = once(Expr::Closure(c), scope).0;
    if let Expr::Closure(c) = &mut c {
        copied(&mut c.body)
    }
    quote!(#of::with(#c))
}
/// What a function in `ui!` is given becomes what it takes, as with props. A number is already whichever kind that is.
fn argument(e: &Expr) -> TokenStream {
    if is_literal(e) && !matches!(e, Expr::Lit(ExprLit { lit: Lit::Str(_), .. })) {
        e.to_token_stream()
    } else {
        quote_spanned!(e.span()=> ::core::convert::Into::into(#e))
    }
}
/// The type of a prop. `Fn(f32) -> Str` is one here, though in Rust it's only something that others can be.
pub fn typed(ty: TokenStream) -> syn::Result<Type> {
    if !ty.clone().into_iter().next().is_some_and(|t| t.to_string() == "Fn") {
        return syn::parse2(ty);
    }
    let of: syn::TraitBound = syn::parse2(ty)?;
    let Some(syn::PathArguments::Parenthesized(a)) = of.path.segments.last().map(|s| &s.arguments) else {
        return Err(fail(of.span(), "expected what it's given, as in `Fn(f32) -> Str`"));
    };
    let given = a.inputs.iter();
    let given = if a.inputs.len() == 1 {
        quote!(#(#given)*)
    } else {
        quote!((#(#given),*))
    };
    let back = match &a.output {
        syn::ReturnType::Type(_, ty) => quote!(#ty),
        syn::ReturnType::Default => quote!(()),
    };
    Ok(parse_quote_spanned!(of.span()=> ::oi_ui::element::On<#given, #back>))
}

/// The right side of `untracked mut x := ..`, which is only gone by at the start.
pub fn remembered(e: Expr, scope: &Scope) -> TokenStream {
    let span = e.span();
    let (e, uses) = once(e, scope);
    let e = item(e);
    uses.before(quote_spanned!(span=> {
        #[allow(clippy::redundant_closure)]
        let __v = ::oi_ui::reactive::untrack(|| #e);
        ::oi_ui::reactive::Untracked::new(__v)
    }))
}

/// The right side of `:=`. What isn't `mutable` is never written to.
pub fn declaration(e: Expr, scope: &Scope, mutable: bool) -> TokenStream {
    if let Some(h) = hook(&e, scope) {
        // What's in context may only be there to look at.
        return match &e {
            Expr::Call(c) if mutable && name(&c.func).is_some_and(|n| n == "ctx") => {
                let of = &c.args;
                quote_spanned!(c.span()=> ::oi_ui::reactive::ctx_mut::<#of>())
            }
            _ => h,
        };
    }
    let list = matches!(e, Expr::Array(_));
    let (e, uses) = expression(e, scope);
    let e = item(e);
    let e = if list {
        quote!(::oi_ui::List::from(#e))
    } else {
        e.into_token_stream()
    };
    // Whoever gets what a hook hands back may write to it.
    let only = (!mutable && scope.given.is_none()).then(|| quote!(.read_only()));
    uses.before(if uses.reads {
        quote_spanned!(e.span()=> ::oi_ui::Signal::derive(move || #e) #only)
    } else {
        quote_spanned!(e.span()=> ::oi_ui::Signal::new(#e) #only)
    })
}
