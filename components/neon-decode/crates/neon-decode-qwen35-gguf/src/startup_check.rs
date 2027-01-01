// SPDX-License-Identifier: Apache-2.0
//! Startup numerical parity check of a candidate implementation of the
//! Qwen3.5 graph (the Apple Metal path) against the exact CPU path.
//!
//! The inputs are two small deterministic synthetic Qwen3.5 GGUF models,
//! generated in memory by the same generator the tests use
//! (`tests/support/tiny.rs`, compiled into this module): `tiny` (F32 weights,
//! F16 embedding) and `mixed` (Q4_K, Q5_K, Q6_K, Q8_0, BF16 and F16 blocks).
//! Each has three recurrent gated-delta-net layers and one full-attention
//! layer. For every fixture and token sequence the reference is the CPU
//! [`forward`] over all ids in one batch through a fresh [`CpuCache`]. The
//! candidate runs the same ids (a) in one batch through a fresh state and
//! (b) one token at a time through a fresh state; the logits after the last
//! id are compared ([`CONTRACT`]):
//!
//! * every candidate logit is finite and `|x - y| <= bound * (1 + |y|)`,
//!   computed in `f32` exactly as the recorded Mac tests do, where `bound`
//!   is the one the Mac record used for that path ([`Bound`]): [`BOUND`]
//!   for `tiny` in both modes and `mixed` stepped, [`BOUND_QUANTISED_BATCH`]
//!   for `mixed` in batch mode;
//! * where the CPU margin (winner minus runner-up) exceeds
//!   `2 * bound * (1 + max |y|)` for that mode's bound, the greedy argmax
//!   (ties to the lowest id) is the same token. This is decided from the CPU
//!   reference when the fixtures are built, so the argmax rule can never
//!   contradict the difference bound.
//!
//! [`run`] takes the candidate through the [`Candidate`] trait, so the same
//! runner is tested on every target with the CPU path as its own candidate.
//!
//! What a pass covers: both fixtures have head dimension 64, GDN state 32 and
//! at most 17 tokens, so the check executes 17 of the 21 Metal pipelines
//! (generic attention, the state-32 GDN scan, partial GEMM token tiles, one
//! chunk) and never the four flash-attention kernels `q35_fa_*` that a
//! head-256 model such as Recipe G runs, its state-128 GDN scan, full GEMM
//! tiles, multi-chunk prefill above 256 tokens or KV-cache growth. So
//! `passed` says that this chip computes the shared kernels at these shapes as
//! the record did; it says nothing about the paths a larger model alone takes.

use crate::{forward, CpuCache, Model, Result};

// The synthetic fixture generator, the one copy shared with the tests of
// this crate and of the root package (`#[path]` includes of the same file).
// This is production code now: every release worker runs it on its first
// Metal load. It must stay deterministic and free of I/O, and a panic in it
// (its `unwrap` and `assert!` on fixed inputs) aborts the worker, since the
// release profile has `panic = "abort"`.
#[allow(dead_code)]
#[path = "../tests/support/tiny.rs"]
mod generator;

/// Versioned name of the rule this module applies.
pub const CONTRACT: &str = "qwen35-metal-vs-cpu/1: every logit finite and |metal-cpu| <= bound*(1+|cpu|), \
     bound 2e-2 for tiny batch and stepped and mixed stepped, 5e-2 for mixed batch (the quantised GEMM); \
     equal greedy argmax where the cpu margin exceeds 2*bound*(1+max|cpu|) at that mode's bound; batch and stepped";

/// Recorded Mac bound for tiny in both modes and mixed in stepped mode.
/// See `metal_forward_matches_cpu` in tests/tiny.rs.
pub const BOUND: f64 = 2e-2;

/// The mixed batch uses `q35_gemm64`. Keep its recorded tolerance until
/// the reference Mac measures that path under [`BOUND`].
pub const BOUND_QUANTISED_BATCH: f64 = 5e-2;

