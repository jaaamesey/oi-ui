//! Unpacks an `.lzma` file a piece at a time: write the packed bytes into `input`, then call `next` until it says 0, reading each piece from `output`.
#![cfg_attr(target_family = "wasm", no_std)]
extern crate alloc;
use alloc::{boxed::Box, vec, vec::Vec};
use lzma_rust2::{LzmaReader, Read};

struct Packed { bytes: Vec<u8>, at: usize }
impl Read for Packed {
    fn read(&mut self, into: &mut [u8]) -> lzma_rust2::Result<usize> {
        let n = into.len().min(self.bytes.len() - self.at);
        into[..n].copy_from_slice(&self.bytes[self.at..][..n]);
        self.at += n;
        Ok(n)
    }
}

pub struct Unpacker { from: LzmaReader<Packed>, piece: Box<[u8]> }
impl Unpacker {
    pub fn new(bytes: Vec<u8>) -> Option<Self> { Some(Self { from: LzmaReader::new_mem_limit(Packed { bytes, at: 0 }, 1 << 17, None).ok()?, piece: vec![0; 1 << 20].into() }) }
    /// The next piece, which is empty at the end. `None` when the bytes are damaged.
    pub fn piece(&mut self) -> Option<&[u8]> { let n = self.from.read(&mut self.piece).ok()?; Some(&self.piece[..n]) }
}

#[cfg(target_family = "wasm")]
mod exports {
    use super::*;
    #[global_allocator]
    static ALLOCATOR: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;
    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! { core::arch::wasm32::unreachable() }

    static mut INPUT: Vec<u8> = Vec::new();
    static mut UNPACKER: Option<Unpacker> = None;
    // SAFETY, for all of these: wasm without atomics has one thread, and no export calls another.
    #[unsafe(no_mangle)]
    pub extern "C" fn input(len: usize) -> *mut u8 { let i = unsafe { &mut *&raw mut INPUT }; *i = vec![0; len]; i.as_mut_ptr() }
    /// How long the next piece is: 0 at the end, -1 when the bytes are damaged.
    #[unsafe(no_mangle)]
    pub extern "C" fn next() -> i32 {
        let (unpacker, input) = unsafe { (&mut *&raw mut UNPACKER, &mut *&raw mut INPUT) };
        if !input.is_empty() { *unpacker = Unpacker::new(core::mem::take(input)) }
        unpacker.as_mut().and_then(Unpacker::piece).map_or(-1, |p| p.len() as i32)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn output() -> *const u8 { unsafe { &*&raw const UNPACKER }.as_ref().map_or(core::ptr::null(), |u| u.piece.as_ptr()) }
}
