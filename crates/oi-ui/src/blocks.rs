//! A list kept in fixed blocks, so that growing never copies it, leaves a hole behind, or needs one large piece of memory.
use alloc::vec::Vec;

pub struct Blocks<T> {
    /** Those that nothing in was used any longer are empty, until there's something new for them. */
    blocks: Vec<Vec<T>>,
    empty: Vec<usize>,
    /** Which is being filled. */
    open: usize,
    len: usize,
}
impl<T> Default for Blocks<T> {
    fn default() -> Self {
        Blocks {
            blocks: Vec::new(),
            empty: Vec::new(),
            open: 0,
            len: 0,
        }
    }
}
impl<T> Blocks<T> {
    const BLOCK: usize = 32;
    /// How many there are.
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    #[inline]
    pub(crate) fn get(&self, i: usize) -> Option<&T> {
        self.blocks.get(i / Self::BLOCK)?.get(i % Self::BLOCK)
    }
    #[inline]
    pub(crate) fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.blocks.get_mut(i / Self::BLOCK)?.get_mut(i % Self::BLOCK)
    }
    /// Where the next one goes.
    pub(crate) fn next(&self) -> usize {
        match self.blocks.get(self.open).map(Vec::len) {
            Some(n) if n > 0 && n < Self::BLOCK => self.open * Self::BLOCK + n,
            _ => self.empty.last().copied().unwrap_or(self.blocks.len()) * Self::BLOCK,
        }
    }
    pub(crate) fn push(&mut self, t: T) {
        let i = self.next();
        if i % Self::BLOCK == 0 {
            self.open = i / Self::BLOCK;
            let block = Vec::with_capacity(Self::BLOCK);
            if self.empty.pop().is_some() {
                self.blocks[self.open] = block
            } else {
                self.blocks.push(block)
            }
        }
        self.blocks[self.open].push(t);
        self.len += 1
    }
    /// Lets go of the blocks in which nothing is `used`, and says what else was in those.
    pub(crate) fn trim(&mut self, used: impl Fn(&T) -> bool, mut gone: impl FnMut(T)) {
        for (i, b) in self.blocks.iter_mut().enumerate() {
            if !b.is_empty() && !b.iter().any(&used) {
                self.len -= b.len();
                self.empty.push(i);
                core::mem::take(b).into_iter().for_each(&mut gone)
            }
        }
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.blocks.iter().flatten()
    }
    pub(crate) fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        self.blocks.iter_mut().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_that_nothing_uses_go_and_come_again() {
        let mut all = Blocks::default();
        for i in 0..100 {
            assert_eq!(all.next(), i);
            all.push(i)
        }
        let mut gone = 0;
        all.trim(|i| *i < 32 || *i == 70, |_| gone += 1);
        // The second and the last. The one with 70 in it stays whole.
        assert_eq!((gone, all.len()), (36, 64));
        assert!(all.get(40).is_none() && all.get(98).is_none() && all.get(71) == Some(&71));
        for i in 0..70 {
            let at = all.next();
            assert!(all.get(at).is_none());
            all.push(1000 + i);
            assert_eq!(all.get(at), Some(&(1000 + i)))
        }
        assert_eq!(all.iter().count(), 134)
    }
}
