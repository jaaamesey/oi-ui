//! Pictures: size, shape, sharpness, and arriving late.
#![cfg(feature = "headless")]
use oi_ui::{
    font,
    headless::Harness,
    image::{self, size},
    prelude::*,
};

/// 40 by 20, left half red and right half blue.
const TWO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><path d="M0 0h20v20H0z" fill="#f00"/><path d="M20 0h20v20H20z" fill="#00f"/></svg>"##;
const PHOTO: &[u8] = include_bytes!("../../../examples/gallery/web/pictures/dawn.jpg");

fn show(ui: impl Fn() + 'static) -> Harness {
    Harness::new(
        Window {
            w: 400.0,
            h: 300.0,
            ..Default::default()
        },
        move |_| ui(),
    )
}
fn at(h: &mut Harness, x: f32, y: f32) -> [u8; 3] {
    let (w, _, p) = h.pixels();
    let i = (y as usize * w as usize + x as usize) * 4;
    [p[i], p[i + 1], p[i + 2]]
}
fn rect(h: &Harness, name: &str) -> (f32, f32, f32, f32) {
    let r = h.get(name).rect;
    (r.x, r.y, r.w, r.h)
}
fn held() -> String {
    image::describe()
}

ui! {
    Shapes() =
        <v align=start>
            <img src={TWO} alt="own size" />
            <img src={TWO} alt="by width" w=30 />
            <img src={TWO} alt="by height" h=5 />
            <h w=5><img src={TWO} alt="squeezed" /></>
        </>
    Fits() =
        <v align=start>
            <img src={TWO} alt="cover" w=10 h=10 />
            <img src={TWO} alt="contain" w=10 h=10 fit=contain />
            <img src={TWO} w=10 h=10 r=full />
        </>
    Grows(w = 10.0) = <v align=start><img src={TWO} alt="it" w={w} /></>
    Twice() =
        <v align=start>
            <img src={PHOTO} w=10 />
            <img src={PHOTO} w=90 />
        </>
    Late() = <v fallback={<text>"One moment"</>}><img src="nowhere.png" alt="it" w=10 h=10 /></>
}

#[test]
fn pictures_keep_their_shape() {
    let h = show(|| oi_ui::element::component(Shapes::props()));
    assert_eq!(rect(&h, "own size"), (0.0, 0.0, 40.0, 20.0));
    assert_eq!(rect(&h, "by width"), (0.0, 20.0, 120.0, 60.0));
    assert_eq!(rect(&h, "by height"), (0.0, 80.0, 40.0, 20.0));
    assert_eq!(rect(&h, "squeezed"), (0.0, 100.0, 20.0, 10.0));
}

#[test]
fn cover_cuts_and_contain_does_not() {
    let mut h = show(|| oi_ui::element::component(Fits::props()));
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    let empty = at(&mut h, 200.0, 200.0);
    // Boxes of 40: the first is full of the picture's middle, the second has room above and below.
    assert_eq!([at(&mut h, 2.0, 2.0), at(&mut h, 37.0, 37.0)], [red, blue]);
    assert_eq!(
        [
            at(&mut h, 2.0, 42.0),
            at(&mut h, 2.0, 60.0),
            at(&mut h, 37.0, 60.0),
            at(&mut h, 2.0, 78.0)
        ],
        [empty, red, blue, empty]
    );
    assert_eq!(
        [at(&mut h, 1.0, 81.0), at(&mut h, 10.0, 100.0)],
        [empty, red],
        "corners are cut"
    );
}

#[test]
fn an_svg_is_drawn_again_when_it_grows() {
    let w = Signal::new(10.0f32);
    let mut h = show(move || oi_ui::element::component(Grows::props().w(w)));
    for to in [90.0, 20.0] {
        w.set(to);
        h.wait(50.0);
        assert_eq!(held(), "1 pictures, 0 on their way,", "one size is kept");
        let mid = to * 2.0;
        // The edge between the halves is as sharp as the screen allows.
        assert_eq!(
            [at(&mut h, mid - 2.0, 5.0), at(&mut h, mid + 1.0, 5.0)],
            [[255, 0, 0], [0, 0, 255]]
        );
    }
}

