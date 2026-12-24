//! The machine itself: starting up, memory, the screen, the buttons, the clock and the save chip.
#![expect(
    unsafe_code,
    reason = "all of it is at fixed addresses, and there's nothing underneath to ask"
)]
use crate::console::{Console, W};
use crate::soft::{Ink, Loops, Pixel, Soft};
use alloc::{format, string::String};
use core::{
    arch::{asm, global_asm},
    fmt::Write,
    ptr,
};
use oi_ui::{Str, bare::Host};

// The cartridge's header first. Where Nintendo's logo goes there's nothing: emulators start without it.
global_asm!(r#"
.section .start, "ax"
.arm
.global _start
_start:
    b 1f
    .fill 156, 1, 0
    .ascii "OI-UI TODOMV"
    .ascii "OIUI00"
    .byte 0x96, 0, 0
    .fill 7, 1, 0
    .byte 0
    .byte (0 - 0x19 - 0x96 - 0x4f - 0x49 - 0x2d - 0x55 - 0x49 - 0x20 - 0x54 - 0x4f - 0x44 - 0x4f - 0x4d - 0x56 - 0x4f - 0x49 - 0x55 - 0x49 - 0x30 - 0x30) & 0xff
    .hword 0
1:  ldr sp, =__stack
    ldr r0, =0x04000204
    ldr r1, =0x4317
    strh r1, [r0]
    ldr r0, =__iwram_from
    ldr r1, =__iwram
    ldr r2, =__iwram_end
    bl 2f
    ldr r0, =__data_from
    ldr r1, =__data
    ldr r2, =__data_end
    bl 2f
    ldr r1, =__bss
    ldr r2, =__bss_end
    mov r3, #0
3:  cmp r1, r2
    strlo r3, [r1], #4
    blo 3b
    ldr r1, =__bottom
    ldr r2, =__deep
    ldr r3, =0xaaaaaaaa
4:  cmp r1, r2
    strlo r3, [r1], #4
    blo 4b
    ldr r0, ={main}
    bx r0
2:  cmp r1, r2
    ldrlo r3, [r0], #4
    strlo r3, [r1], #4
    blo 2b
    bx lr
.pool
"#, main = sym main);

struct Reg(usize);
impl Reg {
    fn get(self) -> u16 {
        unsafe { ptr::read_volatile(self.0 as *const u16) }
    }
    fn set(self, v: u16) {
        unsafe { ptr::write_volatile(self.0 as *mut u16, v) }
    }
}
const DISPCNT: usize = 0x0400_0000;
const VCOUNT: usize = 0x0400_0006;
const TIMERS: usize = 0x0400_0100;
const KEYS: usize = 0x0400_0130;
const VRAM: usize = 0x0600_0000;

unsafe extern "C" {
    static mut __deep: u8;
    static mut __bottom: u8;
    static mut __spare: u8;
    static mut __spare_end: u8;
    static mut __heap: u8;
    static mut __heap_end: u8;
}

/// What's left of either memory, each handed over at once: the smaller, faster one first.
struct Ram;
unsafe impl dlmalloc::Allocator for Ram {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        static mut LEFT: [bool; 2] = [true; 2];
        let both = [
            (&raw mut __spare, &raw mut __spare_end),
            (&raw mut __heap, &raw mut __heap_end),
        ];
        for (i, (from, end)) in both.into_iter().enumerate() {
            let all = end as usize - from as usize & !7;
            if unsafe { LEFT[i] } && size <= all {
                unsafe { LEFT[i] = false }
                return (from, all, 0);
            }
        }
        (ptr::null_mut(), 0, 0)
    }
    fn remap(&self, _: *mut u8, _: usize, _: usize, _: bool) -> *mut u8 {
        ptr::null_mut()
    }
    fn free_part(&self, _: *mut u8, _: usize, _: usize) -> bool {
        false
    }
    fn free(&self, _: *mut u8, _: usize) -> bool {
        false
    }
    fn can_release_part(&self, _: u32) -> bool {
        false
    }
    fn allocates_zeros(&self) -> bool {
        false
    }
    fn page_size(&self) -> usize {
        8
    }
}
struct Heap;
/// Most of what's asked for is a few dozen bytes, which would take as much as half again to keep track of. So sizes up to 128,
/// in steps of four, are cut from blocks of their own. What's freed waits for the next of its size, each pointing to one more.
static mut FREE: [*mut u8; 33] = [ptr::null_mut(); 33];
fn class(l: core::alloc::Layout) -> Option<usize> {
    (l.size() <= 128 && l.align() <= 4).then(|| l.size().div_ceil(4).max(1))
}
static mut MALLOC: dlmalloc::Dlmalloc<Ram> = dlmalloc::Dlmalloc::new_with_allocator(Ram);
/// How much is in use, and the most there has been.
static mut USED: (usize, usize) = (0, 0);
// SAFETY: there's one thread, and no interrupts are on.
#[allow(static_mut_refs)]
unsafe impl core::alloc::GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        unsafe {
            USED.0 += l.size();
            USED.1 = USED.1.max(USED.0);
            let Some(c) = class(l) else {
                return MALLOC.malloc(l.size(), l.align());
            };
            if FREE[c].is_null() {
                let (size, n) = (c * 4, (512 / (c * 4)).min(32));
                let block = MALLOC.malloc(size * n, 4);
                if block.is_null() {
                    return block;
                }
                for i in 0..n {
                    let p = block.add(i * size);
                    p.cast::<*mut u8>().write(FREE[c]);
                    FREE[c] = p
                }
            }
            let p = FREE[c];
            FREE[c] = p.cast::<*mut u8>().read();
            p
        }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: core::alloc::Layout) {
        unsafe {
            USED.0 -= l.size();
            let Some(c) = class(l) else {
                return MALLOC.free(p, l.size(), l.align());
            };
            p.cast::<*mut u8>().write(FREE[c]);
            FREE[c] = p
        }
    }
    unsafe fn realloc(&self, p: *mut u8, l: core::alloc::Layout, n: usize) -> *mut u8 {
        unsafe {
            let new = core::alloc::Layout::from_size_align_unchecked(n, l.align());
            match (class(l), class(new)) {
                (Some(a), Some(b)) if a == b => {
                    USED.0 = USED.0 + n - l.size();
                    p
                }
                (None, None) => {
                    USED.0 = USED.0 + n - l.size();
                    USED.1 = USED.1.max(USED.0);
                    MALLOC.realloc(p, l.size(), l.align(), n)
                }
                _ => {
                    let to = self.alloc(new);
                    if !to.is_null() {
                        ptr::copy_nonoverlapping(p, to, n.min(l.size()));
                        self.dealloc(p, l)
                    }
                    to
                }
            }
        }
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

#[panic_handler]
fn panic(why: &core::panic::PanicInfo) -> ! {
    // A red screen, and what happened for emulators to log. Nothing here needs memory of its own.
    for i in 0..W * 160 {
        Reg(VRAM + i * 2).set(0x001f)
    }
    let _ = write!(Log(0), "{why}, with {:?} bytes in use", unsafe { USED });
    Log(0).send(0);
    loop {
        halt()
    }
}

/// mGBA prints what's written here. Other machines have nothing there.
struct Log(usize);
impl Log {
    fn send(&mut self, level: u16) {
        Reg(0x04ff_f700).set(0x100 | level);
        self.0 = 0
    }
}
impl Write for Log {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        Reg(0x04ff_f780).set(0xc0de);
        for b in s.bytes() {
            unsafe { ptr::write_volatile((0x04ff_f600 + self.0) as *mut u8, b) }
            self.0 += 1;
            if self.0 == 255 {
                self.send(3)
            }
        }
        Ok(())
    }
}
global_asm!(
    r#"
.arm
gba_deep:
    push {{r4, lr}}
    mov r4, sp
    ldr sp, =__deep
    mov lr, pc
    bx r1
    mov sp, r4
    pop {{r4, lr}}
    bx lr
.pool
"#
);
unsafe extern "C" {
    safe fn gba_deep(f: &mut &mut dyn FnMut(), run: extern "C" fn(&mut &mut dyn FnMut()));
}
/// The larger and smaller of two numbers, as whole numbers in the same order: a few steps, where the usual ones compare as
/// floating point, in software, four times over. Neither is ever NaN here.
fn order(v: f32) -> i32 {
    let b = v.to_bits() as i32;
    b ^ (b >> 31 & 0x7fff_ffff)
}
#[unsafe(no_mangle)]
extern "C" fn fmaximum_numf(a: f32, b: f32) -> f32 {
    if order(a) >= order(b) { a } else { b }
}
#[unsafe(no_mangle)]
extern "C" fn fminimum_numf(a: f32, b: f32) -> f32 {
    if order(a) <= order(b) { a } else { b }
}

