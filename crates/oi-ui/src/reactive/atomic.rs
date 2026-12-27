//! What's in a row of an `atomic` list. The graph only knows the row, and what the row reads from outside.
//!
//! In there a value is a `Cell`, which has no links to others. Instead, everything that a change in the row can begin with is one of its
//! *roots*, by number: what's read from outside, what the components in it keep, and what's derived from those, so that a change
//! goes no further than something that comes out the same. A cell says which of them it goes by, as one bit each. Layout and
//! paint aren't roots: whatever reads those goes by what they do. So when a root changes, one look at every cell of the row finds all
//! that's out of date, and nothing else is worked out again.
//!
//! A row can have more roots than there are bits. The last bit is then for all that are left, and a change in any of them counts for
//! whatever goes by it. That's never wrong, but it's more to work out again.
use super::*;
use core::ops::Range;

/// The highest bit of an id's place says that it's a cell, and the next one that it's all of an atomic row, as what reads something.
const CELL: Half = 1 << (Half::BITS - 1);
const ATOM: Half = CELL >> 1;
/// No number yet: nothing asked for it so far. And none at all, as it was taken for something that never changes.
const UNREAD: u8 = u8::MAX;
const FIXED: u8 = UNREAD - 1;

type Bits = u64;
/// The number that all roots past the last one share.
const SHARED: usize = Bits::BITS as usize - 1;

impl Id {
    #[inline]
    pub(super) fn cell(self) -> Option<usize> {
        cell_at(self.ix)
    }
    pub(super) fn is_atom(self) -> bool {
        self.ix & (CELL | ATOM) == ATOM
    }
}

/// Which cell it is, if it's one.
#[inline]
pub(super) fn cell_at(ix: Half) -> Option<usize> {
    (ix & CELL != 0 && ix != Half::MAX).then_some((ix & !CELL) as usize)
}

/// A value in an atomic row.
pub(super) struct Cell {
    pub work: Work,
    row: Half,
    /// Its own number among the roots, if it's one.
    root: u8,
    /// Whether anything outside of the row reads it, whether it made anything, and whether there's `More` of it.
    seen: bool,
    owns: bool,
    more: bool,
    /// Which roots it goes by.
    by: Bits,
    #[cfg(feature = "headless")]
    pub runs: (u64, u32),
}
impl Cell {
    /// About to run again. Whether that takes anything apart.
    pub fn restart(&mut self) -> bool {
        self.by = 0;
        if self.root == FIXED {
            self.root = UNREAD
        }
        self.owns || self.more || self.work.keeps
    }
    fn id(&self, ix: usize) -> Id {
        Id {
            ix: ix as Half | CELL,
            generation: self.work.generation,
        }
    }
    pub fn name(&self) -> &'static str {
        match self.work.compute {
            Compute::Held => "signal",
            Compute::Of(..) => "layout",
            Compute::By(_) => "derived",
        }
    }
}

