//! That the components look as they did. If they're meant to look different, `LOOKS=save` keeps how they do now, and what changed is there to
//! see in the pictures.
#![cfg(feature = "headless")]
#![expect(clippy::unwrap_used, reason = "a test that stops is one that fails")]
use oi_ui::{headless::Harness, stage::Event};
use oi_ui_kit::prelude::*;
use std::{fs::File, io::BufReader, path::Path};

/// Pixels to a side of what's compared. Another graphics driver smooths edges a little differently, which this evens out.
const BLOCK: usize = 4;
/// How far apart the colours of one can be, out of 255.
const OFF: f32 = 16.0;

fn blocks((w, h, px): (u32, u32, Vec<u8>)) -> (usize, Vec<f32>) {
    let (across, down) = (w as usize / BLOCK, h as usize / BLOCK);
    let mut out = vec![0.0; across * down * 3];
    for y in 0..down * BLOCK {
        for x in 0..across * BLOCK {
            for c in 0..3 {
                out[(y / BLOCK * across + x / BLOCK) * 3 + c] +=
                    px[(y * w as usize + x) * 4 + c] as f32 / (BLOCK * BLOCK) as f32
            }
        }
    }
    (across, out)
}
fn open(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = File::open(path).unwrap_or_else(|e| panic!("{}: {e}. `LOOKS=save` makes it", path.display()));
    let mut r = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
    let mut px = vec![0; r.output_buffer_size().unwrap()];
    let of = r.next_frame(&mut px).unwrap();
    (of.width, of.height, px)
}

#[test]
fn components_look_as_they_did() {
    let mut wrong = Vec::new();
    for (name, w, h, dark) in [("wide", 275.0, 200.0, false), ("phone", 97.0, 195.0, true)] {
        let window = Window {
            w,
            h,
            dark,
            touch: name == "phone",
            ..Window::default()
        };
        let mut h = Harness::new(window, |w| {
            oi_ui::element::component(components::App::props().window(w))
        })
        .real_pixels(2.0);
        for i in 0..4 {
            h.wait(1000.0);
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/looks/{name}-{i}.png"));
            if std::env::var("LOOKS").is_ok_and(|v| v == "save") {
                h.shot(&path)
            } else {
                let ((across, is), (_, was)) = (blocks(h.pixels()), blocks(open(&path)));
                assert_eq!(is.len(), was.len(), "{name}-{i} has another size");
                let off: Vec<usize> = (0..is.len())
                    .filter(|n| (is[*n] - was[*n]).abs() > OFF)
                    .map(|n| n / 3)
                    .collect();
                if let Some(first) = off.first() {
                    let now = std::env::temp_dir().join(format!("{name}-{i}.png"));
                    h.shot(&now);
                    wrong.push(format!(
                        "{name}-{i} is different in {} places, the first at pixel {}, {}: {} is how it looks now",
                        off.len(),
                        first % across * BLOCK,
                        first / across * BLOCK,
                        now.display()
                    ))
                }
            }
            h.send(Event::Wheel {
                x: 48.0,
                y: 100.0,
                dx: 0.0,
                dy: 150.0,
            })
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"))
}
