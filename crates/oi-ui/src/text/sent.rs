//! Text as bytes, for whoever draws it in another thread than the app's. A paragraph only goes over once, and after that it's known by its number.
use super::*;
use crate::web::wire::{Wire, fields, ways};

// The paragraphs that were sent here.
local!(static LINES: RefCell<BTreeMap<u32, Rc<Line>>> = RefCell::new(BTreeMap::new()));

/// Which paragraphs, and which letters of the system's own fonts, the other side has.
#[derive(Default)]
pub(crate) struct Told {
    lines: BTreeMap<u32, Rc<Line>>,
    /** With more than this, it's time to look which of them are still used. */
    most: usize,
    drawn: usize,
    /** What's new: how many, and those. */
    many: u32,
    new: Vec<u8>,
}
impl Told {
    /// Has whatever this needs sent along, if it isn't there yet.
    pub(crate) fn needs(&mut self, s: &Shaped) {
        for l in s.paras.iter().map(|p| &p.line) {
            self.line(l)
        }
        if let Some(t) = &s.tails {
            t.iter().for_each(|l| self.line(l))
        }
    }
    fn line(&mut self, l: &Rc<Line>) {
        if !self.lines.contains_key(&l.nth) {
            self.lines.insert(l.nth, l.clone());
            self.add(l)
        }
    }
    fn add(&mut self, l: &Line) {
        self.many += 1;
        l.nth.put(&mut self.new);
        l.put(&mut self.new)
    }
    /// Everything that's new since last time, and what nothing uses any more.
    pub(crate) fn put(&mut self, to: &mut Vec<u8>) {
        core::mem::take(&mut self.many).put(to);
        to.append(&mut self.new);
        let mut gone: Vec<u32> = Vec::new();
        if self.lines.len() > self.most.max(256) {
            self.lines.retain(|nth, l| {
                let stays = Rc::strong_count(l) > 1;
                if !stays {
                    gone.push(*nth)
                }
                stays
            });
            self.most = self.lines.len() * 2
        }
        gone.put(to);
        CONTEXT.with(|c| {
            let all = &c.borrow().drawn;
            all[self.drawn..].to_vec().put(to);
            self.drawn = all.len()
        })
    }
}
/// Whoever sent all this starts over.
pub(crate) fn start_over() {
    LINES.with(|l| l.borrow_mut().clear());
    CONTEXT.with(|c| c.borrow_mut().drawn.clear())
}
/// Takes in what `Told::put` has sent.
pub(crate) fn hear(from: &mut &[u8]) -> Option<()> {
    LINES.with(|l| {
        let mut l = l.borrow_mut();
        for _ in 0..u32::get(from)? {
            let nth = u32::get(from)?;
            l.insert(nth, Rc::new(Line::get(from)?));
        }
        for nth in Vec::<u32>::get(from)? {
            l.remove(&nth);
        }
        Some(())
    })?;
    let drawn = Vec::<Str>::get(from)?;
    CONTEXT.with(|c| c.borrow_mut().drawn.extend(drawn));
    Some(())
}

impl Wire for Shaped {
    fn put(&self, to: &mut Vec<u8>) {
        (self.above, self.min, self.max).put(to);
        (self.height, self.pending, self.track.clone()).put(to);
        self.paras.put(to);
        self.rows.put(to);
        self.tails.put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let (above, min, max) = Wire::get(from)?;
        let (height, pending, track) = Wire::get(from)?;
        Some(Shaped {
            paras: Wire::get(from)?,
            rows: Wire::get(from)?,
            tails: Wire::get(from)?,
            track,
            from: None,
            above,
            min,
            max,
            height,
            pending,
        })
    }
}
impl Wire for Rc<Line> {
    fn put(&self, to: &mut Vec<u8>) {
        self.nth.put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let nth = u32::get(from)?;
        LINES.with(|l| l.borrow().get(&nth).cloned())
    }
}
fields! {
    Line { nth, clusters, glyphs, runs, end, rtl, mixed, height, baseline, cap, under, min, width, spaces }
    Cluster { at, advance, glyphs, font, level, kind }
    Glyph { id, x, y }
    Run { from, size, make }
    Make { weight, width, slant, optical, features }
    Para { at, line }
    Row { para, from, to, width, x, gap, tail }
    Track { points, closed, from, align, w, h }
}
ways! {
    Kind { 0 Joined, 1 Breaks, 2 Space, 3 Newline, 4 Soft }
    Tail { 0 None, 1 Hyphen, 2 Dots }
}
