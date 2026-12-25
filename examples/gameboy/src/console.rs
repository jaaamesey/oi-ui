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
            ahead: 0.0,
            ..Window::default()
        };
        let mut stage = Stage::new(window, |window| oi_ui::__component(App::props().window(window)));
        stage.set_real_pixels(SCALE);
        stage.move_pixels(true);
        stage.slide_to_focus(true);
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
    pub fn frame(&mut self, now: f64, to: &mut impl Screen) -> bool {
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
    use oi_ui::{paint::Rect, stage::Drawn};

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
    /// On the way to what has focus, that's what there was before, and all there is to see in the end, that much further along.
    #[test]
    fn what_changed_is_all_that_changed() {
        let (mut c, mut on, mut now) = (Console::new(Soft::default()), Shot::default(), 0.0);
        let (mut frames, mut slides) = (0, 0);
        for b in " A>AvASA>SRA^RARRAvvvLLA<<ABvvvvvvvvvvvvvv^^^^^^^^^^^^^".chars() {
            c.press(b, now);
            // Before it set off, how far it has gone in each frame since and what that looked like, and all there is to see there.
            let (mut before, mut way, mut there) = (Shot::default(), Vec::new(), None);
            for _ in 0..60 {
                now += 16.0;
                let Some(d) = c.stage.draw(now) else { continue };
                if d.damage.is_empty() {
                    before.0.clone_from(&on.0)
                }
                let slides = d.damage.is_empty() || !way.is_empty() && d.moved.is_some();
                c.soft.draw(&d, &mut on);
                frames += 1;
                if slides {
                    let by = d.moved.map_or(0, |m| (m.y * SCALE).round() as i32);
                    way.push((by, on.0.clone()));
                    there = Some(whole(&d))
                } else {
                    way.clear();
                    same(&on, &whole(&d), &format!("after {b:?}, at {now}"))
                }
            }
            let Some(there) = there.filter(|_| !way.is_empty()) else {
                continue;
            };
            same(&on, &there, &format!("there, after {b:?}"));
            let (mut gone, all) = (0, way.iter().map(|w| w.0).sum::<i32>());
            assert!(
                all != 0 && way.iter().all(|w| w.0 * all >= 0),
                "back and forth, after {b:?}"
            );
            for (by, on) in &way {
                gone += by;
                for (i, p) in on.iter().enumerate().filter(|(i, _)| i % W < W - 8) {
                    let from = |shot: &Shot, by: i32| {
                        let y = (i / W) as i32 - by;
                        (0..H as i32).contains(&y).then(|| shot.0[y as usize * W + i % W])
                    };
                    let is = [from(&there, gone - all), from(&before, gone)];
                    assert!(
                        is.contains(&Some(*p)),
                        "after {b:?}, {gone} of {all} along, at {:?}",
                        (i % W, i / W)
                    )
                }
            }
            slides += 1
        }
        assert!(frames > 100 && slides > 3, "only {frames} frames, and {slides} slides")
    }
}