/// The result of one startup parity check.
#[derive(Clone, Debug, PartialEq)]
pub struct StartupCheck {
    pub passed: bool,
    /// [`CONTRACT`].
    pub contract: &'static str,
    /// Largest `|candidate - cpu|` over every compared logit.
    pub max_abs_diff: f64,
    /// Largest `|candidate - cpu| / (1 + |cpu|)` over the comparisons held
    /// to [`BOUND`]: the gated quantity.
    pub max_scaled_diff: f64,
    /// [`BOUND`].
    pub bound: f64,
    /// Largest `|candidate - cpu| / (1 + |cpu|)` over the comparisons held
    /// to [`BOUND_QUANTISED_BATCH`].
    pub max_scaled_diff_quantised_batch: f64,
    /// [`BOUND_QUANTISED_BATCH`].
    pub bound_quantised_batch: f64,
    pub argmax_mismatches: u32,
    pub comparisons: u32,
    /// One sentence naming the first failing comparison; `None` when passed.
    pub failure: Option<String>,
    /// True when the check could not run to the end: a forward returned an
    /// error, a fixture candidate could not be built, or nothing ran. Such a
    /// result says nothing about the chip's numbers, so it is not kept: the
    /// next load runs the check again. A completed failure (a bound, an
    /// argmax, a non-finite logit, a wrong logit count) has `incomplete == false`.
    pub incomplete: bool,
}

impl StartupCheck {
    /// A check that could not run any comparison, for `reason`.
    pub fn failed(reason: String) -> StartupCheck {
        StartupCheck {
            passed: false,
            contract: CONTRACT,
            max_abs_diff: 0.0,
            max_scaled_diff: 0.0,
            bound: BOUND,
            max_scaled_diff_quantised_batch: 0.0,
            bound_quantised_batch: BOUND_QUANTISED_BATCH,
            argmax_mismatches: 0,
            comparisons: 0,
            failure: Some(reason),
            incomplete: true,
        }
    }
}

/// Which recorded bound a comparison is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// [`BOUND`]: `tiny` in both modes, `mixed` stepped.
    Standard,
    /// [`BOUND_QUANTISED_BATCH`]: `mixed` in batch mode.
    QuantisedBatch,
}

impl Bound {
    pub fn value(self) -> f64 {
        match self {
            Bound::Standard => BOUND,
            Bound::QuantisedBatch => BOUND_QUANTISED_BATCH,
        }
    }

    /// The bound as a failure sentence names it.
    fn phrase(self) -> String {
        match self {
            Bound::Standard => format!("the bound {BOUND:e}"),
            Bound::QuantisedBatch => format!("the quantised batch bound {BOUND_QUANTISED_BATCH:e}"),
        }
    }
}

/// The implementation under test, built over one fixture.
pub trait Candidate {
    /// Discard all state: the next [`Candidate::feed`] starts at position 0.
    fn reset(&mut self) -> Result<()>;
    /// Feed `ids` from the current position; return the logits after the last id.
    fn feed(&mut self, ids: &[u32]) -> Result<Vec<f32>>;
}

/// How a sequence reaches the candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    /// All ids in one call through a fresh state.
    Batch,
    /// One id per call through one fresh state.
    Stepped,
}

impl Feed {
    pub fn name(self) -> &'static str {
        match self {
            Feed::Batch => "batch",
            Feed::Stepped => "stepped",
        }
    }
}

/// One token sequence of a fixture with its CPU reference logits.
#[derive(Clone, Debug)]
pub struct Case {
    /// Position in [`Fixture::cases`]; failures name it as "sequence N".
    pub index: usize,
    pub ids: &'static [u32],
    /// True for a sequence found by the margin search (the `searched` lists
    /// of the fixtures); false for a sequence of a recorded Mac test.
    pub searched: bool,
    /// Compare the greedy argmax in batch mode: the CPU margin is safe at
    /// the fixture's batch bound.
    pub argmax_batch: bool,
    /// Compare the greedy argmax in stepped mode: the CPU margin is safe at
    /// the fixture's stepped bound.
    pub argmax_stepped: bool,
    /// CPU [`forward`] logits after all ids in one batch.
    pub reference: Vec<f32>,
}

