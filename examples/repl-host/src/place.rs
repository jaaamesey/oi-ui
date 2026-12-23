//! Turns the object file rustc makes of a program into a module that shares a running program's memory,
//! functions and stack. It's most of one already: what it doesn't define it imports by name. What's left
//! is to say where its data and the functions it points at ended up.
//! The format: https://github.com/WebAssembly/tool-conventions/blob/main/Linking.md
use alloc::{format, string::{String, ToString}, vec, vec::Vec};

/// The running program.
pub trait Host {
    /// Where something of its data is.
    fn address(&self, name: &str) -> Option<u32>;
    /// Sets memory aside, all zeros.
    fn room(&self, size: usize, align: usize) -> u32;
    /// Makes room for this many more functions to point at, and gives the first's number.
    fn slots(&self, n: u32) -> u32;
}

pub struct Placed { pub module: Vec<u8>, /** Names to import from `env`. */ pub wants: Vec<String> }
impl Placed {
    /// rustc's own symbols carry a hash of its version, and the host was built by a sibling of the REPL's.
    pub fn ours(&self, name: &str) -> String {
        match name.find("7___rustc") { Some(i) => format!("{RUSTC}{}", &name[i..]), None => name.to_string() }
    }
}
const RUSTC: &str = match option_env!("OI_RUSTC_HASH") { Some(h) => h, None => "" };

#[derive(Clone)]
struct Read<'a> { b: &'a [u8], at: usize }
impl<'a> Read<'a> {
    fn new(b: &'a [u8]) -> Self { Read { b, at: 0 } }
    fn done(&self) -> bool { self.at >= self.b.len() }
    fn byte(&mut self) -> Result<u8, String> { let b = *self.b.get(self.at).ok_or("cut short")?; self.at += 1; Ok(b) }
    fn num(&mut self) -> Result<u32, String> {
        let (mut n, mut shift) = (0u64, 0);
        loop {
            let b = self.byte()?;
            n |= ((b & 127) as u64) << shift;
            shift += 7;
            if b < 128 || shift > 63 { return Ok(n as u32) }
        }
    }
    fn signed(&mut self) -> Result<i32, String> {
        let (mut n, mut shift) = (0i64, 0);
        loop {
            let b = self.byte()?;
            n |= ((b & 127) as i64) << shift;
            shift += 7;
            if b < 128 { return Ok((if b & 64 != 0 && shift < 64 { n | -1 << shift } else { n }) as i32) }
            if shift > 56 { return Err("a number too long".into()) }
        }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> { let s = self.b.get(self.at..self.at + n).ok_or("cut short")?; self.at += n; Ok(s) }
    fn part(&mut self) -> Result<&'a [u8], String> { let n = self.num()? as usize; self.take(n) }
    fn name(&mut self) -> Result<&'a str, String> { core::str::from_utf8(self.part()?).map_err(|e| e.to_string()) }
}

fn num(out: &mut Vec<u8>, mut n: u32) { loop { let b = (n & 127) as u8; n >>= 7; if n == 0 { out.push(b); break } out.push(b | 128) } }
fn constant(out: &mut Vec<u8>, n: u32) {
    out.push(0x41);
    let mut n = n as i32;
    loop { let b = (n & 127) as u8; n >>= 7; if n == 0 && b & 64 == 0 || n == -1 && b & 64 != 0 { out.push(b); break } out.push(b | 128) }
    out.push(0x0b);
}
fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) { out.push(id); num(out, body.len() as u32); out.extend(body); }

enum Symbol<'a> { Function(u32, &'a str), Data { segment: usize, offset: u32 }, Elsewhere(&'a str), Other }
struct Segment<'a> { data: &'a [u8], start: usize, align: u32, at: u32 }
struct Move { kind: u8, at: usize, symbol: usize, by: i32 }

