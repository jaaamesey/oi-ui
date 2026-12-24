//! What there is of a host: buttons in, rows of pixels out.
use crate::app::App;
use alloc::rc::Rc;
use core::cell::Cell;
use oi_ui::{Signal, soft::{Pixel, Soft}, stage::{Event, Stage}, window::Window};

pub const W: usize = 240;
pub const H: usize = 160;

pub struct Console { stage: Stage, soft: Soft, typing: Rc<Cell<Option<Signal<bool>>>> }
impl Console {
    pub fn new(soft: Soft) -> Self {
        oi_ui::font::install(oi_ui::font::ENGLISH);
        let typing = Rc::new(Cell::new(None));
        let set = typing.clone();
        let window = Window { w: W as f32, h: H as f32, ui_scale: 0.55, ..Window::default() };
        let stage = Stage::new(window, move |window| {
            let typing = Signal::new(true);
            set.set(Some(typing));
            oi_ui::__component(App::props().window(window).typing(typing))
        });
        Console { stage, soft, typing }
    }

    /// The buttons by their letters: `<` `>` `^` `v`, A, B, L, R, and S for start.
    pub fn press(&mut self, button: char, now: f64) {
        let typing = self.stage.typing();
        let (key, shift) = match button {
            // Away from a field, there's nothing to go sideways in but the order Tab has.
            '^' if !typing => ("Tab", true), 'v' if !typing => ("Tab", false),
            '<' if !typing => ("Tab", true), '>' if !typing => ("Tab", false),
            '^' => ("ArrowUp", false), 'v' => ("ArrowDown", false), '<' => ("ArrowLeft", false), '>' => ("ArrowRight", false),
            'L' => ("Tab", true), 'R' => ("Tab", false),
            'A' => ("Enter", false), 'S' => ("Enter", true),
            'B' => (if typing { "Backspace" } else { "Escape" }, false),
            _ => return
        };
        self.stage.event(Event::Key { key: key.into(), shift, word: false }, now);
    }

    /// All that has been drawn, for the one in the ROM to start with.
    #[cfg(not(target_os = "none"))]
    pub fn pack(&self) -> Vec<u8> { self.soft.pack() }

    /// Whether there was anything to draw.
    pub fn frame(&mut self, now: f64, put: impl FnMut(usize, usize, &[Pixel])) -> bool {
        if let Some(t) = self.typing.get() { t.set(self.stage.typing()) }
        let drawn = self.stage.draw(now);
        if let Some(d) = &drawn { self.soft.draw(d, put) }
        drawn.is_some()
    }
    #[cfg(target_os = "none")]
    /// Whether anything is going on, or is about to.
    pub fn busy(&self, now: f64) -> bool { self.stage.is_dirty() || self.stage.next_wake().is_some_and(|at| at <= now) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oi_ui::{paint::Rect, stage::Drawn};

    /// Every frame, what's on screen after drawing only what changed is what drawing all of it anew would give.
    #[test]
    fn what_changed_is_all_that_changed() {
        let (mut c, mut px, mut now, mut frames) = (Console::new(Soft::default()), vec![0; W * H], 0.0, 0);
        for b in " A>AvASA>SRA^RARRAvvvLLA<<AB".chars() {
            c.press(b, now);
            for _ in 0..40 {
                now += 16.0;
                if let Some(t) = c.typing.get() { t.set(c.stage.typing()) }
                let Some(d) = c.stage.draw(now) else { continue };
                c.soft.draw(&d, |x, y, row| px[y * W + x..][..row.len()].copy_from_slice(row));
                let (mut anew, all) = (vec![0; W * H], Drawn { damage: vec![Rect::new(0.0, 0.0, W as f32, H as f32)], ..d });
                Soft::default().draw(&all, |x, y, row| anew[y * W + x..][..row.len()].copy_from_slice(row));
                let off = px.iter().zip(&anew).position(|(a, b)| a != b);
                assert_eq!(off.map(|i| (i % W, i / W)), None, "after {b:?}, at {now}");
                frames += 1
            }
        }
        assert!(frames > 100, "only {frames} frames")
    }
}
