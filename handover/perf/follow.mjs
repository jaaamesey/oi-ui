// From pictures of a list, works out where it was in each, and so how it moved.
const TICK = 1000 / 60;
/** `frames` have a hash for each row of pixels, and "-" for one that's all one colour. What counts is from `from` to `to`. */
export function follow(frames, from, to) {
  const where = new Map(), h = frames[0].rows.length, track = [];
  let at = 0, by = 0;
  for (const f of frames) {
    // Every row that's been seen before says where the list would be. Most votes win.
    const votes = new Map();
    f.rows.forEach((r, y) => { const k = where.get(r); if (r !== "-" && k !== undefined && k !== null) votes.set(k - y, (votes.get(k - y) ?? 0) + 1) });
    const [best, n] = [...votes].sort((a, b) => b[1] - a[1])[0] ?? [at, 0], known = !track.length || n >= 5, was = at;
    // With nothing in common with what there was, it's taken to have gone as far as the last time.
    at = !track.length ? 0 : known ? best : at + by;
    if (known && track.length) by = at - was;
    { f.rows.forEach((r, y) => { if (r !== "-") { const k = where.get(r); if (k === undefined) where.set(r, at + y); else if (k !== at + y) where.set(r, null) } }) }
    // Nothing in a full list is without anything for as much as 90 rows of pixels.
    let blank = 0, run = 0;
    for (const r of [...f.rows, "x"]) if (r === "-") run++; else { if (run > 90) blank += run; run = 0 }
    track.push({ t: f.t, at: known ? at : null, blank: blank / h });
  }
  const seen = track.filter((f) => f.t > from && f.t < to);
  const before = track.filter((f) => f.t <= from).at(-1) ?? track[0];
  const all = [before, ...seen];
  // While it goes at 2 pixels a frame or more there has to be a new picture for each. Any that isn't there is missed.
  let missed = 0, frames_ = 0, longest = 0, moved = 0, blankFor = 0; const steps = [];
  for (let i = 1; i < all.length; i++) {
    const a = all[i - 1], b = all[i], gap = b.t - a.t, by = a.at === null || b.at === null ? Infinity : Math.abs(b.at - a.at);
    if (i > 1 && by / (gap / TICK) < 2) continue;
    if (i > 1) { frames_++; missed += Math.max(0, Math.round(gap / TICK) - 1); longest = Math.max(longest, gap); steps.push(by / Math.max(1, Math.round(gap / TICK))) }
    moved = b.t - from;
  }
  // How long something was blank, each moment counted by how much of the list was.
  for (let i = 0; i < all.length; i++) blankFor += all[i].blank * (Math.min(to, all[i + 1]?.t ?? to) - Math.max(from, all[i].t));
  const jumps = steps.slice(1).map((s, i) => Math.abs(s - steps[i])).filter(Number.isFinite).sort((a, b) => a - b);
  const known = all.filter((f) => f.at !== null);
  return { frames: frames_, missed, longest, moved, blankFor, blankMost: Math.max(...all.map((f) => f.blank)), uneven: jumps[Math.floor(jumps.length * 0.9)] ?? 0, distance: known.length ? known.at(-1).at - known[0].at : 0, lost: all.length - known.length };
}
