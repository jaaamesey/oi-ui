//! Text: shaping, breaking, direction, and fonts that arrive late.
#![cfg(feature = "headless")]
use oi_ui::{
    font::{self, Font},
    headless::Harness,
    prelude::*,
    text::{Placed, SYSTEM, Set, Shaped, Wrap, shape, word_around, word_from},
};
use oi_ui_shaper::Shaper;

fn show(fonts: &[Font], ui: impl Fn() + 'static) -> Harness {
    Harness::slow(
        Window {
            w: 400.0,
            h: 300.0,
            ..Default::default()
        },
        fonts,
        move |_| ui(),
    )
}
/// Somewhere to shape text, with every font it asks for.
fn shaped(text: &str) -> Shaped {
    let mut h = show(font::ENGLISH, || ());
    let style = |weight| TextStyle {
        weight,
        ..TextStyle::DEFAULT
    };
    for _ in 0..4 {
        let s = shape(text, style(400.0));
        if !s.pending {
            return s;
        }
        h.arrive();
    }
    panic!("{text:?} never got its fonts")
}
fn glyphs(s: &Shaped) -> Vec<Placed> {
    let mut out = Vec::new();
    s.glyphs(|g| out.push(g));
    out
}
fn lines(text: &str, width: f32) -> usize {
    shaped(text).broken(width).lines().count()
}

/// The small shaper stands in for the full one, so it has to give the same answer: same glyphs, same places.
#[test]
fn both_shapers_agree() {
    let alphabet = |s: &str| {
        let cs: Vec<char> = s.chars().collect();
        cs.iter()
            .flat_map(|a| cs.iter().flat_map(move |b| [*a, *b]))
            .collect::<String>()
    };
    let texts = [
        alphabet("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,:;-/'\"()"),
        alphabet("ÀÅÆÇÉÖØßåäöéñüÿŒœ€AVTWYLavtwy.,-"),
        "Office fluff, affine waffle: “fi” ‘fl’ ffi ffl — $5.00 (50%) & more…".into(),
    ];
    let latin = include_bytes!("../fonts/noto-sans-latin.ttf");
    let mut full = Shaper::default();
    full.add(0, latin.to_vec());
    for weight in [400.0, 500.0, 640.0, 700.0] {
        let _h = show(font::ENGLISH, || ());
        for t in &texts {
            let fonts = vec![[0; 2]; t.chars().count()];
            let small = shape(
                t,
                TextStyle {
                    size: 250.0,
                    line: 300.0,
                    weight,
                    ..TextStyle::DEFAULT
                },
            );
            let (mut pen, small) = (0, glyphs(&small));
            let full = full.shape(t, &fonts, &format!("wght={weight} |")).1;
            assert_eq!(small.len(), full.len());
            // At 1000 pixels an em, a pixel is a font unit. Each rounds a little differently, so an error may not add up.
            for (i, (a, b)) in small.iter().zip(&full).enumerate() {
                assert_eq!(a.id, b.id as u32, "glyph {i} of {t:?}");
                assert!(
                    (a.x - (pen + b.x) as f32).abs() <= 1.0 + i as f32 * 0.5,
                    "{weight}: glyph {i} at {} not {pen}, in {:?}",
                    a.x,
                    t.chars().skip(i.saturating_sub(3)).take(5).collect::<String>()
                );
                pen += b.advance;
            }
        }
    }
}

#[test]
fn lines_break_where_they_may() {
    assert_eq!(lines("one two three", 1000.0), 1);
    assert_eq!(lines("one two three", 1.0), 3);
    assert_eq!(lines("trailing     ", 60.0), 1, "spaces hang");
    assert_eq!(lines("a\nb\n", 1000.0), 3);
    assert_eq!(lines("no\u{a0}break", 1.0), 1);
    assert_eq!(lines("well-known and/or", 1.0), 4);
    assert_eq!(lines("-5 1/2 2020-12-23", 1.0), 3, "not inside numbers");
    assert_eq!(lines("日本語", 1.0), 3);
    assert_eq!(lines("「日」。", 1.0), 1, "brackets and stops cling");
    assert_eq!(lines("ちょっと", 1.0), 2, "small kana cling");
    assert_eq!(lines("👨‍👩‍👧🇸🇪", 1.0), 2);
    assert_eq!(shaped("").lines().count(), 1);
    // `ffi` is one glyph, but still three letters.
    let s = shaped("ffi");
    assert_eq!((glyphs(&s).len(), s.step(0, true, true)), (1, 1));
}

