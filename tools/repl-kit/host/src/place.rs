//! Turns the object file rustc makes of a program into a module that shares a running program's memory,
//! functions and stack. It's most of one already: what it doesn't define it imports by name. What's left
//! is to say where its data and the functions it points at ended up.
//! The format: https://github.com/WebAssembly/tool-conventions/blob/main/Linking.md
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

/// The running program.
pub trait Host {
    /// Where something of its data is.
    fn address(&self, name: &str) -> Option<u32>;
    /// Sets memory aside, all zeros.
    fn room(&self, size: u32, align: u32) -> Option<u32>;
    /// Makes room for this many more functions to point at, and gives the first's number.
    fn slots(&self, n: u32) -> Option<u32>;
}

pub struct Placed {
    pub module: Vec<u8>,
    /** Names to import from `env`. */
    pub wants: Vec<String>,
}
impl Placed {
    /// rustc's own symbols carry a hash of its version, and the host was built by a sibling of the REPL's.
    pub fn ours(&self, name: &str) -> String {
        match name.find("7___rustc") {
            Some(i) => format!("{RUSTC}{}", &name[i..]),
            None => name.to_string(),
        }
    }
}
const RUSTC: &str = match option_env!("OI_RUSTC_HASH") {
    Some(h) => h,
    None => "",
};

type Result<T> = core::result::Result<T, String>;

pub fn place(object: &[u8], host: &dyn Host) -> Result<Placed> {
    let object = Object::read(object)?;
    let layout = Layout::of(&object, host)?;
    Ok(Placed {
        module: object.write(&layout, host)?,
        wants: object.wants.iter().map(|w| w.to_string()).collect(),
    })
}

// ---- Reading

struct Object<'a> {
    sections: Vec<(u8, &'a [u8])>,
    wants: Vec<&'a str>,
    symbols: Vec<Symbol<'a>>,
    segments: Vec<Segment<'a>>,
    /** By section. */
    moves: Vec<(usize, Vec<Move>)>,
}
/// A name something can be found by. Functions keep their numbers.
enum Symbol<'a> {
    Function(u32, &'a str),
    Data { segment: usize, offset: u32 },
    Elsewhere(&'a str),
    Other,
}
/// A piece of data, and where in its section it starts.
struct Segment<'a> {
    data: &'a [u8],
    start: usize,
    align: u32,
}
/// Somewhere in a section that depends on where a symbol ends up.
struct Move {
    kind: u8,
    at: usize,
    symbol: usize,
    by: i32,
}

const FUNCTION_SLOT: u8 = 1;
const FUNCTION_POINTER: u8 = 2;
const ADDRESS: u8 = 3;
const ADDRESS_SIGNED: u8 = 4;
const ADDRESS_POINTER: u8 = 5;

impl<'a> Object<'a> {
    fn read(object: &'a [u8]) -> Result<Self> {
        if object.get(..8) != Some(b"\0asm\x01\0\0\0") {
            return Err("not a wasm object".into());
        }
        let mut o = Object {
            sections: Vec::new(),
            wants: Vec::new(),
            symbols: Vec::new(),
            segments: Vec::new(),
            moves: Vec::new(),
        };
        let (mut r, mut functions, mut linking) = (Reader { b: object, at: 8 }, Vec::new(), None);
        while !r.done() {
            let (id, body) = (r.byte()?, r.part()?);
            o.sections.push((id, body));
            let mut r = Reader { b: body, at: 0 };
            match id {
                0 => match r.name()? {
                    "linking" => linking = Some(r),
                    n if n.starts_with("reloc.") => o.moves.push((r.num()? as usize, r.list(Self::a_move)?)),
                    _ => {}
                },
                2 => functions = o.imports(&mut r)?,
                11 => o.segments = r.list(Self::segment)?,
                _ => {}
            }
        }
        o.linking(linking.ok_or("no linking section")?, &functions)?;
        Ok(o)
    }

    fn a_move(r: &mut Reader) -> Result<Move> {
        let (kind, at, symbol) = (r.byte()?, r.num()? as usize, r.num()? as usize);
        Ok(Move {
            kind,
            at,
            symbol,
            by: if matches!(kind, ADDRESS | ADDRESS_SIGNED | ADDRESS_POINTER | 8 | 9) {
                r.signed()?
            } else {
                0
            },
        })
    }

