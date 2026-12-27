//! What the graph has to say about a row of an `atomic` list, for it to be taken apart and made again: what it goes by, whether there's
//! more to it than how it looks, and what was in it.
use super::*;
use core::ops::Range;

/// Numbers of elements, from low to high. They're mostly made one after the other, so it's stretches of them.
#[derive(Default)]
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
    fn next(&mut self) -> Option<u32> {
        let id = self.0.last_mut()?.next();
        if self.0.last().is_some_and(Range::is_empty) {
            self.0.pop();
        }
        id
    }
}

/// What was in a row before. It gets that back as it's made again, so that only what's different is drawn anew.
pub(crate) struct Before {
    /// What its elements are called, in the order they're made.
    pub ids: Ids,
    /// Text takes long to set.
    pub texts: Vec<Rc<Shaped>>,
}

impl Runtime {
    /// Everything that a node owns, however deep, and itself, in order.
    fn all_in(&self, id: Id) -> Vec<Id> {
        let (mut all, mut at) = (alloc::vec![id], 0);
        while let Some(&id) = all.get(at) {
            at += 1;
            let mut next = self.nodes.get(id.ix as usize).map_or(Half::MAX, |n| n.newest);
            while let Some(n) = self.nodes.get(next as usize) {
                all.push(Id {
                    ix: next,
                    generation: n.generation,
                });
                next = n.before
            }
        }
        all.sort_unstable();
        all
    }
    /// What was in the row before that `id` is in.
    fn before(&mut self, id: Id) -> Option<&mut Before> {
        // Mostly nothing was.
        if self.before.is_empty() {
            return None;
        }
        let mut at = Some(id);
        while let Some(id) = at {
            if self.before.contains_key(&id) {
                return self.before.get_mut(&id);
            }
            at = self.try_node(id)?.owner()
        }
        None
    }
    /// In an `atomic` row, notes what a signal was before the app first changed it, until it's that again.
    pub(super) fn stray(&mut self, id: Id, was: Shared, is_default: impl Fn(&Shared) -> bool) {
        let making = self.starting > 0;
        let n = self.node(id);
        // Writing to a lens is writing to something else, and while a row is made it's still being given its defaults.
        if !n.atomic || making || !matches!(n.compute, Compute::Held) {
            return;
        }
        let default = &mut n.rare().default;
        match default {
            None => *default = Some(was),
            Some(d) if is_default(d) => *default = None,
            Some(_) => {}
        }
    }
}

impl Scope {
    /// Has what's in a row count as part of an `atomic` one.
    pub(crate) fn is_atomic(self) {
        rt(|r| r.node(self.0).atomic = true)
    }
    /// Says what was in a row before.
    pub(crate) fn was(self, before: Before) {
        rt(|r| r.before.insert(self.0, before));
    }
    /// What the next element in a row was called when it was there before, if it was.
    pub(crate) fn id_again(self) -> Option<u32> {
        rt(|r| r.before(self.0)?.ids.next())
    }
    /// A text that was in it then.
    pub(crate) fn text_again(self, is: impl Fn(&Shaped) -> bool) -> Option<Rc<Shaped>> {
        rt(|r| {
            let texts = &mut r.before(self.0)?.texts;
            let at = texts.iter().position(|t| is(t))?;
            Some(texts.swap_remove(at))
        })
    }
    pub(crate) fn is_in(self, row: Scope) -> bool {
        rt(|r| {
            let mut at = Some(self.0);
            while let Some(id) = at.filter(|id| *id != row.0) {
                at = r.try_node(id).and_then(|n| n.owner())
            }
            at.is_some()
        })
    }
    /// All outside of a row that what's in it goes by, and so do those of `also` that are. `None` if there's more to it than that:
    /// something isn't what it was at first, or does something by itself, or is on its way.
    pub(crate) fn sources(self, now: Signal<f64>, also: &[Id]) -> Option<Vec<Id>> {
        rt(|r| {
            let all = r.all_in(self.0);
            let outside = |s: &&Id| all.binary_search(s).is_err();
            let mut out: Vec<Id> = also.iter().filter(outside).copied().collect();
            for id in &all {
                let n = r.try_node(*id)?;
                let more = n
                    .rare
                    .as_ref()
                    .is_some_and(|r| r.default.is_some() || !r.cleanups.is_empty());
                if more || n.is_effect() {
                    return None;
                }
                out.extend(n.sources.iter().filter(outside))
            }
            out.sort_unstable();
            out.dedup();
            out.shrink_to_fit();
            (!out.contains(&now.id)).then_some(out)
        })
    }
}

