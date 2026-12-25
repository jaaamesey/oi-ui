//! Code as the end of a link, and back: deflated, then written in the 64 characters links leave alone.
use alloc::{string::String, vec::Vec};
use oi_ui::Str;

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/// Whoever made the link, it can't unpack to more than this.
const MOST: usize = 1 << 20;

pub fn write(code: Str) -> Str {
    let mut out = String::from("code=");
    for three in miniz_oxide::deflate::compress_to_vec(code.as_bytes(), 9).chunks(3) {
        let bits = three
            .iter()
            .enumerate()
            .fold(0, |b, (i, v)| b | (*v as usize) << (16 - i * 8));
        (0..three.len() + 1).for_each(|i| out.push(LETTERS[bits >> (18 - i * 6) & 63] as char));
    }
    out.into()
}

pub fn read(route: Str) -> Option<Str> {
    let mut data = Vec::new();
    for four in route.strip_prefix("code=")?.as_bytes().chunks(4) {
        let mut bits = 0;
        for (i, c) in four.iter().enumerate() {
            bits |= LETTERS.iter().position(|l| l == c)? << (18 - i * 6)
        }
        data.extend((0..four.len() - 1).map(|i| (bits >> (16 - i * 8)) as u8));
    }
    String::from_utf8(miniz_oxide::inflate::decompress_to_vec_with_limit(&data, MOST).ok()?)
        .ok()
        .map(Into::into)
}