#[test]
fn emoji_are_one_thing_each() {
    for one in ["🎉", "👨‍👩‍👧", "🇸🇪", "👍🏽", "❤️", "1️⃣", "🏴󠁧󠁢󠁳󠁣󠁴󠁿"]
    {
        let s = shaped(one);
        let g = glyphs(&s);
        assert!(g.len() == 1 && g[0].font == SYSTEM, "{one}");
        assert_eq!(s.step(0, true, true), one.len(), "the caret steps over {one} whole");
    }
    assert!(glyphs(&shaped("1 # * ©")).iter().all(|g| g.font != SYSTEM));
    // Next to text the full shaper has to set, too.
    let g = glyphs(&shaped("مرحبا 👨‍👩‍👧 é"));
    assert_eq!(g.iter().filter(|g| g.font == SYSTEM).count(), 1);
}

#[test]
fn arabic_reads_from_the_right() {
    let s = shaped("مرحبا بالعالم");
    assert!(s.rtl());
    let end = s.end();
    assert!(s.x_of(0) > s.x_of(end), "it starts at the right");
    assert!(s.step(4, false, true) > 4, "left is onwards");
    assert_eq!(s.step(4, true, false), 6, "deleting forward goes by reading order");
    for at in [0, 4, 11, end] {
        assert_eq!(s.at_x(0, s.x_of(at)), at)
    }
    // Letters join: the same letter differs by where it stands.
    let beh = glyphs(&shaped("ببب"));
    assert!(beh.iter().any(|g| g.id != beh[0].id));
    // Lines hang from the right.
    let (x, w, _) = s.broken(200.0).lines().next().unwrap();
    assert_eq!(x + w, 200.0);
    // A number inside still reads left to right.
    let s = shaped("في 123 مساء");
    let at = |c| "في 123 مساء".find(c).unwrap();
    assert!(s.x_of(at('1')) < s.x_of(at('3')));
}

/// Drawn with our own fonts, so the caret goes letter by letter rather than over whole words.
#[test]
fn every_script_we_ship_is_set_by_us() {
    // How many places the caret can be, before each letter with whatever sits on it.
    for (text, stops) in [
        ("שלום", 5),
        ("ภาษาไทย", 8),
        ("ที่นี่", 3),
        ("नमस्ते", 5),
        ("한국어", 4),
        ("ㄱㄴ", 3),
        ("韓國", 3),
    ] {
        let s = shaped(text);
        assert!(glyphs(&s).iter().all(|g| g.font != SYSTEM && g.id != 0), "{text}");
        let (mut at, mut seen) = (0, 1);
        while at < s.end() {
            at = s.step(at, true, false);
            seen += 1
        }
        assert_eq!(seen, stops, "{text}");
    }
    assert!(shaped("שלום").rtl());
}

#[test]
fn words() {
    let t = "Buy milk, 牛乳とパン";
    assert_eq!(word_from(t, 0, true), 3);
    assert_eq!(word_from(t, 3, true), 8);
    assert_eq!(word_from(t, 9, false), 4);
    assert_eq!(&t[word_around(t, 5)], "milk");
    assert_eq!(&t[word_around(t, 10)], "牛乳");
    assert_eq!(word_around("", 0), 0..0);
}

const LATE: &[Font] = &[Font::Lazy {
    from: "fonts/latin.ttf.gz",
    covers: font::LATIN,
}];
const EAGER: &[Font] = &[Font::Eager {
    from: "fonts/latin.ttf.gz",
    covers: font::LATIN,
}];

#[test]
fn lazy_fonts_wait_to_be_needed() {
    let _h = show(LATE, || ());
    assert_eq!(font::wanted(), []);
    let _h = show(EAGER, || ());
    assert_eq!(font::wanted().len(), 1);
    let _h = show(font::ENGLISH, || {
        oi_ui::element::text(oi_ui::element::Val::Is("Hello".into()))
    });
    assert_eq!(font::wanted(), []);
}

ui! {
    Late = <text>"Hello"</>
    Guarded(extra = false) =
        <v fallback={<v w=20 h=20 label="waiting" role=button />}>
            <text>"Hello"</>
            <h>if extra { <text>"こんにちは"</> }</>
        </>
}

#[test]
fn text_shows_once_its_font_arrives() {
    let mut h = show(LATE, || oi_ui::element::component(Late::props()));
    let ink = |h: &mut Harness| h.pixels().2.chunks(4).filter(|p| p[0] < 128).count();
    let room = h.get("Hello").rect;
    assert!(room.w > 0.0 && room.h > 0.0, "blank text keeps its room");
    assert!(font::loading());
    assert_eq!(ink(&mut h), 0);
    h.arrive();
    assert!(!font::loading());
    assert!(ink(&mut h) > 50);
}