impl Case {
    /// Whether the greedy argmax is compared in mode `feed`.
    pub fn argmax(&self, feed: Feed) -> bool {
        match feed {
            Feed::Batch => self.argmax_batch,
            Feed::Stepped => self.argmax_stepped,
        }
    }
}

/// One synthetic model: its GGUF bytes (a few MB), the parsed model, the
/// bound of each mode and its cases.
#[derive(Clone)]
pub struct Fixture {
    pub name: &'static str,
    pub data: Vec<u8>,
    pub model: Model,
    pub batch_bound: Bound,
    pub stepped_bound: Bound,
    pub cases: Vec<Case>,
}

impl Fixture {
    /// The recorded bound of mode `feed` on this fixture.
    pub fn bound(&self, feed: Feed) -> Bound {
        match feed {
            Feed::Batch => self.batch_bound,
            Feed::Stepped => self.stepped_bound,
        }
    }
}

/// The five sequences of the recorded Mac test `metal_forward_matches_cpu`
/// (`seqs()` in tests/tiny.rs) as id lists: "A", "hello", "hello world",
/// `<|im_start|>user<|im_end|>` and 17 ids `(37 i + 11) mod 260`.
const RECORD_SEQUENCES: [&[u32]; 5] = [
    &[69],
    &[108, 105, 112, 112, 115],
    &[108, 105, 112, 112, 115, 36, 123, 115, 118, 112, 104],
    &[1, 121, 119, 105, 118, 2],
    &[11, 48, 85, 122, 159, 196, 233, 10, 47, 84, 121, 158, 195, 232, 9, 46, 83],
];

/// `byte_ids(b"abcde")`, the only mixture sequence with a Mac measurement.
const MIXTURE_RECORD_SEQUENCE: &[u32] = &[101, 102, 103, 104, 105];

struct FixtureSpec {
    name: &'static str,
    build: fn() -> Vec<u8>,
    batch_bound: Bound,
    stepped_bound: Bound,
    /// Sequences of this fixture's own recorded Mac test, after the five
    /// [`RECORD_SEQUENCES`] that every fixture runs.
    own_record: &'static [&'static [u32]],
    /// The first trials of the margin search (the ignored test
    /// `print_margin_table` prints every trial it examines) whose CPU margin
    /// exceeds the threshold at [`BOUND_QUANTISED_BATCH`], the largest bound,
    /// by more than the test guard `MARGIN_GUARD` (5 %), so their argmax is
    /// compared in both modes on every machine, whatever its libm's last
    /// bits. They give each fixture at least four argmax cases in each mode
    /// where the recorded sequences fall short.
    searched: &'static [&'static [u32]],
}

fn mixed_packed() -> Vec<u8> {
    generator::mixed().0
}

/// The fixtures of [`CONTRACT`]. Changing this list, a bound or a case list
/// changes the contract: raise its version.
const FIXTURES: &[FixtureSpec] = &[
    FixtureSpec {
        name: "tiny",
        build: generator::tiny,
        batch_bound: Bound::Standard,
        stepped_bound: Bound::Standard,
        own_record: &[],
        // Search trials 2 and 14 (trial 12 clears 5e-2 by only 2.8 %).
        searched: &[
            &[1, 174, 172, 66, 164, 105, 196, 163, 79, 229, 31],
            &[230, 233, 253, 39, 175, 46, 53, 179, 259, 86],
        ],
    },
    FixtureSpec {
        name: "mixed",
        build: mixed_packed,
        batch_bound: Bound::QuantisedBatch,
        stepped_bound: Bound::Standard,
        own_record: &[MIXTURE_RECORD_SEQUENCE],
        // Search trials 0, 1, 4 and 5.
        searched: &[
            &[19, 170, 55, 161, 28, 225, 193, 180, 70, 137, 30],
            &[102, 216, 219],
            &[59, 135, 178, 241],
            &[218, 38, 59],
        ],
    },
];

