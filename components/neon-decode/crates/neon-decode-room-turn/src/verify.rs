// SPDX-License-Identifier: Apache-2.0
//! Full-vocabulary verification for every draft kind. At T=0 use the target
//! argmax with the lowest-ID tie rule. At T>0 use Leviathan–Chen: the caller
//! must have sampled x from the supplied q. Accept with min(1,p(x)/q(x));
//! otherwise sample from normalized positive (p-q). q is given as nonnegative
//! weights in target-ID order, not as logits. A missing proposal samples p.
//!
//! Stream a max-shifted softmax with f64 sums, not a dense residual matrix.
//! Greedy consumes no random draws. Sampling consumes one draw for a direct
//! or residual sample and one for the acceptance test if 0 < p(x) < q(x).
//! Deterministic for a fixed platform/build; different libm implementations
//! can round exp differently. This is a reference sampler, not a CSPRNG.

/// The six supported draft kinds. Verification math is identical for all of
/// them; the kind travels in [`WindowOutcome`] for telemetry and typing.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum DraftKind {
    Plain,
    Mtp,
    DFlash2,
    DSpark,
    SoloSpec,
    NgramCopy,
}

impl DraftKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 6] = [
        Self::Plain,
        Self::Mtp,
        Self::DFlash2,
        Self::DSpark,
        Self::SoloSpec,
        Self::NgramCopy,
    ];

    /// Stable lowercase name (`"plain"`, `"mtp"`, `"dflash2"`, `"dspark"`,
    /// `"solospec"`, `"ngram_copy"`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Mtp => "mtp",
            Self::DFlash2 => "dflash2",
            Self::DSpark => "dspark",
            Self::SoloSpec => "solospec",
            Self::NgramCopy => "ngram_copy",
        }
    }

    /// Inverse of [`DraftKind::name`]; exact lowercase match only.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// Deterministic PRNG: xoshiro256** seeded through SplitMix64 expansion.
///
/// Same seed always yields the same stream on every platform (integer ops
/// only). The caller owns the instance and its seed policy; this module
/// only advances it according to the draw discipline in the module docs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prng {
    state: [u64; 4],
}

fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Prng {
    /// Seeds from any `u64` (including 0) via SplitMix64 expansion; the
    /// expanded state is never the absorbing all-zero state.
    pub fn new(seed: u64) -> Self {
        let mut next = seed;
        let mut state = [0u64; 4];
        for slot in &mut state {
            next = splitmix64(next);
            *slot = next;
        }
        Self { state }
    }

    /// Restarts the stream exactly as [`Prng::new`] with the same seed.
    pub fn reseed(&mut self, seed: u64) {
        *self = Self::new(seed);
    }

    /// Next 64 random bits (xoshiro256**).
    pub fn next_u64(&mut self) -> u64 {
        let result = (self.state[1].wrapping_mul(5))
            .rotate_left(7)
            .wrapping_mul(9);
        let t = self.state[1] << 17;
        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];
        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);
        result
    }

    /// Uniform `f64` in `[0, 1)` with 53 random bits.
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / 9_007_199_254_740_992.0)
    }
}

/// Outcome of verifying one row. `accepted` is true iff a proposal was
/// present and emitted unchanged; otherwise `id` is the target's own token
/// (greedy argmax, a sample from `p`, or a residual resample).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VerifyOutcome {
    pub id: u32,
    pub accepted: bool,
}

/// Outcome of verifying a window of proposal rows.
///
/// Invariants: `tokens` holds every accepted proposal plus at most one
/// extra target token: the correction token after a rejection
/// (`stopped_early == true`, all later proposals dropped) or the bonus token
/// from the bonus row when every proposal was accepted. `accepted` counts
/// accepted proposals only, never the correction/bonus token.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WindowOutcome {
    pub kind: DraftKind,
    pub tokens: Vec<u32>,
    pub accepted: usize,
    pub stopped_early: bool,
}

