//! Scalar kernels. Accumulate in slice order so a fresh room is bit reproducible.

pub fn dot_f64(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub fn norm_f64(a: &[f64]) -> f64 {
    dot_f64(a, a).sqrt()
}

pub fn axpy_f64(dst: &mut [f64], src: &[f64], weight: f64) {
    for (to, from) in dst.iter_mut().zip(src) {
        *to += weight * from;
    }
}

#[inline]
pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

pub fn normalize(v: &mut [f64]) -> bool {
    let norm = norm_f64(v);
    if norm <= 1e-9 {
        return false;
    }
    let inv = norm.recip();
    for x in v {
        *x *= inv;
    }
    true
}

/// Keep the selected order at arm precision. Only lift a tie or inversion,
/// by one representable step above the following score.
pub fn ordered_scores(mut hits: Vec<(usize, f32)>) -> Vec<(usize, f32)> {
    hits.retain(|&(_, score)| score.is_finite() && score > 0.0);
    let mut next = 0.0_f32;
    for (_, score) in hits.iter_mut().rev() {
        *score = score.max(next.next_up());
        next = *score;
    }
    hits
}