/// Top-1 margin of a logit vector, as `greedy` in the root `src/backend.rs`
/// computes it (ties go to the lowest id, margin 0 on a tie).
#[derive(Clone, Copy, Debug)]
struct Margin {
    winner: usize,
    margin: f64,
    max_abs: f64,
}

impl Margin {
    fn of(logits: &[f32]) -> Margin {
        let (mut best, mut next, mut winner) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0);
        let mut max_abs = 0.0f64;
        for (i, &x) in logits.iter().enumerate() {
            if x > best {
                next = best;
                best = x;
                winner = i;
            } else if x > next {
                next = x;
            }
            max_abs = max_abs.max(f64::from(x.abs()));
        }
        Margin { winner, margin: f64::from(best) - f64::from(next), max_abs }
    }

    /// The smallest margin the difference bound `bound` cannot overturn.
    fn threshold(&self, bound: f64) -> f64 {
        2.0 * bound * (1.0 + self.max_abs)
    }

    fn safe(&self, bound: f64) -> bool {
        self.margin > self.threshold(bound)
    }
}

/// Greedy argmax, ties to the lowest id (`greedy` in the root `src/backend.rs`).
fn argmax(logits: &[f32]) -> usize {
    Margin::of(logits).winner
}

fn build_fixture(spec: &FixtureSpec) -> Result<Fixture> {
    let data = (spec.build)();
    let model = Model::parse(&data).map_err(|e| format!("fixture {}: {e}", spec.name))?;
    let record = RECORD_SEQUENCES.iter().chain(spec.own_record).map(|&ids| (ids, false));
    let searched = spec.searched.iter().map(|&ids| (ids, true));
    let mut cases = Vec::new();
    for (index, (ids, searched)) in record.chain(searched).enumerate() {
        let reference = forward(&model, &data, &mut CpuCache::default(), ids)
            .map_err(|e| format!("fixture {}, sequence {index}: the CPU reference failed: {e}", spec.name))?;
        if let Some(i) = reference.iter().position(|v| !v.is_finite()) {
            return Err(format!(
                "fixture {}, sequence {index}: the CPU reference logit {i} is not finite",
                spec.name
            ));
        }
        let margin = Margin::of(&reference);
        cases.push(Case {
            index,
            ids,
            searched,
            argmax_batch: margin.safe(spec.batch_bound.value()),
            argmax_stepped: margin.safe(spec.stepped_bound.value()),
            reference,
        });
    }
    Ok(Fixture {
        name: spec.name,
        data,
        model,
        batch_bound: spec.batch_bound,
        stepped_bound: spec.stepped_bound,
        cases,
    })
}

/// Generate every fixture of [`CONTRACT`] with its CPU reference logits.
pub fn fixtures() -> Result<Vec<Fixture>> {
    FIXTURES.iter().map(build_fixture).collect()
}

fn feed_case<C: Candidate>(candidate: &mut C, ids: &[u32], feed: Feed) -> Result<Vec<f32>> {
    candidate.reset()?;
    match feed {
        Feed::Batch => candidate.feed(ids),
        Feed::Stepped => {
            let mut last = Err("empty token sequence".to_string());
            for &id in ids {
                last = Ok(candidate.feed(&[id])?);
            }
            last
        }
    }
}

#[derive(Default)]
struct Tally {
    max_abs_diff: f64,
    max_scaled_diff: f64,
    max_scaled_diff_quantised_batch: f64,
    argmax_mismatches: u32,
    comparisons: u32,
    failed_comparisons: u32,
    fixtures: u32,
    fixtures_without_candidate: u32,
    /// A forward returned an error: the check did not run to the end.
    forward_errors: u32,
    first_failure: Option<String>,
}

impl Tally {
    fn note(&mut self, sentence: String) {
        if self.first_failure.is_none() {
            self.first_failure = Some(sentence);
        }
    }

    fn fail(&mut self, sentence: String) {
        self.failed_comparisons += 1;
        self.note(sentence);
    }