fn order2(v: f64) -> i64 {
    let b = v.to_bits() as i64;
    b ^ (b >> 63 & i64::MAX)
}
#[unsafe(no_mangle)]
extern "C" fn fmaximum_num(a: f64, b: f64) -> f64 {
    if order2(a) >= order2(b) { a } else { b }
}
#[unsafe(no_mangle)]
extern "C" fn fminimum_num(a: f64, b: f64) -> f64 {
    if order2(a) <= order2(b) { a } else { b }
}

/// Goes on with the other stack once the fast one is nearly full.
fn deep(mut f: &mut dyn FnMut()) {
    extern "C" fn run(f: &mut &mut dyn FnMut()) {
        f()
    }
    let here = &raw const f as usize;
    if here >> 24 == 3 && here < 0x0300_0000 + (6 << 10) {
        gba_deep(&mut f, run)
    } else {
        f()
    }
}
/// How far into its other stack it has ever gone, by what's still as it was filled.
fn deepest() -> usize {
    let (mut at, end) = (&raw const __bottom as usize, &raw const __deep as usize);
    while at < end && unsafe { ptr::read_volatile(at as *const u32) } == 0xaaaa_aaaa {
        at += 4
    }
    end - at
}
fn log(s: &str) {
    let mut l = Log(0);
    let _ = l.write_str(s);
    l.send(3)
}

