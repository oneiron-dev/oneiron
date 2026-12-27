// SPDX-License-Identifier: Apache-2.0
//! The mix of rule page 4.5, exact and in FP64, in the order of operations of the reference
//! `mix_logits_text_rule_numpy` and of the weights in `query_cursor_next_token_from_text`:
//!
//! - `p_model` is the softmax of the f32 logits in f64 with the maximum subtracted first; its sum is NumPy's
//!   pairwise sum of a contiguous float64 array ([`pairwise_sum`]); `exp` and `ln` are the platform's libm.
//! - `w(rank) = recency_gamma ^ rank` is libm `pow` (CPython's `float ** int`); weights add up per token in rank
//!   order; their total is CPython's `sum()` (3.12 and later: Neumaier's compensation, [`python_sum`]).
//! - `p_mix = (1 - lam) * p_model`, then `+ lam * p_csm(v)` for the tokens of the index;
//!   `logits_out = ln(max(p_mix, 1e-30))` cast to f32 (round to nearest).
//!
//! NumPy on a host with AVX-512 runs its own float64 `exp` and `log`, which differ from libm in the last bit
//! for some inputs; bits equal to the reference's hold where NumPy runs libm (its baseline dispatch).
use super::wiped::WipedBuf;
use super::params::{Params, Policy};

/// The floor of `p_mix` in 4.5 step 5.
pub const P_FLOOR: f64 = 1e-30;

/// `ln(P_FLOOR)` cast to f32: the output of every token whose mixed probability is at or below the floor
/// (computed by the same libm `ln` the mix uses, see the unit test).
pub const LN_P_FLOOR: f32 = -69.07755;

/// ln(1e-30) in f64 (unit test: libm's value).
const LN_P_FLOOR_F64: f64 = -69.07755278982137;

/// The distance from an f32 rounding point below which the mix computes ln(q) with libm (see
/// [`mix_logits_threaded`]): over 30 times the bound on the error of the shortcut.
const LN_MARGIN: f64 = 1e-12;

/// p_csm (4.5 step 1) over the mapped hits in rank order. M1: the rank is the position among the hits that
/// map to a token (`enumerate(mapped)`). `out` holds `(token, p)` in the order of first appearance; each
/// token's weights are added in rank order, `0.0 + w0 + w1 + ...`. Above 64 hits the tokens are grouped by a
/// sort in a wiped buffer (the ids spell stored text), with the same additions in the same order. `out` grows
/// by `Vec`'s own rule; the engine hands it wiped storage with room for every hit.
pub fn csm_distribution(mapped: &[u32], policy: Policy, recency_gamma: f64, out: &mut Vec<(u32, f64)>) {
    out.clear();
    let weight = |rank: usize| match policy {
        Policy::NewestWins => python_pow(recency_gamma, rank),
        Policy::Uniform => 1.0,
    };
    if mapped.len() <= 64 {
        for (rank, &v) in mapped.iter().enumerate() {
            let w = weight(rank);
            match out.iter().position(|e| e.0 == v) {
                Some(at) => out[at].1 += w,
                None => out.push((v, 0.0 + w)),
            }
        }
    } else {
        let mut by_token = WipedBuf::<(u32, usize)>::default();
        by_token.reserve_total(mapped.len());
        for (rank, &v) in mapped.iter().enumerate() {
            by_token.push((v, rank));
        }
        by_token.sort_unstable();
        // (first rank, token, summed weight) per token, then in the order of first appearance.
        let mut groups = WipedBuf::<(usize, u32, f64)>::default();
        let mut i = 0;
        while i < by_token.len() {
            let (v, first) = by_token[i];
            let mut sum = 0.0 + weight(first);
            i += 1;
            while i < by_token.len() && by_token[i].0 == v {
                sum += weight(by_token[i].1);
                i += 1;
            }
            groups.push((first, v, sum));
        }
        groups.sort_unstable_by_key(|g| g.0);
        out.extend(groups.iter().map(|&(_, v, sum)| (v, sum)));
    }
    let total = python_sum(out.iter().map(|e| e.1));
    for e in out.iter_mut() {
        e.1 /= total;
    }
}

/// CPython's `float ** int`: `float_pow` hands both to libm `pow` (an exponent of 0 gives 1.0 first).
fn python_pow(base: f64, rank: usize) -> f64 {
    if rank == 0 {
        return 1.0;
    }
    base.powf(std::hint::black_box(rank as f64))
}