    fn no_candidate(&mut self, fixture: &Fixture, reason: &str) {
        self.fixtures_without_candidate += 1;
        self.note(format!("fixture {}: the candidate could not be built: {reason}", fixture.name));
    }

    fn compare(&mut self, fixture: &Fixture, case: &Case, feed: Feed, got: Result<Vec<f32>>) {
        self.comparisons += 1;
        let origin = if case.searched { "searched" } else { "record" };
        let at = format!("fixture {}, sequence {} ({origin}), {}", fixture.name, case.index, feed.name());
        let got = match got {
            Ok(got) => got,
            Err(e) => {
                self.forward_errors += 1;
                return self.fail(format!("{at}: the forward failed: {e}"));
            }
        };
        let want = &case.reference;
        if got.len() != want.len() {
            return self.fail(format!("{at}: {} logits returned, {} expected", got.len(), want.len()));
        }
        let bound = fixture.bound(feed);
        // The gate is assert_close_tol of tests/tiny.rs: f32 arithmetic.
        let tol = bound.value() as f32;
        let mut non_finite: Option<(usize, f32)> = None;
        // (scaled, absolute, logit) of the worst logit above the bound.
        let mut worst: Option<(f64, f64, usize)> = None;
        let mut max_scaled = 0.0f64;
        for (i, (&x, &y)) in got.iter().zip(want).enumerate() {
            if !x.is_finite() {
                non_finite.get_or_insert((i, x));
                continue;
            }
            let diff = (x - y).abs();
            let absolute = f64::from(diff);
            let scaled = absolute / (1.0 + f64::from(y.abs()));
            self.max_abs_diff = self.max_abs_diff.max(absolute);
            max_scaled = max_scaled.max(scaled);
            if !(diff <= tol * (1.0 + y.abs())) && worst.is_none_or(|(s, _, _)| scaled > s) {
                worst = Some((scaled, absolute, i));
            }
        }
        match bound {
            Bound::Standard => self.max_scaled_diff = self.max_scaled_diff.max(max_scaled),
            Bound::QuantisedBatch => {
                self.max_scaled_diff_quantised_batch = self.max_scaled_diff_quantised_batch.max(max_scaled)
            }
        }
        if let Some((i, x)) = non_finite {
            return self.fail(format!("{at}: logit {i} is not finite ({x})"));
        }
        let mut reasons = Vec::new();
        if case.argmax(feed) {
            let (got_top, want_top) = (argmax(&got), argmax(want));
            if got_top != want_top {
                self.argmax_mismatches += 1;
                reasons.push(format!("the greedy token is {got_top}, the CPU's is {want_top}"));
            }
        }
        if let Some((scaled, absolute, i)) = worst {
            reasons.push(format!(
                "logit {i} differs by {absolute:.4e}, scaled {scaled:.4e} above {}",
                bound.phrase()
            ));
        }
        if !reasons.is_empty() {
            self.fail(format!("{at}: {}", reasons.join(" and ")));
        }
    }

    fn finish(self) -> StartupCheck {
        let failure = match self.first_failure {
            None if self.comparisons == 0 => Some("no comparison ran".to_string()),
            None => None,
            Some(first) if self.failed_comparisons + self.fixtures_without_candidate > 1 => {
                let mut counts = Vec::new();
                if self.failed_comparisons > 0 {
                    counts.push(format!("{} of {} comparisons failed", self.failed_comparisons, self.comparisons));
                }
                if self.fixtures_without_candidate > 0 {
                    counts.push(format!(
                        "{} of {} fixtures had no candidate",
                        self.fixtures_without_candidate, self.fixtures
                    ));
                }
                Some(format!("{first}; {}", counts.join("; ")))
            }
            Some(first) => Some(first),
        };
        StartupCheck {
            passed: failure.is_none(),
            contract: CONTRACT,
            max_abs_diff: self.max_abs_diff,
            max_scaled_diff: self.max_scaled_diff,
            bound: BOUND,
            max_scaled_diff_quantised_batch: self.max_scaled_diff_quantised_batch,
            bound_quantised_batch: BOUND_QUANTISED_BATCH,
            argmax_mismatches: self.argmax_mismatches,
            comparisons: self.comparisons,
            failure,
            incomplete: self.comparisons == 0 || self.forward_errors > 0 || self.fixtures_without_candidate > 0,
        }
    }
}

