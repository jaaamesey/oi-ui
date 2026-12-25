//! Grids, and layouts that apps bring themselves.
#![cfg(feature = "headless")]
use oi_ui::{
    grid::{Arrange, Ask, Axis, Cell, Room},
    headless::Harness,
    prelude::*,
};

/// A box with a name to find it by. Sizes below are in units, which are 4 pixels.
fn w(w: f32) -> Window {
    Window {
        w,
        h: 400.0,
        ..Default::default()
    }
}

ui! {
    /// It fills its cell, whatever that is.
    Box(n: usize, tall = 5) =
        <v role=listitem label="{n}">
            <v h={tall} />
        </>

    Even() =
        <grid cols=3 gap=5>
            for n in 0..5 { <Box n /> }
        </>
    Mixed() =
        <grid cols={(20, fill, fr(2), fit)} rows={each(10)}>
            <Box n=0 />
            <Box n=1 />
            <Box n=2 />
            <v role=listitem label="3">
                <v w=15 />
            </>
        </>
    Many() =
        <grid cols={at_least(30)} gap=2>
            for n in 0..6 { <Box n /> }
        </>
    /// The shape of a page.
    Areas() =
        <grid cols={(20, fill)} rows={(10, fill, 5)} h=fill>
            <v colSpan=2 role=listitem label="top" />
            <v role=listitem label="side" />
            <v role=listitem label="main" />
            <v colSpan=2 role=listitem label="foot" />
        </>
    Tiles() =
        <grid cols=3 rows={each(10)}>
            <v col=1 row=0 rowSpan=2 role=listitem label="a" />
            <v role=listitem label="b" />
            <v colSpan=2 role=listitem label="c" />
            <v role=listitem label="d" />
        </>
    Sits() =
        <grid cols=2 rows={each(20)} align=end>
            <v w=10 h=5 role=listitem label="low" />
            <v w=10 h=5 place=center role=listitem label="mid" />
        </>
    /// As wide as what's in it, and squeezed when there's no room.
    Hugs() =
        <v align=start>
            <grid cols={(fit, fit)} gap=2 role=list label="hug">
                <text nowrap>"some words"</>
                <text>"quite a few more words that can wrap"</>
            </>
        </>
    Rooms() =
        <grid cols={(10, fill)} rows={each(10)}>
            <v><Says /></>
            <v><Says /></>
        </>
    Says() = <text>"room {space.w:.0} by {space.h:.0}"</>

    Ours() =
        <layout by={Stairs { step: 10.0 }} role=list label="stairs">
            for n in 0..3 { <Box n /> }
        </>
}

ui! {
    Bricks() =
        <layout by={masonry} gap=2 role=list label="wall">
            for tall in [10, 4, 4, 3, 5] { <Box n={tall as usize} tall /> }
            <Box n=0 tall={space.w.0 as i32 / 7} />
        </>
    Laid(width: f32) =
        <v align=start w={width}>
            <layout
                by={|ask: &Ask| ask.kids.iter().map(|k| Cell::new(0.0, k.most())).collect::<Vec<_>>()}
                role=list
                label="pile"
            >
                <Box n=1 />
                <v w=12 h=7 />
            </>
        </>
}
/// Two columns, each child in the shorter one.
fn masonry(ask: &Ask) -> Vec<Cell> {
    let w = (ask.width - ask.gap) / 2.0;
    if ask.axis == Axis::X {
        return ask.kids.iter().map(|_| Cell::new(0.0, w)).collect();
    }
    let mut ends = [0.0; 2];
    ask.kids
        .iter()
        .map(|k| {
            let c = (ends[1] < ends[0]) as usize;
            let cell = Cell::new(ends[c], k.most()).across(c as f32 * (w + ask.gap));
            assert_eq!(k.width(), w);
            ends[c] += cell.size + ask.gap;
            cell
        })
        .collect()
}

/// Each further along and further down than the last.
struct Stairs {
    step: f32,
}
impl Arrange for Stairs {
    fn place(&self, ask: &Ask) -> Vec<Cell> {
        let steps = self.step * (ask.kids.len() - 1) as f32;
        let mut at = 0.0;
        ask.kids
            .iter()
            .enumerate()
            .map(|(i, k)| {
                if ask.axis == Axis::Y {
                    let cell = Cell::new(at, k.most());
                    at += cell.size;
                    return cell;
                }
                Cell::new(
                    i as f32 * self.step,
                    if let Room::Of(w) = ask.room {
                        w - steps
                    } else {
                        k.most()
                    },
                )
            })
            .collect()
    }
}

fn at(h: &Harness, name: &str) -> [f32; 4] {
    let r = h.get(name).rect;
    [r.x / 4.0, r.y / 4.0, r.w / 4.0, r.h / 4.0]
}