/// CPython's built-in `sum()` of floats from the int start 0 (3.12 and later): the first term exactly, then
/// Neumaier's compensated sum, the compensation added at the end when it is finite and not zero.
pub fn python_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut it = values.into_iter();
    let Some(first) = it.next() else { return 0.0 };
    let mut sum = 0.0 + first;
    let mut c = 0.0f64;
    for x in it {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            c += (sum - t) + x;
        } else {
            c += (x - t) + sum;
        }
        sum = t;
    }
    if c != 0.0 && c.is_finite() {
        sum += c;
    }
    sum
}

/// NumPy's `pairwise_sum` of a contiguous float64 array (`np.sum`): blocks of up to 128 with eight
/// accumulators, split at half rounded down to a multiple of 8 above that.
pub fn pairwise_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut r = -0.0;
        for &x in a {
            r += x;
        }
        r
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let end = n - n % 8;
        let mut i = 8;
        while i < end {
            for j in 0..8 {
                r[j] += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        for &x in &a[end..] {
            res += x;
        }
        res
    } else {
        let mut half = n / 2;
        half -= half % 8;
        pairwise_sum(&a[..half]) + pairwise_sum(&a[half..])
    }
}

/// Python's `min(a, b)`: `b` only if it is smaller.
fn py_min(a: f64, b: f64) -> f64 { if b < a { b } else { a } }

/// Python's `max(a, b)`: `b` only if it is larger.
fn py_max(a: f64, b: f64) -> f64 { if b > a { b } else { a } }

/// The quantities of one mix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MixResult {
    pub lam: f64,
    pub c_len: f64,
    pub u: f64,
    pub p_model_max: f64,
}

/// Mix p_csm into the logits in place (4.5). `csm` is the output of [`csm_distribution`]; `l_max` is at least
/// `min_len_bytes`; `scratch` is reused from step to step. A token of `csm` outside the logits gets no mass
/// (the reference skips it as well). A `-inf` logit is a token of probability 0: it comes out at `ln(1e-30)`,
/// or at `ln(lam * p_csm)` if the index maps to it, as the formula gives. NaN or `+inf` in the logits, or no
/// finite logit, is an error: the formula has no value then.
pub fn mix_logits(
    logits: &mut [f32], csm: &[(u32, f64)], l_max: u32, params: &Params, scratch: &mut Vec<f64>,
) -> crate::Result<MixResult> {
    mix_logits_threaded(logits, csm, l_max, params, scratch, 1)
}