/// What few cells have.
pub(super) enum More {
    Write(Rc<dyn Fn(Shared)>),
    Cleanup(Box<dyn FnOnce()>),
    Path(&'static str, Id),
    /** What it was to begin with, while it's anything else. */
    Default(Shared),
}

/// An atomic row. Its place is used again for another, along with the room its lists take.
#[derive(Default)]
pub(super) struct Atom {
    generation: Half,
    /// The node that owns what's in it.
    scope: Half,
    /// How many roots there have to be for another look at which of them aren't any longer.
    crowd: usize,
    /// Everything made in it, in order.
    pub all: Vec<Half>,
    /// By number, those that share the last one at the end.
    roots: Vec<Id>,
    /// Which of its cells are read from outside, and by what.
    seen: Vec<(Half, Id)>,
    more: Vec<(Half, More)>,
    before: Before,
}
/// What was in a row before it came to rest. It gets that back as it's built again, so that only what's different is drawn anew.
#[derive(Default)]
pub(crate) struct Before {
    /// What its elements are called, in the order they're made.
    pub ids: Ids,
    /// Text takes long to set.
    pub texts: Vec<Rc<Shaped>>,
}
/// Numbers of elements, from low to high. They're mostly made one after the other, so it's stretches of them.
#[derive(Clone, Default)]
pub(crate) struct Ids(Vec<Range<u32>>);
impl Ids {
    pub fn of(mut all: Vec<u32>) -> Self {
        all.sort_unstable();
        let mut out: Vec<Range<u32>> = Vec::new();
        for id in all {
            match out.last_mut() {
                Some(r) if r.end == id => r.end += 1,
                _ => out.push(id..id + 1),
            }
        }
        // They're taken from the end.
        out.reverse();
        out.shrink_to_fit();
        Ids(out)
    }
    pub fn next(&mut self) -> Option<u32> {
        let id = self.0.last_mut()?.next();
        if self.0.last().is_some_and(Range::is_empty) {
            self.0.pop();
        }
        id
    }
}
impl Atom {
    pub fn forget(&mut self, ix: Half) {
        // Mostly what goes is the last there is.
        if let Some(i) = self.all.iter().rposition(|a| *a == ix) {
            self.all.remove(i);
        }
    }
}

impl Runtime {
    /// The atomic row that what's owned by the node or cell at `ix` is in.
    pub(super) fn row(&self, ix: Half) -> Option<Half> {
        let row = match cell_at(ix) {
            Some(ix) => self.cells.get(ix)?.row,
            None => self.nodes.get(ix as usize)?.row,
        };
        Some(row).filter(|r| *r != Half::MAX)
    }
    fn atom(&mut self, row: Half) -> &mut Atom {
        &mut self.atoms[row as usize]
    }
    pub(super) fn again(&mut self, scope: Id) -> Option<&mut Before> {
        let row = self.row(scope.ix)?;
        Some(&mut self.atom(row).before)
    }
    fn atom_id(&self, row: Half) -> Id {
        Id {
            ix: row | ATOM,
            generation: self.atoms[row as usize].generation,
        }
    }

    /// Makes the row that `scope` owns an atomic one.
    pub(super) fn begin(&mut self, scope: Id) {
        let row = self.free_atoms.pop().unwrap_or_else(|| {
            self.atoms.push(Atom::default());
            self.atoms.len() as Half - 1
        });
        self.atom(row).scope = scope.ix;
        self.node(scope).row = row
    }
    /// Has it no longer go by anything outside, as it's about to go.
    pub(super) fn close(&mut self, scope: Id) {
        let Some(row) = self.row(scope.ix) else { return };
        let me = self.atom_id(row);
        let mut roots = core::mem::take(&mut self.atom(row).roots);
        for r in roots.drain(..) {
            if !self.is_in(r, row) {
                self.leave(r, me)
            }
        }
        self.atom(row).roots = roots
    }
    /// It's gone, with all that was in it.
    pub(super) fn end(&mut self, scope: Id) {
        let Some(row) = self.row(scope.ix) else { return };
        let a = self.atom(row);
        debug_assert!(a.all.is_empty() && a.more.is_empty() && a.seen.is_empty());
        *a = Atom {
            generation: a.generation.wrapping_add(1),
            ..Atom::default()
        };
        self.free_atoms.push(row)
    }
    pub(super) fn create_cell(&mut self, row: Half, owner: Id, value: Option<Value>, compute: Compute) -> Id {
        let state = if matches!(compute, Compute::Held) {
            State::Clean
        } else {
            State::Dirty
        };
        let at = self.free_cells.pop().unwrap_or(self.cells.next() as Half | CELL);
        let ix = (at & !CELL) as usize;
        if let Some(o) = owner.cell() {
            self.cells.get_mut(o).unwrap().owns = true
        }
        self.atom(row).all.push(at);
        let old = self.cells.get_mut(ix);
        let generation = old.as_ref().map_or(self.first, |c| c.work.generation + 1);
        let cell = Cell {
            work: Work {
                generation,
                owner: owner.ix,
                what: What::Any,
                state,
                running: false,
                keeps: false,
                marked: false,
                value,
                compute,
            },
            row,
            root: UNREAD,
            seen: false,
            owns: false,
            more: false,
            by: 0,
            #[cfg(feature = "headless")]
            runs: (0, 0),
        };
        match old {
            Some(c) => *c = cell,
            None => self.cells.push(cell),
        }
        Id { ix: at, generation }
    }
    /// Something that nothing in here is made to go by, as it's not expected to change. If it does, all is worked out again.
    pub(super) fn fix(&mut self, id: Id) {
        if let Some(c) = id.cell().and_then(|ix| self.cells.get_mut(ix)) {
            c.root = FIXED
        }
    }
    /// Whether anything goes along with it, or has a say when it goes.
    pub(super) fn owns(&self, id: Id) -> bool {
        match id.cell() {
            Some(ix) => {
                let c = self.cells.get(ix).unwrap();
                c.owns || c.more || c.work.keeps
            }
            None => {
                let n = self.nodes.get(id.ix as usize).unwrap();
                n.row != Half::MAX || n.owns()
            }
        }
    }
    /// The last thing made in a row that `owner` owns.
    pub(super) fn last_of(&self, row: Half, owner: Half) -> Option<Half> {
        let owned = |ix: &Half| {
            self.at(*ix)
                .and_then(|id| self.look(id))
                .is_some_and(|w| w.owner == owner)
        };
        self.atoms[row as usize].all.iter().rev().copied().find(owned)
    }
    /// All in an atomic row that `id` owns in the end and that may have something to do before it goes, newest first. `None` if that's not in one.
    pub(super) fn to_say_farewell(&self, id: Id) -> Option<Vec<Id>> {
        let row = self.row(id.ix)?;
        let a = &self.atoms[row as usize];
        let has = |ix: Half| cell_at(ix).is_none_or(|ix| self.cells.get(ix).unwrap().more);
        let is_in = |mut ix: Half| {
            while ix != id.ix {
                match self.at(ix).and_then(|id| self.look(id)) {
                    Some(w) if ix != a.scope => ix = w.owner,
                    _ => return false,
                }
            }
            true
        };
        let all = a
            .all
            .iter()
            .rev()
            .copied()
            .filter(|ix| *ix != id.ix && has(*ix) && is_in(*ix));
        Some(all.filter_map(|ix| self.at(ix)).collect())
    }

