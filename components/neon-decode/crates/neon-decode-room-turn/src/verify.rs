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

/// At zero temperature (including `-0.0`), the target argmax wins without
/// consulting `q` or advancing `rng`. Sampling requires draft weights
/// exactly when a proposal is present.
pub fn verify_row(
    logits: &[f32],
    proposal: Option<u32>,
    q: Option<&[f32]>,
    temperature: f64,
    rng: &mut Prng,
) -> Result<VerifyOutcome, &'static str> {
    if !is_sampled(temperature)? {
        if proposal.is_some_and(|x| x as usize >= logits.len()) {
            return Err("proposal id out of range");
        }
        let id = greedy(logits)?;
        return Ok(VerifyOutcome {
            id,
            accepted: proposal == Some(id),
        });
    }

    // The argmax validates the entire vocabulary, including non-proposal rows.
    let peak = f64::from(logits[greedy(logits)? as usize]);
    let weight = |&x: &f32| ((f64::from(x) - peak) / temperature).exp();
    let weights = logits.iter().map(weight);
    let total = weights.clone().sum::<f64>();
    let Some(id) = proposal else {
        return Ok(VerifyOutcome {
            id: sample(weights, total, rng),
            accepted: false,
        });
    };
    let logit = logits.get(id as usize).ok_or("proposal id out of range")?;
    let q = q.ok_or("proposal without draft distribution")?;
    let q_sum = validate_draft_q(q, logits.len())?;
    let px = weight(logit) / total;
    let qx = f64::from(q[id as usize]) / q_sum;
    if qx == 0.0 {
        return Err("proposal outside draft support");
    }
    // Only a nontrivial acceptance probability consumes an acceptance draw.
    if px >= qx || (px > 0.0 && rng.next_f64() < px / qx) {
        return Ok(VerifyOutcome { id, accepted: true });
    }

    let residual = weights
        .clone()
        .zip(q)
        .map(|(w, &draft)| (w / total - f64::from(draft) / q_sum).max(0.0));
    let mass = residual.clone().sum::<f64>();
    let id = if mass > 0.0 && mass.is_finite() {
        sample(residual, mass, rng)
    } else {
        sample(weights, total, rng)
    };
    Ok(VerifyOutcome {
        id,
        accepted: false,
    })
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
    if rows.len() != proposals.len() && rows.len() != proposals.len() + 1 {
        return Err("window length mismatch");
    }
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

/// Inverse CDF over unnormalized weights. If rounding puts the draw
/// exactly at the upper bound, the last positive bin keeps it in support.
fn sample(weights: impl Iterator<Item = f64>, total: f64, rng: &mut Prng) -> u32 {
    let target = rng.next_f64() * total;
    let mut cumulative = 0.0;
    let mut last = 0;
    for (i, w) in weights.enumerate() {
        if w > 0.0 {
            last = i as u32;
            cumulative += w;
            if target < cumulative {
                break;
            }
        }
    }
    last
}