fn halt() {
    unsafe { asm!("swi 0x02", out("r0") _, out("r1") _, out("r2") _, out("r3") _, options(nostack)) }
}

/// Milliseconds since it was turned on, by two timers that count 16384ths of a second.
fn now() -> f64 {
    let at = || Reg(TIMERS + 4).get() as u32;
    let (high, low) = loop {
        let h = at();
        let l = Reg(TIMERS).get();
        if h == at() {
            break (h, l);
        }
    };
    (high << 16 | low as u32) as f64 * (1000.0 / 16384.0)
}

/// The save chip keeps 32 KB, a byte at a time: a mark, how long it is, and then all of `key\0value\0`.
mod saved {
    use super::*;
    const AT: usize = 0x0e00_0000;
    const MARK: [u8; 4] = *b"oi01";
    fn get(i: usize) -> u8 {
        unsafe { ptr::read_volatile((AT + i) as *const u8) }
    }
    fn put(i: usize, v: u8) {
        unsafe { ptr::write_volatile((AT + i) as *mut u8, v) }
    }
    fn all() -> String {
        if (0..4).any(|i| get(i) != MARK[i]) {
            return String::new();
        }
        let n = (get(4) as usize | (get(5) as usize) << 8).min(0x7ff0);
        String::from_utf8((0..n).map(|i| get(6 + i)).collect()).unwrap_or_default()
    }
    fn pairs(all: &str) -> impl Iterator<Item = (&str, &str)> {
        let mut parts = all.split('\0');
        core::iter::from_fn(move || Some((parts.next()?, parts.next()?)))
    }
    pub fn load(key: &str) -> Option<Str> {
        pairs(&all()).find(|p| p.0 == key).map(|p| p.1.into())
    }
    fn write(key: &str, value: Option<&str>) {
        let old = all();
        let mut new = String::new();
        for (k, v) in pairs(&old).filter(|p| p.0 != key).chain(value.map(|v| (key, v))) {
            let _ = write!(new, "{k}\0{v}\0");
        }
        if new == old || new.len() > 0x7ff0 {
            return;
        }
        for (i, b) in new.bytes().enumerate() {
            put(6 + i, b)
        }
        (put(4, new.len() as u8), put(5, (new.len() >> 8) as u8));
        for i in 0..4 {
            put(i, MARK[i])
        }
    }
    pub fn save(key: &str, value: &str) {
        write(key, Some(value))
    }
    pub fn forget(key: &str) {
        write(key, None)
    }
    // Emulators look for this to know what kind of chip there is.
    #[used]
    static KIND: [u8; 12] = *b"SRAM_V113\0\0\0";
}

