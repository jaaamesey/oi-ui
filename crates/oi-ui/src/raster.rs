//! Turns outlines into coverage masks. Fills add up signed areas, so overlapping contours stay solid;
//! strokes measure the distance to the line, which rounds every cap and join.
use alloc::vec::Vec;

/// A mask, and where its corner sits relative to the shape's origin.
pub struct Mask {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

type Point = (f32, f32);
/// Outlines, flattened to line segments as they're drawn. `y` counts down.
#[derive(Default)]
pub struct Path {
    lines: Vec<(Point, Point)>,
    start: Point,
    at: Point,
}

/// How many pixels a shape can take, which is more than any screen has. It would take seconds, and memory to match.
const LARGEST: usize = 4096 * 4096;

/// How far across and down the grid goes that icons are drawn on, and that their strokes are measured in.
const GRID: f32 = 24.0;

impl Path {
    /// An icon so many real pixels large. A `stroke` of 0 fills it.
    pub fn icon(path: &str, size: f32, stroke: f32) -> Option<Mask> {
        let k = size / GRID;
        let p = Path::svg(path, k);
        if stroke > 0.0 { p.stroke(stroke * k) } else { p.fill() }
    }
    pub fn move_to(&mut self, p: Point) {
        (self.start, self.at) = (p, p)
    }
    pub fn line_to(&mut self, p: Point) {
        self.lines.push((self.at, p));
        self.at = p
    }
    pub fn lines(&self) -> &[(Point, Point)] {
        &self.lines
    }
    pub fn close(&mut self) {
        if self.at != self.start {
            self.line_to(self.start)
        }
    }
    pub fn quad_to(&mut self, c: Point, p: Point) {
        let a = self.at;
        self.curve(2.0 * bend(a, c, p), |t| {
            let u = 1.0 - t;
            (
                u * u * a.0 + 2.0 * u * t * c.0 + t * t * p.0,
                u * u * a.1 + 2.0 * u * t * c.1 + t * t * p.1,
            )
        })
    }
    pub fn cubic_to(&mut self, b: Point, c: Point, p: Point) {
        let a = self.at;
        self.curve(6.0 * bend(a, b, c).max(bend(b, c, p)), |t| {
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            (
                k[0] * a.0 + k[1] * b.0 + k[2] * c.0 + k[3] * p.0,
                k[0] * a.1 + k[1] * b.1 + k[2] * c.1 + k[3] * p.1,
            )
        })
    }
    /// Enough pieces that none strays a twentieth of a pixel from the curve: its error is an eighth of the second derivative over the pieces squared.
    fn curve(&mut self, second: f32, at: impl Fn(f32) -> Point) {
        let n = libm::ceilf(libm::sqrtf(second / 8.0 / 0.05)).clamp(1.0, 64.0) as u32;
        for i in 1..=n {
            self.line_to(at(i as f32 / n as f32))
        }
    }
    /// An SVG arc.
    fn arc_to(&mut self, r: Point, turn: f32, large: bool, sweep: bool, to: Point) {
        let a = self.at;
        let (sin, cos) = libm::sincosf(turn.to_radians());
        let (dx, dy) = ((a.0 - to.0) / 2.0, (a.1 - to.1) / 2.0);
        let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
        let (mut rx, mut ry) = (r.0.abs(), r.1.abs());
        if rx == 0.0 || ry == 0.0 || (dx, dy) == (0.0, 0.0) {
            return self.line_to(to);
        }
        let size = (x / rx) * (x / rx) + (y / ry) * (y / ry);
        if size > 1.0 {
            let s = libm::sqrtf(size);
            rx *= s;
            ry *= s
        }
        let side = if large == sweep { -1.0 } else { 1.0 };
        let k =
            side * libm::sqrtf(((rx * ry) * (rx * ry) / ((rx * y) * (rx * y) + (ry * x) * (ry * x)) - 1.0).max(0.0));
        let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
        let (from, end) = (
            libm::atan2f((y - cy) / ry, (x - cx) / rx),
            libm::atan2f((-y - cy) / ry, (-x - cx) / rx),
        );
        const TURN: f32 = core::f32::consts::TAU;
        let mut by = end - from;
        if sweep && by < 0.0 {
            by += TURN
        } else if !sweep && by > 0.0 {
            by -= TURN
        }
        let middle = (
            cos * cx - sin * cy + (a.0 + to.0) / 2.0,
            sin * cx + cos * cy + (a.1 + to.1) / 2.0,
        );
        self.curve(rx.max(ry) * by * by, |t| {
            if t == 1.0 {
                return to;
            }
            let (s, c) = libm::sincosf(from + by * t);
            (
                middle.0 + cos * rx * c - sin * ry * s,
                middle.1 + sin * rx * c + cos * ry * s,
            )
        })
    }