pub fn place(object: &[u8], host: &dyn Host) -> Result<Placed, String> {
    if object.get(..8) != Some(b"\0asm\x01\0\0\0") { return Err("not a wasm object".into()) }
    let (mut r, mut sections, mut linking) = (Read { b: object, at: 8 }, Vec::new(), None);
    let mut moves: Vec<(usize, Vec<Move>)> = Vec::new();
    while !r.done() {
        let (id, body) = (r.byte()?, r.part()?);
        sections.push((id, body));
        if id != 0 { continue }
        let mut c = Read::new(body);
        match c.name()? {
            "linking" => { c.num()?; linking = Some(c) }
            n if n.starts_with("reloc.") => {
                let of = c.num()? as usize;
                let list = (0..c.num()?).map(|_| {
                    let (kind, at, symbol) = (c.byte()?, c.num()? as usize, c.num()? as usize);
                    Ok(Move { kind, at, symbol, by: if matches!(kind, 3 | 4 | 5 | 8 | 9) { c.signed()? } else { 0 } })
                }).collect::<Result<Vec<_>, String>>()?;
                moves.push((of, list));
            }
            _ => {}
        }
    }
    let find = |want: u8| sections.iter().position(|(id, _)| *id == want);

    // What it imports, and how many of those are functions, which are numbered first.
    let (mut wants, mut functions) = (Vec::new(), Vec::new());
    if let Some(i) = find(2) {
        let mut c = Read::new(sections[i].1);
        for _ in 0..c.num()? {
            c.name()?;
            let name = c.name()?;
            wants.push(name.to_string());
            let limits = |c: &mut Read| -> Result<(), String> { let max = c.byte()? & 1; c.num()?; if max != 0 { c.num()?; } Ok(()) };
            match c.byte()? { 0 => { c.num()?; functions.push(name) } 1 => { c.byte()?; limits(&mut c)? } 2 => limits(&mut c)?, 3 => { c.take(2)?; } k => return Err(format!("an import of kind {k}")) }
        }
    }

    let mut segments = Vec::new();
    if let Some(i) = find(11) {
        let mut c = Read::new(sections[i].1);
        for _ in 0..c.num()? {
            if c.num()? != 0 || c.byte()? != 0x41 { return Err("data that isn't at a fixed place".into()) }
            c.signed()?; c.byte()?;
            let data = c.part()?;
            segments.push(Segment { data, start: c.at - data.len(), align: 1, at: 0 });
        }
    }
    let mut symbols = Vec::new();
    let mut l = linking.ok_or("no linking section")?;
    while !l.done() {
        let (kind, body) = (l.byte()?, l.part()?);
        let mut c = Read::new(body);
        match kind {
            5 => for i in 0..c.num()? as usize { c.name()?; let align = 1 << c.num()?; c.num()?; if let Some(s) = segments.get_mut(i) { s.align = align } },
            8 => for _ in 0..c.num()? {
                let (kind, flags) = (c.byte()?, c.num()?);
                let (elsewhere, named) = (flags & 0x10 != 0, flags & 0x40 != 0);
                symbols.push(match kind {
                    1 => { let name = c.name()?; if elsewhere { Symbol::Elsewhere(name) } else { let (segment, offset) = (c.num()? as usize, c.num()?); c.num()?; Symbol::Data { segment, offset } } }
                    3 => { c.num()?; Symbol::Other }
                    _ => {
                        let i = c.num()?;
                        let name = if !elsewhere || named { c.name()? } else { functions.get(i as usize).copied().unwrap_or("") };
                        if kind == 0 { Symbol::Function(i, name) } else { Symbol::Other }
                    }
                });
            },
            _ => {}
        }
    }

    // Everything of its own goes in one piece of memory.
    let mut size = 0u32;
    for s in &mut segments { size = size.next_multiple_of(s.align); s.at = size; size += s.data.len() as u32 }
    let base = host.room(size as usize, segments.iter().map(|s| s.align).max().unwrap_or(1).max(16) as usize);
    for s in &mut segments { s.at += base }

    // Functions that are pointed at get a number each in the table.
    let mut pointed: Vec<u32> = Vec::new();
    let of = |s: &Symbol| if let Symbol::Function(i, _) = s { Ok(*i) } else { Err("a pointer to something that isn't a function".to_string()) };
    for (_, list) in &moves { for m in list { if matches!(m.kind, 1 | 2) { pointed.push(of(symbols.get(m.symbol).ok_or("no such symbol")?)?) } } }
    pointed.sort_unstable();
    pointed.dedup();
    let first = if pointed.is_empty() { 0 } else { host.slots(pointed.len() as u32) };

    let mut bodies: Vec<Vec<u8>> = sections.iter().map(|(id, b)| if matches!(id, 10 | 11) { b.to_vec() } else { Vec::new() }).collect();
    for (of_section, list) in &moves {
        let Some(body) = bodies.get_mut(*of_section).filter(|b| !b.is_empty()) else { continue };
        for m in list {
            let symbol = symbols.get(m.symbol);
            let value = match m.kind {
                // Functions, types, globals and tables keep their numbers.
                0 | 6 | 7 | 20 => continue,
                1 | 2 => first + pointed.binary_search(&of(symbol.ok_or("no such symbol")?)?).unwrap() as u32,
                3..=5 => match symbol {
                    Some(Symbol::Data { segment, offset }) => segments.get(*segment).ok_or("no such data")?.at + offset,
                    Some(Symbol::Elsewhere(name)) => host.address(name).ok_or_else(|| format!("oi-ui doesn't have {name}"))?,
                    _ => return Err("the address of something that isn't data".into()),
                }.wrapping_add_signed(m.by),
                k => return Err(format!("a relocation of kind {k}")),
            };
            let to = body.get_mut(m.at..m.at + if matches!(m.kind, 2 | 5) { 4 } else { 5 }).ok_or("a relocation out of place")?;
            match m.kind {
                2 | 5 => to.copy_from_slice(&value.to_le_bytes()),
                3 => for (i, b) in to.iter_mut().enumerate() { *b = (value >> (7 * i)) as u8 & 127 | if i < 4 { 128 } else { 0 } },
                _ => for (i, b) in to.iter_mut().enumerate() { *b = (value as i32 >> (7 * i)) as u8 & 127 | if i < 4 { 128 } else { 0 } },
            }
        }
    }

    let mut out = b"\0asm\x01\0\0\0".to_vec();
    let after_functions = || {
        let mut out = Vec::new();
        let named: Vec<(u32, &str)> = symbols.iter().filter_map(|s| if let Symbol::Function(i, "oi_main") = s { Some((*i, "oi_main")) } else { None }).take(1).collect();
        let mut body = Vec::new();
        num(&mut body, named.len() as u32);
        for (i, name) in named { num(&mut body, name.len() as u32); body.extend(name.bytes()); body.push(0); num(&mut body, i) }
        section(&mut out, 7, &body);
        if !pointed.is_empty() {
            let mut body = vec![1, 0];
            constant(&mut body, first);
            num(&mut body, pointed.len() as u32);
            for i in &pointed { num(&mut body, *i) }
            section(&mut out, 9, &body);
        }
        out
    };
    let mut told = false;
    for (i, (id, body)) in sections.iter().enumerate() {
        if matches!(id, 10..=12) && !told { told = true; out.extend(after_functions()) }
        match id {
            0 => {}
            10 => section(&mut out, 10, &bodies[i]),
            11 => {
                let mut b = Vec::new();
                num(&mut b, segments.len() as u32);
                for s in &segments { b.push(0); constant(&mut b, s.at); num(&mut b, s.data.len() as u32); b.extend(&bodies[i][s.start..s.start + s.data.len()]) }
                section(&mut out, 11, &b);
            }
            _ => section(&mut out, *id, body),
        }
    }
    Ok(Placed { module: out, wants })
}
