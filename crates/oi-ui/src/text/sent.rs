//! Text for another thread. Which number a font has, or a glyph that the system draws, is up to each thread, so what those are goes along.
use super::*;
use crate::sent::Sent;

impl Shaped {
    fn all_lines(&self) -> impl Iterator<Item = &Line> {
        let tails = self.tails.iter().flat_map(|t| t.iter());
        self.paras.iter().map(|p| &*p.line).chain(tails)
    }
}
impl Sent for Shaped {
    fn put(&self, to: &mut Vec<u8>) {
        self.paras.put(to);
        self.rows.put(to);
        self.tails.put(to);
        self.track.put(to);
        (self.above, self.min, self.max, self.height, self.pending).put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let (paras, rows, tails, track) = Sent::get(from)?;
        let (above, min, max, height, pending) = Sent::get(from)?;
        Some(Shaped {
            paras,
            rows,
            tails,
            track,
            // Only what sets text goes by that.
            from: None,
            above,
            min,
            max,
            height,
            pending,
        })
    }
}
impl Sent for Make {
    fn put(&self, to: &mut Vec<u8>) {
        ((self.weight, self.width), (self.slant, self.optical)).put(to);
        Str::from(self.features).put(to)
    }
    fn get(from: &mut &[u8]) -> Option<Self> {
        let ((weight, width), (slant, optical)) = Sent::get(from)?;
        Some(Make {
            weight,
            width,
            slant,
            optical,
            features: kept(&Str::get(from)?),
        })
    }
}
crate::local!(static FEATURES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) });
/// Names in the app's own code, of which there are few. So each is kept, once.
fn kept(s: &str) -> &'static str {
    FEATURES.with(|f| {
        let f = &mut *f.borrow_mut();
        f.iter().find(|f| **f == s).copied().unwrap_or_else(|| {
            f.push(String::from(s).leak());
            f[f.len() - 1]
        })
    })
}

#[derive(Default)]
pub(crate) struct Told {
    fonts: Vec<u16>,
    drawn: usize,
    new: Vec<u16>,
}
impl Told {
    /// Has the fonts this is in go over first, unless they have.
    pub(crate) fn needs(&mut self, s: &Shaped) {
        for c in s.all_lines().flat_map(|l| &l.clusters) {
            if c.font != SYSTEM && !self.fonts.contains(&c.font) {
                self.fonts.push(c.font);
                self.new.push(c.font)
            }
        }
    }
    pub(crate) fn tell(&mut self, to: &mut Vec<u8>) {
        self.new.len().put(to);
        for f in self.new.drain(..) {
            let data = font::data(f);
            (f, data.len()).put(to);
            to.extend_from_slice(data)
        }
        CONTEXT.with(|c| {
            let all = &c.borrow().drawn;
            all[self.drawn..].to_vec().put(to);
            self.drawn = all.len()
        })
    }
}
#[derive(Default)]
pub(crate) struct Heard {
    fonts: BTreeMap<u16, u16>,
    drawn: Vec<u32>,
}
impl Heard {
    pub(crate) fn hear(&mut self, from: &mut &[u8]) -> Option<()> {
        for _ in 0..usize::get(from)? {
            let (f, n) = <(u16, usize)>::get(from)?;
            let (data, rest) = from.split_at_checked(n)?;
            *from = rest;
            self.fonts.insert(f, font::find_or_add(data));
        }
        let new = Vec::<Str>::get(from)?;
        CONTEXT.with(|c| {
            let c = &mut *c.borrow_mut();
            self.drawn.extend(new.iter().map(|s| c.drawn(s)))
        });
        Some(())
    }
    /// Has it go by this thread's numbers.
    pub(crate) fn rename(&self, s: &mut Shaped) -> Option<()> {
        let tails = s.tails.as_mut().map(Rc::get_mut);
        let tails = tails.into_iter().flatten().flatten();
        for l in s.paras.iter_mut().filter_map(|p| Rc::get_mut(&mut p.line)).chain(tails) {
            for i in 0..l.clusters.len() {
                if l.clusters[i].font != SYSTEM {
                    l.clusters[i].font = *self.fonts.get(&l.clusters[i].font)?;
                    continue;
                }
                let own = l.glyphs_at(i);
                for g in l.glyphs.get_mut(own)? {
                    g.id = *self.drawn.get(g.id as usize)?
                }
            }
        }
        Some(())
    }
}