// In the fast memory, where whole instructions arrive at once rather than in halves. By hand, as nothing from `core` can be
// inlined there: it's compiled for the short instructions the cartridge is better at.
global_asm!(
    r#"
.section .iwram.loops, "ax"
.arm
@ (to: *mut u16, count, pixel)
.global gba_set
gba_set:
    cmp r1, #0
    bxeq lr
    orr r2, r2, r2, lsl #16
    tst r0, #2
    strhne r2, [r0], #2
    subne r1, r1, #1
    push {{r4, r5}}
    mov r3, r2
    mov r4, r2
    mov r5, r2
1:  subs r1, r1, #8
    stmiahs r0!, {{r2-r5}}
    bhi 1b
    popeq {{r4, r5}}
    bxeq lr
    adds r1, r1, #8
    popeq {{r4, r5}}
    bxeq lr
2:  subs r1, r1, #1
    strhhs r2, [r0], #2
    bhi 2b
    pop {{r4, r5}}
    bx lr

@ (to: *mut u16, count, ink, much), with much under 32
.global gba_blend
gba_blend:
    cmp r1, #0
    bxeq lr
    push {{r4-r7}}
    ldr r4, =0x03e07c1f
    @ What stays the same for each: ink * much
    mul r5, r2, r3
    rsb r6, r3, #32
1:  ldrh r7, [r0]
    orr r7, r7, r7, lsl #16
    and r7, r7, r4
    mul r12, r7, r6
    add r12, r12, r5
    and r12, r4, r12, lsr #5
    orr r12, r12, r12, lsr #16
    strh r12, [r0], #2
    subs r1, r1, #1
    bne 1b
    pop {{r4-r7}}
    bx lr

@ (to: *mut u16, count, ink, much, mask: *const u8)
.global gba_mask
gba_mask:
    ldr r12, [sp]
    cmp r1, #0
    bxeq lr
    push {{r4-r9}}
    ldr r4, =0x03e07c1f
    orr r8, r2, r2, lsr #16
1:  ldrb r5, [r12], #1
    cmp r5, #0
    beq 3f
    mul r6, r5, r3
    movs r5, r6, lsr #5
    beq 3f
    cmp r5, #32
    strhhs r8, [r0], #2
    bhs 4f
    ldrh r7, [r0]
    orr r7, r7, r7, lsl #16
    and r7, r7, r4
    rsb r9, r5, #32
    mul r6, r7, r9
    mla r9, r2, r5, r6
    and r6, r4, r9, lsr #5
    orr r6, r6, r6, lsr #16
    strh r6, [r0], #2
4:  subs r1, r1, #1
    bne 1b
    b 5f
3:  add r0, r0, #2
    subs r1, r1, #1
    bne 1b
5:  pop {{r4-r9}}
    bx lr

@ (to: *mut u16, count, from: *const u16), both on whole words but for the first
.global gba_copy
gba_copy:
    cmp r1, #0
    bxeq lr
1:  ldrh r3, [r2], #2
    strh r3, [r0], #2
    tst r0, #31
    beq 2f
3:  subs r1, r1, #1
    bne 1b
    bx lr
2:  subs r1, r1, #1
    bxeq lr
    tst r2, #3
    bne 1b
    push {{r4-r10}}
4:  subs r1, r1, #16
    ldmiahs r2!, {{r3-r10}}
    stmiahs r0!, {{r3-r10}}
    bhi 4b
    pop {{r4-r10}}
    bxeq lr
    adds r1, r1, #16
    bxeq lr
5:  ldrh r3, [r2], #2
    strh r3, [r0], #2
    subs r1, r1, #1
    bne 5b
    bx lr
.pool
"#
);
unsafe extern "C" {
    fn gba_set(to: *mut u16, count: usize, pixel: u32);
    fn gba_blend(to: *mut u16, count: usize, ink: u32, much: u32);
    fn gba_mask(to: *mut u16, count: usize, ink: u32, much: u32, mask: *const u8);
    fn gba_copy(to: *mut u16, count: usize, from: *const u16);
}
fn fill(under: &mut [Pixel], ink: Ink, much: u32) {
    let (at, n) = (under.as_mut_ptr(), under.len());
    unsafe {
        if much >= 32 {
            gba_set(at, n, ink.pixel() as u32)
        } else {
            gba_blend(at, n, ink.0, much)
        }
    }
}
fn mask(under: &mut [Pixel], mask: &[u8], ink: Ink, much: u32) {
    unsafe {
        gba_mask(
            under.as_mut_ptr(),
            under.len().min(mask.len()),
            ink.0,
            much,
            mask.as_ptr(),
        )
    }
}
fn show(x: usize, y: usize, row: &[Pixel]) {
    unsafe { gba_copy((VRAM + (y * W + x) * 2) as *mut u16, row.len(), row.as_ptr()) }
}