    /// An SVG path string, scaled. What it doesn't understand ends it.
    pub fn svg(d: &str, scale: f32) -> Path {
        let mut p = Path::default();
        let mut s = Reader { rest: d };
        let (mut cmd, mut last, mut control) = (b' ', b' ', (0.0, 0.0));
        while let Some(c) = s.command(cmd) {
            cmd = c;
            let from = p.at;
            let base = if c.is_ascii_lowercase() { from } else { (0.0, 0.0) };
            // `None` when a number is missing.
            let mut step = || -> Option<()> {
                macro_rules! num {
                    () => {
                        s.number()? * scale
                    };
                }
                macro_rules! point {
                    () => {
                        (base.0 + num!(), base.1 + num!())
                    };
                }
                let mirror = |kinds: &[u8]| {
                    if kinds.contains(&last.to_ascii_uppercase()) {
                        (2.0 * from.0 - control.0, 2.0 * from.1 - control.1)
                    } else {
                        from
                    }
                };
                match c.to_ascii_uppercase() {
                    b'M' => {
                        let to = point!();
                        p.move_to(to);
                        cmd = if c == b'm' { b'l' } else { b'L' }
                    }
                    b'L' => {
                        let to = point!();
                        p.line_to(to)
                    }
                    b'H' => {
                        let x = base.0 + num!();
                        p.line_to((x, from.1))
                    }
                    b'V' => {
                        let y = base.1 + num!();
                        p.line_to((from.0, y))
                    }
                    b'C' => {
                        let (a, b, to) = (point!(), point!(), point!());
                        control = b;
                        p.cubic_to(a, b, to)
                    }
                    b'S' => {
                        let (a, b, to) = (mirror(b"CS"), point!(), point!());
                        control = b;
                        p.cubic_to(a, b, to)
                    }
                    b'Q' => {
                        let (a, to) = (point!(), point!());
                        control = a;
                        p.quad_to(a, to)
                    }
                    b'T' => {
                        let (a, to) = (mirror(b"QT"), point!());
                        control = a;
                        p.quad_to(a, to)
                    }
                    b'A' => {
                        let (r, turn, large, sweep) = ((num!(), num!()), s.number()?, s.flag()?, s.flag()?);
                        let to = point!();
                        p.arc_to(r, turn, large, sweep, to)
                    }
                    b'Z' => {
                        p.close();
                        cmd = b' '
                    }
                    _ => return None,
                }
                Some(())
            };
            if step().is_none() {
                break;
            }
            last = c;
        }
        p
    }

    fn bounds(&self, grow: f32) -> Option<(i32, i32, usize, usize)> {
        let ends = || self.lines.iter().flat_map(|l| [l.0, l.1]);
        let edge = |of: fn(Point) -> f32, pick: fn(f32, f32) -> f32| ends().map(of).reduce(pick);
        let (l, t) = (
            libm::floorf(edge(|p| p.0, f32::min)? - grow) as i32,
            libm::floorf(edge(|p| p.1, f32::min)? - grow) as i32,
        );
        let (r, b) = (
            libm::ceilf(edge(|p| p.0, f32::max)? + grow) as i32,
            libm::ceilf(edge(|p| p.1, f32::max)? + grow) as i32,
        );
        (r > l && b > t).then_some((l, t, (r - l) as usize, (b - t) as usize))
    }

