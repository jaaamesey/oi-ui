//! Sums in markup are written as anywhere else, whatever kind of number is in them.
use oi_ui::prelude::*;

#[test]
fn numbers_mix() {
    let (t, f, d, i, n, u) = (Num(0.25), 2.0f32, 1.0f64, 3i32, 4usize, 5u32);
    assert!(1 - t == 0.75 && 1.0 - t == 0.75 && t - 1 == -0.75 && t - 1.0 == -0.75 && -t == -0.25);
    assert!(
        t + f == 2.25
            && t + d == 1.25
            && t * i == 0.75
            && t * n == 1
            && t * u == 1.25
            && t % 0.2 < 0.06
            && i - t > 2
            && d - t < f
            && t < n
    );
    // The kind of number needn't be said for what's done with the sum.
    assert!(
        (1 - t).max(0) == 0.75 && (1.0 - t).clamp(0, 0.5) == 0.5 && (t - 1).max(0) == 0 && (t * 2.0 + 1).min(1) == 1
    );
    let mut m = t;
    m += 1;
    m *= f;
    m -= 0.5;
    m /= n;
    m %= t;
    assert!(m == 0);
    assert!([t, t].into_iter().sum::<Num>() == 0.5);
}
