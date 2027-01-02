//! `ui!`: components, hooks and markup, compiled to plain Rust items. See the README for the syntax.
mod markup;
mod parse;
mod rewrite;

use parse::{Tokens, fail};
use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::{format_ident, quote};
use rewrite::{Kind, Scope, Writes};
use std::rc::Rc;
use syn::{Pat, Type, spanned::Spanned};

#[proc_macro]
pub fn ui(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let mut t = Tokens::new(input.into());
    let mut out = TokenStream::new();
    while !t.done() {
        match definition(&mut t) {
            Ok(d) => out.extend(d),
            // Report it, then carry on with the next definition so its names still resolve.
            Err(e) => {
                out.extend(e.to_compile_error());
                while !t.done() && !t.at_definition() {
                    t.next();
                }
            }
        }
    }
    out.into()
}

struct Param {
    name: Ident,
    ty: Type,
    kind: Kind,
    /** Whether it's written to, which whoever passes it then has to say too. */
    mutable: Option<syn::Token![mut]>,
    default: Option<TokenStream>,
}

fn definition(t: &mut Tokens) -> syn::Result<TokenStream> {
    let mut attrs = TokenStream::new();
    while t.punct("#") {
        attrs.extend(t.next());
        attrs.extend(t.next())
    }
    if !t.at_definition() {
        return Err(fail(
            t.span(),
            "expected a component (`Name =`), a hook (`use_name(..) -> Type =`), an `enum` or a `struct`",
        ));
    }
    if t.at_type().is_some() {
        return own_type(attrs, t);
    }
    let name = t.ident()?;
    // Without it, calling one would hand it values, and make it again whenever they changed.
    let named = name.to_string();
    if !named.starts_with(char::is_uppercase) && !named.starts_with("use_") {
        return Err(fail(
            name.span(),
            &format!("hooks start with `use_`, so `ui!` can tell them from plain functions: `use_{named}`"),
        ));
    }
    let params = match t.group('(') {
        Some(g) => self::params(g)?,
        None => Vec::new(),
    };
    let ret = if t.eat("->") {
        Some(t.until(|t| t.punct("=")))
    } else {
        None
    };
    t.expect("=")?;
    let mut body = Tokens::empty(name.span());
    while !t.done() && !t.at_definition() && !(t.first_on_line() && t.punct("#")) {
        let Some(token) = t.next() else { break };
        body.push(token)
    }

    let is_component = name.to_string().starts_with(char::is_uppercase);
    let mut scope = Scope::default();
    let mut writes = Vec::new();
    for p in &params {
        let mutable = p.mutable.map(|_| p.name.clone());
        writes.push(scope.add_among(&p.name, p.kind, mutable.as_slice()))
    }
    if !is_component {
        let given = params.iter().filter(|p| p.mutable.is_none() && p.kind == Kind::Signal);
        scope.given = Some(given.map(|p| p.name.clone()).collect())
    }
    if is_component {
        scope.add(&Ident::new("children", Span::call_site()), Kind::Ui);
    }
    let shadowed = params.iter().any(|p| p.name == "space");
    if !shadowed {
        scope.add(&Ident::new("space", Span::call_site()), Kind::Space);
    }
    let uses_space = !shadowed && body.mentions("space");
    let uses_children = body.mentions("children");
    let body = statements(&mut body, &mut scope, is_component)?;
    let checks = writes.iter().map(|w| w.check());
    let body = quote!(#(#checks)* #body);
    let space = uses_space.then(|| {
        let s = Ident::new("space", name.span());
        quote!(let #s = ::oi_ui::element::space();)
    });

    if !is_component {
        let args = params.iter().map(|p| {
            let (n, ty) = (&p.name, &p.ty);
            if p.mutable.is_some() {
                quote!(#n: impl ::oi_ui::reactive::IntoMut<#ty>)
            } else if p.kind == Kind::Signal {
                quote!(#n: impl ::core::convert::Into<::oi_ui::Signal<#ty>>)
            } else {
                quote!(#n: #ty)
            }
        });
        let into = params.iter().filter(|p| p.kind == Kind::Signal).map(|p| {
            let (n, ty, m) = (&p.name, &p.ty, &p.mutable);
            let v = if m.is_some() {
                quote!(::oi_ui::reactive::IntoMut::signal(#n))
            } else {
                quote!(#n.into())
            };
            quote!(let #m #n: ::oi_ui::Signal<#ty> = #v;)
        });
        if let Some(p) = params.iter().find(|p| p.default.is_some()) {
            return Err(fail(
                p.name.span(),
                "hook parameters can't have defaults, because hooks are plain Rust functions",
            ));
        }
        let ret = ret.map(|r| quote!(-> #r));
        return Ok(quote!(#attrs pub fn #name(#(#args),*) #ret { #(#into)* #space #body }));
    }
    if ret.is_some() {
        return Err(fail(
            name.span(),
            "components always return interface, so they have no return type",
        ));
    }

    // Which required props are set is tracked in the type, so forgetting one is a compile error.
    let required: Vec<_> = params.iter().filter(|p| p.default.is_none()).collect();
    let flag = |p: &Param| format_ident!("has_{}", p.name);
    let flags: Vec<_> = required.iter().map(|p| flag(p)).collect();
    let (on, off) = (
        flags.iter().map(|_| quote!(true)).collect::<Vec<_>>(),
        flags.iter().map(|_| quote!(false)).collect::<Vec<_>>(),
    );
    let field_ty = |p: &Param| {
        let ty = &p.ty;
        if p.kind == Kind::Signal {
            quote!(::oi_ui::Signal<#ty>)
        } else {
            quote!(#ty)
        }
    };
    let names: Vec<_> = params.iter().map(|p| &p.name).collect();
    let types: Vec<_> = params.iter().map(field_ty).collect();
    let setters = params.iter().map(|p| {
        let (n, ty) = (&p.name, field_ty(p));
        let after = flags.iter().map(|f| if *f == flag(p) { quote!(true) } else { quote!(#f) });
        let others = names.iter().filter(|o| **o != n);
        let of = &p.ty;
        let (arg, v) = if p.mutable.is_some() {
            (quote!(impl ::oi_ui::reactive::IntoMut<#of>), quote!(::oi_ui::reactive::IntoMut::signal(v)))
        } else if p.kind == Kind::Signal {
            (quote!(impl ::core::convert::Into<#ty>), quote!(::oi_ui::reactive::given(v)))
        } else {
            (quote!(#ty), quote!(v))
        };
        quote!(pub fn #n(self, v: #arg) -> #name<#(#after),*> { #name { #n: Some(#v), #(#others: self.#others,)* __children: self.__children } })
    });
    let unpack = params.iter().map(|p| {
        let (n, ty, m) = (&p.name, field_ty(p), &p.mutable);
        match &p.default {
            Some(d) if m.is_some() => {
                quote!(let #m #n: #ty = self.#n.unwrap_or_else(|| ::oi_ui::reactive::IntoMut::signal(#d));)
            }
            Some(d) if p.kind == Kind::Signal => {
                quote!(let #n: #ty = self.#n.unwrap_or_else(|| ::oi_ui::reactive::given(#d));)
            }
            Some(d) => quote!(let #n: #ty = self.#n.unwrap_or_else(|| ::core::convert::Into::into(#d));),
            None => quote!(let #m #n: #ty = self.#n.expect("it compiles only with this given");),
        }
    });
    // The type is said twice, as only then may it be private.
    let takes = params.iter().filter(|p| p.kind != Kind::Ui).map(|p| {
        let (h, ty) = (markup::hash(&p.name.to_string()), &p.ty);
        quote!(impl ::oi_ui::element::Takes<#h, #ty> for #name<#(#on),*> { type Prop = #ty; })
    });
    let children = Ident::new("children", Span::call_site());
    let children = uses_children
        .then(|| quote!(let #children = self.__children.unwrap_or_else(|| ::oi_ui::element::Ui::new(|| ()));));
    Ok(quote! {
        #attrs #[allow(non_upper_case_globals)]
        pub struct #name<#(const #flags: bool = true),*> { #(#names: ::core::option::Option<#types>,)* __children: ::core::option::Option<::oi_ui::element::Ui> }
        impl #name<#(#off),*> { pub fn props() -> Self { #name { #(#names: None,)* __children: None } } }
        #[allow(non_upper_case_globals)]
        impl<#(const #flags: bool),*> #name<#(#flags),*> {
            #(#setters)*
            pub fn children(self, v: ::oi_ui::element::Ui) -> Self { Self { __children: Some(v), ..self } }
        }
        #(#takes)*
        impl ::oi_ui::element::Component for #name<#(#on),*> {
            #[allow(unused_variables, clippy::clone_on_copy)] // What's read is copied out, whatever it is.
            fn build(self) {
                #(#unpack)*
                #children
                #space #body
            }
        }
    })
}

/// An `enum` or a `struct`. What a signal holds is copied out when it's read, and compared when it's written. So that comes with it.
fn own_type(attrs: TokenStream, t: &mut Tokens) -> syn::Result<TokenStream> {
    let mut all = attrs;
    while let Some(next) = t.next() {
        let last = matches!(&next, TokenTree::Punct(p) if p.as_char() == ';')
            || matches!(&next, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
        all.extend([next]);
        if last {
            break;
        }
    }
    let item: syn::DeriveInput = syn::parse2(all)?;
    let mut has = Vec::new();
    for a in item.attrs.iter().filter(|a| a.path().is_ident("derive")) {
        a.parse_nested_meta(|m| {
            has.extend(m.path.segments.last().map(|s| s.ident.to_string()));
            Ok(())
        })?
    }
    let adds = [
        ("Clone", quote!(::core::clone::Clone)),
        ("PartialEq", quote!(::core::cmp::PartialEq)),
    ];
    let adds = adds
        .iter()
        .filter(|(name, _)| !has.iter().any(|h| h == name))
        .map(|a| &a.1);
    Ok(quote!(#[derive(#(#adds),*)] #item))
}

fn params(mut t: Tokens) -> syn::Result<Vec<Param>> {
    let mut out: Vec<Param> = Vec::new();
    while !t.done() {
        let mutable = t.eat_mut();
        let name = t.ident()?;
        let ty = if t.eat(":") {
            let tokens = t.until_type_end();
            Some(rewrite::typed(tokens)?)
        } else {
            None
        };
        let default = if t.eat("=") {
            Some(Tokens::new(t.until(|t| t.punct(","))))
        } else {
            None
        };
        t.eat(",");
        let ty = match (ty, &default) {
            (Some(ty), _) => ty,
            (None, Some(d)) => d
                .literal_type()
                .ok_or_else(|| fail(name.span(), "this prop needs a type, like `name: Str = ..`"))?,
            (None, None) => {
                return Err(fail(
                    name.span(),
                    "props need a type (`name: Str`) or a default (`name = 0`)",
                ));
            }
        };
        let kind = Kind::of(&ty);
        if mutable.is_some() && kind != Kind::Signal {
            return Err(fail(name.span(), ONLY_SIGNALS));
        }
        let mut scope = Scope::default();
        for p in &out {
            scope.add(&p.name, p.kind);
        }
        let default = default.map(|mut d| match mutable {
            Some(_) => syn::Result::Ok(rewrite::own(syn::parse2(d.rest())?, &scope)),
            None => {
                let given = d.rest();
                let shared = kind == Kind::Signal && syn::parse2(given.clone()).is_ok_and(|e| rewrite::is_literal(&e));
                let d = markup::handle(&mut Tokens::new(given), &scope)?;
                Ok(if shared { quote!(::oi_ui::constant!(#ty, #d)) } else { d })
            }
        });
        let default = default.transpose()?;
        out.push(Param {
            name,
            ty,
            kind,
            mutable,
            default,
        });
    }
    Ok(out)
}

const ONLY_SIGNALS: &str = "only signals can be `mut`, and callbacks and markup aren't";

/// `x := ..` declarations, then the markup or, for hooks, the returned value.
fn statements(t: &mut Tokens, scope: &mut Scope, component: bool) -> syn::Result<TokenStream> {
    let mut out = TokenStream::new();
    // What's been declared, and what can write to that, which goes in between once the rest is known.
    let mut declared: Vec<(TokenStream, Vec<Rc<Writes>>)> = Vec::new();
    // Names that aren't there yet, and the awaited values each comes from. Declarations are lazy, so they can
    // go ahead of what they use, which lets every `await` start as soon as its own inputs are there.
    // The first thing that isn't a declaration needs all of them.
    let mut late: Vec<(String, Vec<Ident>)> = Vec::new();
    let mut tasks: Vec<Ident> = Vec::new();
    while !t.done() {
        let mut needs: Vec<Ident> = Vec::new();
        if !late.is_empty() {
            let Some((next, eager)) = t.declaration() else { break };
            for (name, from) in &late {
                if next.mentions(name) {
                    for i in from {
                        if !needs.contains(i) {
                            needs.push(i.clone())
                        }
                    }
                }
            }
            if eager && !needs.is_empty() {
                break;
            }
        }
        if t.declares() {
            let untracked = t.untracked();
            let pat = t.until(|t| t.punct(":"));
            t.expect(":")?;
            let ty = if t.punct("=") {
                None
            } else {
                Some(t.until(|t| t.punct(":") && t.punct_at(1, "=")))
            };
            if ty.is_some() {
                t.expect(":")?;
            }
            t.expect("=")?;
            let pat = syn::parse::Parser::parse2(Pat::parse_single, pat)?;
            let mutable = rewrite::mutable(&pat);
            if let Some(at) = untracked {
                if !matches!(&pat, Pat::Ident(p) if p.mutability.is_some()) {
                    return Err(fail(
                        at,
                        "only one thing that's `mut` can be untracked, `untracked mut x := ..`: the rest never changes on its own",
                    ));
                }
                let e = t.expression();
                if e.is_empty() {
                    return Err(fail(pat.span(), "expected a value after `:=`"));
                }
                let value = rewrite::remembered(syn::parse2(e)?, scope);
                let writes = scope.add_among(&mutable[0], Kind::Untracked, &mutable);
                let ty = ty.map(|ty| quote!(: ::oi_ui::reactive::Untracked<#ty>));
                out.extend(quote!(let #pat #ty = #value;));
                declared.push((core::mem::take(&mut out), vec![writes]));
                continue;
            }
            let ty = ty.map(|ty| quote!(: ::oi_ui::Signal<#ty>));
            let mut writes = Vec::new();
            let value = if t.punct("<") {
                if let Some(n) = mutable.first() {
                    return Err(fail(n.span(), ONLY_SIGNALS));
                }
                let e = markup::element(t, scope)?;
                rewrite::bindings(&pat).iter().for_each(|b| {
                    scope.add(b, Kind::Ui);
                });
                quote!(::oi_ui::element::Ui::new(move || { #e }))
            } else {
                let tokens = t.expression();
                if tokens.is_empty() {
                    return Err(fail(pat.span(), "expected a value after `:=`"));
                }
                if tokens
                    .clone()
                    .into_iter()
                    .next()
                    .is_some_and(|t| t.to_string() == "await")
                {
                    let Pat::Ident(name) = &pat else {
                        return Err(fail(pat.span(), "an awaited value goes in one name"));
                    };
                    if !component {
                        return Err(fail(
                            pat.span(),
                            "hooks can't `await`; do it in the component and pass the value",
                        ));
                    }
                    // What fails goes to the nearest `failed`.
                    let (start, work) = match syn::parse2(tokens.into_iter().skip(1).collect())? {
                        syn::Expr::Try(t) => (quote!(attempt), *t.expr),
                        e => (quote!(start), e),
                    };
                    let work = rewrite::alone(work, scope);
                    let task = format_ident!("__{}", name.ident);
                    out.extend(quote!(
                        let #task = ::oi_ui::task::#start(move || ::oi_ui::task::Is::Here #(.and(::oi_ui::task::is(#needs)))*, move || #work);
                        let #pat #ty = ::oi_ui::task::value(#task);
                    ));
                    needs.push(task.clone());
                    tasks.push(task);
                    let writes = scope.add_among(&name.ident, Kind::Signal, &mutable);
                    declared.push((core::mem::take(&mut out), vec![writes]));
                    late.push((name.ident.to_string(), needs));
                    continue;
                }
                if parse::gives_markup(tokens.clone()) {
                    return Err(fail(
                        pat.span(),
                        "what gives markup is a component, and those go next to this one: `Name(prop: Type) = <..>`",
                    ));
                }
                let e: syn::Expr = syn::parse2(tokens)?;
                let from = scope.lists(&e);
                let filtered = matches!(e, syn::Expr::MethodCall(_) | syn::Expr::If(_) | syn::Expr::Match(_));
                // `save := || ..` is a callback, usable by name wherever one is wanted.
                let (kind, v) = if matches!(e, syn::Expr::Closure(_)) {
                    (Kind::Callback, rewrite::handle(e, scope))
                } else {
                    (Kind::Signal, rewrite::declaration(e, scope, !mutable.is_empty()))
                };
                if let Some(n) = mutable.first().filter(|_| kind != Kind::Signal) {
                    return Err(fail(n.span(), ONLY_SIGNALS));
                }
                rewrite::bindings(&pat).iter().for_each(|b| {
                    let from = if filtered { from.clone() } else { Vec::new() };
                    writes.push(scope.add_filtered(b, kind, &mutable, from));
                    if !needs.is_empty() {
                        late.push((b.to_string(), needs.clone()))
                    }
                });
                v
            };
            out.extend(quote!(let #pat #ty = #value;));
            declared.push((core::mem::take(&mut out), writes));
        } else if t.punct("<") || (component && (t.word("if") || t.word("for") || t.word("match") || t.at_brace())) {
            out.extend(markup::child(t, scope)?);
        } else {
            let tokens = t.expression();
            if tokens.is_empty() {
                return Err(fail(t.span(), "unexpected token"));
            }
            let last = t.done() && !component;
            let e: syn::Expr = syn::parse2(tokens)?;
            // A hook hands back the signals themselves, not their current values.
            let e = if last {
                rewrite::returned(e, scope)
            } else {
                rewrite::statement(e, scope)
            };
            out.extend(if last { e } else { quote!(#e;) });
        }
    }
    if !tasks.is_empty() {
        let rest = statements(t, scope, component)?;
        out.extend(quote!(::oi_ui::element::ready(move || ::oi_ui::task::Is::Here #(.and(::oi_ui::task::is(#tasks)))*, move || { #rest });));
    }
    let declared = declared.iter().map(|(made, writes)| {
        let checks = writes.iter().map(|w| w.check());
        quote!(#made #(#checks)*)
    });
    Ok(quote!(#(#declared)* #out))
}

pub(crate) fn snake(i: &Ident) -> Ident {
    let mut s = String::new();
    for c in i.to_string().chars() {
        if c.is_uppercase() {
            s.push('_')
        }
        s.extend(c.to_lowercase())
    }
    if s.starts_with('_') {
        s.remove(0);
    }
    Ident::new(&s, i.span())
}

/// Has a type of yours go to the background and back: see `background`.
#[proc_macro_derive(Sent)]
pub fn sent(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let t = syn::parse_macro_input!(input as syn::DeriveInput);
    let (name, mut on) = (&t.ident, t.generics.clone());
    for p in on.type_params_mut() {
        p.bounds.push(syn::parse_quote!(::oi_ui::Sent))
    }
    // What each way it can be is called, and what's in that.
    let ways: Vec<(TokenStream, &syn::Fields)> = match &t.data {
        syn::Data::Struct(s) => vec![(quote!(Self), &s.fields)],
        syn::Data::Enum(e) => e
            .variants
            .iter()
            .map(|v| {
                let name = &v.ident;
                (quote!(Self::#name), &v.fields)
            })
            .collect(),
        syn::Data::Union(_) => {
            return fail(name.span(), "a union can't say what's in it")
                .to_compile_error()
                .into();
        }
    };
    let (mut puts, mut gets) = (Vec::new(), Vec::new());
    for (n, (way, fields)) in ways.iter().enumerate() {
        let n = n as u32;
        let at = || fields.members();
        let as_ = || (0..fields.len()).map(|i| quote::format_ident!("__{i}"));
        let (a, b, c) = (at(), as_(), as_());
        puts.push(quote!(#way { #(#a: #b),* } => { ::oi_ui::Sent::put(&#n, __to); #(::oi_ui::Sent::put(#c, __to);)* }));
        let a = at();
        gets.push(quote!(#n => #way { #(#a: ::oi_ui::Sent::get(__from)?),* }));
    }
    let put = if puts.is_empty() {
        quote!(match *self {})
    } else {
        quote!(match self { #(#puts)* })
    };
    let (on, of, which) = on.split_for_impl();
    quote! {
        #[allow(unreachable_code, unused_variables)] // There may be nothing it can be.
        impl #on ::oi_ui::Sent for #name #of #which {
            fn put(&self, __to: &mut ::oi_ui::__Vec<u8>) { #put }
            fn get(__from: &mut &[u8]) -> ::core::option::Option<Self> {
                ::core::option::Option::Some(match <u32 as ::oi_ui::Sent>::get(__from)? { #(#gets,)* _ => return ::core::option::Option::None })
            }
        }
    }
    .into()
}