    /// None if there's nothing to it, or it's too large to be drawn.
    pub fn fill(&self) -> Option<Mask> {
        let (left, top, w, h) = self.bounds(0.0)?;
        if w.saturating_mul(h) > LARGEST {
            return None;
        }
        // Each cell holds how much coverage changes there, so a running sum along the row gives it.
        let mut cells = alloc::vec![0.0f32; (w + 2) * h];
        for &(a, b) in &self.lines {
            if a.1 == b.1 {
                continue;
            }
            let (dir, a, b) = if a.1 < b.1 { (1.0, a, b) } else { (-1.0, b, a) };
            let (ax, ay, bx, by) = (a.0 - left as f32, a.1 - top as f32, b.0 - left as f32, b.1 - top as f32);
            let slope = (bx - ax) / (by - ay);
            let mut x = ax;
            for row in ay as usize..(libm::ceilf(by) as usize).min(h) {
                let dy = by.min(row as f32 + 1.0) - ay.max(row as f32);
                let next = x + slope * dy;
                let d = dy * dir;
                let (x0, x1) = if x < next { (x, next) } else { (next, x) };
                x = next;
                let (x0, x1) = (x0.max(0.0), x1.max(0.0));
                let (first, end) = (libm::floorf(x0), libm::ceilf(x1));
                let i = row * (w + 2) + (first as usize).min(w);
                if end <= first + 1.0 {
                    let mid = (x0 + x1) / 2.0 - first;
                    cells[i] += d * (1.0 - mid);
                    cells[i + 1] += d * mid;
                } else {
                    // The line crosses several cells in this row, spending `per` of its height in each full one.
                    let (per, lead) = (1.0 / (x1 - x0), first + 1.0 - x0);
                    let (one, tail) = (0.5 * per * lead * lead, x1 - end + 1.0);
                    let rest = 0.5 * per * tail * tail;
                    let n = (end - first) as usize;
                    cells[i] += d * one;
                    if n == 2 {
                        cells[i + 1] += d * (1.0 - one - rest)
                    } else {
                        let two = per * (1.5 - (x0 - first));
                        cells[i + 1] += d * (two - one);
                        for k in 2..n - 1 {
                            cells[i + k] += d * per
                        }
                        cells[i + n - 1] += d * (1.0 - (two + (n - 3) as f32 * per) - rest);
                    }
                    cells[i + n] += d * rest;
                }
            }
        }
        let data = cells
            .chunks(w + 2)
            .flat_map(|row| {
                let mut sum = 0.0;
                row[..w].iter().map(move |c| {
                    sum += c;
                    (f32::abs(sum).min(1.0) * 255.0 + 0.5) as u8
                })
            })
            .collect();
        Some(Mask {
            left,
            top,
            w: w as u32,
            h: h as u32,
            data,
        })
    }