/// Full-vocabulary greedy argmax. Exact ties go to the lowest token id
/// (`-0.0` and `0.0` tie, so the earlier index wins).
///
/// Errors: empty `logits`; any NaN or infinite logit anywhere in the row
/// (even outside the max); more tokens than `u32` ids.
pub fn greedy(logits: &[f32]) -> Result<u32, &'static str> {
    if logits.is_empty() {
        return Err("empty logits");
    }
    if logits.len() > u32::MAX as usize {
        return Err("token id overflow");
    }
    // One streaming pass. Strict `>` keeps the earliest maximum, which is
    // the lowest-id tie rule; `i as u32` is safe by the length guard above.
    let mut best = f32::NEG_INFINITY;
    let mut id: u32 = 0;
    for (i, &x) in logits.iter().enumerate() {
        if !x.is_finite() {
            return Err("invalid logit");
        }
        if x > best {
            best = x;
            id = i as u32;
        }
    }
    Ok(id)
}

/// Greedy verification of one row: [`greedy`] decides, and `proposal` is
/// accepted iff it equals the argmax. `None` yields the argmax, unaccepted.
fn verify_greedy(logits: &[f32], proposal: Option<u32>) -> Result<VerifyOutcome, &'static str> {
    if let Some(x) = proposal {
        if x as usize >= logits.len() {
            return Err("proposal id out of range");
        }
    }
    let id = greedy(logits)?;
    Ok(VerifyOutcome {
        id,
        accepted: proposal == Some(id),
    })
}

/// Sampled verification of one row at `temperature > 0` (Leviathan-Chen):
/// accept `proposal ~ q` with probability `min(1, p(x)/q(x))`, else resample
/// from `norm(max(0, p - q))`; with no proposal, sample directly from `p`.
///
/// `q` is required iff `proposal` is `Some` and is ignored otherwise. See the
/// module docs for normalization and PRNG draw discipline.
fn verify_sampled(
    logits: &[f32],
    proposal: Option<u32>,
    q: Option<&[f32]>,
    temperature: f64,
    rng: &mut Prng,
) -> Result<VerifyOutcome, &'static str> {
    let sm = softmax_denominator(logits, temperature)?;
    let Some(x) = proposal else {
        return Ok(VerifyOutcome {
            id: sample_from_softmax(logits, temperature, &sm, rng),
            accepted: false,
        });
    };
    let xi = x as usize;
    if xi >= logits.len() {
        return Err("proposal id out of range");
    }
    let q = q.ok_or("proposal without draft distribution")?;
    let q_sum = validate_draft_q(q, logits.len())?;
    let px = weight(logits[xi], sm.max, temperature) / sm.sum;
    let qx = f64::from(q[xi]) / q_sum;
    accept_or_resample(x, px, qx, rng, |rng| {
        residual_from_logits(logits, temperature, &sm, q, q_sum, rng)
    })
}

/// Unified single-row verification: `temperature == 0` (including `-0.0`)
/// is greedy and ignores `q` and `rng`; `temperature > 0` is sampled.
/// Negative, NaN, or infinite temperatures are errors.
pub fn verify_row(
    logits: &[f32],
    proposal: Option<u32>,
    q: Option<&[f32]>,
    temperature: f64,
    rng: &mut Prng,
) -> Result<VerifyOutcome, &'static str> {
    if is_sampled(temperature)? {
        verify_sampled(logits, proposal, q, temperature, rng)
    } else {
        verify_greedy(logits, proposal)
    }
}

/// Unified window verification: `T = 0` (including `-0.0`) is greedy and
/// ignores `qs` and `rng` entirely; `T > 0` is sampled. `rows.len()` must
/// equal `proposals.len()` (no bonus row) or `proposals.len() + 1` (bonus
/// row, used only when every proposal is accepted). On the first rejection
/// the correction token from that row is emitted and later proposals are
/// dropped. Empty proposals with one row yield that row alone as a single
/// target token; empty rows with empty proposals yield an empty outcome.
pub fn verify_window(
    rows: &[&[f32]],
    proposals: &[Option<u32>],
    qs: &[Option<&[f32]>],
    temperature: f64,
    rng: &mut Prng,
    kind: DraftKind,
) -> Result<WindowOutcome, &'static str> {
    let sampled = is_sampled(temperature)?;
    check_window(rows.len(), proposals.len())?;
    if sampled && qs.len() != proposals.len() {
        return Err("draft distribution count mismatch");
    }
    let mut out = WindowOutcome {
        kind,
        tokens: Vec::with_capacity(rows.len()),
        accepted: 0,
        stopped_early: false,
    };
    for (i, &row) in rows.iter().enumerate() {
        let proposal = proposals.get(i).copied().flatten();
        let q = qs.get(i).copied().flatten();
        let pick = verify_row(row, proposal, q, temperature, rng)?;
        out.tokens.push(pick.id);
        if pick.accepted {
            out.accepted += 1;
        } else if i < proposals.len() {
            out.stopped_early = true;
            break;
        }
    }
    Ok(out)
}

