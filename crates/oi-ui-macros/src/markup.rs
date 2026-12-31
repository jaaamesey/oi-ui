//! Tags, text and control flow.
use crate::{
    parse::{Tokens, fail},
    rewrite::{self, Kind, Part, Scope, Writes, interpolate},
    snake,
};
use proc_macro2::{Ident, Literal, Span, TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use std::rc::Rc;
use syn::{Expr, LitStr, Pat, parse::Parser, spanned::Spanned};

/// Children up to the closing tag or the end of the block.
pub fn children(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let mut out = TokenStream::new();
    while !t.done() && !t.punct("</") {
        out.extend(child(t, scope)?)
    }
    Ok(out)
}

pub fn child(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    if t.punct("<") {
        return element(t, scope);
    }
    if t.word("if") {
        return branch_if(t, scope);
    }
    if t.word("match") {
        return branch_match(t, scope);
    }
    if t.word("for") {
        return each(t, scope);
    }
    if let Some(mut g) = t.group('{') {
        if g.punct("<") {
            return children(&mut g, scope);
        }
        let e = handle(&mut g, scope)?;
        return Ok(quote_spanned!(e.span()=> ::oi_ui::element::IntoChild::place(#e);));
    }
    if let Some(s) = string(t) {
        let v = value(interpolate(&[Part::Text(s)])?, scope);
        return Ok(quote!(::oi_ui::element::text(#v);));
    }
    Err(fail(
        t.span(),
        "expected a tag, a string, `{value}`, `if`, `match` or `for`",
    ))
}

fn string(t: &mut Tokens) -> Option<LitStr> {
    let Some(TokenTree::Literal(l)) = t.peek(0) else {
        return None;
    };
    let s = syn::parse2(l.to_token_stream()).ok()?;
    t.next();
    Some(s)
}

/// A value being passed along: markup becomes a slot, signals go by reference, the rest is derived. `mut x` is one to write to.
pub fn handle(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    if t.eat_word("mut") {
        return Ok(rewrite::lent(syn::parse2(t.rest())?, scope));
    }
    if t.punct("<") {
        let c = children(t, scope)?;
        return Ok(quote!(::oi_ui::element::Ui::new(move || { #c })));
    }
    Ok(rewrite::handle(syn::parse2(t.rest())?, scope))
}

/// A prop's `Val`: fixed when nothing in it can change.
fn value(e: Expr, scope: &Scope) -> TokenStream {
    let (e, uses) = rewrite::expression(e, scope);
    let e = rewrite::item(e);
    let span = e.span();
    uses.before(if uses.reads || (uses.calls && !is_text(&e)) {
        quote_spanned!(span=> ::oi_ui::element::Val::of(move || ::core::convert::Into::into(#e)))
    } else {
        quote_spanned!(span=> ::oi_ui::element::Val::Is(::core::convert::Into::into(#e)))
    })
}
fn is_text(e: &Expr) -> bool {
    matches!(e, Expr::Call(c) if c.args.len() == 1 && matches!(c.args[0], Expr::Lit(_)))
}

const TAGS: [&str; 13] = [
    "v", "h", "grid", "layout", "layer", "text", "input", "textarea", "icon", "img", "fill", "stroke", "mask",
];
/// What makes part of a text something to press.
const PRESS: [&str; 10] = [
    "on_click",
    "on_menu",
    "on_hold",
    "hover",
    "press",
    "focus",
    "focus_ring",
    "role",
    "label",
    "disabled",
];
/// What part of a text can say.
const SPAN: [&str; 12] = [
    "style",
    "size",
    "weight",
    "tracking",
    "font",
    "width",
    "slant",
    "features",
    "color",
    "underline",
    "strike",
    "leading",
];
/// Props the library writes to, so they take a signal, as a component's do.
const BOUND: [&str; 10] = [
    "snapped",
    "busy",
    "value",
    "selection",
    "pointed",
    "writing",
    "hover",
    "press",
    "focus",
    "focus_ring",
];
/// Props that take markup.
const MARKUP: [&str; 1] = ["fallback"];

pub fn element(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let open = t.span();
    t.expect("<")?;
    let path = t.path();
    let path: syn::Path = syn::parse2(path).map_err(|_| fail(open, "expected a tag name after `<`"))?;
    let name = path
        .segments
        .last()
        .expect("a path has at least one name")
        .ident
        .clone();
    let tag = path.get_ident().map(Ident::to_string).unwrap_or_default();

    if tag == "provide" {
        let mut v = Tokens::new(t.until(|t| t.punct(">")));
        t.expect(">")?;
        let mut given = Vec::new();
        let mut give = |t: TokenStream| {
            let mut t = Tokens::new(t);
            if t.word("mut") {
                given.push(handle(&mut t, scope)?);
                return syn::Result::Ok(());
            }
            let mut e = syn::parse2(t.rest())?;
            rewrite::hexes(&mut e);
            given.push(rewrite::signal(e, scope));
            Ok(())
        };
        let mut some = false;
        while let Some(mut g) = v.group('{') {
            some = true;
            give(g.rest())?
        }
        if !some {
            give(v.rest())?
        } else if !v.done() {
            return Err(fail(v.span(), "expected `>`, or something else to provide in `{}`"));
        }
        let kids = close(t, scope, &name)?;
        return Ok(
            quote!(::oi_ui::element::provide_to(|| { #(::oi_ui::reactive::provide(#given);)* }, move || { #kids });),
        );
    }

    let builtin = TAGS.contains(&tag.as_str());
    // Lowercase tags beyond the primitives come from whichever `kit` is in scope.
    let path = if tag.starts_with(char::is_lowercase) {
        let n = camel(&name);
        quote!(kit::#n)
    } else {
        path.to_token_stream()
    };
    let mut props = TokenStream::new();
    let (mut scrolls, mut near_end, mut contains) = (false, None, false);
    while !t.punct(">") && !t.punct("/>") {
        if t.done() {
            return Err(fail(name.span(), "this tag is never closed"));
        }
        let mutable = t.eat_mut();
        let raw = t.ident().map_err(|_| fail(t.span(), "expected a prop, `>` or `/>`"))?;
        let mut prop = snake(&raw);
        scrolls |= prop == "scroll";
        contains |= prop == "failed";
        if prop == "on_near_end" {
            near_end = Some(prop.span())
        }
        if tag == "stroke" && prop == "align" {
            prop = Ident::new("edge", prop.span())
        }
        if tag == "img" && prop == "alt" {
            prop = Ident::new("label", prop.span())
        }
        let v = value_of(t, scope, &raw, &prop, mutable, (!builtin).then_some(&path))?;
        props.extend(quote_spanned!(prop.span()=> .#prop(#v)));
    }

    if builtin {
        if let Some(at) = near_end
            && !scrolls
        {
            return Err(fail(at, "`onNearEnd` goes on what scrolls, next to `scroll`"));
        }
        if tag == "textarea" {
            props.extend(quote!(.multiline(::oi_ui::element::Val::Is(true))))
        }
        let kind = format_ident!(
            "{}",
            {
                let mut c = if tag == "textarea" {
                    "input".into()
                } else if tag == "layout" {
                    "grid".into()
                } else {
                    tag.clone()
                };
                c[..1].make_ascii_uppercase();
                c
            },
            span = name.span()
        );
        let kids = if t.eat("/>") {
            TokenStream::new()
        } else {
            t.expect(">")?;
            if tag == "text" {
                let mut parts = Vec::new();
                // Ones inside it are parts with a style of their own.
                let (mut spans, mut spanned) = (Vec::new(), false);
                // Which of those can be pressed, and what then happens.
                let mut presses: Vec<(usize, TokenStream)> = Vec::new();
                let plain = |parts: &mut Vec<Part>, spans: &mut Vec<TokenStream>| {
                    if parts.is_empty() {
                        return syn::Result::Ok(());
                    }
                    let v = value(interpolate(&core::mem::take(parts))?, scope);
                    spans.push(quote!(::oi_ui::element::span(#v, <::oi_ui::element::Props as ::core::default::Default>::default())));
                    Ok(())
                };
                while !t.punct("</") {
                    if t.punct("<") && matches!(t.peek(1), Some(TokenTree::Ident(i)) if i == "text") {
                        plain(&mut parts, &mut spans)?;
                        spanned = true;
                        t.next();
                        t.next();
                        let (mut props, mut press) = (TokenStream::new(), TokenStream::new());
                        while !t.punct(">") {
                            let mutable = t.eat_mut();
                            let raw = t.ident().map_err(|_| fail(t.span(), "expected a prop or `>`"))?;
                            let prop = snake(&raw);
                            let presses = PRESS.contains(&prop.to_string().as_str());
                            if !presses && !SPAN.contains(&prop.to_string().as_str()) {
                                return Err(fail(
                                    prop.span(),
                                    &format!(
                                        "part of a text can only be pressed and have a look of its own: {}, {}",
                                        PRESS.join(", "),
                                        SPAN.join(", ")
                                    ),
                                ));
                            }
                            let v = value_of(t, scope, &raw, &prop, mutable, None)?;
                            if presses { &mut press } else { &mut props }
                                .extend(quote_spanned!(prop.span()=> .#prop(#v)));
                        }
                        t.expect(">")?;
                        let mut inner = Vec::new();
                        while !t.punct("</") {
                            if let Some(s) = string(t) {
                                inner.push(Part::Text(s))
                            } else if let Some(mut g) = t.group('{') {
                                inner.push(Part::Expr(syn::parse2(g.rest())?))
                            } else {
                                return Err(fail(t.span(), "part of a text holds strings and `{values}`"));
                            }
                        }
                        t.expect("</>")?;
                        let v = value(interpolate(&inner)?, scope);
                        if !press.is_empty() {
                            presses.push((spans.len(), press))
                        }
                        spans.push(quote!(::oi_ui::element::span(#v, <::oi_ui::element::Props as ::core::default::Default>::default() #props)));
                        continue;
                    }
                    if let Some(s) = string(t) {
                        parts.push(Part::Text(s))
                    } else if let Some(mut g) = t.group('{') {
                        parts.push(Part::Expr(syn::parse2(g.rest())?))
                    } else {
                        return Err(fail(
                            t.span(),
                            "`text` holds strings, `{values}` and `<text>` with another style; use `v` or `h` to hold tags",
                        ));
                    }
                }
                t.expect("</>")?;
                if spanned {
                    plain(&mut parts, &mut spans)?;
                    props.extend(quote!(.parts([#(#spans),*])))
                } else {
                    let v = value(interpolate(&parts)?, scope);
                    props.extend(quote!(.label(#v)));
                }
                // The others are only there to be read in between.
                let kids = (0..if presses.is_empty() { 0 } else { spans.len() }).map(|i| {
                    let press = presses.iter().find(|p| p.0 == i).map(|p| &p.1);
                    quote!(::oi_ui::element::el(::oi_ui::element::Kind::Part, <::oi_ui::element::Props as ::core::default::Default>::default().part(::oi_ui::element::Val::Is(::core::convert::Into::into(#i))) #press, || ());)
                });
                quote!(#(#kids)*)
            } else {
                let kids = close(t, scope, &name)?;
                // All of it is made again when it's tried again.
                if contains {
                    quote!(::oi_ui::element::boundary(move || { #kids });)
                } else {
                    kids
                }
            }
        };
        return Ok(
            quote!(::oi_ui::element::el(::oi_ui::element::Kind::#kind, <::oi_ui::element::Props as ::core::default::Default>::default() #props, move || { #kids });),
        );
    }

    if !t.eat("/>") {
        t.expect(">")?;
        let kids = close(t, scope, &name)?;
        if !kids.is_empty() {
            props.extend(quote!(.children(::oi_ui::element::Ui::new(move || { #kids }))))
        }
    }
    Ok(quote_spanned!(name.span()=> ::oi_ui::element::component(#path::props() #props);))
}

/// What a prop is given, for a component if there's one or else for one of the library's own: `x={..}`, `x=..`, or only `x`, which is
/// short for `x={x}` if there's an `x` and `true` if there isn't. `mut x` is short for `x={mut x}`.
fn value_of(
    t: &mut Tokens,
    scope: &Scope,
    raw: &Ident,
    prop: &Ident,
    mutable: Option<syn::Token![mut]>,
    of: Option<&TokenStream>,
) -> syn::Result<TokenStream> {
    let own = quote!(::oi_ui::element::Props);
    let bound = BOUND.contains(&prop.to_string().as_str());
    if t.punct("=") {
        if mutable.is_some() {
            return Err(fail(
                raw.span(),
                &format!("write `{raw}={{mut x}}`, with the signal it may write to"),
            ));
        }
        t.eat("=");
        return match of {
            Some(of) => component_value(t, scope, of, prop),
            None if bound => component_value(t, scope, &own, prop),
            None => builtin_value(t, scope, prop),
        };
    }
    let name = snake(raw);
    if mutable.is_none() && scope.get(&name).is_none() {
        return Ok(if of.is_some() || bound {
            quote!(true)
        } else {
            quote!(::oi_ui::element::Val::Is(::core::convert::Into::into(true)))
        });
    }
    let mut same = Tokens::new(quote!({ #mutable #name }));
    match of {
        Some(of) => component_value(&mut same, scope, of, prop),
        None if bound => component_value(&mut same, scope, &own, prop),
        None => builtin_value(&mut same, scope, prop),
    }
}

fn close(t: &mut Tokens, scope: &Scope, name: &Ident) -> syn::Result<TokenStream> {
    let kids = children(t, scope)?;
    if !t.eat("</>") {
        return Err(fail(name.span(), &format!("`<{name}>` is missing its `</>`")));
    }
    Ok(kids)
}

/// Words the library itself knows, in `element::kw`. Any other is one of the prop's own: `look=soft` is `Look::Soft`.
const WORDS: [&str; 39] = [
    "fit",
    "fill",
    "hairline",
    "start",
    "center",
    "end",
    "stretch",
    "between",
    "both",
    "cover",
    "contain",
    "inside",
    "middle",
    "outside",
    "regular",
    "medium",
    "bold",
    "button",
    "checkbox",
    "radio",
    "heading",
    "list",
    "listitem",
    "decoration",
    "switch",
    "slider",
    "tab",
    "menu",
    "menuitem",
    "dialog",
    "tooltip",
    "progress",
    "status",
    "above",
    "below",
    "before",
    "after",
    "x",
    "y",
];
/// FNV-1a.
pub fn hash(s: &str) -> u64 {
    s.bytes()
        .fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
fn word(i: &Ident, of: &TokenStream, prop: &Ident) -> TokenStream {
    if WORDS.contains(&i.to_string().as_str()) && !(prop == "fit" && i == "stretch") {
        return quote!(::oi_ui::element::kw::#i);
    }
    let (n, h) = (camel(i), hash(&prop.to_string()));
    quote_spanned!(i.span()=> <<#of as ::oi_ui::element::Takes<#h, _>>::Prop>::#n)
}
/// The same for the library's own elements. `stretch` is also what a picture does.
fn own_word(i: &Ident, prop: &str) -> TokenStream {
    if prop == "fit" && i == "stretch" {
        quote!(::oi_ui::image::Fit::Stretch)
    } else {
        quote!(::oi_ui::element::kw::#i)
    }
}
fn camel(i: &Ident) -> Ident {
    let mut n = String::new();
    for part in i.to_string().split('_').filter(|p| !p.is_empty()) {
        n.push_str(&part[..1].to_uppercase());
        n.push_str(&part[1..])
    }
    Ident::new(&n, i.span())
}

fn component_value(t: &mut Tokens, scope: &Scope, of: &TokenStream, prop: &Ident) -> syn::Result<TokenStream> {
    if let Some(mut g) = t.group('{') {
        if g.punct("<") {
            return handle(&mut g, scope);
        }
        if g.word("mut") {
            return handle(&mut g, scope);
        }
        let mut e = syn::parse2(g.rest())?;
        rewrite::words(&mut e, scope, &|i| {
            syn::parse2(word(i, of, prop)).expect("what it writes itself is Rust")
        });
        return Ok(rewrite::prop(e, scope, of, hash(&prop.to_string())));
    }
    if let Some(s) = string(t) {
        return Ok(rewrite::handle(interpolate(&[Part::Text(s)])?, scope));
    }
    let minus = t.eat("-").then(|| quote!(-));
    match t.next() {
        Some(TokenTree::Literal(l)) => {
            let v = over(t, &l)?.unwrap_or_else(|| quote!(#l));
            Ok(quote!(#minus #v))
        }
        Some(TokenTree::Ident(i)) if i == "true" || i == "false" => Ok(quote!(#i)),
        Some(TokenTree::Ident(i)) => Ok(word(&i, of, prop)),
        t => Err(fail(
            t.map_or(Span::call_site(), |t| t.span()),
            "expected a value; wrap expressions in `{}`",
        )),
    }
}

/// The whole of a fraction that begins with `l`, as in `w=1/3`. In `size=4/>` it's only the tag that ends.
fn over(t: &mut Tokens, l: &Literal) -> syn::Result<Option<TokenStream>> {
    let Some(TokenTree::Literal(of)) = t.peek(1).filter(|_| t.punct("/")).cloned() else {
        return Ok(None);
    };
    t.eat("/");
    t.next();
    let e = rewrite::fraction(&syn::parse_quote!(#l / #of)).ok_or_else(|| fail(l.span(), "expected a number"))?;
    Ok(Some(quote!(#e)))
}

/// `failed={|why, retry| <..>}`. Either name can be left out, and so can both.
fn failed(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let mut names = Vec::new();
    if t.eat("||") {
    } else if t.eat("|") {
        while !t.eat("|") {
            names.push(t.ident()?);
            t.eat(",");
        }
    }
    if names.len() > 2 {
        return Err(fail(
            names[2].span(),
            "it's given why it failed and how to try again, and no more",
        ));
    }
    let mut inner = scope.clone();
    let given: Vec<_> = (0..2)
        .map(|i| {
            names
                .get(i)
                .cloned()
                .unwrap_or_else(|| Ident::new("_", Span::call_site()))
        })
        .collect();
    let mut writes = Vec::new();
    for (n, kind) in given.iter().zip([Kind::Signal, Kind::Callback]) {
        if *n != "_" {
            writes.push(inner.add(n, kind))
        }
    }
    let (why, retry) = (&given[0], &given[1]);
    let body = children(t, &inner)?;
    let checks = writes.iter().map(|w| w.check());
    Ok(quote!(::oi_ui::element::Failed::new(move |#why, #retry| { #(#checks)* #body })))
}

fn builtin_value(t: &mut Tokens, scope: &Scope, prop: &Ident) -> syn::Result<TokenStream> {
    let p = prop.to_string();
    let is = |v: TokenStream| quote!(::oi_ui::element::Val::Is(#v));
    let colour = matches!(
        p.as_str(),
        "color" | "bg" | "ink" | "border_color" | "outline_color" | "shadow_color"
    );
    // Tokens come from whichever set is in scope, so an app's own set wins and typos don't compile.
    let tokens = if colour {
        Some("Palette")
    } else if p == "r" {
        Some("Radii")
    } else if p == "style" {
        Some("Type")
    } else {
        None
    };
    let tokens = tokens.map(|t| Ident::new(t, Span::call_site()));
    if let Some(mut g) = t.group('{') {
        if g.word("mut") {
            return Err(fail(
                g.span(),
                &format!("`{prop}` is only read, so it doesn't take a `mut`"),
            ));
        }
        if p.starts_with("on_") {
            return Ok(rewrite::prop(
                syn::parse2(g.rest())?,
                scope,
                &quote!(::oi_ui::element::Props),
                hash(&p),
            ));
        }
        if p == "failed" {
            return failed(&mut g, scope);
        }
        if MARKUP.contains(&p.as_str()) {
            return handle(&mut g, scope);
        }
        let mut e = syn::parse2(g.rest())?;
        // So that it's known what these are given.
        if let "enter" | "leave" | "flight" = p.as_str() {
            if let syn::Expr::Closure(_) = &e {
                let f = if p == "flight" { quote!(flight) } else { quote!(way) };
                e = syn::parse_quote!(::oi_ui::morph::#f(#e))
            }
            return Ok(value(e, scope));
        }
        let Some(tokens) = tokens else {
            rewrite::words(&mut e, scope, &|i| {
                syn::parse2(own_word(i, &p)).expect("what it writes itself is Rust")
            });
            return Ok(value(e, scope));
        };
        if colour {
            rewrite::hexes(&mut e)
        }
        let used = core::cell::Cell::new(false);
        rewrite::words(&mut e, scope, &|i| {
            used.set(true);
            let key = i.to_string();
            syn::parse_quote!(__tokens.at(#key, |v| &v.#i, |v| &mut v.#i).get())
        });
        let v = value(e, scope);
        return Ok(if used.get() {
            quote!({ let __tokens = ::oi_ui::reactive::ctx::<#tokens>(); #v })
        } else {
            v
        });
    }
    if let Some(s) = string(t) {
        if !colour {
            return Ok(value(interpolate(&[Part::Text(s)])?, scope));
        }
        let hex = rewrite::hex(&s).ok_or_else(|| fail(s.span(), "colours are `#rrggbb` or `#rrggbbaa`"))?;
        return Ok(is(quote!(::core::convert::Into::into(::oi_ui::Color::hex(#hex)))));
    }
    let minus = t.eat("-").then(|| quote!(-));
    match t.next() {
        Some(TokenTree::Literal(l)) => {
            if let Some(e) = over(t, &l)? {
                return Ok(is(quote!(::core::convert::Into::into(#minus #e))));
            }
            if !t.eat("%") {
                return Ok(is(quote!(::core::convert::Into::into(#minus #l))));
            }
            let n: f32 = l.to_string().parse().map_err(|_| fail(l.span(), "expected a number"))?;
            Ok(is(quote!(::oi_ui::element::Len::Pct(#n / 100.0))))
        }
        Some(TokenTree::Ident(i)) => {
            if i == "true" || i == "false" {
                return Ok(is(quote!(::core::convert::Into::into(#i))));
            }
            let Some(tokens) = tokens else {
                let i = if p == "edge" && i == "center" {
                    Ident::new("middle", i.span())
                } else {
                    i
                };
                let v = own_word(&i, &p);
                return Ok(is(quote!(::core::convert::Into::into(#v))));
            };
            let key = i.to_string();
            Ok(quote!({
                let __tokens = ::oi_ui::reactive::ctx::<#tokens>();
                ::oi_ui::element::Val::of(move || ::core::convert::Into::into(__tokens.at(#key, |v| &v.#i, |v| &mut v.#i).get()))
            }))
        }
        t => Err(fail(
            t.map_or(prop.span(), |t| t.span()),
            "expected a value; wrap expressions in `{}`",
        )),
    }
}

/// `if` chains. Each arm is `(pattern it tests, what it tests, body)`.
fn branch_if(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    let (mut hooks, mut keys, mut arms) = (TokenStream::new(), TokenStream::new(), TokenStream::new());
    let mut n = 0usize;
    loop {
        t.eat_word("if");
        let mut inner = scope.clone();
        let mut bound = Bound::default();
        if t.eat_word("let") {
            let mut pat = Pat::parse_multi.parse2(t.until(|t| t.punct("=") && !t.punct("==")))?;
            let mutable = rewrite::immutable(&mut pat);
            t.expect("=")?;
            let of = t.until(Tokens::at_brace);
            let (of, uses) = rewrite::expression(syn::parse2(of)?, scope);
            hooks.extend(uses.hooks);
            keys.extend(quote!(if let #pat = #of { #n } else));
            bound = bind(&pat, &of, None, &mut inner, &mutable);
        } else {
            let cond = t.until(Tokens::at_brace);
            let (cond, uses) = rewrite::expression(syn::parse2(cond)?, scope);
            hooks.extend(uses.hooks);
            keys.extend(quote!(if #cond { #n } else));
        }
        let mut body = t.group('{').ok_or_else(|| fail(t.span(), "expected `{`"))?;
        let body = bound.before(children(&mut body, &inner)?);
        arms.extend(quote!(#n => { #body }));
        n += 1;
        if !t.eat_word("else") {
            keys.extend(quote!({ #n }));
            break;
        }
        if t.word("if") {
            continue;
        }
        let mut body = t.group('{').ok_or_else(|| fail(t.span(), "expected `{` or `if`"))?;
        let body = children(&mut body, scope)?;
        keys.extend(quote!({ #n }));
        arms.extend(quote!(#n => { #body }));
        break;
    }
    Ok(
        quote!({ #hooks ::oi_ui::element::branch(#[allow(unused_variables, irrefutable_let_patterns)] move || #keys, move |__arm| match __arm { #arms _ => {} }); }),
    )
}

fn branch_match(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    t.eat_word("match");
    let of = t.until(Tokens::at_brace);
    let (of, uses) = rewrite::expression(syn::parse2(of)?, scope);
    let mut g = t.group('{').ok_or_else(|| fail(t.span(), "expected `{`"))?;
    let (mut keys, mut arms) = (TokenStream::new(), TokenStream::new());
    let mut n = 0usize;
    while !g.done() {
        let mut pat = Pat::parse_multi_with_leading_vert.parse2(g.until(|t| t.punct("=>") || t.word("if")))?;
        let mutable = rewrite::immutable(&mut pat);
        let mut plain = scope.clone();
        plain.forget(&rewrite::bindings(&pat));
        let guard = if g.eat_word("if") {
            let e = g.until(|t| t.punct("=>"));
            let e = rewrite::alone(syn::parse2(e)?, &plain);
            Some(quote!(if #e))
        } else {
            None
        };
        g.expect("=>")?;
        keys.extend(quote!(#pat #guard => #n,));
        let mut inner = scope.clone();
        let bound = bind(&pat, &of, guard, &mut inner, &mutable);
        let body = if g.at_brace() {
            children(&mut g.group('{').expect("it is at one"), &inner)?
        } else {
            child(&mut g, &inner)?
        };
        g.eat(",");
        let body = bound.before(body);
        arms.extend(quote!(#n => { #body }));
        n += 1;
    }
    Ok(uses.before(quote!(::oi_ui::element::branch(#[allow(unused_variables)] move || match #of { #keys }, move |__arm| match __arm { #arms _ => {} });)))
}

/// Names bound by a pattern become signals, so the arm updates in place when only they change.
#[derive(Default)]
struct Bound {
    made: TokenStream,
    writes: Vec<Rc<Writes>>,
}
impl Bound {
    fn before(self, body: TokenStream) -> TokenStream {
        let (made, checks) = (self.made, self.writes.iter().map(|w| w.check()));
        quote!(#made #(#checks)* #body)
    }
}
fn bind(
    pat: &Pat,
    of: &Expr,
    guard: Option<TokenStream>,
    scope: &mut Scope,
    mutable: &[(syn::Token![mut], Ident)],
) -> Bound {
    let names = rewrite::bindings(pat);
    let is: Vec<_> = mutable.iter().map(|(_, n)| n.clone()).collect();
    let muts = names
        .iter()
        .map(|n| mutable.iter().find(|(_, m)| m == n).map(|(m, _)| m));
    let made = quote!(#(let #muts #names = ::oi_ui::element::bind(#[allow(unused_variables, unreachable_patterns)] move || match #of { #pat #guard => ::core::option::Option::Some(#names.clone()), _ => ::core::option::Option::None });)*);
    let writes = names.iter().map(|n| scope.add_among(n, Kind::Signal, &is)).collect();
    Bound { made, writes }
}

/// What a `for` can say about its rows.
const OPTIONS: [&str; 7] = ["key", "h", "w", "eager", "forget", "reveal", "overhang"];

fn each(t: &mut Tokens, scope: &Scope) -> syn::Result<TokenStream> {
    t.eat_word("for");
    // A row that's written to: `for mut t in todos`.
    let item_mut = t.eat_mut();
    // A pattern takes each item apart: `for (name, colour) in ..`.
    let (item, mut pat) = match t.peek(0) {
        Some(TokenTree::Ident(i)) if i.to_string().starts_with(|c: char| c.is_lowercase() || c == '_') => {
            (t.ident()?, None)
        }
        _ => {
            let at = t.span();
            (
                Ident::new("__row", at),
                Some(
                    Pat::parse_single
                        .parse2(t.until(|t| t.word("in")))
                        .map_err(|_| fail(at, "expected a name"))?,
                ),
            )
        }
    };
    let mutable = match &mut pat {
        Some(p) if item_mut.is_some() => {
            return Err(fail(p.span(), "`mut` goes ahead of a name: `for (mut a, b) in ..`"));
        }
        Some(p) => rewrite::immutable(p),
        None => Vec::new(),
    };
    let names = pat.as_ref().map_or_else(|| vec![item.clone()], rewrite::bindings);
    if !t.eat_word("in") {
        return Err(fail(t.span(), "expected `in`"));
    }
    // A name right after a whole expression can only be an option.
    let option = |t: &Tokens| t.after_value() && !t.word("as") && matches!(t.peek(0), Some(TokenTree::Ident(_)));
    let of = t.until(|t| t.at_brace() || option(t));
    let list: Expr = syn::parse2(of.clone())?;
    // Rows are written to where they are, so whatever list they're in has to be `mut` as well.
    if item_mut.is_some() {
        scope.writes_items(&list)
    }
    let put = item_mut.and_then(|_| rewrite::put_row(&list, scope));
    let (list, hooks) = rewrite::expression(list, scope);
    let mut plain = scope.clone();
    names.iter().for_each(|n| {
        plain.add(n, Kind::Item);
    });
    let apart = pat.as_ref().map(|p| quote!(let #p = #item;));
    let mut uses = of;
    let (mut key, mut sizes, mut single, mut eager, mut forget) =
        (quote!(__i), TokenStream::new(), None, quote!(false), quote!(false));
    let mut reveal = quote!(::core::option::Option::None);
    let (mut said, mut forgets) = (Vec::<String>::new(), None);
    let (mut overhang, mut hangs) = (quote!(0), None);
    while !t.at_brace() {
        let name = t.ident().map_err(|_| fail(t.span(), "expected `{`"))?;
        let word = name.to_string();
        if !OPTIONS.contains(&word.as_str()) {
            return Err(fail(
                name.span(),
                "a `for` takes `key=`, `h=`, `w=`, `reveal=`, `overhang=`, `eager` and `forget`",
            ));
        }
        let flag = word == "eager" || word == "forget";
        if said.contains(&word) {
            return Err(fail(name.span(), &format!("`{word}` is already there")));
        }
        if said
            .iter()
            .any(|s| matches!((&word[..], &s[..]), ("h", "w") | ("w", "h")))
        {
            return Err(fail(
                name.span(),
                "rows only go one way, so give `h` if that's down or `w` if it's sideways, not both",
            ));
        }
        said.push(word.clone());
        if word == "forget" {
            forgets = Some(name.span())
        }
        if flag && !t.punct("=") {
            *if word == "eager" { &mut eager } else { &mut forget } = quote!(true);
            continue;
        }
        if !t.eat("=") {
            return Err(fail(name.span(), &format!("write `{word}=..`")));
        }
        let v = match t.group('{') {
            Some(mut g) => g.rest(),
            None => t.until(|t| t.at_brace() || option(t)),
        };
        // It's taken out again once it's been scrolled to.
        if word == "reveal" {
            let h = handle(&mut Tokens::new(v), scope)?;
            reveal = quote_spanned!(name.span()=> ::core::option::Option::Some(::oi_ui::reactive::IntoMut::<::core::option::Option<_>>::signal(#h)));
            continue;
        }
        if word == "overhang" {
            let v = rewrite::alone(syn::parse2(v)?, scope);
            (overhang, hangs) = (quote!(#v), Some(name.span()));
            continue;
        }
        if flag {
            let v = rewrite::alone(syn::parse2(v)?, scope);
            *if word == "eager" { &mut eager } else { &mut forget } = quote!(#v);
            continue;
        }
        let own = names.iter().any(|n| Tokens::new(v.clone()).mentions(&n.to_string()));
        uses.extend(v.clone());
        let v = rewrite::alone(syn::parse2(v)?, &plain);
        if word == "key" {
            key = v.into_token_stream();
            continue;
        }
        single = Some(name.clone());
        sizes.extend(quote_spanned!(name.span()=> .#name(#own, #[allow(unused_variables)] move |#item| { #apart ::core::convert::Into::into(#v) })));
    }
    if let (Some(at), "true", "true") = (forgets, &*eager.to_string(), &*forget.to_string()) {
        return Err(fail(
            at,
            "an `eager` loop keeps every row, so there's nothing to forget",
        ));
    }
    if let (Some(at), "true") = (hangs, &*eager.to_string()) {
        return Err(fail(
            at,
            "an `eager` loop builds every row, so it needn't know how far anything hangs out of one",
        ));
    }
    let keyed = said.iter().any(|s| s == "key");
    let back = put.map(|put| quote!(.back(#keyed, #put)));
    let source = quote!(::oi_ui::rows::source(move || #list, #[allow(unused_variables)] move |#item, __i| { #apart #key })#back #sizes);
    let source = hooks.before(source);
    let source = scope
        .hoist(&Tokens::new(uses), &source)
        .map_or(source, |n| n.into_token_stream());
    let own = item_mut.map(|_| item.clone());
    let (mut inner, writes) = scope.row(&item, own.as_slice());
    let apart = match &pat {
        Some(p) => {
            let (of, _) = rewrite::expression(syn::parse_quote!(#item), &inner);
            bind(p, &of, None, &mut inner, &mutable)
        }
        None => Bound::default(),
    };
    let mut body = t.group('{').ok_or_else(|| fail(t.span(), "expected `{`"))?;
    let made = if let Some(name) = single {
        let alone = fail(
            name.span(),
            &format!("`{name}=` is the size of each row, so the loop holds one element and nothing else"),
        );
        if !body.punct("<") {
            return Err(alone);
        }
        let made = element(&mut body, &inner);
        if made.is_ok() && !body.done() {
            return Err(alone);
        }
        made
    } else {
        children(&mut body, &inner)
    };
    let ahead = inner.leave();
    let (made, check) = (apart.before(made?), writes.check());
    Ok(
        quote!({ #(#ahead)* #source.each(move || #eager, move || #forget, move || ::core::convert::Into::into(#overhang), #reveal, #[allow(unused_variables)] move |#item_mut #item| { #check #made }); }),
    )
}