#[test]
fn a_photo_is_only_as_big_as_it_shows() {
    assert_eq!(size((1800.0, 1200.0), false, (40.0, 0.0)), (56, 38));
    assert_eq!(
        size((1800.0, 1200.0), false, (5000.0, 0.0)),
        (1800, 1200),
        "and never blown up"
    );
    assert_eq!(size((40.0, 20.0), true, (0.0, 50.0)), (100, 50));
    // The same one at two sizes settles down with both.
    let mut h = show(|| oi_ui::element::component(Twice::props()));
    h.wait(100.0);
    assert_eq!(held(), "2 pictures, 0 on their way,");
}

#[test]
fn a_fallback_waits_for_pictures() {
    let mut h = Harness::slow(
        Window {
            w: 400.0,
            h: 300.0,
            ..Default::default()
        },
        font::ENGLISH,
        |_| oi_ui::element::component(Late::props()),
    );
    assert!(h.find("One moment").is_some() && h.find("it").is_none());
    // Even one that never comes doesn't hold everything up.
    h.arrive();
    assert!(h.find("One moment").is_none() && h.find("it").is_some());
}

#[test]
fn a_fallback_waits_for_every_picture_at_once() {
    ui! {
        Three() =
            <v fallback={<text>"One moment"</>}>
                <img src={TWO} alt="first" />
                <h><img src={PHOTO} alt="second" w=20 /></>
                <text>"Caption"</>
                if true { <img src="nowhere.png" alt="third" w=10 h=10 /> }
            </>
    }
    let mut h = Harness::slow(
        Window {
            w: 400.0,
            h: 300.0,
            ..Default::default()
        },
        font::ENGLISH,
        |_| oi_ui::element::component(Three::props()),
    );
    let mut wanted = image::wanted();
    assert_eq!(wanted.len(), 3, "all asked for together");
    let two = |ix| {
        (
            ix,
            Some(image::Got {
                natural: (40.0, 20.0),
                vector: false,
                pixels: image::Pixels {
                    w: 1,
                    h: 1,
                    data: image::Data::Bytes(vec![255; 4]),
                },
            }),
        )
    };
    while let Some(w) = wanted.pop() {
        assert!(
            h.find("One moment").is_some() && h.find("Caption").is_none() && h.find("first").is_none(),
            "{} still to come",
            wanted.len() + 1
        );
        let (ix, got) = two(w.ix);
        image::deliver(ix, got);
        h.wait(20.0);
    }
    assert!(h.find("One moment").is_none() && h.find("Caption").is_some() && h.find("first").is_some());
}

ui! {
    Laid() =
        <v align=start>
            <img src={TWO} w=10 h=20 fit=stretch />
            <img src={TWO} w=30 h=15 fit=tile />
            <img src={TWO} w=30 h=5 fit={tiled(5)} />
            <img src={TWO} w=30 h=10 fit=tile_x />
            <img src={TWO} w=5 h=15 fit=tile_y />
        </>
    Rows(w = 40.0) =
        <v w={w}>
            <img src={TWO} alt="across" w=fill fit=tile />
            <img src={TWO} alt="strip" w=fill fit=tile_x />
            <h h=30><img src={TWO} alt="down" h=fill fit=tile_y /></>
        </>
}