    fn is_in(&self, id: Id, row: Half) -> bool {
        id.cell()
            .is_some_and(|ix| self.cells.get(ix).is_some_and(|c| c.work.is(id) && c.row == row))
    }
    /// Notes down that the cell `reader`, which is running, goes by `id`.
    pub(super) fn note(&mut self, reader: Id, id: Id) {
        if reader == id {
            return;
        }
        let at = reader.cell().unwrap();
        let row = self.cells.get(at).unwrap().row;
        let by = match id
            .cell()
            .map(|ix| (ix, self.cells.get(ix).unwrap()))
            .filter(|c| c.1.row == row)
        {
            // What it was derived from never changes, so nor does this.
            Some((ix, c))
                if c.root == FIXED || matches!(c.work.compute, Compute::By(_)) && c.root == UNREAD && c.by == 0 =>
            {
                self.cells.get_mut(ix).unwrap().root = FIXED;
                0
            }
            Some((_, c)) if matches!(c.work.compute, Compute::Of(..)) => c.by,
            Some((ix, c)) => {
                let mut root = c.root;
                if root == UNREAD {
                    root = self.number(row, id);
                    self.cells.get_mut(ix).unwrap().root = root
                }
                1 << root
            }
            None => 1 << self.number(row, id),
        };
        self.cells.get_mut(at).unwrap().by |= by;
        // Out of date again by now, and this wasn't there to be told.
        if self.look(id).is_some_and(|w| w.state != State::Clean) && !self.late.contains(&reader) {
            self.late.push(reader)
        }
    }
    /// Which root something is. From outside it's one from now on, if it wasn't.
    fn number(&mut self, row: Half, id: Id) -> u8 {
        if let Some(i) = self.atom(row).roots.iter().position(|r| *r == id) {
            return i.min(SHARED) as u8;
        }
        if !self.is_in(id, row) {
            let me = self.atom_id(row);
            self.join(id, me);
        }
        if self.atom(row).roots.len() >= self.atom(row).crowd.max(SHARED) {
            self.make_room(row)
        }
        let roots = &mut self.atom(row).roots;
        if let Some(i) = roots.iter().take(SHARED).position(|r| *r == Id::NONE) {
            roots[i] = id;
            return i as u8;
        }
        roots.push(id);
        (roots.len() - 1).min(SHARED) as u8
    }
    /// Has numbers that nothing goes by any longer be free again.
    fn make_room(&mut self, row: Half) {
        let used = self.cells_of(row).fold(0, |b, ix| b | self.cells.get(ix).unwrap().by);
        for i in (0..SHARED).filter(|i| used & 1 << i == 0) {
            self.give_up(row, i)
        }
        // Those that share a number can only all be done without, or be gone.
        let last = self.atom(row).roots.split_off(SHARED);
        let (keep, gone): (Vec<_>, Vec<_>) = last
            .into_iter()
            .partition(|r| used >> SHARED != 0 && self.look(*r).is_some());
        let me = self.atom_id(row);
        for r in gone {
            if self.is_in(r, row) {
                self.cells.get_mut(r.cell().unwrap()).unwrap().root = UNREAD
            } else {
                self.leave(r, me)
            }
        }
        let a = self.atom(row);
        a.roots.extend(keep);
        a.crowd = a.roots.len() * 2
    }
    /// Nothing goes by the root `i` any longer.
    fn give_up(&mut self, row: Half, i: usize) {
        let me = self.atom_id(row);
        let root = core::mem::replace(&mut self.atom(row).roots[i], Id::NONE);
        if self.is_in(root, row) {
            self.cells.get_mut(root.cell().unwrap()).unwrap().root = UNREAD
        } else {
            self.leave(root, me)
        }
    }
    fn cells_of(&self, row: Half) -> impl Iterator<Item = usize> {
        self.atoms[row as usize].all.iter().filter_map(|ix| cell_at(*ix))
    }

