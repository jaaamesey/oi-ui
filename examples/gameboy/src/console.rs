//! What there is of a host: buttons in, rows of pixels out.
#[cfg(not(target_os = "none"))]
use crate::soft::{Area, Pixel};
use crate::{
    app::App,
    soft::{Screen, Soft},
};
use oi_ui::{
    stage::{Event, Stage},
    window::Window,
};

pub const W: usize = 240;
pub const H: usize = 160;

/// How many of its pixels go in a unit. There are so few that everything has to be small.
///
/// Everything stands on 1024ths of a unit. One of these is 366 of them, so that what scrolls can be moved instead of drawn.
const SCALE: f32 = 1024.0 / 366.0;

pub struct Console {
    stage: Stage,
    soft: Soft,
}
impl Console {
    pub fn new(soft: Soft) -> Self {
        oi_ui::font::install(oi_ui::font::ENGLISH);
        let window = Window {
            w: W as f32 / SCALE,
            h: H as f32 / SCALE,
            // With more than that it runs out of memory.
            ahead: 0.4,
            ..Window::default()
        };
        let mut stage = Stage::new(window, |window| {
            oi_ui::__component(App::props().window(oi_ui::reactive::Mut(window)))
        });
        stage.set_real_pixels(SCALE);
        Console { stage, soft }
    }

    /// The buttons by their letters: `<` `>` `^` `v`, A, B, L, R, S for start, and s for select, which shows what each frame draws.
    pub fn press(&mut self, button: char, now: f64) {
        if button == 's' {
            return self.stage.window.update(|w| w.show_changes = !w.show_changes);
        }
        let typing = self.stage.typing();
        let (key, shift) = match button {
            // Away from a field, there's nothing to go sideways in but the order Tab has.
            '^' if !typing => ("Tab", true),
            'v' if !typing => ("Tab", false),
            '<' if !typing => ("Tab", true),
            '>' if !typing => ("Tab", false),
            '^' => ("ArrowUp", false),
            'v' => ("ArrowDown", false),
            '<' => ("ArrowLeft", false),
            '>' => ("ArrowRight", false),
            'L' => ("Tab", true),
            'R' => ("Tab", false),
            'A' => ("Enter", false),
            'S' => ("Enter", true),
            'B' => (if typing { "Backspace" } else { "Escape" }, false),
            _ => return,
        };
        self.stage.event(
            Event::Key {
                key: key.into(),
                shift,
                word: false,
            },
            now,
        );
    }

    /// All that has been drawn, for the one in the ROM to start with.
    #[cfg(not(target_os = "none"))]
    pub fn pack(&self) -> Vec<u8> {
        self.soft.pack()
    }

    /// Whether there was anything to draw.
    pub fn frame(&mut self, now: f64, to: &mut impl Screen) -> bool {
        let drawn = self.stage.draw(now);
        if let Some(d) = &drawn {
            self.soft.draw(d, to)
        }
        drawn.is_some()
    }
    #[cfg(target_os = "none")]
    /// What's next, when nothing was pressed.
    pub fn idle(&mut self, now: f64) -> oi_ui::stage::Next {
        self.stage.idle(now)
    }
}

/// A screen that's only kept in memory.
#[cfg(not(target_os = "none"))]
pub struct Shot(pub Vec<Pixel>);
#[cfg(not(target_os = "none"))]
impl Default for Shot {
    fn default() -> Self {
        Shot(vec![0; W * H])
    }
}
#[cfg(not(target_os = "none"))]
impl Screen for Shot {
    fn put(&mut self, x: usize, y: usize, row: &[Pixel]) {
        self.0[y * W + x..][..row.len()].copy_from_slice(row)
    }
    fn shift(&mut self, area: Area, (x, y): (i32, i32)) {
        let was = self.0.clone();
        let to = area.cut(area.at((x, y)));
        for row in to.y..to.b {
            for i in to.x..to.r {
                self.0[row as usize * W + i as usize] = was[(row - y) as usize * W + (i - x) as usize]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oi_ui::{
        headless::Harness,
        paint::Rect,
        prelude::*,
        stage::{Drawn, Event},
    };

    /// All of a frame, drawn by itself.
    fn whole(d: &Drawn) -> Shot {
        let mut out = Shot::default();
        let mut all = d.clone();
        (all.moved, all.damage) = (None, vec![Rect::new(0.0, 0.0, W as f32 / SCALE, H as f32 / SCALE)]);
        Soft::default().draw(&all, &mut out);
        out
    }
    fn same(a: &Shot, b: &Shot, what: &str) {
        let off = a.0.iter().zip(&b.0).position(|(a, b)| a != b);
        assert_eq!(off.map(|i| (i % W, i / W)), None, "{what}")
    }

    /// Every frame, what's on screen after moving what was there and drawing only what changed is what drawing all of it would give.
    #[test]
    fn what_changed_is_all_that_changed() {
        let (mut c, mut on, mut now) = (Console::new(Soft::default()), Shot::default(), 0.0);
        let (mut frames, mut moved) = (0, 0);
        for b in " A>AvASA>SRA^RARRAvvvLLA<<ABsvvvvv^^sRAvvvvvvvvvvvvvv^^^^^^^^^^^^^".chars() {
            c.press(b, now);
            for _ in 0..60 {
                now += 16.0;
                let Some(d) = c.stage.draw(now) else { continue };
                c.soft.draw(&d, &mut on);
                (frames, moved) = (frames + 1, moved + d.moved.is_some() as i32);
                same(&on, &whole(&d), &format!("after {b:?}, at {now}"))
            }
        }
        assert!(
            frames > 100 && moved > 50,
            "only {frames} frames, and {moved} that moved something"
        )
    }

    oi_ui::ui! {
        /// Lists in one another, which the app has none of.
        Nested() =
            <v w=fill h=fill bg="#ffffff" scroll>
                for i in 0..9 {
                    <text>"Row {i}"</>
                    <h h=11 scroll r={if i % 2 == 0 { 2.0 } else { 0.0 }} bg="#ddeeff">
                        for j in 0..9 {
                            <v w=9 h=fill scroll bg={if j % 2 == 0 { Color::hex(0xffeeddff) } else { Color::CLEAR }}>
                                for k in 0..6 { <text>"{j}{k}"</> }
                            </>
                        }
                    </>
                }
            </>
    }
    #[test]
    fn lists_in_lists() {
        let window = Window {
            w: W as f32 / SCALE,
            h: H as f32 / SCALE,
            ..Default::default()
        };
        let mut h = Harness::new(window, |_| oi_ui::__component(Nested::props())).real_pixels(SCALE);
        let (mut soft, mut on, mut moved, mut seed) = (Soft::default(), Shot::default(), 0, 7u32);
        // The first frame has been drawn by now, though not with this.
        h.stage.redraw();
        for step in 0..150 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let r = seed >> 16;
            let by = (r % 97) as f32 * 0.071 - 2.9;
            let (x, y) = ((r % 53) as f32, (r % 31) as f32);
            let (dx, dy) = if r % 3 == 0 { (by, 0.0) } else { (0.0, by) };
            h.stage.event(Event::Wheel { x, y, dx, dy }, h.now);
            h.now += 16.0;
            let Some(d) = h.stage.draw(h.now) else { continue };
            soft.draw(&d, &mut on);
            moved += d.moved.is_some() as i32;
            same(&on, &whole(&d), &format!("step {step}"))
        }
        assert!(moved > 20, "only {moved} moved something")
    }
}