/// [`mix_logits`] with the two passes over the vocabulary (the `exp` of every logit, and the `ln` of every
/// mixed probability) cut into `threads` contiguous parts, and the pairwise sum's top splits taken in parallel.
/// Every element is computed by the same operations and the sum keeps NumPy's tree, so the result is the same
/// bit for bit for every `threads`.
pub fn mix_logits_threaded(
    logits: &mut [f32], csm: &[(u32, f64)], l_max: u32, params: &Params, scratch: &mut Vec<f64>, threads: usize,
) -> crate::Result<MixResult> {
    if l_max < params.min_len_bytes {
        return Err(format!("exact_memory: L_max {l_max} is below min_len_bytes {}", params.min_len_bytes));
    }
    let mut max = f32::NEG_INFINITY;
    let mut broken = false;
    for &x in logits.iter() {
        broken |= x.is_nan() | (x == f32::INFINITY);
        max = if x > max { x } else { max };
    }
    if broken {
        return Err("exact_memory: the logits hold NaN or +inf".into());
    }
    if max == f32::NEG_INFINITY {
        return Err("exact_memory: no logit is finite".into());
    }
    let m = f64::from(max);
    // The exp pass below writes every element, so a scratch of the right length needs no zero-fill
    // (that fill is one 2 MiB memset per mixed token at the real vocabulary size).
    if scratch.len() != logits.len() {
        scratch.clear();
        scratch.resize(logits.len(), 0.0);
    }
    // p_model = e / sum. max over i of fl(e_i / sum) is fl(max e_i / sum): division by a positive number keeps
    // the order.
    let e_max = in_parts(threads, logits, scratch, |xs: &mut [f32], es: &mut [f64]| {
        let mut e_max = 0.0f64;
        for (e, &x) in es.iter_mut().zip(xs.iter()) {
            *e = (f64::from(x) - m).exp();
            e_max = if *e > e_max { *e } else { e_max };
        }
        e_max
    }).into_iter().fold(0.0f64, |a, e| if e > a { e } else { a });
    let sum = pairwise_sum_threaded(scratch, threads);
    let p_model_max = e_max / sum;
    let c_len = py_min(1.0, f64::from(l_max - params.min_len_bytes + 1) / params.len_ramp_bytes);
    let u = if params.entropy_gate { py_max(0.0, py_min(1.0, 1.0 - p_model_max)) } else { 1.0 };
    let lam = py_min(params.lam_max, params.lam_max * c_len * (params.base + params.uncert_scale * u));
    let keep = 1.0 - lam;
    // ln(q_i) for q_i = fl(keep * fl(e_i / sum)) and e_i = libm exp(z_i), z_i = fl(x_i - max), is
    // z_i + ln(keep) - ln(sum) up to exp's and the two roundings' relative errors (below 5e-16 in absolute
    // terms); `shift` computes ln(keep) - ln(sum) once with libm ln. So y_i = fl(z_i + shift) is within
    // 3e-14 of libm's ln(q_i) wherever |y_i| <= 70 (the floor is ln(1e-30) = -69.08): libm ln and exp are
    // within one ulp, |ln keep| <= ln(100), |ln sum| <= ln(2^32), and each rounding adds half an ulp. Where
    // every f64 within LN_MARGIN (over 30 times that bound) of y_i rounds to the same f32, that f32 is libm
    // ln(q_i) cast to f32, bit for bit; elsewhere (about one element in 10^6) ln(q_i) is computed.
    let shift = keep.ln() - sum.ln();
    in_parts(threads, logits, scratch, |xs: &mut [f32], es: &mut [f64]| {
        for (x, &e) in xs.iter_mut().zip(es.iter()) {
            let y = (f64::from(*x) - m) + shift;
            if y > LN_P_FLOOR_F64 + LN_MARGIN {
                let f = y as f32;
                if (y - LN_MARGIN) as f32 == f && (y + LN_MARGIN) as f32 == f {
                    *x = f;
                    continue;
                }
            } else if y < LN_P_FLOOR_F64 - LN_MARGIN {
                *x = LN_P_FLOOR;
                continue;
            }
            let q = keep * (e / sum);
            *x = if q > P_FLOOR { q.ln() as f32 } else { LN_P_FLOOR };
        }
    });
    for &(v, p) in csm {
        if let Some(&e) = scratch.get(v as usize) {
            let q = keep * (e / sum) + lam * p;
            logits[v as usize] = if q > P_FLOOR { q.ln() as f32 } else { LN_P_FLOOR };
        }
    }
    Ok(MixResult { lam, c_len, u, p_model_max })
}

/// Run `work` on `threads` contiguous parts of the two arrays (the last on this thread) and give each part's
/// result in order.
fn in_parts<R: Send>(
    threads: usize, xs: &mut [f32], es: &mut [f64], work: impl Fn(&mut [f32], &mut [f64]) -> R + Sync,
) -> Vec<R> {
    let threads = threads.clamp(1, 64).min(xs.len().max(1));
    if threads == 1 {
        return vec![work(xs, es)];
    }
    let part = xs.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let work = &work;
        let mut handles = Vec::new();
        let mut rest_x = xs;
        let mut rest_e = es;
        while rest_x.len() > part {
            let (x, rx) = rest_x.split_at_mut(part);
            let (e, re) = rest_e.split_at_mut(part);
            handles.push(scope.spawn(move || work(x, e)));
            rest_x = rx;
            rest_e = re;
        }
        let last = work(rest_x, rest_e);
        let mut out: Vec<R> = handles.into_iter().map(|h| h.join().expect("a mix thread panicked")).collect();
        out.push(last);
        out
    })
}