    /// Something that a row reads has changed, or may have.
    pub(super) fn reach(&mut self, atom: Id, root: Id, state: State, todo: &mut Vec<(Id, State)>) {
        let row = atom.ix & !ATOM;
        if self.atoms[row as usize].generation != atom.generation {
            return;
        }
        let Some(i) = self.atom(row).roots.iter().position(|r| *r == root) else {
            return;
        };
        if !self.follow(row, 1 << i.min(SHARED), state, todo) && i < SHARED {
            self.give_up(row, i)
        }
    }
    /// Has all in a row that goes by some of the roots go stale. Whether anything does.
    fn follow(&mut self, row: Half, by: Bits, state: State, todo: &mut Vec<(Id, State)>) -> bool {
        let (mut by, mut done, mut state, mut any) = (by, 0, state, false);
        while by != 0 {
            let mut next = 0;
            for i in 0..self.atoms[row as usize].all.len() {
                let Some(ix) = cell_at(self.atoms[row as usize].all[i]) else {
                    continue;
                };
                if self.cells.get(ix).unwrap().by & by != 0 {
                    any = true;
                    next |= self.go_stale(ix, state, todo)
                }
            }
            done |= by;
            (by, state) = (next & !done, State::Check)
        }
        any
    }
    /// Which root that is, if whatever goes by it has to go stale too.
    fn go_stale(&mut self, ix: usize, state: State, todo: &mut Vec<(Id, State)>) -> Bits {
        let c = self.cells.get_mut(ix).unwrap();
        let (was, id) = (c.work.state, c.id(ix));
        let late = c.work.running && was != State::Clean;
        if was < state {
            c.work.state = state
        }
        if was != State::Clean && !(late && (state == State::Check || was == State::Dirty)) {
            return 0;
        }
        let (seen, root) = (c.seen, c.root);
        if was == State::Clean && matches!(c.work.what, What::Branch | What::Ease) {
            self.late_to_know.push(id)
        }
        if late && !self.late.contains(&id) {
            self.late.push(id)
        }
        if seen {
            self.tell_outside(ix, id, State::Check, todo)
        }
        if root < FIXED { 1 << root } else { 0 }
    }
    fn tell_outside(&mut self, ix: usize, id: Id, state: State, todo: &mut Vec<(Id, State)>) {
        let row = self.cells.get(ix).unwrap().row;
        for (_, reader) in self.atoms[row as usize].seen.iter().filter(|s| s.0 == id.ix) {
            if reader.is_atom() {
                todo.push((id, state))
            }
            todo.push((*reader, state))
        }
    }
    /// One cell goes stale, and with it what goes by it.
    pub(super) fn mark(&mut self, id: Id, state: State, todo: &mut Vec<(Id, State)>) {
        let Some(ix) = id.cell().filter(|_| self.look(id).is_some()) else {
            return;
        };
        let (row, by) = (self.cells.get(ix).unwrap().row, self.go_stale(ix, state, todo));
        self.follow(row, by, State::Check, todo);
    }
    /// The value of a cell is another now, or may be. Has what reads it go stale.
    pub(super) fn tell_row(&mut self, id: Id, state: State, todo: &mut Vec<(Id, State)>) {
        let ix = id.cell().unwrap();
        let c = self.cells.get_mut(ix).unwrap();
        let (row, root) = (c.row, c.root);
        if c.seen {
            self.tell_outside(ix, id, state, todo)
        }
        match root {
            UNREAD => {}
            // It was taken for something that never changes, so there's no telling what goes by it.
            FIXED => {
                self.cells.get_mut(ix).unwrap().root = UNREAD;
                let all: Vec<_> = self
                    .cells_of(row)
                    .filter(|c| *c != ix && self.is_worked_out(*c))
                    .collect();
                for c in all {
                    self.go_stale(c, state, todo);
                }
            }
            _ => {
                self.follow(row, 1 << root, state, todo);
            }
        }
    }
    fn is_worked_out(&self, ix: usize) -> bool {
        self.cells
            .get(ix)
            .is_some_and(|c| c.work.is_live() && !matches!(c.work.compute, Compute::Held))
    }
    /// All cells that aren't simply held, to be worked out again.
    pub(super) fn worked_out(&self) -> impl Iterator<Item = (Id, State)> {
        let all = (0..self.cells.len()).filter(|ix| self.is_worked_out(*ix));
        all.map(|ix| (self.cells.get(ix).unwrap().id(ix), State::Dirty))
    }

