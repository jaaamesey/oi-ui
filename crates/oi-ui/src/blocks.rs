//! A list kept in fixed blocks, so that growing never copies it, leaves a hole behind, or needs one large piece of memory.
use alloc::vec::Vec;

pub struct Blocks<T> {
    blocks: Vec<Vec<T>>,
    len: usize,
}
impl<T> Default for Blocks<T> {
    fn default() -> Self {
        Blocks {
            blocks: Vec::new(),
            len: 0,
        }
    }
}
impl<T> Blocks<T> {
    const BLOCK: usize = 32;
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    pub(crate) fn get(&self, i: usize) -> Option<&T> {
        self.blocks.get(i / Self::BLOCK)?.get(i % Self::BLOCK)
    }
    pub(crate) fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.blocks.get_mut(i / Self::BLOCK)?.get_mut(i % Self::BLOCK)
    }
    pub(crate) fn push(&mut self, t: T) {
        if self.len % Self::BLOCK == 0 {
            self.blocks.push(Vec::with_capacity(Self::BLOCK))
        }
        self.blocks.last_mut().expect("the first of a block makes it").push(t);
        self.len += 1
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.blocks.iter().flatten()
    }
    pub(crate) fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        self.blocks.iter_mut().flatten()
    }
}