/// Works something out, and says what it read.
pub(crate) fn reads_of<T: 'static>(f: impl FnOnce() -> T + 'static) -> (T, Vec<Id>) {
    let scope = Scope::new();
    let (out, f) = (Rc::new(RefCell::new(None)), RefCell::new(Some(f)));
    let to = out.clone();
    let id = scope.run(|| {
        let s = Signal::memo("reads", move |_: Option<&()>| {
            let f = f.take()?;
            *to.borrow_mut() = Some(f());
            Some(())
        });
        s.get();
        s.id
    });
    let read = rt(|r| r.node(id).sources.to_vec());
    scope.dispose();
    let out = out.take().unwrap();
    (out, read)
}
/// Whether any of these goes by what's in `el`, however far back.
pub(crate) fn go_by(all: &[Id], el: &Rc<El>) -> bool {
    let children = el.property_id("children");
    rt(|r| {
        let (mut todo, mut seen) = (all.to_vec(), BTreeSet::new());
        while let Some(id) = todo.pop() {
            if Some(id) == children {
                return true;
            }
            if seen.insert(id)
                && let Some(n) = r.try_node(id)
            {
                todo.extend(n.sources.iter().copied())
            }
        }
        false
    })
}
/// Counts how often any of these changed.
pub(crate) fn changes_of(all: Vec<Id>) -> Signal<u32> {
    Signal::memo("resting", move |was: Option<&u32>| {
        for id in &all {
            if rt(|r| r.try_node(*id).is_some()) {
                read(*id);
            }
        }
        Some(was.map_or(0, |w| w + 1))
    })
}
/// Lets go of what was in rows that weren't made again, and gives back the room that many more values than there are now left behind.
pub(crate) fn trim() {
    rt(|r| {
        r.before.clear();
        let mut first = r.first;
        // One that was used up stays, or its number could come again.
        r.nodes.trim(
            |n| n.is_live() || n.generation == Half::MAX,
            |n| first = first.max(n.generation + 1),
        );
        r.first = first;
        r.free.retain(|ix| r.nodes.get(*ix as usize).is_some());
        // The first ones go first, so that whole blocks can stay empty.
        r.free.sort_unstable_by(|a, b| b.cmp(a));
        r.free.shrink_to_fit()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_not_its_default_counts_as_changed() {
        let (home, now) = (Scope::new(), Signal::new(0.0));
        let row = home.run(Scope::row);
        row.is_atomic();
        let outside = home.run(|| Signal::new(3));
        let (hovered, draft, twice) = row.run(|| {
            let twice = Signal::memo("twice", move |_| Some(outside.get() * 2));
            (Signal::new(false), Signal::new(Str::from("")), twice)
        });
        assert_eq!(twice.get(), 6);
        let plain = || row.sources(now, &[]) == Some(alloc::vec![outside.id]);
        assert!(plain());
        hovered.set(true);
        assert!(!plain());
        draft.set("half a tho".into());
        draft.set("half a thought".into());
        // Back to what they were, however they got there.
        hovered.set(false);
        assert!(!plain());
        draft.set("".into());
        assert!(plain());
        // Setting something to what it already is changes nothing.
        draft.set("".into());
        assert!(plain());
        home.dispose()
    }
    #[test]
    fn numbers_come_again_in_order() {
        let mut ids = Ids::of(alloc::vec![9, 4, 5, 6, 12]);
        assert_eq!(ids.0.len(), 3);
        let all: Vec<_> = core::iter::from_fn(|| ids.next()).collect();
        assert_eq!(all, [4, 5, 6, 9, 12])
    }
}