/// A font that can't be had doesn't leave anything waiting for good.
#[test]
fn a_lost_font_shows_boxes() {
    let mut h = show(
        &[Font::Lazy {
            from: "no/such/font",
            covers: "41-5a",
        }],
        || oi_ui::element::text(oi_ui::element::Val::Is("ABC".into())),
    );
    h.arrive();
    assert!(!font::loading());
    // The library's own list still has these letters.
    assert_eq!(glyphs(&shape("ABC", TextStyle::DEFAULT)).len(), 3);
}

#[test]
fn a_fallback_stands_in_until_fonts_arrive() {
    let extra = Signal::new(false);
    let mut h = show(LATE, move || oi_ui::element::component(Guarded::props().extra(extra)));
    assert!(
        h.find("waiting").is_some() && h.find("Hello").is_none(),
        "{}",
        h.command("see")
    );
    h.arrive();
    assert!(
        h.find("waiting").is_none() && h.find("Hello").is_some(),
        "{}",
        h.command("see")
    );
    // Once shown, it stays: new text with a new font only leaves a gap of its own.
    h.slow = true;
    extra.set(true);
    h.wait(50.0);
    assert!(font::loading());
    assert!(h.find("waiting").is_none() && h.find("Hello").is_some());
}

#[test]
fn a_fallback_waits_for_your_own_data_too() {
    ui! {
        Own(busy = true) =
            <v waiting={busy} fallback={<text>"One moment"</>}>
                <text>"Done"</>
            </>
    }
    let busy = Signal::new(true);
    let mut h = show(font::ENGLISH, move || {
        oi_ui::element::component(Own::props().busy(busy))
    });
    assert!(h.find("One moment").is_some() && h.find("Done").is_none());
    busy.set(false);
    h.wait(50.0);
    assert!(h.find("One moment").is_none() && h.find("Done").is_some());
}

/// One boundary holds everything back until all of its fonts and pictures are here, and they load side by side.
#[test]
fn a_fallback_waits_for_every_font_at_once() {
    ui! {
        World() =
            <v fallback={<text>"One moment"</>}>
                <text>"English"</>
                <text>"Ελλάδα"</>
                <h><text>"Привет"</></>
                <text>"مرحبا"</>
                <text>"日本"</>
                <img src="nowhere.png" alt="a picture" w=10 h=10 />
            </>
    }
    let mut h = show(font::ENGLISH, || oi_ui::element::component(World::props()));
    let waiting = |h: &Harness| h.find("One moment").is_some() && h.find("English").is_none();
    assert!(waiting(&h));
    let (fonts, pictures) = (font::wanted(), oi_ui::image::wanted());
    let from: Vec<_> = fonts.iter().map(|f| f.1.as_str()).collect();
    for part in ["greek", "cyrillic", "arabic", "japanese", "shaper"] {
        assert!(from.iter().any(|f| f.contains(part)), "{part} not in {from:?}")
    }
    assert_eq!(pictures.len(), 1);
    for (what, _) in fonts {
        assert!(waiting(&h));
        font::deliver(what, None);
        h.wait(20.0)
    }
    assert!(waiting(&h), "the picture is still to come");
    oi_ui::image::deliver(pictures[0].ix, None);
    h.wait(20.0);
    assert!(!waiting(&h) && h.find("日本").is_some());
}

fn laid(text: &str, width: f32, how: Set) -> Vec<(f32, f32)> {
    shaped(text).set(width, how).lines().map(|l| (l.0, l.1)).collect()
}
const PROSE: &str = "In the beginning there was only a small plumber, his taller brother, and a very large number of pipes to look into a";

#[test]
fn balanced_lines_are_as_long_as_each_other() {
    let _h = show(font::ENGLISH, || ());
    let spread = |wrap| {
        let w: Vec<f32> = laid(PROSE, 330.0, Set { wrap, ..Set::default() })
            .iter()
            .map(|l| l.1)
            .collect();
        (
            w.len(),
            w.iter().fold(0.0, |a: f32, b| a.max(*b)) - w.iter().fold(1e9, |a: f32, b| a.min(*b)),
        )
    };
    let (plain, balanced) = (spread(Wrap::On), spread(Wrap::Balance));
    assert!(
        plain.0 == balanced.0 && balanced.1 < plain.1 / 2.0,
        "{plain:?} {balanced:?}"
    );
}

#[test]
fn pretty_text_ends_in_more_than_a_word() {
    let _h = show(font::ENGLISH, || ());
    let mut short = 0;
    for w in 200..400 {
        let lines = laid(
            PROSE,
            w as f32,
            Set {
                wrap: Wrap::Pretty,
                ..Set::default()
            },
        );
        assert!(lines.iter().all(|l| l.1 <= w as f32 + 0.1), "{w}: {lines:?}");
        short += (lines.last().unwrap().1 < w as f32 * 0.2) as usize;
    }
    let greedy = (200..400)
        .filter(|w| laid(PROSE, *w as f32, Set::default()).last().unwrap().1 < *w as f32 * 0.2)
        .count();
    assert!(greedy > 20 && short == 0, "{greedy} {short}");
}

