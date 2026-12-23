//! Tags, text and control flow.
use crate::{parse::{Tokens, fail}, rewrite::{self, Kind, Part, Scope, interpolate}, snake};
use proc_macro2::{Ident, Span, TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::{Expr, LitStr, Pat, parse::Parser, spanned::Spanned};

/// Children up to the closing tag or the end of the block.
pub fn children(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let mut out = TokenStream::new();
    while !t.done() && !t.punct("</") { out.extend(child(t, scope)?) }
    Ok(out)
}

pub fn child(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    if t.punct("<") { return element(t, scope) }
    if t.word("if") { return branch_if(t, scope) }
    if t.word("match") { return branch_match(t, scope) }
    if t.word("for") { return each(t, scope) }
    if let Some(mut g) = t.group('{') {
        if g.punct("<") { return children(&mut g, scope) }
        let e = handle(&mut g, scope)?;
        return Ok(quote_spanned!(e.span()=> ::oi_ui::element::IntoChild::place(#e);));
    }
    if let Some(s) = string(t) {
        let v = value(interpolate(&[Part::Text(s)])?, scope);
        return Ok(quote!(::oi_ui::element::text(#v);));
    }
    Err(fail(t.span(), "expected a tag, a string, `{value}`, `if`, `match` or `for`"))
}

fn string(t: &mut Tokens) -> Option<LitStr> {
    let Some(TokenTree::Literal(l)) = t.peek(0) else { return None };
    let s = syn::parse2(l.to_token_stream()).ok()?;
    t.next();
    Some(s)
}

/// A value being passed along: markup becomes a slot, signals go by reference, the rest is derived.
pub fn handle(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    if t.punct("<") {
        let c = children(t, scope)?;
        return Ok(quote!(::oi_ui::element::Ui::new(move || { #c })));
    }
    Ok(rewrite::handle(syn::parse2(t.rest())?, scope))
}

/// A prop's `Val`: fixed when nothing in it can change.
fn value(e: Expr, scope: &Scope) -> TokenStream {
    let (e, uses) = rewrite::expression(e, scope);
    let span = e.span();
    uses.before(if uses.reads || (uses.calls && !is_text(&e)) { quote_spanned!(span=> ::oi_ui::element::Val::of(move || ::core::convert::Into::into(#e))) }
    else { quote_spanned!(span=> ::oi_ui::element::Val::Is(::core::convert::Into::into(#e))) })
}
fn is_text(e: &Expr) -> bool { matches!(e, Expr::Call(c) if c.args.len() == 1 && matches!(c.args[0], Expr::Lit(_))) }

const TAGS: [&str; 9] = ["v", "h", "text", "input", "textarea", "icon", "img", "fill", "stroke"];
/// Props bound to a signal, written as well as read.
const BOUND: [&str; 6] = ["value", "selection", "hover", "press", "focus", "focus_ring"];
/// Props that take markup.
const MARKUP: [&str; 1] = ["fallback"];

pub fn element(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let open = t.span();
    t.expect("<")?;
    let path = t.path();
    let path: syn::Path = syn::parse2(path).map_err(|_| fail(open, "expected a tag name after `<`"))?;
    let name = path.segments.last().unwrap().ident.clone();
    let tag = path.get_ident().map(Ident::to_string).unwrap_or_default();

    if tag == "provide" {
        let mut v = Tokens::new(t.until(|t| t.punct(">")));
        t.expect(">")?;
        if let Some(g) = v.group('{') { v = g }
        let h = rewrite::signal(syn::parse2(v.rest())?, scope);
        let kids = close(t, scope, &name)?;
        return Ok(quote!(::oi_ui::element::provide_to(#h, move || { #kids });));
    }

    let builtin = TAGS.contains(&tag.as_str());
    let mut props = TokenStream::new();
    while !t.punct(">") && !t.punct("/>") {
        if t.done() { return Err(fail(name.span(), "this tag is never closed")) }
        let raw = t.ident().map_err(|_| fail(t.span(), "expected a prop, `>` or `/>`"))?;
        let mut prop = snake(&raw);
        let v = if builtin {
            if tag == "stroke" && prop == "align" { prop = Ident::new("edge", prop.span()) }
            if tag == "img" && prop == "alt" { prop = Ident::new("label", prop.span()) }
            builtin_value(t, scope, &prop)?
        } else if t.eat("=") {
            component_value(t, scope)?
        } else if scope.get(&prop).is_some() { quote!(#prop) } else { quote!(true) };
        props.extend(quote_spanned!(prop.span()=> .#prop(#v)));
    }

    if builtin {
        if tag == "textarea" { props.extend(quote!(.multiline(::oi_ui::element::Val::Is(true)))) }
        let kind = format_ident!("{}", { let mut c = if tag == "textarea" { "input".into() } else { tag.clone() }; c[..1].make_ascii_uppercase(); c }, span = name.span());
        let kids = if t.eat("/>") { TokenStream::new() } else {
            t.expect(">")?;
            if tag == "text" {
                let mut parts = Vec::new();
                while !t.punct("</") {
                    if let Some(s) = string(t) { parts.push(Part::Text(s)) }
                    else if let Some(mut g) = t.group('{') { parts.push(Part::Expr(syn::parse2(g.rest())?)) }
                    else { return Err(fail(t.span(), "`text` holds strings and `{values}`; use `v` or `h` to hold tags")) }
                }
                t.expect("</>")?;
                let v = value(interpolate(&parts)?, scope);
                props.extend(quote!(.label(#v)));
                TokenStream::new()
            } else { close(t, scope, &name)? }
        };
        return Ok(quote!(::oi_ui::element::el(::oi_ui::element::Kind::#kind, <::oi_ui::element::Props as ::core::default::Default>::default() #props, move || { #kids });));
    }

    // Lowercase tags beyond the primitives are the default component set.
    let path = if tag.starts_with(char::is_lowercase) {
        let mut n = String::new();
        for part in tag.split('_') { n.push_str(&part[..1].to_uppercase()); n.push_str(&part[1..]) }
        let n = Ident::new(&n, name.span());
        quote!(::oi_ui::kit::#n)
    } else { path.to_token_stream() };
    if !t.eat("/>") {
        t.expect(">")?;
        let kids = close(t, scope, &name)?;
        if !kids.is_empty() { props.extend(quote!(.children(::oi_ui::element::Ui::new(move || { #kids })))) }
    }
    Ok(quote_spanned!(name.span()=> ::oi_ui::element::component(#path::props() #props);))
}

fn close(t: &mut Tokens, scope: &Scope, name: &Ident) -> syn::Result<TokenStream> {
    let kids = children(t, scope)?;
    if !t.eat("</>") { return Err(fail(name.span(), &format!("`<{name}>` is missing its `</>`"))) }
    Ok(kids)
}

fn component_value(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    if let Some(mut g) = t.group('{') {
        if g.punct("<") { return handle(&mut g, scope) }
        let mut e = syn::parse2(g.rest())?;
        rewrite::words(&mut e, scope, &|i| syn::parse_quote!(::oi_ui::element::kw::#i));
        return Ok(rewrite::handle(e, scope))
    }
    if let Some(s) = string(t) { return Ok(rewrite::handle(interpolate(&[Part::Text(s)])?, scope)) }
    let minus = t.eat("-").then(|| quote!(-));
    match t.next() {
        Some(TokenTree::Literal(l)) => Ok(quote!(#minus #l)),
        Some(TokenTree::Ident(i)) if i == "true" || i == "false" => Ok(quote!(#i)),
        Some(TokenTree::Ident(i)) => Ok(quote!(::oi_ui::element::kw::#i)),
        t => Err(fail(t.map_or(Span::call_site(), |t| t.span()), "expected a value; wrap expressions in `{}`")),
    }
}

fn builtin_value(t: &mut Tokens, scope: &Scope, prop: &Ident) -> syn::Result<TokenStream> {
    let p = prop.to_string();
    let is = |v: TokenStream| quote!(::oi_ui::element::Val::Is(#v));
    let colour = matches!(p.as_str(), "color" | "bg" | "ink" | "border_color");
    // Tokens come from whichever set is in scope, so an app's own set wins and typos don't compile.
    let tokens = if colour { Some("Palette") } else if p == "r" { Some("Radii") } else if p == "style" { Some("Type") } else { None };
    let tokens = tokens.map(|t| Ident::new(t, Span::call_site()));
    if !t.eat("=") { return Ok(is(quote!(true))) }
    if let Some(mut g) = t.group('{') {
        if p.starts_with("on_") || BOUND.contains(&p.as_str()) || MARKUP.contains(&p.as_str()) { return handle(&mut g, scope) }
        let mut e = syn::parse2(g.rest())?;
        let Some(tokens) = tokens else {
            rewrite::words(&mut e, scope, &|i| syn::parse_quote!(::oi_ui::element::kw::#i));
            return Ok(value(e, scope))
        };
        let used = core::cell::Cell::new(false);
        rewrite::words(&mut e, scope, &|i| { used.set(true); let key = i.to_string(); syn::parse_quote!(__tokens.at(#key, |v| &v.#i, |v| &mut v.#i).get()) });
        let v = value(e, scope);
        return Ok(if used.get() { quote!({ let __tokens = ::oi_ui::reactive::ctx::<#tokens>(); #v }) } else { v });
    }
    if let Some(s) = string(t) {
        if !colour { return Ok(value(interpolate(&[Part::Text(s)])?, scope)) }
        let digits = s.value().strip_prefix('#').map(|d| if d.len() == 6 { format!("{d}ff") } else { d.to_string() });
        let hex = digits.filter(|d| d.len() == 8).and_then(|d| u32::from_str_radix(&d, 16).ok());
        let hex = hex.ok_or_else(|| fail(s.span(), "colours are `#rrggbb` or `#rrggbbaa`"))?;
        return Ok(is(quote!(::oi_ui::Color::hex(#hex))));
    }
    let minus = t.eat("-").then(|| quote!(-));
    match t.next() {
        Some(TokenTree::Literal(l)) => {
            if !t.eat("%") { return Ok(is(quote!(::core::convert::Into::into(#minus #l)))) }
            let n: f32 = l.to_string().parse().map_err(|_| fail(l.span(), "expected a number"))?;
            Ok(is(quote!(::oi_ui::element::Len::Pct(#n / 100.0))))
        }
        Some(TokenTree::Ident(i)) => {
            if i == "true" || i == "false" { return Ok(is(quote!(#i))) }
            let Some(tokens) = tokens else {
                let i = if p == "edge" && i == "center" { Ident::new("middle", i.span()) } else { i };
                return Ok(is(quote!(::oi_ui::element::kw::#i)));
            };
            let key = i.to_string();
            Ok(quote!({
                let __tokens = ::oi_ui::reactive::ctx::<#tokens>();
                ::oi_ui::element::Val::of(move || __tokens.at(#key, |v| &v.#i, |v| &mut v.#i).get())
            }))
        }
        t => Err(fail(t.map_or(prop.span(), |t| t.span()), "expected a value; wrap expressions in `{}`")),
    }
}

/// `if` chains. Each arm is `(pattern it tests, what it tests, body)`.
fn branch_if(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let (mut hooks, mut keys, mut arms) = (TokenStream::new(), TokenStream::new(), TokenStream::new());
    let mut n = 0usize;
    loop {
        t.eat_word("if");
        let mut inner = scope.clone();
        let mut binds = TokenStream::new();
        if t.eat_word("let") {
            let pat = Pat::parse_multi.parse2(t.until(|t| t.punct("=") && !t.punct("==")))?;
            t.expect("=")?;
            let of = t.until(Tokens::at_brace);
            let (of, uses) = rewrite::expression(syn::parse2(of)?, scope);
            hooks.extend(uses.hooks);
            keys.extend(quote!(if let #pat = #of { #n } else));
            binds = bind(&pat, &of, None, &mut inner);
        } else {
            let cond = t.until(Tokens::at_brace);
            let (cond, uses) = rewrite::expression(syn::parse2(cond)?, scope);
            hooks.extend(uses.hooks);
            keys.extend(quote!(if #cond { #n } else));
        }
        let mut body = t.group('{').ok_or_else(|| fail(t.span(), "expected `{`"))?;
        let body = children(&mut body, &inner)?;
        arms.extend(quote!(#n => { #binds #body }));
        n += 1;
        if !t.eat_word("else") { keys.extend(quote!({ #n })); break }
        if t.word("if") { continue }
        let mut body = t.group('{').ok_or_else(|| fail(t.span(), "expected `{` or `if`"))?;
        let body = children(&mut body, scope)?;
        keys.extend(quote!({ #n }));
        arms.extend(quote!(#n => { #body }));
        break;
    }
    Ok(quote!({ #hooks ::oi_ui::element::branch(#[allow(unused_variables, irrefutable_let_patterns)] move || #keys, move |__arm| match __arm { #arms _ => {} }); }))
}

fn branch_match(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    t.eat_word("match");
    let of = t.until(Tokens::at_brace);
    let (of, uses) = rewrite::expression(syn::parse2(of)?, scope);
    let mut g = t.group('{').ok_or_else(|| fail(t.span(), "expected `{`"))?;
    let (mut keys, mut arms) = (TokenStream::new(), TokenStream::new());
    let mut n = 0usize;
    while !g.done() {
        let pat = Pat::parse_multi_with_leading_vert.parse2(g.until(|t| t.punct("=>") || t.word("if")))?;
        let mut plain = scope.clone();
        plain.forget(&rewrite::bindings(&pat));
        let guard = if g.eat_word("if") { let e = g.until(|t| t.punct("=>")); let e = rewrite::alone(syn::parse2(e)?, &plain); Some(quote!(if #e)) } else { None };
        g.expect("=>")?;
        keys.extend(quote!(#pat #guard => #n,));
        let mut inner = scope.clone();
        let binds = bind(&pat, &of, guard, &mut inner);
        let body = if g.at_brace() { children(&mut g.group('{').unwrap(), &inner)? } else { child(&mut g, &inner)? };
        g.eat(",");
        arms.extend(quote!(#n => { #binds #body }));
        n += 1;
    }
    Ok(uses.before(quote!(::oi_ui::element::branch(#[allow(unused_variables)] move || match #of { #keys }, move |__arm| match __arm { #arms _ => {} });)))
}

/// Names bound by a pattern become signals, so the arm updates in place when only they change.
fn bind(pat: &Pat, of: &Expr, guard: Option<TokenStream>, scope: &mut Scope) -> TokenStream {
    let names = rewrite::bindings(pat);
    names.iter().for_each(|n| scope.add(n, Kind::Signal));
    quote!(#(let #names = ::oi_ui::element::bind(#[allow(unused_variables, unreachable_patterns)] move || match #of { #pat #guard => ::core::option::Option::Some(#names.clone()), _ => ::core::option::Option::None });)*)
}

fn each(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    t.eat_word("for");
    let item = t.ident()?;
    if !t.eat_word("in") { return Err(fail(t.span(), "expected `in`")) }
    let of = t.until(|t| t.at_brace() || t.word("key"));
    let (of, uses) = rewrite::expression(syn::parse2(of)?, scope);
    let mut inner = scope.clone();
    inner.add(&item, Kind::Signal);
    let key = if t.eat_word("key") { rewrite::alone(syn::parse2(t.until(Tokens::at_brace))?, &inner).into_token_stream() } else { quote!(__i) };
    let mut body = t.group('{').ok_or_else(|| fail(t.span(), "expected `{`"))?;
    let body = children(&mut body, &inner)?;
    Ok(uses.before(quote!(::oi_ui::element::each(move || #of, #[allow(unused_variables)] move |#item, __i| #key, #[allow(unused_variables)] move |#item| { #body });)))
}
