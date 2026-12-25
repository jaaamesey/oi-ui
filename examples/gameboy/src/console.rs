//! What there is of a host: buttons in, rows of pixels out.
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
const SCALE: f32 = 2.8;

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
            ahead: 0.0,
            ..Window::default()
        };
        let mut stage = Stage::new(window, |window| oi_ui::__component(App::props().window(window)));
        stage.set_real_pixels(SCALE);
        Console { stage, soft }
    }

    /// The buttons by their letters: `<` `>` `^` `v`, A, B, L, R, and S for start.
    pub fn press(&mut self, button: char, now: f64) {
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
    pub fn frame(&mut self, now: f64, to: impl Screen) -> bool {
        let drawn = self.stage.draw(now);
        if let Some(d) = &drawn {
            self.soft.draw(d, to)
        }
        drawn.is_some()
    }
    #[cfg(target_os = "none")]
    /// Whether anything is going on, or is about to.
    pub fn busy(&self, now: f64) -> bool {
        self.stage.is_dirty() || self.stage.next_wake().is_some_and(|at| at <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soft::Pixel;
    use oi_ui::paint::Rect;

    /// Every frame, what's on screen after drawing only what changed is what drawing all of it anew would give.
    #[test]
    fn what_changed_is_all_that_changed() {
        let (mut c, mut px, mut now, mut frames) = (Console::new(Soft::default()), vec![0; W * H], 0.0, 0);
        for b in " A>AvASA>SRA^RARRAvvvLLA<<AB".chars() {
            c.press(b, now);
            for _ in 0..40 {
                now += 16.0;
                let Some(mut d) = c.stage.draw(now) else { continue };
                c.soft.draw(&d, |x: usize, y: usize, row: &[Pixel]| {
                    px[y * W + x..][..row.len()].copy_from_slice(row)
                });
                let mut anew = vec![0; W * H];
                d.damage = vec![Rect::new(0.0, 0.0, W as f32 / SCALE, H as f32 / SCALE)];
                Soft::default().draw(&d, |x: usize, y: usize, row: &[Pixel]| {
                    anew[y * W + x..][..row.len()].copy_from_slice(row)
                });
                let off = px.iter().zip(&anew).position(|(a, b)| a != b);
                assert_eq!(off.map(|i| (i % W, i / W)), None, "after {b:?}, at {now}");
                frames += 1
            }
        }
        assert!(frames > 100, "only {frames} frames")
    }
}