#[test]
fn justified_lines_reach_both_edges() {
    let _h = show(font::ENGLISH, || ());
    let s = shaped(PROSE).set(
        300.0,
        Set {
            align: Align::Stretch,
            ..Set::default()
        },
    );
    let mut ends = vec![0.0f32; s.row_count()];
    let step = s.line_height();
    s.glyphs(|g| {
        let r = (g.y / step) as usize;
        ends[r] = ends[r].max(g.x)
    });
    assert!(
        ends[..ends.len() - 1].iter().all(|e| *e > 285.0) && ends[ends.len() - 1] < 285.0,
        "{ends:?}"
    );
}

#[test]
fn lines_hang_where_they_are_aligned() {
    let _h = show(font::ENGLISH, || ());
    let l = laid(
        "one two\nthree",
        200.0,
        Set {
            align: Align::Center,
            ..Set::default()
        },
    );
    assert!(l.iter().all(|l| (l.0 * 2.0 + l.1 - 200.0).abs() < 0.1), "{l:?}");
    let l = laid(
        "one two\nthree",
        200.0,
        Set {
            align: Align::End,
            ..Set::default()
        },
    );
    assert!(l.iter().all(|l| (l.0 + l.1 - 200.0).abs() < 0.1), "{l:?}");
}

#[test]
fn soft_hyphens_show_only_where_a_line_breaks() {
    let _h = show(font::ENGLISH, || ());
    let n = |w: f32| {
        let s = shaped("extra\u{ad}ordinary").broken(w);
        (s.row_count(), glyphs(&s).len())
    };
    assert_eq!((n(1000.0), n(90.0)), ((1, 13), (2, 14)));
}

ui! {
    Short() = <h w=30><text lines=1 w=fill>"much too long for that"</></>
    Two() = <v w=30><text lines=2>"much too long for that, and for a second line as well"</></>
    Mixed() = <text>"plain " <text weight=bold>"bold"</> " and " <text size=8>"big"</></>
    Along(turn: f32) = <text path={circle(20.0, 5.0)} from={turn}>"round"</>
    Cap() = <v><text trim>"Hxg"</></>
    Digits() =
        <v align=start>
            <text features="tnum">"111"</>
            <text features="tnum">"888"</>
            <text>"111"</>
            <text>"888"</>
        </>
}

#[test]
fn text_past_its_last_line_is_dots() {
    let h = show(font::ENGLISH, || oi_ui::element::component(Short::props()));
    let r = h.get("Text:much").rect;
    assert!(r.w <= 120.0 && r.h == 24.0, "{r:?}");
    let h = show(font::ENGLISH, || oi_ui::element::component(Two::props()));
    assert_eq!(h.get("Text:much").rect.h, 48.0);
}

#[test]
fn parts_of_a_text_read_as_one() {
    let h = show(font::ENGLISH, || oi_ui::element::component(Mixed::props()));
    let whole = h.get("Text:plain bold and big").rect;
    let plain = shaped("plain bold and big").max;
    assert!(whole.w > plain + 10.0 && whole.h == 24.0, "{whole:?} {plain}");
}

#[test]
fn a_path_turns_its_letters() {
    let turn = oi_ui::Signal::new(0.0f32);
    let mut h = show(font::ENGLISH, move || {
        oi_ui::element::component(Along::props().turn(turn))
    });
    let r = h.get("Text:round").rect;
    // The far side of the circle, and nothing beyond.
    assert!((r.h - 180.0).abs() < 1.0, "{r:?}");
    let before = h.pixels().2;
    turn.set(0.25);
    h.wait(50.0);
    assert!(before != h.pixels().2);
}

#[test]
fn trimmed_text_is_as_tall_as_its_capitals() {
    let h = show(font::ENGLISH, || oi_ui::element::component(Cap::props()));
    let r = h.get("Text:Hxg").rect;
    assert!((r.h - 16.0 * 0.714).abs() < 0.5, "{r:?}");
}

#[test]
fn features_need_no_shaper() {
    let h = show(font::ENGLISH, || oi_ui::element::component(Digits::props()));
    let w: Vec<f32> = oi_ui::semantics::semantics(&h.stage)
        .iter()
        .filter(|n| n.role == oi_ui::element::Role::Text)
        .map(|n| n.rect.w)
        .collect();
    assert_eq!(w[0], w[1]);
}
