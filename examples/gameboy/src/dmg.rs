//! TodoMVC on the first Game Boy, whose 8 KB of memory is far too little to run any of this. So it's run here instead:
//! every button in every state the app can get into, until there's nothing new. The ROM holds what each of them looks
//! like and where each button leads, and `dmg.s` shows that.
use alloc::{collections::{BTreeMap, VecDeque}, rc::Rc};
use oi_ui::{semantics::semantics, soft::{Pixel, Soft}, stage::{Event, Stage}, storage, window::Window};
use oi_ui_kit::prelude::*;

const W: usize = 160;
const H: usize = 144;
/// All there is to write, a letter for each press: with letters to pick from there'd be no end to what can be on screen.
const TITLES: [&str; 3] = ["Milk", "Bread", "Tea"];
/// Up, down, A, B and start.
const BUTTONS: [char; 5] = ['^', 'v', 'A', 'B', 'S'];
/// How long a press gets to settle, in ms, and how long a caret stays, and stays away.
const SETTLED: f64 = 450.0;
const BLINK: f64 = 500.0;

ui! {
    App(window: Window) =
        <provide {Material::plain()}>
            <v h=fill bg=background><todomvc::App window /></>
        </>
}

/// The screen in four greys, and once more while the caret is off.
type Looks = [Rc<Vec<u8>>; 2];
/// Everything that what comes next can depend on.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct State { looks: Looks, todos: String, route: String, draft: String, focus: usize }

struct Run { stage: Stage, soft: Soft, now: f64, px: Vec<Pixel> }
impl Run {
    fn new() -> Self {
        oi_ui::font::install(oi_ui::font::ENGLISH);
        storage::save("todos", "");
        let window = Window { w: W as f32, h: H as f32, ui_scale: 0.45, ..Window::default() };
        let stage = Stage::new(window, |window| oi_ui::__component(App::props().window(window)));
        Run { stage, soft: Soft::default(), now: 0.0, px: vec![0; W * H] }
    }
    fn go(&mut self, ms: f64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += 16.0;
            if !self.stage.is_dirty() && self.stage.next_wake().is_none_or(|at| at > self.now) { continue }
            if let Some(d) = self.stage.draw(self.now) { self.soft.draw(&d, |x, y, row| self.px[y * W + x..][..row.len()].copy_from_slice(row)) }
        }
    }
    fn key(&mut self, key: &str, shift: bool) { self.stage.event(Event::Key { key: key.into(), shift, word: false }, self.now) }
    fn draft(&self) -> String { semantics(&self.stage).into_iter().find_map(|n| n.value).map_or(String::new(), |v| v.to_string()) }
    fn todos() -> String { storage::load("todos").unwrap_or_default().to_string() }
    fn write(&mut self, text: &str) { if !text.is_empty() { self.stage.event(Event::Text(text.into()), self.now) } }
    /// What the word being written still needs. It's one that isn't in the list.
    fn rest(&self) -> &'static str {
        let (draft, todos) = (self.draft(), Self::todos());
        TITLES.iter().filter(|t| !todos.lines().any(|l| l[1..] == ***t)).find_map(|t| t.strip_prefix(&*draft)).unwrap_or("")
    }
    fn press(&mut self, b: char) -> State {
        let typing = self.stage.typing();
        match b {
            '^' => self.key("Tab", true), 'v' => self.key("Tab", false),
            'A' if typing => { let rest = self.rest(); self.write(rest.get(..1).unwrap_or("")) }
            // Half a word can't be added: it takes the rest along.
            'S' if typing => {
                if !self.draft().is_empty() { self.write(self.rest()) }
                self.key("Enter", false)
            }
            'B' if typing => self.key("Backspace", false),
            'A' | 'S' => self.key("Enter", false),
            _ => {}
        }
        self.settle()
    }
    fn settle(&mut self) -> State {
        self.go(32.0);
        let focus = |r: &Self| semantics(&r.stage).iter().position(|n| n.focused);
        // What had it may have gone.
        if focus(self).is_none() { self.key("Tab", false) }
        self.go(SETTLED);
        // Whichever way the caret was, half a second on it's the other. There's more ink with it.
        let mut looks = [self.grey(), { self.go(BLINK); self.grey() }];
        looks.sort_by_key(|l| core::cmp::Reverse(l.iter().map(|p| *p as u32).sum::<u32>()));
        // It starts without one, which is the same as this.
        let route = Some(self.stage.window.peek().route.to_string()).filter(|r| !r.is_empty()).unwrap_or("/".into());
        State { looks, todos: Self::todos(), route, draft: self.draft(), focus: focus(self).expect("nothing has focus") }
    }
    /// White is only what's all but white, so thin lines and pale letters stay.
    fn grey(&self) -> Rc<Vec<u8>> {
        Rc::new(self.px.iter().map(|p| match (p & 31) * 2 + (p >> 5 & 31) * 5 + (p >> 10 & 31) { 236.. => 0, 140.. => 1, 64.. => 2, _ => 3 }).collect())
    }
}

