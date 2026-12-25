//! The same thing on any computer: each argument is a row of buttons to press, and `target/gameboy.ppm` how it looks after.
//! `pack` uses all of the app instead, and keeps what that drew for the ROM.
use crate::{
    console::{Console, H, W},
    soft::Soft,
};

pub fn main() {
    let (mut c, mut px, mut now) = (Console::new(Soft::default()), vec![0u16; W * H], 0.0);
    let mut press = |c: &mut Console, buttons: &str| {
        for b in core::iter::once(' ').chain(buttons.chars()) {
            c.press(b, now);
            for _ in 0..30 {
                now += 16.0;
                c.frame(now, |x: usize, y: usize, row: &[u16]| {
                    px[y * W + x..][..row.len()].copy_from_slice(row)
                });
            }
        }
    };
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "pack") {
        // A todo of each row of letters. `pack` adds each letter half a pixel on. Then a tick, the filters, and an edit.
        for row in ["", "v", "v"] {
            press(&mut c, row);
            for _ in 0..12 {
                press(&mut c, "A>")
            }
            press(&mut c, "S")
        }
        for _ in 0..24 {
            press(&mut c, "RA")
        }
        return std::fs::write("target/gameboy.pack", c.pack()).unwrap();
    }
    for a in args {
        press(&mut c, &a)
    }
    let mut out = format!("P6 {W} {H} 255\n").into_bytes();
    out.extend(
        px.iter()
            .flat_map(|p| [p & 31, p >> 5 & 31, p >> 10 & 31].map(|v| (v << 3 | v >> 2) as u8)),
    );
    std::fs::write("target/gameboy.ppm", out).unwrap()
}
