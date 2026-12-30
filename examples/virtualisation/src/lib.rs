//! Two lists far too long to build: a feed of 100,000 posts, and a sheet of 100,000 rows by 1,000 columns.
#![no_std]
extern crate alloc;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use oi_ui::font::{self, Font};
use oi_ui_kit::prelude::*;

#[derive(Clone, PartialEq)]
pub struct Post {
    pub id: usize,
    pub liked: bool,
}
/// The ones from `from` up, as they'd come from a server.
pub fn posts(from: usize, count: usize) -> Vec<Post> {
    (from..from + count).map(|id| Post { id, liked: false }).collect()
}

const PEOPLE: [&str; 6] = ["Mario", "Λουίτζι", "Дейзи", "Koopa", "Toad", "Lena"];
/// All from the Super Mario Bros. film of 1993, some of it translated.
const SAID: [&str; 8] = [
    "Nothing's impossible, Mario. Improbable, unlikely, but never impossible.",
    "Do you know what I love about mud? It's clean and it's dirty at the same time.",
    "Μάριο, έχω ένα προαίσθημα. Έχω το προαίσθημα πως δεν είμαστε πια στο Μπρούκλιν.",
    "Доверься грибу!",
    "Right now, on Miraculous World, this guy just found out he was in another dimension.",
    "Uh, I'm a vegetarian. I don't eat anything with a face.",
    "Mario Brothers Plumbing. No leak too small.",
    "Thợ sửa ống nước à? Báo động, có thợ sửa ống nước!",
];
/// How wide each of the pictures is for its height. A server would send that along, so that there's room for one before it's here.
const SHAPES: [f32; 4] = [320.0 / 180.0, 1.0, 320.0 / 420.0, 320.0 / 140.0];
/// Numbers that look random but are always the same for a post.
fn mix(id: usize, salt: usize) -> usize {
    let x = (id as u64 ^ ((salt as u64) << 40)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((x ^ (x >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 33) as usize
}
/// Mostly short. One in twenty goes on for up to forty lines.
fn words(id: usize) -> Str {
    let lines = if mix(id, 1) % 20 == 0 {
        8 + mix(id, 2) % 33
    } else {
        1 + mix(id, 2) % 4
    };
    (0..lines)
        .map(|i| SAID[mix(id, 3 + i) % SAID.len()])
        .collect::<Vec<_>>()
        .join(if lines > 4 { "\n" } else { " " })
        .into()
}

pub const ROWS: usize = 100_000;
pub const COLUMNS: usize = 1_000;
/// Every column has its own width, from narrow to wide.
fn width(c: usize) -> f32 {
    14.0 + (mix(c, 9) % 5) as f32 * 5.0
}
/// A, B, … Z, AA, AB, …
fn letters(c: usize) -> String {
    let last = (b'A' + (c % 26) as u8) as char;
    if c < 26 {
        last.into()
    } else {
        letters(c / 26 - 1) + last.encode_utf8(&mut [0; 4])
    }
}
fn formula(r: usize, c: usize) -> Str {
    match c % 5 {
        0 => format!("{}{}", letters(c), r + 1),
        1 => PEOPLE[mix(r, c) % 6].into(),
        2 => format!("£{}.{:02}", mix(r, c) % 9000, mix(c, r) % 100),
        3 => format!("{}%", mix(r, c) % 100),
        _ => format!("{}", mix(r, c) % 100_000),
    }
    .into()
}

/// Has the app do nothing else for a few seconds, as something that takes long would.
fn freeze() {
    // Unoptimised, each turn takes far longer.
    let turns = if cfg!(debug_assertions) {
        400_000_000
    } else {
        4_000_000_000
    };
    for i in 0..turns {
        core::hint::black_box::<u64>(i);
    }
}

// People say things in these scripts as well, so the fonts are fetched at the start rather than when a post first needs one.
oi_ui::launch!(App, fonts: [
    font::ENGLISH[0],
    Font::Eager { from: "fonts/greek.ttf.gz", covers: font::GREEK },
    Font::Eager { from: "fonts/cyrillic.ttf.gz", covers: font::CYRILLIC },
    Font::Eager { from: "fonts/vietnamese.ttf.gz", covers: font::VIETNAMESE },
]);

ui! {
    App(mut window: Window) =
        sheet := window.route == "/sheet"
        <v h=fill bg=background ink=on_surface>
            <h px=4 py=2 gap=2 bg=surface>
                <btn look={if sheet { plain } else { soft }} onClick={|| window.route = "/"}>"Feed"</>
                <btn look={if sheet { soft } else { plain }} onClick={|| window.route = "/sheet"}>"Sheet"</>
                <v w=fill />
                // Scrolling goes on meanwhile, if it's on.
                <btn look=plain onClick={|| freeze()}>"Freeze the app"</>
                <btn
                    look={if window.async_scroll { soft } else { plain }}
                    onClick={|| window.async_scroll = !window.async_scroll}
                >
                    {if window.async_scroll { "Async scrolling on" } else { "Async scrolling off" }}
                </>
            </>
            <divider />
            // Letters of another font have other widths, so nothing shows until they're all here.
            <v
                h=fill
                align=stretch
                waiting={font::loading()}
                fallback={<v pad=4><text color=on_surface_dim>"One moment"</></>}
            >
                if sheet {
                    <Sheet rows={ROWS} columns={COLUMNS} />
                } else {
                    <Feed posts={List::from(posts(0, 100_000))} />
                }
            </>
        </>

    Feed(mut posts: List<Post>, eager = false) =
        untracked mut newest := 1_000_000
        mut to := None::<usize>
        more := || {
            let next = posts.len();
            posts.extend(crate::posts(next, 50))
        }
        <h px=4 py=2 gap=2 bg=surface wrap>
            <btn
                look=soft
                onClick={|| {
                    posts.splice(0, crate::posts(newest, 5));
                    newest += 5
                }}
            >
                "5 new posts"
            </>
            <btn look=plain onClick={|| to = Some(posts.len() / 2)}>"Middle"</>
            <btn look=plain onClick={|| to = Some(posts.len() - 1)}>"End"</>
            <text style=label color=on_surface_dim>"{posts.len()} posts"</>
        </>
        <divider />
        <v scroll h=fill px=4 onNearEnd={more}>
            <v w=fill max_w=140 place=center gap=3 py=4>
                for mut post in posts key=post.id eager={eager} reveal={mut to} { <Entry mut post /> }
            </>
        </>

    Entry(mut post: Post) =
        id := post.id
        view := mix(id, 61) % 4
        <v role=listitem bg=surface r=xl pad=4 gap=3>
            <h gap=2>
                <v w=8 h=8 r=full bg=primary_soft ink=on_primary_soft justify=center>
                    <text style=label place=center>{&PEOPLE[mix(id, 0) % 6][..2]}</>
                </>
                <text style=label>{PEOPLE[mix(id, 0) % 6]}</>
                <text style=caption color=on_surface_faint>"#{id}"</>
            </>
            <text>{words(id)}</>
            if mix(id, 50) % 6 == 0 {
                <v border=0.25 border_color=edge r=lg pad=3 gap=1>
                    <text style=label>{PEOPLE[mix(id, 51) % 6]}</>
                    <text color=on_surface_dim>{SAID[mix(id, 52) % 8]}</>
                </>
            }
            if mix(id, 60) % 5 == 0 {
                <img
                    src="pictures/{view}.svg"
                    alt="A view of the hills"
                    w=fill
                    aspect={SHAPES[view]}
                    r=lg
                    fallback={<v bg=primary_soft />}
                />
            }
            <h>
                <btn look={if post.liked { soft } else { plain }} onClick={|| post.liked = !post.liked}>
                    {if post.liked { "Liked" } else { "Like" }}
                </>
            </>
        </>

    Sheet(rows: usize, columns: usize, eager = false) =
        mut edits := BTreeMap::<(usize, usize), Str>::new()
        <v scroll=both h=fill bg=surface style=label>
            for r in 0..rows h=8 eager={eager} {
                <h align=stretch>for c in 0..columns w=width(c) eager={eager} { <Cell r c mut edits /> }</>
            }
        </>

    Cell(r: usize, c: usize, mut edits: BTreeMap<(usize, usize), Str>) =
        mut editing := false
        mut draft := ""
        shown := edits.get(&(r, c)).cloned().unwrap_or_else(|| formula(r, c))
        <h
            px=2
            clip
            border=0.125
            border_color=edge
            onDoubleClick={|| {
                draft = shown;
                editing = true
            }}
        >
            if editing {
                <input
                    value={mut draft}
                    label="Cell"
                    w=fill
                    focus={mut editing}
                    onEnter={|| {
                        edits.update(|e| {
                            e.insert((r, c), draft.clone());
                        });
                        editing = false
                    }}
                    onEscape={|| editing = false}
                    onBlur={|| editing = false}
                />
            } else {
                <text nowrap>{shown}</>
            }
        </>
}