/// All states, the first being where it starts, and which one each button leads to.
fn explore() -> (Vec<State>, Vec<[usize; 5]>) {
    let mut run = Run::new();
    let (mut states, mut next) = (vec![run.settle()], vec![[usize::MAX; 5]]);
    let mut known = BTreeMap::from([(states[0].clone(), 0)]);
    let (mut at, mut pressed) = (0, 0);
    // Goes to the nearest button that hasn't been pressed yet, as there's no going back. Or else it starts over.
    loop {
        let way = match nearest(&next, at) {
            Some(way) => way,
            None => match nearest(&next, 0) { Some(way) => { run = Run::new(); at = known[&run.settle()]; assert_eq!(at, 0); way } None => break }
        };
        for b in way {
            let state = run.press(BUTTONS[b]);
            pressed += 1;
            let to = *known.entry(state.clone()).or_insert_with(|| { states.push(state); next.push([usize::MAX; 5]); states.len() - 1 });
            assert!(next[at][b] == usize::MAX || next[at][b] == to, "{:?} led to {} once, and to {to} now", BUTTONS[b], next[at][b]);
            next[at][b] = to;
            at = to;
            if pressed % 1000 == 0 { eprintln!("{pressed} presses, {} states, {} left", states.len(), next.iter().flatten().filter(|n| **n == usize::MAX).count()) }
        }
    }
    eprintln!("{pressed} presses, {} states", states.len());
    (states, next)
}
fn nearest(next: &[[usize; 5]], from: usize) -> Option<Vec<usize>> {
    let (mut came, mut queue) = (vec![None; next.len()], VecDeque::from([from]));
    while let Some(at) = queue.pop_front() {
        if let Some(b) = next[at].iter().position(|n| *n == usize::MAX) {
            let (mut way, mut at) = (vec![b], at);
            while at != from { let (before, b) = came[at].unwrap(); way.push(b); at = before }
            way.reverse();
            return Some(way)
        }
        for (b, to) in next[at].iter().enumerate() { if came[*to].is_none() { came[*to] = Some((at, b)); queue.push_back(*to) } }
    }
    None
}

/// Numbers for things in the order they first turned up, each only once.
struct Set<T> { all: Vec<T>, known: BTreeMap<T, u16> }
impl<T: Ord + Clone> Set<T> {
    fn new() -> Self { Set { all: vec![], known: BTreeMap::new() } }
    fn add(&mut self, t: T) -> u16 {
        *self.known.entry(t).or_insert_with_key(|t| { self.all.push(t.clone()); u16::try_from(self.all.len() - 1).expect("over 65,536 of something") })
    }
}
const BANK: usize = 0x4000;
/// Things that each take `room`, one bank after another.
fn banks<const N: usize>(all: impl Iterator<Item = [u8; N]>, room: usize) -> Vec<u8> {
    let mut out: Vec<u8> = all.flat_map(|t| { let mut t = t.to_vec(); t.resize(room, 0); t }).collect();
    out.resize(out.len().next_multiple_of(BANK), 0);
    out
}