    /// The only root of a cell that may have changed, to have that find out. With several there's no telling in which order they have to be asked,
    /// as one can say whether another may be. So then the cell is worked out again.
    pub(super) fn next_doubt(&mut self, id: Id) -> Option<Id> {
        let c = self
            .cells
            .get(id.cell()?)
            .filter(|c| c.work.is(id) && c.work.state == State::Check)?;
        let (roots, mut one) = (&self.atoms[c.row as usize].roots, None);
        for (i, root) in roots.iter().enumerate() {
            if c.by & 1 << i.min(SHARED) == 0 || self.look(*root).is_some_and(|w| w.state == State::Clean) {
                continue;
            }
            if one.is_some() || self.look(*root).is_none() {
                self.work(id).state = State::Dirty;
                return None;
            }
            one = Some(*root)
        }
        one
    }
    pub(super) fn roots(&self, id: Id) -> SmallVec<[Id; 8]> {
        let c = self.cells.get(id.cell().unwrap()).unwrap();
        let roots = self.atoms[c.row as usize].roots.iter().enumerate();
        roots
            .filter(|(i, _)| c.by & 1 << i.min(&SHARED) != 0)
            .map(|(_, r)| *r)
            .collect()
    }
    /// Whether any of what reads something, wherever that is, passes `is`. It's not asked about the rest.
    pub(super) fn has_reader(&self, id: Id, is: &mut dyn FnMut(Id) -> bool) -> bool {
        let Some(ix) = id.cell() else {
            let of = self.nodes.get(id.ix as usize).filter(|n| n.is(id));
            return of.is_some_and(|n| n.subs.0.iter().any(|s| self.is_reader(id, *s, is)));
        };
        let row = self.cells.get(ix).unwrap().row;
        let seen = &self.atoms[row as usize].seen;
        seen.iter().any(|s| s.0 == id.ix && self.is_reader(id, s.1, is)) || self.has_reader_in(id, row, is)
    }
    fn is_reader(&self, id: Id, reader: Id, is: &mut dyn FnMut(Id) -> bool) -> bool {
        if reader.is_atom() {
            self.has_reader_in(id, reader.ix & !ATOM, is)
        } else {
            is(reader)
        }
    }
    fn has_reader_in(&self, id: Id, row: Half, is: &mut dyn FnMut(Id) -> bool) -> bool {
        let Some(i) = self.atoms[row as usize].roots.iter().position(|r| *r == id) else {
            return false;
        };
        self.cells_of(row).any(|ix| {
            let c = self.cells.get(ix).unwrap();
            c.by & 1 << i.min(SHARED) != 0 && is(c.id(ix))
        })
    }