    pub fn stroke(&self, width: f32) -> Option<Mask> {
        let half = width / 2.0;
        let (left, top, w, h) = self.bounds(half + 0.5)?;
        let away = |x: f32, y: f32| {
            self.lines
                .iter()
                .map(|&(a, b)| {
                    let (dx, dy, px, py) = (b.0 - a.0, b.1 - a.1, x - a.0, y - a.1);
                    let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
                    let (ex, ey) = (px - t * dx, py - t * dy);
                    ex * ex + ey * ey
                })
                .fold(f32::INFINITY, f32::min)
        };
        let data = (0..w * h)
            .map(|i| {
                let d = libm::sqrtf(away(
                    (left + (i % w) as i32) as f32 + 0.5,
                    (top + (i / w) as i32) as f32 + 0.5,
                ));
                ((half - d + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
            })
            .collect();
        Some(Mask {
            left,
            top,
            w: w as u32,
            h: h as u32,
            data,
        })
    }
}

impl Mask {
    /// How far inside each pixel is and which way is out, in four bytes: 16 bits in 64ths of a pixel, then x and y.
    /// Also how far in it gets. From the coverage, as the outlines of a letter may overlap.
    pub fn field(&self) -> (Mask, f32) {
        const PAD: usize = 2;
        let (w, h) = (self.w as usize + 2 * PAD, self.h as usize + 2 * PAD);
        let (mut out_, mut in_) = (alloc::vec![FAR; w * h], alloc::vec![0.0f32; w * h]);
        for (i, c) in self.data.iter().enumerate() {
            let at = (i / self.w as usize + PAD) * w + i % self.w as usize + PAD;
            // An edge pixel is as far from the edge as it's covered.
            let d = 0.5 - *c as f32 / 255.0;
            (out_[at], in_[at]) = match c {
                0 => (FAR, 0.0),
                255 => (0.0, FAR),
                _ => (d.max(0.0) * d.max(0.0), d.min(0.0) * d.min(0.0)),
            };
        }
        for g in [&mut out_, &mut in_] {
            spread(g, w, h)
        }
        let far: Vec<f32> = out_
            .iter()
            .zip(&in_)
            .map(|(o, i)| libm::sqrtf(*i) - libm::sqrtf(*o))
            .collect();
        let deep = far.iter().fold(0.0, |a: f32, b| a.max(*b));
        // Smoothed, so that where the two sides of a stroke meet it's round rather than a crease.
        let (mut soft, by) = (far.clone(), libm::roundf(deep * 0.3).max(1.0) as isize);
        for (lines, step, n) in [(h, 1, w), (w, w, h)] {
            for _ in 0..2 {
                let was = soft.clone();
                for line in 0..lines {
                    let first = if step == 1 { line * w } else { line };
                    let at = |i: isize| was[first + i.clamp(0, n as isize - 1) as usize * step];
                    let mut sum: f32 = (-by..=by).map(at).sum();
                    for i in 0..n as isize {
                        soft[first + i as usize * step] = sum / (2 * by + 1) as f32;
                        sum += at(i + by + 1) - at(i - by)
                    }
                }
            }
        }
        let mut data = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let of = |x: usize, y: usize| soft[y.min(h - 1) * w + x.min(w - 1)];
                let (dx, dy) = (
                    (of(x.saturating_sub(1), y) - of(x + 1, y)) / 2.0,
                    (of(x, y.saturating_sub(1)) - of(x, y + 1)) / 2.0,
                );
                data.extend(
                    ((far[y * w + x] * 64.0).clamp(-32000.0, 32000.0) as i16)
                        .wrapping_add(i16::MIN)
                        .to_be_bytes(),
                );
                data.extend([dx, dy].map(|v| ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0 + 0.5) as u8));
            }
        }
        (
            Mask {
                left: self.left - PAD as i32,
                top: self.top - PAD as i32,
                w: w as u32 * 4,
                h: h as u32,
                data,
            },
            deep,
        )
    }
}
/// Further than anything is.
const FAR: f32 = 1e10;
/// Squared distances to the nearest zero, or to what's near one and says how far, squared too and less than half a pixel.
/// Columns, then rows.
fn spread(g: &mut [f32], w: usize, h: usize) {
    // Up and down, whatever comes first wins, as anything else is a whole pixel further. All columns at once.
    let mut last = alloc::vec![(FAR, 1.0f32); w];
    for up in [false, true] {
        last.fill((FAR, 1.0));
        for y in 0..h {
            let row = if up { h - 1 - y } else { y };
            for (v, (far, more)) in g[row * w..][..w].iter_mut().zip(&mut last) {
                let on = *far + *more;
                if *v <= on {
                    (*far, *more) = (*v, 1.0)
                } else {
                    (*far, *more) = (on, *more + 2.0);
                    *v = on
                }
            }
        }
    }
    // Along a row it's the lowest of the parabolas standing on each. Felzenszwalb and Huttenlocher.
    let mut on: Vec<(f32, f32, f32)> = Vec::with_capacity(w);
    for row in g.chunks_exact_mut(w) {
        on.clear();
        for q in 0..w {
            let f = row[q];
            // Between two zeros, another has nothing that's closer to it.
            if f >= FAR || f == 0.0 && q > 0 && q + 1 < w && row[q - 1] == 0.0 && row[q + 1] == 0.0 {
                continue;
            }
            let at = q as f32;
            let mut from = f32::NEG_INFINITY;
            while let Some(&(p, low, start)) = on.last() {
                from = ((f - low) / (at - p) + at + p) / 2.0;
                if from > start {
                    break;
                }
                on.pop();
                from = f32::NEG_INFINITY
            }
            on.push((at, f, from))
        }
        let mut k = 0;
        for (x, v) in row.iter_mut().enumerate().filter(|_| !on.is_empty()) {
            if *v == 0.0 {
                continue;
            }
            let x = x as f32;
            while on.get(k + 1).is_some_and(|n| n.2 < x) {
                k += 1
            }
            let (p, low, _) = on[k];
            *v = (x - p) * (x - p) + low
        }
    }
}