/// [`pairwise_sum`] with the tree's top splits summed on separate threads: the same tree, the same bits.
fn pairwise_sum_threaded(a: &[f64], threads: usize) -> f64 {
    if threads <= 1 || a.len() <= 4096 {
        return pairwise_sum(a);
    }
    let mut half = a.len() / 2;
    half -= half % 8;
    let (left, right) = a.split_at(half);
    let (l, r) = std::thread::scope(|scope| {
        let l = scope.spawn(|| pairwise_sum_threaded(left, threads / 2));
        let r = pairwise_sum_threaded(right, threads - threads / 2);
        (l.join().expect("a sum thread panicked"), r)
    });
    l + r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grouping by sort above 64 hits gives the bits of the first-appearance scan of the reference.
    #[test]
    fn csm_distribution_above_64_hits_has_the_bits_of_the_scan() {
        let mut state = 0x5EED_u64;
        for n in [65usize, 100, 300, 2000] {
            for distinct in [1u64, 7, 64, 500] {
                let mapped: Vec<u32> = (0..n).map(|_| {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    ((state >> 33) % distinct) as u32 * 977
                }).collect();
                for (policy, gamma) in [(Policy::NewestWins, 0.35), (Policy::NewestWins, 0.999), (Policy::Uniform, 1.0)] {
                    let mut want: Vec<(u32, f64)> = Vec::new();
                    for (rank, &v) in mapped.iter().enumerate() {
                        let w = match policy { Policy::NewestWins => python_pow(gamma, rank), Policy::Uniform => 1.0 };
                        match want.iter().position(|e| e.0 == v) {
                            Some(at) => want[at].1 += w,
                            None => want.push((v, 0.0 + w)),
                        }
                    }
                    let total = python_sum(want.iter().map(|e| e.1));
                    want.iter_mut().for_each(|e| e.1 /= total);
                    let mut got = Vec::new();
                    csm_distribution(&mapped, policy, gamma, &mut got);
                    let bits = |d: &[(u32, f64)]| d.iter().map(|&(v, p)| (v, p.to_bits())).collect::<Vec<_>>();
                    assert_eq!(bits(&got), bits(&want), "n {n} distinct {distinct} {policy:?} {gamma}");
                }
            }
        }
    }

    #[test]
    fn floor_constant_is_libm_ln() {
        assert_eq!(LN_P_FLOOR.to_bits(), (P_FLOOR.ln() as f32).to_bits());
        assert_eq!(LN_P_FLOOR_F64.to_bits(), P_FLOOR.ln().to_bits());
    }

    /// The shortcut of the ln pass against libm ln for each element, over logits at every scale the floor
    /// leaves (and some below it), many sums and many lam: equal f32 bits everywhere.
    #[test]
    fn ln_shortcut_is_libm_ln_bit_for_bit() {
        let mut state = 0x1234_5678_9ABC_DEF0u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut shortcut = 0usize;
        let mut computed = 0usize;
        for round in 0..40 {
            let n = 4096 + round * 37;
            let spread = [0.5f32, 4.0, 20.0, 80.0][round % 4];
            let logits: Vec<f32> = (0..n).map(|_| ((next() >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * spread)
                .collect();
            let lam_max = [0.0, 0.3, 0.85, 0.99][(round / 4) % 4];
            let p = Params { lam_max, base: 1.0, uncert_scale: 1.0, ..Params::default() };
            let mut fast = logits.clone();
            let r = mix_logits(&mut fast, &[], 40, &p, &mut Vec::new()).unwrap();
            let m = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
            let e: Vec<f64> = logits.iter().map(|&x| (x as f64 - m).exp()).collect();
            let sum = pairwise_sum(&e);
            let keep = 1.0 - r.lam;
            for i in 0..n {
                let q = keep * (e[i] / sum);
                let want = if q > P_FLOOR { q.ln() as f32 } else { LN_P_FLOOR };
                assert_eq!(fast[i].to_bits(), want.to_bits(), "round {round} element {i}");
                let y = (logits[i] as f64 - m) + (keep.ln() - sum.ln());
                if ((y - LN_MARGIN) as f32 == y as f32 && (y + LN_MARGIN) as f32 == y as f32)
                    || y < LN_P_FLOOR_F64 - LN_MARGIN {
                    shortcut += 1;
                } else {
                    computed += 1;
                }
            }
        }
        assert!(shortcut > 100 * computed, "{shortcut} {computed}");
    }

    #[test]
    fn python_sum_compensates() {
        assert_eq!(python_sum([1e16, 1.0, -1e16]), 1.0);
        assert_eq!(python_sum([]), 0.0);
        assert_eq!(python_sum([0.35]), 0.35);
        let plain = [0.1, 0.2, 0.3].iter().fold(0.0, |a, b| a + b);
        assert_eq!(plain, 0.6000000000000001);
        assert_eq!(python_sum([0.1, 0.2, 0.3]), 0.6);
    }

    #[test]
    fn pairwise_sum_order() {
        // 1e16 + 1 + 1 ... loses the ones one by one; pairwise adds them up first.
        let mut a = vec![1.0f64; 1000];
        a[0] = 1e16;
        let s = pairwise_sum(&a);
        let mut seq = 0.0;
        for &x in &a { seq += x; }
        assert_eq!(seq, 1e16);
        assert!(s > 1e16);
        assert_eq!(pairwise_sum(&[]), 0.0);
        assert_eq!(pairwise_sum(&[2.0, 3.0]), 5.0);
    }
}