/// True for `T > 0`; false for `T = 0` (including `-0.0`); error otherwise.
fn is_sampled(temperature: f64) -> Result<bool, &'static str> {
    if !temperature.is_finite() || temperature < 0.0 {
        return Err("invalid temperature");
    }
    Ok(temperature > 0.0)
}

fn check_window(rows: usize, proposals: usize) -> Result<(), &'static str> {
    if rows == proposals || rows == proposals + 1 {
        Ok(())
    } else {
        Err("window length mismatch")
    }
}

/// `proposal` must be in q's support. If p >= q, no random draw is needed.
fn accept_or_resample<F>(
    proposal: u32,
    px: f64,
    qx: f64,
    rng: &mut Prng,
    residual: F,
) -> Result<VerifyOutcome, &'static str>
where
    F: FnOnce(&mut Prng) -> u32,
{
    if qx == 0.0 {
        return Err("proposal outside draft support");
    }
    if px == 0.0 {
        return Ok(VerifyOutcome {
            id: residual(rng),
            accepted: false,
        });
    }
    if px >= qx {
        return Ok(VerifyOutcome {
            id: proposal,
            accepted: true,
        });
    }
    if rng.next_f64() < px / qx {
        Ok(VerifyOutcome {
            id: proposal,
            accepted: true,
        })
    } else {
        Ok(VerifyOutcome {
            id: residual(rng),
            accepted: false,
        })
    }
}

/// Softmax denominator state: row max, `sum_j exp((x_j - max) / T)`, and the
/// last index whose unnormalized weight is positive (`exp` underflow can
/// zero out far-below-max bins at low temperature; the max bin always has
/// weight exactly 1, so `sum >= 1`).
struct Softmax {
    max: f32,
    sum: f64,
    last_positive: u32,
}

fn weight(x: f32, max: f32, temperature: f64) -> f64 {
    ((f64::from(x) - f64::from(max)) / temperature).exp()
}

fn softmax_denominator(logits: &[f32], temperature: f64) -> Result<Softmax, &'static str> {
    if logits.is_empty() {
        return Err("empty logits");
    }
    if logits.len() > u32::MAX as usize {
        return Err("token id overflow");
    }
    if !temperature.is_finite() || temperature <= 0.0 {
        return Err("invalid temperature");
    }
    let mut max = f32::NEG_INFINITY;
    for &x in logits {
        if !x.is_finite() {
            return Err("invalid logit");
        }
        if x > max {
            max = x;
        }
    }
    let mut sum = 0.0f64;
    let mut last_positive: u32 = 0;
    for (i, &x) in logits.iter().enumerate() {
        let w = weight(x, max, temperature);
        sum += w;
        if w > 0.0 {
            last_positive = i as u32;
        }
    }
    Ok(Softmax {
        max,
        sum,
        last_positive,
    })
}

/// Validates draft weights `q` against the vocabulary length and returns
/// their total mass (callers normalize by it on the fly).
fn validate_draft_q(q: &[f32], len: usize) -> Result<f64, &'static str> {
    if q.len() != len {
        return Err("draft distribution length mismatch");
    }
    let mut sum = 0.0f64;
    for &x in q {
        if !x.is_finite() || x < 0.0 {
            return Err("invalid draft probability");
        }
        sum += f64::from(x);
    }
    if sum == 0.0 {
        return Err("draft distribution has no mass");
    }
    if !sum.is_finite() {
        return Err("invalid draft probability");
    }
    Ok(sum)
}

/// Sample from `softmax(logits / T)` by inverse CDF over unnormalized
/// weights, so no normalized `p` vector is ever built.
fn sample_from_softmax(logits: &[f32], temperature: f64, sm: &Softmax, rng: &mut Prng) -> u32 {
    let target = rng.next_f64() * sm.sum;
    let mut cumulative = 0.0f64;
    for (i, &x) in logits.iter().enumerate() {
        let w = weight(x, sm.max, temperature);
        if w > 0.0 {
            cumulative += w;
            if target < cumulative {
                return i as u32;
            }
        }
    }
    sm.last_positive
}