    /// Something outside of its row reads a cell. Whether it didn't yet.
    pub(super) fn show(&mut self, ix: usize, reader: Id) -> bool {
        let c = self.cells.get_mut(ix).unwrap();
        c.seen = true;
        let (row, is) = (c.row, (ix as Half | CELL, reader));
        let seen = &mut self.atom(row).seen;
        let new = !seen.contains(&is);
        if new {
            seen.push(is)
        }
        new
    }
    pub(super) fn hide(&mut self, ix: usize, id: Id, reader: Id) {
        let Some(c) = self.cells.get(ix).filter(|c| c.work.is(id)) else {
            return;
        };
        let seen = &mut self.atoms[c.row as usize].seen;
        if let Some(i) = seen.iter().position(|s| *s == (id.ix, reader)) {
            seen.swap_remove(i);
        }
        let still = seen.iter().any(|s| s.0 == id.ix);
        self.cells.get_mut(ix).unwrap().seen = still
    }
    /// Nothing reads a cell any longer, as it's about to go.
    pub(super) fn unread(&mut self, ix: usize, id: Id) {
        let row = self.cells.get(ix).unwrap().row;
        self.atom(row).crowd = 0;
        let c = self.cells.get_mut(ix).unwrap();
        c.by = 0;
        if core::mem::take(&mut c.seen) {
            self.atom(row).seen.retain(|s| s.0 != id.ix)
        }
    }

