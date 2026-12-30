//! Markup is laid out as Prettier would, and nothing but blanks changes.
#![expect(clippy::unwrap_used, reason = "a test that stops is one that fails")]
use oi_ui_fmt::markup;
use std::path::Path;

/// Formats what's in a `ui!`, at 120 columns.
fn formatted(inside: &str) -> String {
    let out = markup(format!("ui! {{\n{inside}\n}}\n"), Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert!(out.left.is_empty(), "{:?}", out.left);
    let again = markup(out.text.clone(), Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert_eq!(again.text, out.text, "formatting twice changes nothing more");
    out.text
}
#[track_caller]
fn becomes(from: &str, to: &str) {
    assert_eq!(formatted(from), format!("ui! {{\n{}\n}}\n", to.trim_matches('\n')))
}

#[test]
fn what_fits_goes_on_one_line() {
    becomes(
        "A =\n<v   pad = 2>\n\n<text>\n\"b\"\n</>\n</>",
        "
    A =
        <v pad=2><text>\"b\"</></>",
    );
    becomes("A = <v   pad={ 2 }/>", "    A = <v pad={2} />");
}

#[test]
fn several_tags_never_share_a_line() {
    becomes(
        "A =\n<v><a /><b /></>",
        "
    A =
        <v>
            <a />
            <b />
        </>",
    );
}

#[test]
fn a_tag_that_does_not_fit_gives_each_prop_a_line() {
    becomes(
        "A(on: bool) =\n<btn look=outline disabled label=\"Something that takes up a lot of room\" onClick={|| { on = !on; more() }} w=50% h=-1>\"Go\"</>",
        "
    A(on: bool) =
        <btn
            look=outline
            disabled
            label=\"Something that takes up a lot of room\"
            onClick={|| {
                on = !on;
                more()
            }}
            w=50%
            h=-1
        >
            \"Go\"
        </>",
    );
}

#[test]
fn text_fills_its_lines() {
    let long = "\"One of several texts that go together\"";
    becomes(
        &format!("A(n: i32) =\n<text>{long} {{n}}{long}{long}</>"),
        &format!(
            "
    A(n: i32) =
        <text>
            {long} {{n}} {long}
            {long}
        </>"
        ),
    );
}

#[test]
fn what_is_written_to_says_so() {
    becomes(
        "A(mut  on:bool,mut n=0) =\nmut  x:i32:=1\n(mut a , b):=use_two( )\nmut y := 2\nuntracked   mut  z:i32:=use_x( &mut  y)\n<provide {mut  y}{ 1 }><B  mut  on n={ mut   t . n } x={mut x /* Why */}/>\nfor mut  t in  ts reveal={mut  to}{<C t={mut  t}/>}</>",
        "
    A(mut on: bool, mut n = 0) =
        mut x: i32 := 1
        (mut a, b) := use_two()
        mut y := 2
        untracked mut z: i32 := use_x(&mut y)
        <provide {mut y} {1}>
            <B mut on n={mut t.n} x={mut x /* Why */} />
            for mut t in ts reveal={mut to} { <C t={mut t} /> }
        </>",
    );
}

#[test]
fn what_is_lent_may_take_several_lines() {
    let part = "some_long_name_for_what_is_written_to.with_a_field_in_it.and_another_after_that.that_make_it_too_long";
    let lent = formatted(&format!("A() = <B x={{mut {part}}} />"));
    assert!(lent.contains("x={mut\n"), "{lent}");
    assert!(!lent.contains(" \n"), "{lent}");
}

#[test]
fn choices_and_loops_stay_as_open_as_they_were() {
    becomes(
        "A(on: bool) =\nif on {<a />}else{ <b/> }\nif on {\n<a /> }\nfor i in 0 .. 3   key = i h={ 2 }{ <a/> }\nmatch on{ true=><a/>, false if x=>{} _ => {<b/>\n<c/>} }",
        "
    A(on: bool) =
        if on { <a /> } else { <b /> }
        if on {
            <a />
        }
        for i in 0..3 key=i h={2} { <a /> }
        match on {
            true => <a />,
            false if x => {}
            _ => {
                <b />
                <c />
            }
        }",
    );
}

#[test]
fn comments_and_empty_lines_stay() {
    becomes(
        "/// What it is.\n#[allow(unused)]\nA(\n// The number.\nn: i32, // It counts.\n) =\n// First\nx := 1 // one\n\n\n\n/* Then */\n<v // here\npad=2 /* there */>\n// Nothing yet\n</>\n// The end",
        "
    /// What it is.
    #[allow(unused)]
    A(
        // The number.
        n: i32, // It counts.
    ) =
        // First
        x := 1 // one

        /* Then */
        <v
            // here
            pad=2 /* there */
        >
            // Nothing yet
        </>
    // The end",
    );
}

#[test]
fn markup_goes_in_props_and_names() {
    becomes(
        "A =\nhead := <h><a/><b/></>\n<v failed={|why,retry|<text>{why}</>} fallback={<a/>} icon={\n<b/>}><Page /></>",
        "
    A =
        head := <h>
            <a />
            <b />
        </>
        <v
            failed={|why, retry| <text>{why}</>}
            fallback={<a />}
            icon={
                <b />
            }
        >
            <Page />
        </>",
    );
}

#[test]
fn hooks_keep_a_statement_to_a_line() {
    becomes(
        "use_it( n:i32 )->(Signal<bool>,i32)=\n(a,b) := use_that( n )\nwait: Option<Str> := await fetch( \"a\" )?\neffect(||a.set(1))\n(a,b)",
        "
    use_it(n: i32) -> (Signal<bool>, i32) =
        (a, b) := use_that(n)
        wait: Option<Str> := await fetch(\"a\")?
        effect(|| a.set(1))
        (a, b)",
    );
}

#[test]
fn a_whole_macro_can_be_one_line() {
    let near = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = "fn a() {\n    ui! {A( n:i32 )=<text>{ n }</>}\n}\n";
    assert_eq!(
        markup(source.into(), near).unwrap().text,
        "fn a() {\n    ui! { A(n: i32) = <text>{n}</> }\n}\n"
    );
}

#[test]
fn what_makes_no_sense_is_left_alone() {
    let near = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = "ui! {\n  A =\n <v><text>\"never closed\"</>\n}\nui! { B =   <v/> }\n";
    let out = markup(source.into(), near).unwrap();
    assert_eq!(out.text, source.replace("{ B =   <v/> }", "{ B = <v /> }"));
    assert_eq!(out.left, [(3, "expected `</>`".to_string())]);
}

/// The name is in a text and a comment too, and those aren't code.
#[test]
fn only_macros_are_touched() {
    let near = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = "// ui! { A = <v/> }\nconst A: &str = \"ui! { A = <v/> }\";\n";
    assert_eq!(markup(source.into(), near).unwrap().text, source);
}

#[test]
fn types_are_laid_out_as_rust_is() {
    becomes(
        "/// What's going on.\n#[derive(Copy)]\nenum Order { Cooking{minutes:u32},\n// Over there.\nReady }\npub struct Seat(i32) ;\nA = <a />",
        "
    /// What's going on.
    #[derive(Copy)]
    enum Order {
        Cooking { minutes: u32 },
        // Over there.
        Ready,
    }
    pub struct Seat(i32);
    A = <a />",
    );
}