/// `player` is `dmg.s`, assembled. Its comments say what's where.
fn rom(player: &[u8], states: &[State], next: &[[usize; 5]]) -> Vec<u8> {
    let (mut tiles, mut rows, mut found) = (Set::new(), Set::new(), Vec::new());
    tiles.add([0u8; 16]);
    for (s, next) in states.iter().zip(next) {
        let mut out = [0; 82];
        for (i, at) in (0..36).zip(out.chunks_mut(2)) {
            let (look, y) = (&s.looks[i / 18], i % 18 * 8);
            let row: [u16; 20] = core::array::from_fn(|x| tiles.add(core::array::from_fn(|b| {
                // Eight pixels to two bytes: first the low half of each, then the high.
                look[(y + b / 2) * W + x * 8..][..8].iter().fold(0, |all, p| all << 1 | p >> (b % 2) & 1)
            })));
            let bytes: [u8; 40] = core::array::from_fn(|b| row[b / 2].to_le_bytes()[b % 2]);
            at.copy_from_slice(&rows.add(bytes).to_le_bytes())
        }
        for (to, at) in next.iter().zip(out[72..].chunks_mut(2)) { at.copy_from_slice(&u16::try_from(*to).unwrap().to_le_bytes()) }
        found.push(out)
    }
    assert!(states.len() <= 1 << 16, "too many states");
    let mut rom = player[..player.len().min(BANK)].to_vec();
    rom.resize(BANK, 0);
    rom.extend(banks(tiles.all.iter().copied(), 16));
    assert!(rom.len() / BANK < 256, "too many tiles");
    let first_row = (rom.len() / BANK) as u16;
    rom.extend(banks(rows.all.iter().copied(), 64));
    let first_state = (rom.len() / BANK) as u16;
    rom.extend(banks(found.iter().copied(), 128));
    eprintln!("{} tiles, {} rows, {} states: {} KB", tiles.all.len(), rows.all.len(), states.len(), rom.len() / 1024);
    rom[0x3FFC..0x3FFE].copy_from_slice(&first_state.to_le_bytes());
    rom[0x3FFE..0x4000].copy_from_slice(&first_row.to_le_bytes());

    // The header. Where Nintendo's logo goes there are only the four bytes that mGBA knows a ROM by. A real console wants all of it.
    rom.resize(rom.len().next_power_of_two(), 0);
    assert!(rom.len() <= 8 << 20, "more than a cartridge holds");
    rom[0x104..0x108].copy_from_slice(&[0xCE, 0xED, 0x66, 0x66]);
    rom[0x134..0x13F].copy_from_slice(b"OI-UI TODOS");
    // MBC5 with memory that's kept, how large the ROM is, and 8 KB of that memory.
    let large = (rom.len() / 0x8000).trailing_zeros() as u8;
    rom[0x147..0x14A].copy_from_slice(&[0x1B, large, 2]);
    rom[0x14D] = rom[0x134..0x14D].iter().fold(0u8, |sum, b| sum.wrapping_sub(*b).wrapping_sub(1));
    let sum = rom.iter().fold(0u16, |sum, b| sum.wrapping_add(*b as u16));
    rom[0x14E..0x150].copy_from_slice(&sum.to_be_bytes());
    rom
}

/// Makes `target/gameboy.gb`. Given buttons, it instead writes how each should leave the screen, to hold the ROM to:
/// 160 by 144 greys from 0 to 3 for each.
pub fn main(buttons: Option<&str>) {
    if let Some(b) = buttons {
        let mut run = Run::new();
        run.settle();
        let looks: Vec<u8> = b.chars().flat_map(|b| run.press(b).looks[0].to_vec()).collect();
        return std::fs::write("target/dmg.looks", looks).unwrap()
    }
    let player = std::fs::read("target/dmg.bin").expect("`build.sh` assembles that first");
    let (states, next) = explore();
    std::fs::write("target/gameboy.gb", rom(&player, &states, &next)).unwrap()
}