#[test]
fn a_number_of_columns() {
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Even::props()));
    assert_eq!(
        [at(&h, "0"), at(&h, "1"), at(&h, "2")],
        [[0.0, 0.0, 30.0, 5.0], [35.0, 0.0, 30.0, 5.0], [70.0, 0.0, 30.0, 5.0]]
    );
    assert_eq!(at(&h, "4"), [35.0, 10.0, 30.0, 5.0]);
}

#[test]
fn columns_of_every_kind() {
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Mixed::props()));
    assert_eq!(
        [at(&h, "0")[2], at(&h, "1")[2], at(&h, "2")[2], at(&h, "3")[2]].map(|v| (v * 100.0).round()),
        [2000.0, 2167.0, 4333.0, 1500.0]
    );
    assert_eq!(at(&h, "3")[3], 10.0);
}

#[test]
fn as_many_columns_as_fit() {
    let mut h = Harness::new(w(400.0), |_| oi_ui::__component(Many::props()));
    assert_eq!((at(&h, "3")[0], at(&h, "0")[2]), (0.0, 32.0));
    h.resize(240.0, 400.0);
    assert_eq!((at(&h, "2")[0], at(&h, "0")[2]), (0.0, 29.0 + 31.0));
    h.resize(256.0, 400.0);
    assert_eq!((at(&h, "2")[0], at(&h, "0")[2]), (0.0, 31.0));
}

#[test]
fn spans_and_places() {
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Areas::props()));
    assert_eq!(
        ["top", "side", "main", "foot"].map(|n| at(&h, n)),
        [
            [0.0, 0.0, 100.0, 10.0],
            [0.0, 10.0, 20.0, 85.0],
            [20.0, 10.0, 80.0, 85.0],
            [0.0, 95.0, 100.0, 5.0]
        ]
    );
    let h = Harness::new(w(120.0), |_| oi_ui::__component(Tiles::props()));
    assert_eq!(
        ["a", "b", "c", "d"].map(|n| at(&h, n)),
        [
            [10.0, 0.0, 10.0, 20.0],
            [0.0, 0.0, 10.0, 10.0],
            [0.0, 20.0, 20.0, 10.0],
            [20.0, 20.0, 10.0, 10.0]
        ]
    );
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Sits::props()));
    assert_eq!(
        ["low", "mid"].map(|n| at(&h, n)),
        [[0.0, 15.0, 10.0, 5.0], [70.0, 7.5, 10.0, 5.0]]
    );
}

#[test]
fn it_goes_by_its_content_until_theres_no_room() {
    let mut h = Harness::new(w(800.0), |_| oi_ui::__component(Hugs::props()));
    let (wide, one) = (at(&h, "hug"), at(&h, "some words"));
    assert!(wide[2] < 150.0 && wide[3] == 6.0, "{wide:?}");
    h.resize(200.0, 400.0);
    let (tight, still) = (at(&h, "hug"), at(&h, "some words"));
    assert!(tight[2] <= 50.0 && tight[3] > 6.0, "{tight:?}");
    assert_eq!(one[2], still[2], "what can't wrap keeps its width");
}

#[test]
fn whats_in_a_cell_knows_its_room() {
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Rooms::props()));
    assert!(h.find("room 10 by 10").is_some() && h.find("room 90 by 10").is_some());
}

#[test]
fn a_layout_is_a_function() {
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Ours::props()));
    assert_eq!(
        ["0", "1", "2"].map(|n| at(&h, n)),
        [[0.0, 0.0, 80.0, 5.0], [10.0, 5.0, 80.0, 5.0], [20.0, 10.0, 80.0, 5.0]]
    );
    assert_eq!(at(&h, "stairs"), [0.0, 0.0, 100.0, 15.0]);
}

#[test]
fn a_plain_function_can_choose_columns_by_height() {
    let h = Harness::new(w(408.0), |_| oi_ui::__component(Bricks::props()));
    // 10 on the left, then 4, 4 and (the 4s end at 12, as does the 10, and ties go left) 3 there, 5 on the right.
    assert_eq!(
        ["10", "4", "3", "5"].map(|n| at(&h, n)),
        [
            [0.0, 0.0, 50.0, 10.0],
            [52.0, 0.0, 50.0, 4.0],
            [0.0, 12.0, 50.0, 3.0],
            [52.0, 12.0, 50.0, 5.0]
        ]
    );
    let wall = at(&h, "wall");
    assert_eq!(
        (wall[2], wall[3]),
        (102.0, at(&h, "0")[1] + at(&h, "0")[3]),
        "as tall as its tallest column"
    );
    let h = Harness::new(w(400.0), |_| oi_ui::__component(Laid::props().width(100.0)));
    assert_eq!(
        at(&h, "pile"),
        [0.0, 0.0, 12.0, 7.0],
        "and one made on the spot goes by its content"
    );
}