/// Run every case of every fixture, batch and stepped, through the
/// candidate that `open` builds for each fixture (dropped before the next
/// fixture is opened). Every comparison runs; the first failure is named.
pub fn run<'f, C: Candidate>(
    fixtures: &'f [Fixture],
    mut open: impl FnMut(&'f Fixture) -> Result<C>,
) -> StartupCheck {
    let mut tally = Tally::default();
    for fixture in fixtures {
        tally.fixtures += 1;
        let mut candidate = match open(fixture) {
            Ok(candidate) => candidate,
            Err(e) => {
                tally.no_candidate(fixture, &e);
                continue;
            }
        };
        for case in &fixture.cases {
            for feed in [Feed::Batch, Feed::Stepped] {
                let got = feed_case(&mut candidate, case.ids, feed);
                tally.compare(fixture, case, feed, got);
            }
        }
    }
    tally.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    const MARGIN_GUARD: f64 = 1.05;

    /// Reproduce the search behind each fixed argmax margin list.
    #[test]
    #[ignore]
    fn print_margin_table() {
        for (spec, f) in FIXTURES.iter().zip(&fixtures().unwrap()) {
            println!(
                "fixture {} (batch bound {:e}, stepped bound {:e})",
                f.name,
                f.batch_bound.value(),
                f.stepped_bound.value()
            );
            let ratio = |m: Margin, bound| m.margin / m.threshold(bound);
            for c in &f.cases {
                let m = Margin::of(&c.reference);
                let origin = if c.searched { "searched" } else { "record" };
                println!("  sequence {} ({origin}) len {}: winner {} margin {:.4} max|logit| {:.4} ratio@2e-2 {:.4} ratio@5e-2 {:.4} argmax batch {} stepped {}",
                    c.index,c.ids.len(),m.winner,m.margin,m.max_abs,ratio(m,BOUND),ratio(m,BOUND_QUANTISED_BATCH),c.argmax_batch,c.argmax_stepped);
            }
            let mut stream = generator::Rng(1);
            let mut taken = 0;
            for i in 0..2000 {
                if taken == spec.searched.len() {
                    break;
                }
                let len = 2 + stream.next_u64() % 11;
                let ids: Vec<_> = (0..len)
                    .map(|_| (stream.next_u64() % generator::VOCAB as u64) as u32)
                    .collect();
                let logits = forward(&f.model, &f.data, &mut CpuCache::default(), &ids).unwrap();
                let m = Margin::of(&logits);
                let r = ratio(m, BOUND_QUANTISED_BATCH);
                let take = r > MARGIN_GUARD;
                if take {
                    assert_eq!(ids, spec.searched[taken], "{} trial {i}", f.name);
                    taken += 1;
                }
                println!("  search trial {i}: len {len} ratio@2e-2 {:.4} ratio@5e-2 {r:.4} taken {take} ids {ids:?}", ratio(m,BOUND));
            }
            assert_eq!(taken, spec.searched.len(), "{}", f.name);
        }
    }

    #[test]
    fn margin_and_argmax_follow_greedy() {
        let m = Margin::of(&[1.0, 3.0, 3.0, -4.0]);
        assert_eq!(
            (m.winner, m.margin, m.max_abs),
            (1, 0.0, 4.0),
            "a tie goes to the lowest id, margin 0"
        );
        assert!(!m.safe(BOUND));
        let m = Margin::of(&[0.5, -0.25, 2.0, 1.0]);
        assert_eq!((m.winner, m.margin, m.max_abs), (2, 1.0, 2.0));
        assert_eq!(m.threshold(BOUND), 2.0 * BOUND * 3.0);
        assert!(m.safe(BOUND));
        assert_eq!(argmax(&[-1.0, -1.0]), 0);
    }
}