    pub(super) fn add(&mut self, ix: usize, more: More) {
        let c = self.cells.get_mut(ix).unwrap();
        c.more = true;
        let row = c.row;
        self.atom(row).more.push((ix as Half | CELL, more))
    }
    /// A signal is about to be something else than `was`. Only what isn't its default by then has to outlive what's built of a row, so that's
    /// noted as long as it's so, and no longer.
    pub(super) fn stray(&mut self, id: Id, was: Shared, is_default: impl Fn(&Shared) -> bool) {
        // Writing to a lens is writing to something else, and while a row is made it's still being given its defaults.
        let held = self.look(id).is_some_and(|w| matches!(w.compute, Compute::Held));
        let Some(ix) = id.cell().filter(|_| held && self.starting == 0) else {
            return;
        };
        let default = self.more(id).find_map(|m| {
            if let More::Default(d) = m {
                Some(is_default(d))
            } else {
                None
            }
        });
        match default {
            None => self.add(ix, More::Default(was)),
            Some(true) => {
                let row = self.cells.get(ix).unwrap().row;
                self.atom(row)
                    .more
                    .retain(|m| m.0 != id.ix || !matches!(m.1, More::Default(_)));
                let still = self.atom(row).more.iter().any(|m| m.0 == id.ix);
                self.cells.get_mut(ix).unwrap().more = still
            }
            Some(false) => {}
        }
    }
    /// The signals of the row that `scope` owns that aren't their default: which of those made in it, and what they are.
    pub(super) fn strayed(&self, scope: Id) -> Vec<(usize, Shared)> {
        let Some(row) = self.row(scope.ix) else {
            return Vec::new();
        };
        let a = &self.atoms[row as usize];
        let held = a.all.iter().filter(|ix| {
            let c = cell_at(**ix).and_then(|ix| self.cells.get(ix));
            c.is_some_and(|c| matches!(c.work.compute, Compute::Held))
        });
        held.enumerate()
            .filter(|(_, ix)| a.more.iter().any(|m| m.0 == **ix && matches!(m.1, More::Default(_))))
            .filter_map(|(i, ix)| {
                let Some(Value::Shared(v)) = &self.look(self.at(*ix)?)?.value else {
                    return None;
                };
                Some((i, v.clone()))
            })
            .collect()
    }
    /// Whether it's a cell of the atomic row that `scope` owns.
    pub(super) fn is_of(&self, id: Id, scope: Id) -> bool {
        self.row(scope.ix).is_some_and(|row| self.is_in(id, row))
    }
    /// All outside of the atomic row that `scope` owns that it goes by, if that's all there is to say about when it looks different: it does
    /// nothing by itself, and isn't on its way to something.
    pub(super) fn sources_of(&self, scope: Id, now: Id) -> Option<Vec<Id>> {
        let row = self.row(scope.ix)?;
        let a = &self.atoms[row as usize];
        let acts = a.all.iter().any(|ix| match cell_at(*ix) {
            Some(ix) => {
                self.cells.get(ix).unwrap().work.state != State::Clean
                    && self.is_worked_out(ix)
                    && self.cells.get(ix).unwrap().seen
            }
            None => matches!(
                self.nodes.get(*ix as usize).unwrap().what,
                What::Effect | What::Row | What::Apart
            ),
        });
        let ends = a.more.iter().any(|m| matches!(m.1, More::Cleanup(_)));
        let out: Vec<_> = a
            .roots
            .iter()
            .copied()
            .filter(|r| *r != Id::NONE && !self.is_in(*r, row))
            .collect();
        (!acts && !ends && !out.contains(&now)).then_some(out)
    }
    fn more(&self, id: Id) -> impl Iterator<Item = &More> {
        let c = id.cell().and_then(|ix| self.cells.get(ix)).filter(|c| c.more);
        let all = c.map_or(&[][..], |c| &self.atoms[c.row as usize].more);
        all.iter().filter(move |m| m.0 == id.ix).map(|m| &m.1)
    }
    pub(super) fn cell_write(&self, id: Id) -> Option<Rc<dyn Fn(Shared)>> {
        self.more(id)
            .find_map(|m| if let More::Write(w) = m { Some(w.clone()) } else { None })
    }
    pub(super) fn cell_paths(&self, id: Id) -> impl Iterator<Item = (&'static str, Id)> {
        self.more(id).filter_map(|m| {
            if let More::Path(path, to) = m {
                Some((*path, *to))
            } else {
                None
            }
        })
    }
    /// Takes away all there is `More` of a cell.
    pub(super) fn no_more(&mut self, id: Id) -> Vec<(Half, More)> {
        let Some(c) = id.cell().and_then(|ix| self.cells.get_mut(ix)).filter(|c| c.more) else {
            return Vec::new();
        };
        c.more = false;
        let row = c.row;
        self.atom(row).more.extract_if(.., |m| m.0 == id.ix).collect()
    }
    pub(super) fn cell_cleanup(&mut self, ix: usize, id: Id) -> Option<Box<dyn FnOnce()>> {
        let row = self.cells.get(ix).filter(|c| c.work.is(id) && c.more)?.row;
        let more = &mut self.atom(row).more;
        let at = more
            .iter()
            .rposition(|m| m.0 == id.ix && matches!(m.1, More::Cleanup(_)))?;
        match more.remove(at).1 {
            More::Cleanup(f) => Some(f),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_not_its_default_counts_as_changed() {
        let row = Scope::row(true);
        let (hovered, draft) = row.run(|| {
            let hovered = Signal::new(false);
            Signal::new(7);
            (hovered, Signal::new(Str::from("")))
        });
        let changed = || rt(|r| r.strayed(row.0)).iter().map(|s| s.0).collect::<Vec<_>>();
        assert_eq!(changed(), []);
        hovered.set(true);
        assert_eq!(changed(), [0]);
        draft.set("half a tho".into());
        draft.set("half a thought".into());
        assert_eq!(changed(), [0, 2]);
        // Back to what they were, however they got there.
        hovered.set(false);
        assert_eq!(changed(), [2]);
        let kept = rt(|r| r.strayed(row.0)).remove(0).1;
        assert!(kept.downcast_ref() == Some(&Str::from("half a thought")));
        draft.set("".into());
        assert_eq!(changed(), []);
        // Setting something to what it already is changes nothing.
        draft.set("".into());
        assert_eq!(changed(), []);
        row.dispose();
        assert_eq!(rt(|r| r.cells.iter().filter(|c| c.work.is_live()).count()), 0);
    }
}