/// How far a curve's middle point pulls it from straight.
fn bend(a: Point, b: Point, c: Point) -> f32 {
    let (x, y) = (a.0 - 2.0 * b.0 + c.0, a.1 - 2.0 * b.1 + c.1);
    libm::sqrtf(x * x + y * y)
}

struct Reader<'a> {
    rest: &'a str,
}
impl Reader<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',')
    }
    /// The next command letter, or the last one again if a number follows.
    fn command(&mut self, last: u8) -> Option<u8> {
        self.skip();
        let c = *self.rest.as_bytes().first()?;
        if c.is_ascii_alphabetic() {
            self.rest = &self.rest[1..];
            return Some(c);
        }
        (last != b' ').then_some(last)
    }
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let (mut dot, mut exp, mut end) = (false, false, 0);
        for (i, c) in self.rest.bytes().enumerate() {
            let after_e = i > 0 && matches!(self.rest.as_bytes()[i - 1], b'e' | b'E');
            match c {
                b'0'..=b'9' => {}
                b'+' | b'-' if i == 0 || after_e => {}
                b'.' if !dot && !exp => dot = true,
                b'e' | b'E' if !exp && i > 0 => exp = true,
                _ => break,
            }
            end = i + 1;
        }
        let v = self.rest[..end].parse().ok()?;
        self.rest = &self.rest[end..];
        Some(v)
    }
    /// Arc flags may be written with nothing between them.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let v = match self.rest.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.rest = &self.rest[1..];
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every distance is the least there is to anything, whichever way that lies.
    #[test]
    fn what_is_nearest_is_found() {
        let (w, h, mut seed) = (31, 23, 7u32);
        for sparse in 1..60 {
            let mut any = || {
                (seed, _) = seed.overflowing_mul(48271);
                seed >> 8
            };
            let from: Vec<f32> = (0..w * h)
                .map(|_| match any() % (sparse * 2) {
                    0 => 0.0,
                    1 => (any() % 100) as f32 / 400.0,
                    _ => FAR,
                })
                .collect();
            let mut found = from.clone();
            spread(&mut found, w, h);
            for (i, found) in found.iter().enumerate() {
                let away = |j: usize| {
                    let (x, y) = ((i % w).abs_diff(j % w), (i / w).abs_diff(j / w));
                    (x * x + y * y) as f32 + from[j]
                };
                let least = (0..w * h).filter(|j| from[*j] < FAR).map(away).fold(FAR, f32::min);
                assert!(
                    (found - least).abs() < 0.001,
                    "{found} rather than {least} at {i}, 1 in {sparse}"
                )
            }
        }
    }
}