    fn segment(r: &mut Reader<'a>) -> Result<Segment<'a>> {
        if r.num()? != 0 || r.byte()? != 0x41 {
            return Err("data that isn't at a fixed place".into());
        }
        r.signed()?;
        r.byte()?;
        let data = r.part()?;
        Ok(Segment {
            data,
            start: r.at - data.len(),
            align: 1,
        })
    }

    /// Gives the names of the functions among them, which are numbered before its own.
    fn imports(&mut self, r: &mut Reader<'a>) -> Result<Vec<&'a str>> {
        fn limits(r: &mut Reader) -> Result<()> {
            if r.byte()? & 1 != 0 {
                r.num()?;
            }
            r.num()?;
            Ok(())
        }
        let mut functions = Vec::new();
        for _ in 0..r.num()? {
            let (_, name) = (r.name()?, r.name()?);
            self.wants.push(name);
            match r.byte()? {
                0 => {
                    r.num()?;
                    functions.push(name)
                }
                1 => {
                    r.byte()?;
                    limits(r)?
                }
                2 => limits(r)?,
                3 => {
                    r.take(2)?;
                }
                kind => return Err(format!("an import of kind {kind}")),
            }
        }
        Ok(functions)
    }

    fn linking(&mut self, mut r: Reader<'a>, functions: &[&'a str]) -> Result<()> {
        r.num()?;
        while !r.done() {
            let (kind, body) = (r.byte()?, r.part()?);
            let mut r = Reader { b: body, at: 0 };
            match kind {
                5 => {
                    for i in 0..r.num()? as usize {
                        let (_, align, _) = (r.name()?, r.num()?, r.num()?);
                        if align > 16 {
                            return Err(format!("data aligned to 2^{align}"));
                        }
                        if let Some(s) = self.segments.get_mut(i) {
                            s.align = 1 << align
                        }
                    }
                }
                8 => self.symbols = r.list(|r| Self::symbol(r, functions))?,
                _ => {}
            }
        }
        Ok(())
    }

    fn symbol(r: &mut Reader<'a>, functions: &[&'a str]) -> Result<Symbol<'a>> {
        let (kind, flags) = (r.byte()?, r.num()?);
        let (elsewhere, named) = (flags & 0x10 != 0, flags & 0x40 != 0);
        Ok(match kind {
            1 => {
                let name = r.name()?;
                if elsewhere {
                    return Ok(Symbol::Elsewhere(name));
                }
                let (segment, offset, _) = (r.num()? as usize, r.num()?, r.num()?);
                Symbol::Data { segment, offset }
            }
            3 => {
                r.num()?;
                Symbol::Other
            }
            _ => {
                let i = r.num()?;
                let name = if !elsewhere || named {
                    r.name()?
                } else {
                    functions.get(i as usize).copied().unwrap_or("")
                };
                if kind == 0 {
                    Symbol::Function(i, name)
                } else {
                    Symbol::Other
                }
            }
        })
    }

    fn function(&self, symbol: usize) -> Result<u32> {
        if let Some(Symbol::Function(i, _)) = self.symbols.get(symbol) {
            Ok(*i)
        } else {
            Err("a pointer to something that isn't a function".into())
        }
    }
}

// ---- Laying out

/// Where each segment goes, and which functions get slots in the table, from the first.
struct Layout {
    segments: Vec<u32>,
    pointed: Vec<u32>,
    first: u32,
}

impl Layout {
    fn of(object: &Object, host: &dyn Host) -> Result<Self> {
        // All its data goes in one piece of memory.
        let (mut segments, mut size, mut align) = (Vec::new(), 0u32, 16);
        for s in &object.segments {
            let at = size.checked_next_multiple_of(s.align).ok_or("too much data")?;
            size = at.checked_add(s.data.len() as u32).ok_or("too much data")?;
            align = align.max(s.align);
            segments.push(at);
        }
        let base = host.room(size, align).ok_or("there's no memory left")?;
        for at in &mut segments {
            *at += base
        }

        let pointers = object
            .moves
            .iter()
            .flat_map(|(_, list)| list)
            .filter(|m| matches!(m.kind, FUNCTION_SLOT | FUNCTION_POINTER));
        let mut pointed = pointers
            .map(|m| object.function(m.symbol))
            .collect::<Result<Vec<_>>>()?;
        pointed.sort_unstable();
        pointed.dedup();
        let first = if pointed.is_empty() {
            0
        } else {
            host.slots(pointed.len() as u32)
                .ok_or("there's no room for its functions")?
        };
        Ok(Layout {
            segments,
            pointed,
            first,
        })
    }

    /// What to write at a move, unless what's there is right already: functions, types, globals and tables keep their numbers.
    fn value(&self, object: &Object, m: &Move, host: &dyn Host) -> Result<Option<u32>> {
        let to = match m.kind {
            0 | 6 | 7 | 20 => return Ok(None),
            FUNCTION_SLOT | FUNCTION_POINTER => {
                let i = object.function(m.symbol)?;
                return Ok(self.pointed.binary_search(&i).ok().map(|slot| self.first + slot as u32));
            }
            ADDRESS | ADDRESS_SIGNED | ADDRESS_POINTER => match object.symbols.get(m.symbol) {
                Some(Symbol::Data { segment, offset }) => {
                    self.segments.get(*segment).ok_or("no such data")?.wrapping_add(*offset)
                }
                Some(Symbol::Elsewhere(name)) => {
                    host.address(name).ok_or_else(|| format!("oi-ui doesn't have {name}"))?
                }
                _ => return Err("the address of something that isn't data".into()),
            },
            kind => return Err(format!("a relocation of kind {kind}")),
        };
        Ok(Some(to.wrapping_add_signed(m.by)))
    }
}

// ---- Writing