/// Sample from `norm(max(0, p - q))` for `p = softmax(logits / T)`,
/// streaming over logits and draft weights. Falls back to sampling from
/// `p` when the residual has no mass.
fn residual_from_logits(
    logits: &[f32],
    temperature: f64,
    sm: &Softmax,
    q: &[f32],
    q_sum: f64,
    rng: &mut Prng,
) -> u32 {
    let mut total = 0.0f64;
    let mut last_positive = sm.last_positive;
    for (j, (&x, &qj)) in logits.iter().zip(q.iter()).enumerate() {
        let pj = weight(x, sm.max, temperature) / sm.sum;
        let w = (pj - f64::from(qj) / q_sum).max(0.0);
        if w > 0.0 {
            total += w;
            last_positive = j as u32;
        }
    }
    if total <= 0.0 || !total.is_finite() {
        return sample_from_softmax(logits, temperature, sm, rng);
    }
    let target = rng.next_f64() * total;
    let mut cumulative = 0.0f64;
    for (j, (&x, &qj)) in logits.iter().zip(q.iter()).enumerate() {
        let w = (weight(x, sm.max, temperature) / sm.sum - f64::from(qj) / q_sum).max(0.0);
        if w > 0.0 {
            cumulative += w;
            if target < cumulative {
                return j as u32;
            }
        }
    }
    last_positive
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// A clone of `rng` advanced by `n` raw draws, for draw-discipline checks.
    fn advanced(mut rng: Prng, n: usize) -> Prng {
        for _ in 0..n {
            rng.next_u64();
        }
        rng
    }

    fn tally<F: FnMut(&mut Prng) -> u32>(
        n: usize,
        bins: usize,
        rng: &mut Prng,
        mut f: F,
    ) -> Vec<usize> {
        let mut counts = vec![0usize; bins];
        for _ in 0..n {
            counts[f(rng) as usize] += 1;
        }
        counts
    }

    fn assert_frequencies(counts: &[usize], expected: &[f64], tol: f64) {
        let total: usize = counts.iter().sum();
        assert_eq!(counts.len(), expected.len());
        for (count, want) in counts.iter().zip(expected.iter()) {
            let freq = *count as f64 / total as f64;
            assert!(
                (freq - want).abs() <= tol,
                "frequency {freq} differs from expected {want} by more than {tol}"
            );
        }
    }

    #[test]
    fn kind_names_unique_and_parse_roundtrip() {
        assert_eq!(DraftKind::ALL.len(), 6);
        let names: HashSet<&'static str> = DraftKind::ALL.iter().map(|k| k.name()).collect();
        let kinds: HashSet<DraftKind> = DraftKind::ALL.iter().copied().collect();
        assert_eq!(names.len(), 6);
        assert_eq!(kinds.len(), 6);
        for kind in DraftKind::ALL {
            assert_eq!(DraftKind::parse(kind.name()), Some(kind));
        }
        assert_eq!(DraftKind::NgramCopy.name(), "ngram_copy");
        assert_eq!(DraftKind::SoloSpec.name(), "solospec");
        assert_eq!(DraftKind::parse("solospec"), Some(DraftKind::SoloSpec));
        assert_eq!(DraftKind::parse("solo_spec"), None);
        assert_eq!(DraftKind::parse("NgramCopy"), None);
        assert_eq!(DraftKind::parse(""), None);
    }

    #[test]
    fn greedy_ties_go_to_lowest_id() {
        assert_eq!(greedy(&[-1., 5., 5., 5.]), Ok(1));
        assert_eq!(greedy(&[-0., 0.]), Ok(0));
        assert_eq!(greedy(&[0., -0.]), Ok(0));
        assert_eq!(greedy(&[2., 2., 2.]), Ok(0));
        assert_eq!(greedy(&[5., 4.99999]), Ok(0));
        assert_eq!(greedy(&[4.99999, 5.]), Ok(1));
        assert_eq!(greedy(&[3., 2., 1.]), Ok(0));
        assert_eq!(greedy(&[1., 2., 3.]), Ok(2));
        assert_eq!(greedy(&[-7.]), Ok(0));
    }

    #[test]
    fn greedy_rejects_empty_and_non_finite_anywhere() {
        assert_eq!(greedy(&[]), Err("empty logits"));
        assert!(greedy(&[f32::NAN]).is_err());
        assert!(greedy(&[1., f32::NAN]).is_err());
        assert!(greedy(&[f32::NAN, 1.]).is_err());
        assert!(greedy(&[f32::INFINITY, 1.]).is_err());
        assert!(greedy(&[1., f32::INFINITY]).is_err());
        assert!(greedy(&[1., f32::NEG_INFINITY]).is_err());
        assert!(greedy(&[f32::NEG_INFINITY]).is_err());
    }

    #[test]
    fn greedy_row_match_mismatch_and_no_proposal() {
        let logits = [0., 3., 1.];
        let mut rng = Prng::new(9);
        let before = rng.clone();
        let out = verify_row(&logits, Some(1), None, 0.0, &mut rng).unwrap();
        assert_eq!(
            out,
            VerifyOutcome {
                id: 1,
                accepted: true
            }
        );
        let out = verify_row(&logits, Some(0), None, -0.0, &mut rng).unwrap();
        assert_eq!(
            out,
            VerifyOutcome {
                id: 1,
                accepted: false
            }
        );
        let out = verify_row(&logits, None, None, 0.0, &mut rng).unwrap();
        assert_eq!(
            out,
            VerifyOutcome {
                id: 1,
                accepted: false
            }
        );
        assert_eq!(rng, before, "greedy must consume no draws");
        // At T = 0 the draft distribution is ignored entirely.
        let out = verify_row(&logits, Some(1), Some(&[f32::NAN]), 0.0, &mut rng).unwrap();
        assert!(out.accepted);
        assert_eq!(
            verify_row(&logits, Some(3), None, 0.0, &mut rng),
            Err("proposal id out of range")
        );
        for bad in [-1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                verify_row(&logits, None, None, bad, &mut rng),
                Err("invalid temperature")
            );
        }
    }

    #[test]
    fn sampled_validation_errors() {
        let logits = [0., 0.];
        let mut rng = Prng::new(1);
        assert!(verify_row(&logits, Some(0), None, 1.0, &mut rng).is_err());
        assert!(verify_row(&logits, Some(0), Some(&[1.]), 1.0, &mut rng).is_err());
        assert!(verify_row(&logits, Some(0), Some(&[1., -0.5]), 1.0, &mut rng).is_err());
        assert!(verify_row(&logits, Some(0), Some(&[1., f32::NAN]), 1.0, &mut rng).is_err());
        assert!(verify_row(&logits, Some(0), Some(&[0., 0.]), 1.0, &mut rng).is_err());
        assert!(verify_row(&logits, Some(2), Some(&[0.5, 0.5]), 1.0, &mut rng).is_err());
        assert!(verify_row(&[0., f32::NAN], None, None, 1.0, &mut rng).is_err());
        assert!(verify_row(&[], None, None, 1.0, &mut rng).is_err());
        // No proposal: q is ignored, even if malformed.
        assert!(verify_row(&logits, None, Some(&[f32::NAN]), 1.0, &mut rng).is_ok());
        assert!(verify_row(&logits, None, None, 1.0, &mut rng).is_ok());
    }

    #[test]
    fn sampled_zero_p_proposal_rejects_with_one_draw() {
        // exp(-1000/T) underflows to exactly 0.0 in f64, so token 1 has p = 0.
        let logits = [0., -1000.];
        let q = [0.5f32, 0.5];
        let mut rng = Prng::new(3);
        let before = rng.clone();
        for _ in 0..200 {
            let out = verify_row(&logits, Some(1), Some(&q), 1.0, &mut rng).unwrap();
            assert_eq!(
                out,
                VerifyOutcome {
                    id: 0,
                    accepted: false
                }
            );
        }
        assert_eq!(rng, advanced(before, 200));
    }

    #[test]
    fn sampled_p_at_least_q_accepts_without_draws() {
        let logits = [0., 0.]; // p = [1/2, 1/2] exactly.
        let mut rng = Prng::new(4);
        let before = rng.clone();
        let q_eq = [0.5f32, 0.5]; // p == q: always accept.
        for prop in [Some(0), Some(1)] {
            let out = verify_row(&logits, prop, Some(&q_eq), 1.0, &mut rng).unwrap();
            assert_eq!(out.id, prop.unwrap());
            assert!(out.accepted);
        }
        let q_zero = [1.0f32, 0.0]; // No valid sample from q could have yielded token 1.
        assert!(verify_row(&logits, Some(1), Some(&q_zero), 1.0, &mut rng).is_err());
        let q_unnorm = [2.0f32, 2.0]; // normalized internally to p == q.
        let out = verify_row(&logits, Some(0), Some(&q_unnorm), 1.0, &mut rng).unwrap();
        assert!(out.accepted);
        assert_eq!(rng, before, "accept shortcut must consume no draws");
    }

    #[test]
    fn sampled_ratio_branch_draw_discipline() {
        // p = [1/2, 1/2], q = [0.9, 0.1]: proposal 0 has ratio 5/9, proposal 1
        // is always accepted; a rejection of 0 must land on token 1 because
        // the residual is [0, 0.4] normalized.
        let logits = [0., 0.];
        let q = [0.9f32, 0.1];
        let (mut accept_checked, mut reject_checked) = (false, false);
        for seed in 0..1_000u64 {
            let mut rng = Prng::new(seed);
            let before = rng.clone();
            let out = verify_row(&logits, Some(0), Some(&q), 1.0, &mut rng).unwrap();
            if out.accepted {
                assert_eq!(out.id, 0);
                assert_eq!(rng, advanced(before, 1), "accept by draw consumes one draw");
                accept_checked = true;
            } else {
                assert_eq!(out.id, 1);
                assert_eq!(
                    rng,
                    advanced(before, 2),
                    "reject consumes accept + residual draws"
                );
                reject_checked = true;
            }
            if accept_checked && reject_checked {
                break;
            }
        }
        assert!(
            accept_checked && reject_checked,
            "seed scan must hit both branches"
        );
    }

    #[test]
    fn prng_deterministic_seeded_and_unit_range() {
        let (mut a, mut b, mut c) = (Prng::new(42), Prng::new(42), Prng::new(43));
        let seq_a: Vec<u64> = (0..64).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..64).map(|_| b.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
        assert!(seq_a.iter().any(|&x| x != 0));
        let seq_c: Vec<u64> = (0..8).map(|_| c.next_u64()).collect();
        assert!(
            seq_a[..8] != seq_c[..],
            "different seeds must diverge immediately"
        );
        a.reseed(42);
        assert_eq!(a, Prng::new(42));
        let mut rng = Prng::new(0);
        for _ in 0..10_000 {
            let u = rng.next_f64();
            assert!((0.0..1.0).contains(&u), "draw {u} outside [0, 1)");
        }
    }

    #[test]
    fn residual_support_excludes_zero_residual_bins() {
        // p = [0.5, 0.4, 0.1], q = [0.2, 0.2, 0.6]. Proposal 2 has p/q = 1/6:
        // accepted draws emit 2, rejected draws come from the residual
        // [0.6, 0.4, 0] and must never emit 2.
        let logits = [(0.5f32).ln(), (0.4f32).ln(), (0.1f32).ln()];
        let q = [0.2f32, 0.2, 0.6];
        let mut rng = Prng::new(8);
        let (mut accepted, mut rejected) = (0usize, 0usize);
        for _ in 0..60_000 {
            let out = verify_row(&logits, Some(2), Some(&q), 1.0, &mut rng).unwrap();
            if out.accepted {
                assert_eq!(out.id, 2);
                accepted += 1;
            } else {
                assert_ne!(out.id, 2, "rejected draw escaped the residual support");
                rejected += 1;
            }
        }
        let rate = accepted as f64 / (accepted + rejected) as f64;
        assert!(
            (rate - 1.0 / 6.0).abs() <= 0.01,
            "acceptance rate {rate} != 1/6"
        );
    }

    #[test]
    fn leviathan_chen_end_to_end_is_exact() {
        // Target p = [0.5, 0.3, 0.2] via logits ln(p) at T = 1; draft
        // q = [0.25, 0.25, 0.5]. Acceptance rate sum(min(p, q)) = 0.7 and
        // the emitted distribution must be p itself, not q.
        let logits = [(0.5f32).ln(), (0.3f32).ln(), (0.2f32).ln()];
        let q32 = [0.25f32, 0.25, 0.5];
        let mut rng = Prng::new(12345);
        let mut proposal_rng = Prng::new(67890);
        let (mut counts, mut accepted) = (vec![0usize; 3], 0usize);
        let n = 120_000usize;
        for _ in 0..n {
            let u = proposal_rng.next_f64();
            let proposal = if u < 0.25 {
                0
            } else if u < 0.5 {
                1
            } else {
                2
            };
            let out = verify_row(&logits, Some(proposal), Some(&q32), 1.0, &mut rng).unwrap();
            counts[out.id as usize] += 1;
            accepted += out.accepted as usize;
        }
        println!("Leviathan-Chen n={n} bins={counts:?} accepted={accepted} p=[0.5,0.3,0.2] q=[0.25,0.25,0.5]");
        assert_frequencies(&counts, &[0.5, 0.3, 0.2], 0.008);
        let rate = accepted as f64 / n as f64;
        assert!((rate - 0.7).abs() <= 0.008, "acceptance rate {rate} != 0.7");
    }

    #[test]
    fn temperature_scales_the_sampled_distribution() {
        let logits = [0., 2.];
        let mut rng = Prng::new(21);
        let at_one = tally(40_000, 2, &mut rng, |r| {
            verify_row(&logits, None, None, 1.0, r).unwrap().id
        });
        let mut rng = Prng::new(22);
        let at_two = tally(40_000, 2, &mut rng, |r| {
            verify_row(&logits, None, None, 2.0, r).unwrap().id
        });
        // P(token 1): T=1 -> e^2/(1+e^2) = 0.8808; T=2 -> e/(1+e) = 0.7311.
        assert_frequencies(&at_one, &[0.1192, 0.8808], 0.012);
        assert_frequencies(&at_two, &[0.2689, 0.7311], 0.012);
    }

    #[test]
    fn window_greedy_bonus_stop_and_shape_rules() {
        let r0 = [0., 3., 1.];
        let r1 = [0., 1., 3.];
        let bonus = [2., 0., 1.];
        let rows: &[&[f32]] = &[&r0, &r1, &bonus];
        let proposals = [Some(1), Some(2)];
        let mut rng = Prng::new(5);
        let before = rng.clone();
        for kind in DraftKind::ALL {
            let out = verify_window(rows, &proposals, &[], 0.0, &mut rng, kind).unwrap();
            assert_eq!(out.kind, kind);
            assert_eq!(out.tokens, vec![1, 2, 0], "all accepted plus bonus token");
            assert_eq!(out.accepted, 2);
            assert!(!out.stopped_early);
        }
        assert_eq!(rng, before, "greedy window consumes no draws");

        // Rejection at the second row: correction token, then stop; the
        // third proposal (which would match its row) is dropped.
        let proposals = [Some(1), Some(1), Some(2)];
        let out = verify_window(rows, &proposals, &[], 0.0, &mut rng, DraftKind::Plain).unwrap();
        assert_eq!(out.tokens, vec![1, 2]);
        assert_eq!(out.accepted, 1);
        assert!(out.stopped_early);

        // No bonus row: tokens are exactly the accepted proposals.
        let rows2: &[&[f32]] = &[&r0, &r1];
        let out = verify_window(
            rows2,
            &[Some(1), Some(2)],
            &[],
            0.0,
            &mut rng,
            DraftKind::Mtp,
        )
        .unwrap();
        assert_eq!(out.tokens, vec![1, 2]);
        assert!(!out.stopped_early);

        // Empty proposals with one row: that row alone.
        let out = verify_window(&[&r1], &[], &[], 0.0, &mut rng, DraftKind::DSpark).unwrap();
        assert_eq!(out.tokens, vec![2]);
        assert_eq!(out.accepted, 0);

        // Empty in, empty out.
        let out = verify_window(&[], &[], &[], 0.0, &mut rng, DraftKind::Plain).unwrap();
        assert!(out.tokens.is_empty() && out.accepted == 0 && !out.stopped_early);

        // Shape and row validation.
        assert!(verify_window(rows, &[Some(1)], &[], 0.0, &mut rng, DraftKind::Plain).is_err());
        assert!(verify_window(
            &[&r0],
            &[Some(1), Some(2)],
            &[],
            0.0,
            &mut rng,
            DraftKind::Plain
        )
        .is_err());
        let bad = [0., f32::NAN];
        assert!(verify_window(&[&bad], &[None], &[], 0.0, &mut rng, DraftKind::Plain).is_err());
    }

    #[test]
    fn window_sampled_stop_bonus_and_q_rules() {
        let r0 = [0., -1000.]; // p = [1, 0]: proposal 1 always rejects to 0.
        let r1 = [5., 0.];
        let q = [0.5f32, 0.5];
        let rows: &[&[f32]] = &[&r0, &r1];
        let proposals = [Some(1), Some(0)];
        let qs: &[Option<&[f32]>] = &[Some(&q), Some(&q)];
        let mut rng = Prng::new(31);
        let out = verify_window(rows, &proposals, qs, 1.0, &mut rng, DraftKind::DFlash2).unwrap();
        assert_eq!(out.tokens, vec![0]);
        assert_eq!(out.accepted, 0);
        assert!(out.stopped_early);

        // qs must parallel proposals in sampled mode.
        assert!(verify_window(rows, &proposals, &[], 1.0, &mut rng, DraftKind::Plain).is_err());
        // At T = 0 qs is ignored entirely, even with the wrong count.
        let out = verify_window(rows, &proposals, &[], 0.0, &mut rng, DraftKind::Plain).unwrap();
        assert_eq!(out.tokens, vec![0]);
        assert!(out.stopped_early);

        // All accepted (p == q drawless) plus a sampled bonus: exactly one
        // bonus draw is consumed.
        let u = [0., 0.];
        let rows_u: &[&[f32]] = &[&u, &u];
        let qs_u: &[Option<&[f32]>] = &[Some(&q)];
        let before = rng.clone();
        let out = verify_window(
            rows_u,
            &[Some(0)],
            qs_u,
            1.0,
            &mut rng,
            DraftKind::NgramCopy,
        )
        .unwrap();
        assert_eq!(out.tokens.len(), 2);
        assert_eq!(out.tokens[0], 0);
        assert!(out.tokens[1] <= 1);
        assert_eq!(out.accepted, 1);
        assert!(!out.stopped_early);
        assert_eq!(rng, advanced(before, 1));

        assert!(verify_window(rows_u, &[Some(0)], qs_u, -1.0, &mut rng, DraftKind::Plain).is_err());
    }

    #[test]
    fn window_greedy_zero_flips_against_plain_argmax_decode() {
        // Property: for arbitrary rows/proposals, the greedy window output
        // is the plain per-row argmax prefix up to the first proposal
        // mismatch, plus that row argmax as the correction. No flips.
        let mut gen = Prng::new(2024);
        for trial in 0..200u64 {
            let vocab = 37usize;
            let rows_owned: Vec<Vec<f32>> = (0..12)
                .map(|_| {
                    (0..vocab)
                        .map(|_| ((gen.next_u64() % 41) as f32) - 20.0)
                        .collect()
                })
                .collect();
            let rows: Vec<&[f32]> = rows_owned.iter().map(Vec::as_slice).collect();
            let argmaxes: Vec<u32> = rows.iter().map(|r| greedy(r).unwrap()).collect();
            let flip_at = (gen.next_u64() % 11) as usize;
            let mut proposals: Vec<Option<u32>> = argmaxes[..11].iter().map(|&a| Some(a)).collect();
            proposals[flip_at] = Some((argmaxes[flip_at] + 1) % vocab as u32);
            let kind = DraftKind::ALL[(trial % 6) as usize];
            let mut rng = Prng::new(trial);
            let out = verify_window(&rows, &proposals, &[], 0.0, &mut rng, kind).unwrap();
            let mut expected: Vec<u32> = argmaxes[..flip_at].to_vec();
            expected.push(argmaxes[flip_at]);
            assert_eq!(out.tokens, expected, "trial {trial}");
            assert_eq!(out.accepted, flip_at);
            assert!(out.stopped_early);
        }
    }
}
