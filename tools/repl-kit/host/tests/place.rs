//! Places objects written out by hand, the way rustc writes them, and reads what comes out.
use repl_host::place::{Host, place};

struct Running;
impl Host for Running {
    fn address(&self, name: &str) -> Option<u32> {
        (name == "theirs").then_some(5000)
    }
    fn room(&self, _: u32, align: u32) -> Option<u32> {
        assert!(align >= 16);
        Some(0x10000)
    }
    fn slots(&self, _: u32) -> Option<u32> {
        Some(77)
    }
}

fn text(s: &str) -> Vec<u8> {
    [&[s.len() as u8], s.as_bytes()].concat()
}
fn section(id: u8, body: &[u8]) -> Vec<u8> {
    [&[id, body.len() as u8], body].concat()
}
fn custom(name: &str, body: &[u8]) -> Vec<u8> {
    section(0, &[&text(name), body].concat())
}
/// A number that leaves room for any other.
const LATER: [u8; 5] = [0x80, 0x80, 0x80, 0x80, 0];

/// `oi_main` calls the imported `helper` with its own second piece of data plus 1, a pointer to itself, and `theirs` plus 2.
/// Its first piece of data is a pointer to the second.
fn object(theirs: &str, kind: u8) -> Vec<u8> {
    let mut code = vec![1, 0, 0];
    for op in [0x41, 0x41, 0x41, 0x10] {
        code.push(op);
        code.extend(LATER)
    }
    code.push(0x0b);
    code[1] = code.len() as u8 - 2;
    let import = |name: &str, what: &[u8]| [&text("env"), &text(name), what].concat();
    let data = [
        &[2u8, 0, 0x41, 0, 0x0b, 4, 0, 0, 0, 0][..],
        &[0, 0x41, 4, 0x0b, 2, 8, 9],
    ]
    .concat();
    let symbols = [
        &[8u8][..],
        &[0, 0, 1][..],
        &text("oi_main"), // 0: a function of its own
        &[0, 0x10, 0],    // 1: helper
        &[1, 0],
        &text("a"),
        &[0, 0, 4], // 2
        &[1, 0],
        &text("b"),
        &[1, 0, 2], // 3
        &[1, 0x10],
        &text(theirs), // 4
        &[3, 0, 0],    // 5: a section
        &[0, 0x50, 0],
        &text("named"), // 6
        &[2, 0x10, 0],  // 7: a global
    ]
    .concat();
    let names = [&[2u8][..], &text("a"), &[2, 0], &text("b"), &[0, 0]].concat();
    [
        b"\0asm\x01\0\0\0".to_vec(),
        section(1, &[2, 0x60, 3, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0]),
        section(
            2,
            &[
                &[3][..],
                &import("__linear_memory", &[2, 0, 1]),
                &import("helper", &[0, 0]),
                &import("__stack_pointer", &[3, 0x7f, 1]),
            ]
            .concat(),
        ),
        section(3, &[1, 1]),
        section(10, &code),
        section(11, &data),
        custom(
            "linking",
            &[&[2u8][..], &section(5, &names), &section(8, &symbols)].concat(),
        ),
        custom("reloc.CODE", &[3, 4, kind, 4, 3, 1, 1, 10, 0, 4, 16, 4, 2, 0, 22, 1]),
        custom("reloc.DATA", &[4, 1, 5, 6, 3, 0]),
    ]
    .concat()
}
fn find(all: &[u8], part: &[u8]) -> bool {
    all.windows(part.len()).any(|w| w == part)
}

#[test]
fn everything_ends_up_where_it_was_put() {
    let p = place(&object("theirs", 4), &Running).unwrap();
    assert_eq!(p.wants, ["__linear_memory", "helper", "__stack_pointer"]);
    // `b` comes after `a`'s four bytes: 0x10004, and one more. Then slot 77, and 5002.
    assert!(find(
        &p.module,
        &[
            0x41, 0x85, 0x80, 0x84, 0x80, 0, 0x41, 0xcd, 0x80, 0x80, 0x80, 0, 0x41, 0x8a, 0xa7, 0x80, 0x80, 0, 0x10
        ]
    ));
    assert!(find(&p.module, &[4, 4, 0, 1, 0]), "a points at b");
    assert!(find(&p.module, b"\x07oi_main\0\x01"), "what starts it is exported");
    assert!(
        find(&p.module, &[9, 8, 1, 0, 0x41, 0xcd, 0, 0x0b, 1, 1]),
        "it can be pointed at"
    );
}

#[test]
fn what_it_cannot_do_it_says() {
    let why = |o: &[u8]| place(o, &Running).err().unwrap();
    assert!(why(b"hello").contains("not a wasm object"));
    assert!(why(&object("nobody", 4)).contains("doesn't have nobody"));
    assert!(why(&object("theirs", 8)).contains("kind 8"));
}

#[test]
fn damaged_objects_are_errors_rather_than_panics() {
    let whole = object("theirs", 4);
    // Cut between sections, before what says where things are, it's an object still. Anywhere else it isn't.
    let sections = |b: &[u8]| {
        let (mut at, mut ends) = (8, vec![8]);
        while at < b.len() {
            at += 2 + b[at + 1] as usize;
            ends.push(at)
        }
        ends
    };
    for n in 0..whole.len() {
        assert!(
            place(&whole[..n], &Running).is_err() || sections(&whole).contains(&n),
            "cut at {n}"
        )
    }
    for at in 0..whole.len() {
        for value in 0..=255 {
            let mut o = whole.clone();
            o[at] = value;
            let _ = place(&o, &Running);
        }
    }
}

#[test]
fn symbols_of_rustcs_own_are_renamed() {
    let p = place(&object("theirs", 4), &Running).unwrap();
    assert_eq!(p.ours("memcpy"), "memcpy");
    assert!(
        p.ours("_RNvCsbOwsw4zHH1Z_7___rustc12___rust_alloc")
            .ends_with("7___rustc12___rust_alloc")
    );
}