#[test]
fn stretched_and_repeated() {
    let mut h = show(|| oi_ui::element::component(Laid::props()));
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    let (w, _, p) = h.pixels();
    let at = |x: f32, y: f32| {
        let i = (y as usize * w as usize + x as usize) * 4;
        [p[i], p[i + 1], p[i + 2]]
    };
    let empty = at(390.0, 290.0);
    // Halves as wide as those of the box, all the way down it.
    for y in [1.0, 78.0] {
        assert_eq!(
            [at(1.0, y), at(18.0, y), at(21.0, y), at(38.0, y), at(41.0, y)],
            [red, red, blue, blue, empty],
            "stretch at {y}"
        )
    }
    // 40 wide each, 20 each, and as high as the box, which makes them 80. From the top left, and cut off at the end.
    for (y, half) in [
        (82.0, 20.0),
        (138.0, 20.0),
        (142.0, 10.0),
        (158.0, 10.0),
        (162.0, 40.0),
        (198.0, 40.0),
    ] {
        for i in 0..(120.0 / half) as i32 {
            for x in [i as f32 * half + 1.0, (i + 1) as f32 * half - 2.0] {
                assert_eq!(at(x, y), if i % 2 == 0 { red } else { blue }, "at {x}, {y}")
            }
        }
        assert_eq!(at(121.0, y), empty);
    }
    for y in [201.0, 258.0] {
        assert_eq!([at(2.0, y), at(17.0, y)], [red, blue])
    }
}

#[test]
fn what_repeats_is_one_high_unless_told() {
    let h = show(|| oi_ui::element::component(Rows::props()));
    assert_eq!(rect(&h, "across"), (0.0, 0.0, 160.0, 20.0));
    assert_eq!(rect(&h, "strip"), (0.0, 20.0, 160.0, 20.0));
    assert_eq!(rect(&h, "down"), (0.0, 40.0, 40.0, 120.0));
}

/// 4 by 4 pixels, in squares of one, as a PNG.
fn checks() -> &'static [u8] {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 4, 4);
    e.set_color(png::ColorType::Grayscale);
    e.write_header()
        .unwrap()
        .write_image_data(
            &(0..16)
                .map(|i| if (i % 4 + i / 4) % 2 == 0 { 0 } else { 255 })
                .collect::<Vec<u8>>(),
        )
        .unwrap();
    out.leak()
}

#[test]
fn pixel_art_stays_square() {
    let art = checks();
    for fit in [
        image::Fit::Cover,
        image::Fit::Stretch,
        image::Fit::TileX,
        image::Fit::Tiled(10.0),
    ] {
        for sharp in [true, false] {
            let mut h = show(move || {
                ui! {
                    Art(art: Src, fit: image::Fit, sharp: bool) =
                        <v align=start><img src={art} w=20 h=10 fit={fit} pixelated={sharp} /></>
                }
                oi_ui::element::component(Art::props().art(Src::from(art)).fit(fit).sharp(sharp))
            });
            let (w, _, p) = h.pixels();
            let grey = (0..80 * 40)
                .map(|i| (i / 80 * w as usize + i % 80) * 4)
                .filter(|i| !matches!(p[*i], 0 | 255))
                .count();
            assert_eq!(grey == 0, sharp, "{fit:?} {sharp}: {grey} are neither");
        }
    }
}

/// What's next to each other across the edge of a tile is as much alike as inside of one.
#[test]
fn smooth_tiles_run_into_each_other() {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 4, 1);
    e.set_color(png::ColorType::Grayscale);
    e.write_header().unwrap().write_image_data(&[0, 255, 255, 255]).unwrap();
    let art: &'static [u8] = out.leak();
    let mut h = show(move || {
        ui! { Strip(art: Src) = <v align=start><img src={art} w=60 h=10 fit={tiled(20)} /></> }
        oi_ui::element::component(Strip::props().art(Src::from(art)))
    });
    let p = h.pixels().2;
    let row: Vec<i32> = (0..240).map(|x| p[(400 * 5 + x) * 4] as i32).collect();
    assert_eq!(
        row.windows(2)
            .map(|p| (p[0] - p[1]).abs())
            .max()
            .map(|d| (1..30).contains(&d)),
        Some(true),
        "{row:?}"
    );
}