const BUTTONS: [(u16, char); 9] = [
    (0, 'A'),
    (1, 'B'),
    (3, 'S'),
    (4, '>'),
    (5, '<'),
    (6, '^'),
    (7, 'v'),
    (8, 'R'),
    (9, 'L'),
];

/// In the processor's own memory, as all of `.bss` is.
static mut ROW: [Pixel; W] = [0; W];

extern "C" fn main() -> ! {
    // Black until there's something to see.
    Reg(DISPCNT).set(0x0403);
    // A 1024th of the processor's speed, and one that counts how often that has gone around.
    (Reg(TIMERS + 2).set(0x83), Reg(TIMERS + 6).set(0x84));
    oi_ui::bare::install(Host {
        load: saved::load,
        save: saved::save,
        forget: saved::forget,
        warn: log,
        clock: now,
        deep,
    });
    let mut c = Console::new(Soft::with(
        Loops { fill, mask },
        include_bytes!("../../../target/gameboy.pack"),
        unsafe { &mut *(&raw mut ROW) },
    ));
    log(&format!("built at {} ms, {:?} bytes", now() as u32, unsafe { USED }));
    // Held-down arrows go on after a while.
    let (mut held, mut again) = (0, 0.0);
    loop {
        let (down, at) = (!Reg(KEYS).get() & 0x3ff, now());
        let new = down & !held;
        let repeats = if new != 0 {
            again = at + 400.0;
            new
        } else if down & 0xf0 != 0 && at >= again {
            again = at + 120.0;
            down & 0xf0
        } else {
            0
        };
        held = down;
        for (_, b) in BUTTONS.iter().filter(|b| repeats >> b.0 & 1 == 1) {
            c.press(*b, at)
        }
        if new != 0 || c.busy(now()) {
            let from = now();
            // Whatever is below that stack would have been written over.
            assert!(
                unsafe { ptr::read_volatile(&raw const __bottom as *const u32) } == 0xaaaa_aaaa,
                "out of stack"
            );
            if c.frame(from, show) && cfg!(feature = "times") {
                log(&format!(
                    "T{} {:.1} {} {}",
                    if repeats != 0 { '!' } else { ' ' },
                    now() - at,
                    unsafe { USED }.0,
                    deepest()
                ))
            }
        } else {
            while Reg(VCOUNT).get() != 160 {}
            while Reg(VCOUNT).get() == 160 {}
        }
    }
}