impl Object<'_> {
    fn write(&self, layout: &Layout, host: &dyn Host) -> Result<Vec<u8>> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        let mut pending = Some(self.exports_and_slots(layout));
        for (i, &(id, body)) in self.sections.iter().enumerate() {
            if id == 0 {
                continue;
            }
            // Sections come in an order, and these go before the code.
            if id >= 10 {
                out.extend(pending.take().unwrap_or_default())
            }
            if !matches!(id, 10 | 11) {
                section(&mut out, id, body);
                continue;
            }
            let mut body = body.to_vec();
            for m in self.moves.iter().filter(|(of, _)| *of == i).flat_map(|(_, list)| list) {
                if let Some(value) = layout.value(self, m, host)? {
                    write_at(&mut body, m, value)?
                }
            }
            if id == 11 {
                body = self.data(layout, &body)
            }
            section(&mut out, id, &body);
        }
        Ok(out)
    }

    fn exports_and_slots(&self, layout: &Layout) -> Vec<u8> {
        const START: &str = "oi_main";
        let (mut out, mut exports) = (Vec::new(), vec![0]);
        if let Some(i) = self.symbols.iter().find_map(|s| {
            if let Symbol::Function(i, START) = s {
                Some(*i)
            } else {
                None
            }
        }) {
            exports = vec![1, START.len() as u8];
            exports.extend(START.bytes());
            exports.push(0);
            num(&mut exports, i);
        }
        section(&mut out, 7, &exports);
        if !layout.pointed.is_empty() {
            let mut slots = vec![1, 0];
            constant(&mut slots, layout.first);
            num(&mut slots, layout.pointed.len() as u32);
            for i in &layout.pointed {
                num(&mut slots, *i)
            }
            section(&mut out, 9, &slots);
        }
        out
    }

    /// The data section again, with each segment where it's been put.
    fn data(&self, layout: &Layout, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        num(&mut out, self.segments.len() as u32);
        for (s, at) in self.segments.iter().zip(&layout.segments) {
            out.push(0);
            constant(&mut out, *at);
            num(&mut out, s.data.len() as u32);
            out.extend(&body[s.start..][..s.data.len()]);
        }
        out
    }
}

fn write_at(body: &mut [u8], m: &Move, value: u32) -> Result<()> {
    let size = if matches!(m.kind, FUNCTION_POINTER | ADDRESS_POINTER) {
        4
    } else {
        5
    };
    let to = body
        .get_mut(m.at..)
        .and_then(|b| b.get_mut(..size))
        .ok_or("a relocation out of place")?;
    match m.kind {
        FUNCTION_POINTER | ADDRESS_POINTER => to.copy_from_slice(&value.to_le_bytes()),
        // As long as any number can be, which is how rustc left room for it.
        kind => {
            for (i, b) in to.iter_mut().enumerate() {
                let bits = if kind == ADDRESS {
                    value >> (7 * i)
                } else {
                    (value as i32 >> (7 * i)) as u32
                };
                *b = bits as u8 & 127 | if i < 4 { 128 } else { 0 }
            }
        }
    }
    Ok(())
}

// ---- Bytes

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn done(&self) -> bool {
        self.at >= self.b.len()
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self.b.get(self.at..).and_then(|b| b.get(..n)).ok_or("cut short")?;
        self.at += n;
        Ok(s)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    /// The number's bits, and how many there were.
    fn bits(&mut self) -> Result<(u64, u32)> {
        let (mut n, mut size) = (0, 0);
        loop {
            let b = self.byte()?;
            if size > 28 {
                return Err("a number too long".into());
            }
            n |= ((b & 127) as u64) << size;
            size += 7;
            if b < 128 {
                return Ok((n, size));
            }
        }
    }
    fn num(&mut self) -> Result<u32> {
        Ok(self.bits()?.0 as u32)
    }
    fn signed(&mut self) -> Result<i32> {
        let (n, size) = self.bits()?;
        Ok(((n << (64 - size)) as i64 >> (64 - size)) as i32)
    }
    fn part(&mut self) -> Result<&'a [u8]> {
        let n = self.num()? as usize;
        self.take(n)
    }
    fn name(&mut self) -> Result<&'a str> {
        core::str::from_utf8(self.part()?).map_err(|e| e.to_string())
    }
    fn list<T>(&mut self, mut each: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        (0..self.num()?).map(|_| each(self)).collect()
    }
}

fn num(out: &mut Vec<u8>, mut n: u32) {
    loop {
        let b = (n & 127) as u8;
        n >>= 7;
        if n == 0 {
            out.push(b);
            break;
        }
        out.push(b | 128)
    }
}
/// An expression that's just this number.
fn constant(out: &mut Vec<u8>, n: u32) {
    out.push(0x41);
    let mut n = n as i32;
    loop {
        let b = (n & 127) as u8;
        n >>= 7;
        if n == 0 && b & 64 == 0 || n == -1 && b & 64 != 0 {
            out.push(b);
            break;
        }
        out.push(b | 128)
    }
    out.push(0x0b);
}
fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    num(out, body.len() as u32);
    out.extend(body);
}
