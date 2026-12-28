#![cfg(feature = "headless")]
//! What shows what's behind it still does in something that's posed or faded.
use oi_ui::{headless::Harness, prelude::*};

ui! {
    /// Left half red, right half blue. Over both is a group with something white in it, then a pane that blurs.
    Scene(pose: Pose, around: Pose, opacity: Num, x: Num) =
        <v w=100>
            <h h=100>
                <v w={x} h=100 bg="#ff0000" />
                <v w={100 - x} h=100 bg="#0000ff" />
            </>
            <v h=0>
                <v w=100 h=100 dy=-100 pose={around}>
                    <v w=1 h=1 />
                    <v h=0>
                        <v w=100 h=100 dy=-1 pose={pose} opacity={opacity}>
                            <v h=0 w=0>
                                <v w=10 h=10 dx=45 dy=70 bg="#ffffff" />
                            </>
                            <v h=0 w=0>
                                <v w=40 h=40 dx=30 dy=20 backdropBlur=2 />
                            </>
                            <v h=0 w=0>
                                <v w=20 h=20 dx=40 dy=65 backdropBlur=2 />
                            </>
                        </>
                    </>
                </>
            </>
        </>
}
fn scene(pose: Pose, around: Pose, opacity: f32) -> (Harness, Signal<Num>) {
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let to = out.clone();
    let h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        move |_| {
            let x = Signal::new(Num(50.0));
            to.set(Some(x));
            oi_ui::element::component(
                Scene::props()
                    .pose(Signal::new(pose))
                    .around(Signal::new(around))
                    .opacity(Signal::new(Num(opacity)))
                    .x(x),
            );
        },
    );
    (h, out.get().unwrap())
}
/// The colour of one of the real pixels, of which there are 4 to a unit.
#[track_caller]
fn is(h: &mut Harness, x: u32, y: u32, want: [u8; 3], off: u8) {
    let (w, _, p) = h.pixels();
    let i = ((y * w + x) * 4) as usize;
    let got = [p[i], p[i + 1], p[i + 2]];
    assert!(
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= off),
        "{got:?} rather than {want:?} at {x}, {y}"
    )
}

#[test]
fn it_blurs_what_is_behind_the_group_too() {
    let same = Pose::new();
    let poses = [
        (same, same),
        (same.scale(0.5), same),
        (same, same.scale(0.5)),
        (same.scale(0.8), same.scale(0.7)),
        (same.turn(0.5).shift(0, -20), same),
        (same.turn(0.25), same.turn(-0.25)),
        (same.tilt(0.0, 0.1), same),
        (same.shift(3, 0), same.scale(0.6)),
    ];
    let sizes = [1.0, 0.5, 0.5, 0.56, 1.0, 1.0, 1.0, 0.6];
    for (i, (pose, around)) in poses.into_iter().enumerate() {
        let (mut h, x) = scene(pose, around, 1.0);
        if let Ok(d) = std::env::var("SHOTS") {
            h.shot(format!("{d}/behind-{i}.png"))
        }
        // Sharp without it. The smaller the group, the less it blurs.
        let mixed = |off: f32| {
            let r = 255.0 / (1.0 + (1.702 * off / (8.0 * sizes[i])).exp());
            [r as u8, 0, 255 - r as u8]
        };
        for off in [-6, -2, 2, 6] {
            is(&mut h, (200 + off) as u32, 170, mixed(off as f32 + 0.5), 16)
        }
        // It keeps up with what changes behind it.
        x.set(Num(48.0));
        h.wait(20.0);
        for off in [-6, -2, 2, 6] {
            is(&mut h, (192 + off) as u32, 170, mixed(off as f32 + 0.5), 16)
        }
    }
}

#[test]
fn what_is_in_the_group_counts_as_well() {
    let (mut plain, _) = scene(Pose::new(), Pose::new(), 1.0);
    let (_, _, want) = plain.pixels();
    let (mut turned, _) = scene(Pose::new().turn(0.0001), Pose::new(), 1.0);
    let (_, _, got) = turned.pixels();
    let i = ((300 * 400 + 200) * 4) as usize;
    assert!(
        want[i + 1] > 120,
        "it has some of the white in it: {:?}",
        &want[i..i + 3]
    );
    for (x, y) in [(200, 300), (170, 300), (230, 280), (200, 270)] {
        let i = (y * 400 + x) * 4;
        assert!(
            (0..3).all(|c| got[i + c].abs_diff(want[i + c]) < 8),
            "{:?} rather than {:?} at {x}, {y}",
            &got[i..i + 3],
            &want[i..i + 3]
        )
    }
}

#[test]
fn it_fades_with_the_group() {
    let (mut h, _) = scene(Pose::new(), Pose::new(), 0.5);
    is(&mut h, 197, 170, [197, 0, 58], 16);
    is(&mut h, 203, 170, [58, 0, 197], 16);
}

ui! {
    Drops() =
        <v h=fill bg="#ffffff" fuse=4>
            for _i in 0..4 { <v pin=start w=12 h=12 dx=10 dy=10 r=full glass=1 bg="#ff0000" /> }
        </>
}
#[test]
fn drops_on_top_of_each_other_are_no_bigger_than_one() {
    let mut h = Harness::new(
        Window {
            w: 100.0,
            h: 100.0,
            ..Default::default()
        },
        |_| oi_ui::element::component(Drops::props()),
    );
    is(&mut h, 64, 64, [255, 0, 0], 2);
    is(&mut h, 43, 43, [255, 255, 255], 2);
    is(&mut h, 84, 84, [255, 255, 255], 2);
}
