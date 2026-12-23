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

/// The per-logit bound of every path but the quantised batch one: the
/// tolerance of the recorded Mac tests in tests/tiny.rs, lines 699 and 706
/// (`metal_forward_matches_cpu`, `tiny()` batch and stepped, `2e-2`) and
/// line 406 (`packed_mixed_weights_match_expanded_f32`, the mixture
/// stepped, `0.02`).
pub const BOUND: f64 = 2e-2;

/// The per-logit bound of the quantised fixture `mixed` in batch mode (the
/// `q35_gemm64` GEMM path): the tolerance of the recorded Mac test
/// `packed_mixed_weights_match_expanded_f32`, tests/tiny.rs line 402
/// (`0.05`, batch). Set it to [`BOUND`] once the reference Mac measures
/// that path under `2e-2`.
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

/// `byte_ids(b"abcde")`, the sequence of the recorded Mac test
/// `packed_mixed_weights_match_expanded_f32` (tests/tiny.rs line 392): the
/// only mixture sequence with a Mac measurement.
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
    use std::collections::BTreeSet;
    use std::sync::OnceLock;

    /// Trials the margin search may draw before it gives up.
    const SEARCH_TRIALS: usize = 2000;
    /// A margin counts as robustly safe only when it exceeds its threshold by
    /// more than this factor, so a last-bit difference of another machine's
    /// libm (about 1e-6 relative) cannot change a searched list or a count.
    const MARGIN_GUARD: f64 = 1.05;
    /// The logit the fault-injecting candidates change.
    const CHANGED_LOGIT: usize = 7;
    /// Cases per fixture: tiny 5 record + 2 searched; mixed 5 + "abcde" + 4 searched.
    const COMPARISONS: u32 = 2 * (7 + 10);

    fn shared() -> &'static [Fixture] {
        static FIXTURES: OnceLock<Vec<Fixture>> = OnceLock::new();
        FIXTURES.get_or_init(|| fixtures().expect("fixtures must build"))
    }

    fn fixture(name: &str) -> &'static Fixture {
        shared().iter().find(|f| f.name == name).expect("fixture present")
    }

    fn total_comparisons() -> u32 {
        2 * shared().iter().map(|f| f.cases.len() as u32).sum::<u32>()
    }

    /// The exact CPU path as a candidate.
    struct Cpu<'f> {
        fixture: &'f Fixture,
        cache: CpuCache,
    }

    impl Candidate for Cpu<'_> {
        fn reset(&mut self) -> Result<()> {
            self.cache = CpuCache::default();
            Ok(())
        }

        fn feed(&mut self, ids: &[u32]) -> Result<Vec<f32>> {
            forward(&self.fixture.model, &self.fixture.data, &mut self.cache, ids)
        }
    }

    fn cpu(fixture: &Fixture) -> Result<Cpu<'_>> {
        Ok(Cpu { fixture, cache: CpuCache::default() })
    }

    /// What a faulty candidate does to the comparisons it targets.
    #[derive(Clone, Copy)]
    enum Fault {
        /// Move logit [`CHANGED_LOGIT`] by this scaled amount: `y + s * (1 + |y|)`.
        Offset(f32),
        SwapTopTwo,
        Error,
        NotANumber,
        DropLast,
    }

    /// Which comparisons a faulty candidate changes.
    #[derive(Clone, Copy)]
    enum Target {
        Every,
        /// Every comparison of one fixture in one mode.
        Mode { fixture: &'static str, feed: Feed },
        One { fixture: &'static str, case: usize, feed: Feed },
    }

    /// The CPU path with a fault injected into the targeted comparisons.
    struct Faulty<'f> {
        cpu: Cpu<'f>,
        target: Target,
        fault: Fault,
        /// Comparisons started on this fixture: one reset each, in the
        /// order of `run` (per case: batch, then stepped).
        resets: usize,
    }

    impl Faulty<'_> {
        fn targeted(&self) -> bool {
            let current = self.resets - 1;
            let mode = |feed: Feed| current % 2 == usize::from(feed == Feed::Stepped);
            match self.target {
                Target::Every => true,
                Target::Mode { fixture, feed } => self.cpu.fixture.name == fixture && mode(feed),
                Target::One { fixture, case, feed } => {
                    self.cpu.fixture.name == fixture && current / 2 == case && mode(feed)
                }
            }
        }
    }

    impl Candidate for Faulty<'_> {
        fn reset(&mut self) -> Result<()> {
            self.resets += 1;
            self.cpu.reset()
        }

        fn feed(&mut self, ids: &[u32]) -> Result<Vec<f32>> {
            let mut logits = self.cpu.feed(ids)?;
            if !self.targeted() {
                return Ok(logits);
            }
            match self.fault {
                Fault::Offset(scaled) => {
                    let y = logits[CHANGED_LOGIT];
                    logits[CHANGED_LOGIT] = y + scaled * (1.0 + y.abs());
                }
                Fault::SwapTopTwo => {
                    let first = argmax(&logits);
                    let mut rest = logits.clone();
                    rest[first] = f32::NEG_INFINITY;
                    logits.swap(first, argmax(&rest));
                }
                Fault::Error => return Err("injected fault: command buffer failed".to_string()),
                Fault::NotANumber => logits[CHANGED_LOGIT] = f32::NAN,
                Fault::DropLast => {
                    logits.pop();
                }
            }
            Ok(logits)
        }
    }

    fn faulty_check(target: Target, fault: Fault) -> StartupCheck {
        run(shared(), |fixture| {
            Ok(Faulty { cpu: Cpu { fixture, cache: CpuCache::default() }, target, fault, resets: 0 })
        })
    }

    fn failure(check: &StartupCheck) -> &str {
        assert!(!check.passed);
        check.failure.as_deref().expect("a failed check names its failure")
    }

    /// Deterministic splitmix64 for the margin search.
    struct Stream(u64);

    impl Stream {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
    }

    /// The ratio of a margin to its threshold at `bound`: above 1 is safe.
    fn ratio(m: &Margin, bound: f64) -> f64 {
        m.margin / m.threshold(bound)
    }

    /// One trial of the margin search.
    struct Trial {
        index: usize,
        ids: Vec<u32>,
        margin: Margin,
        taken: bool,
    }

    /// The margin search: splitmix64 from seed 1; each trial draws a length
    /// `2 + r mod 11`, then that many ids `r mod VOCAB`; a trial is taken when
    /// its CPU batch margin over the threshold at `BOUND_QUANTISED_BATCH`
    /// exceeds `MARGIN_GUARD`. Returns every trial examined, up to the
    /// `count`-th one taken.
    fn search(fixture: &Fixture, count: usize) -> Vec<Trial> {
        let vocab = generator::VOCAB as u64;
        let mut stream = Stream(1);
        let mut trials = Vec::new();
        let mut taken = 0;
        for index in 0..SEARCH_TRIALS {
            if taken == count {
                break;
            }
            let len = 2 + (stream.next() % 11) as usize;
            let ids: Vec<u32> = (0..len).map(|_| (stream.next() % vocab) as u32).collect();
            let logits = forward(&fixture.model, &fixture.data, &mut CpuCache::default(), &ids).unwrap();
            let margin = Margin::of(&logits);
            let take = ratio(&margin, BOUND_QUANTISED_BATCH) > MARGIN_GUARD;
            taken += usize::from(take);
            trials.push(Trial { index, ids, margin, taken: take });
        }
        trials
    }

    /// Prints the ratio table behind every argmax flag and every searched
    /// sequence: each case of each fixture, then every trial the margin search
    /// examines up to the last one the fixture takes:
    /// `cargo test -p neon-decode-qwen35-gguf --lib -- --ignored --nocapture print_margin_table`
    #[test]
    #[ignore]
    fn print_margin_table() {
        for (spec, fixture) in FIXTURES.iter().zip(shared()) {
            println!(
                "fixture {} (batch bound {:e}, stepped bound {:e})",
                fixture.name,
                fixture.batch_bound.value(),
                fixture.stepped_bound.value()
            );
            for case in &fixture.cases {
                let m = Margin::of(&case.reference);
                println!(
                    "  sequence {} ({}) len {}: winner {} margin {:.4} max|logit| {:.4} \
                     ratio@2e-2 {:.4} ratio@5e-2 {:.4} argmax batch {} stepped {}",
                    case.index,
                    if case.searched { "searched" } else { "record" },
                    case.ids.len(),
                    m.winner,
                    m.margin,
                    m.max_abs,
                    ratio(&m, BOUND),
                    ratio(&m, BOUND_QUANTISED_BATCH),
                    case.argmax_batch,
                    case.argmax_stepped
                );
            }
            for t in search(fixture, spec.searched.len()) {
                println!(
                    "  search trial {}: len {} ratio@2e-2 {:.4} ratio@5e-2 {:.4} taken {} ids {:?}",
                    t.index,
                    t.ids.len(),
                    ratio(&t.margin, BOUND),
                    ratio(&t.margin, BOUND_QUANTISED_BATCH),
                    t.taken,
                    t.ids
                );
            }
        }
    }

    #[test]
    fn cpu_path_as_its_own_candidate_passes_exactly() {
        let check = run(shared(), cpu);
        assert!(check.passed, "{:?}", check.failure);
        assert_eq!(check.failure, None);
        assert_eq!(check.max_abs_diff, 0.0);
        assert_eq!(check.max_scaled_diff, 0.0);
        assert_eq!(check.max_scaled_diff_quantised_batch, 0.0);
        assert_eq!(check.argmax_mismatches, 0);
        assert_eq!(check.comparisons, total_comparisons());
        assert_eq!(check.comparisons, COMPARISONS);
        assert_eq!(check.contract, CONTRACT);
        assert_eq!((check.bound, check.bound_quantised_batch), (BOUND, BOUND_QUANTISED_BATCH));
        assert!(!check.incomplete);
    }

    #[test]
    fn incomplete_marks_only_a_check_that_could_not_run_to_the_end() {
        let one = |fixture, case, feed| Target::One { fixture, case, feed };
        // Could not run to the end: not kept by the macOS cache.
        let error = faulty_check(one("tiny", 4, Feed::Stepped), Fault::Error);
        assert!(!error.passed && error.incomplete, "forward error");
        let unbuilt = run(shared(), |fixture| {
            if fixture.name == "mixed" { Err("device creation refused".to_string()) } else { cpu(fixture) }
        });
        assert!(!unbuilt.passed && unbuilt.incomplete, "candidate could not be built");
        assert!(run(&[], cpu).incomplete, "nothing ran");
        assert!(StartupCheck::failed("the fixtures could not be built".to_string()).incomplete);
        // Completed failures: the chip's numbers, kept.
        for (what, check) in [
            ("bound", faulty_check(one("tiny", 2, Feed::Batch), Fault::Offset(0.03))),
            ("quantised batch bound", faulty_check(one("mixed", 5, Feed::Batch), Fault::Offset(0.06))),
            ("argmax", faulty_check(one("mixed", 6, Feed::Batch), Fault::SwapTopTwo)),
            ("not finite", faulty_check(one("mixed", 0, Feed::Batch), Fault::NotANumber)),
            ("logit count", faulty_check(one("tiny", 1, Feed::Batch), Fault::DropLast)),
        ] {
            assert!(!check.passed && !check.incomplete, "{what}: {:?}", check.failure);
        }
        // A pass.
        let pass = faulty_check(Target::Every, Fault::Offset(0.018));
        assert!(pass.passed && !pass.incomplete);
    }

    #[test]
    fn offset_above_the_bound_fails_and_names_the_case() {
        let check = faulty_check(Target::One { fixture: "tiny", case: 2, feed: Feed::Batch }, Fault::Offset(0.03));
        let f = failure(&check);
        assert!(f.starts_with("fixture tiny, sequence 2 (record), batch: logit 7 differs by "), "{f}");
        assert!(f.ends_with(", scaled 3.0000e-2 above the bound 2e-2"), "{f}");
        assert_eq!(check.comparisons, COMPARISONS);
        assert_eq!(check.argmax_mismatches, 0);
        assert!((check.max_scaled_diff - 0.03).abs() < 1e-6, "{}", check.max_scaled_diff);
        assert_eq!(check.max_scaled_diff_quantised_batch, 0.0);

        let check =
            faulty_check(Target::One { fixture: "mixed", case: 7, feed: Feed::Stepped }, Fault::Offset(-0.03));
        let f = failure(&check);
        assert!(f.starts_with("fixture mixed, sequence 7 (searched), stepped: logit 7 differs by "), "{f}");
        assert!(f.ends_with("above the bound 2e-2"), "{f}");

        // Every comparison off by 3e-2: all run and are counted, the first is
        // named, and the mixed batch comparisons (bound 5e-2) still pass.
        let check = faulty_check(Target::Every, Fault::Offset(0.03));
        assert_eq!(check.comparisons, COMPARISONS);
        assert_eq!(check.argmax_mismatches, 0);
        let f = failure(&check);
        assert!(f.starts_with("fixture tiny, sequence 0 (record), batch: logit 7 differs by "), "{f}");
        let failed = COMPARISONS - fixture("mixed").cases.len() as u32;
        assert!(f.ends_with(&format!("; {failed} of {COMPARISONS} comparisons failed")), "{f}");
        assert!((check.max_scaled_diff_quantised_batch - 0.03).abs() < 1e-6);
    }

    #[test]
    fn offset_between_the_two_bounds_passes_only_on_the_quantised_batch_path() {
        let between = Fault::Offset(0.035);
        let check = faulty_check(Target::Mode { fixture: "mixed", feed: Feed::Batch }, between);
        assert!(check.passed, "{:?}", check.failure);
        assert_eq!(check.max_scaled_diff, 0.0, "the comparisons held to BOUND are untouched");
        assert!((check.max_scaled_diff_quantised_batch - 0.035).abs() < 1e-6);
        assert!(check.max_scaled_diff_quantised_batch > BOUND && check.max_scaled_diff_quantised_batch < BOUND_QUANTISED_BATCH);

        for (name, feed) in [("mixed", Feed::Stepped), ("tiny", Feed::Batch), ("tiny", Feed::Stepped)] {
            let check = faulty_check(Target::Mode { fixture: name, feed }, between);
            let f = failure(&check);
            let first = format!("fixture {name}, sequence 0 (record), {}: logit 7 differs by ", feed.name());
            assert!(f.starts_with(&first), "{f}");
            let n = fixture(name).cases.len();
            assert!(f.ends_with(&format!(", scaled 3.5000e-2 above the bound 2e-2; {n} of {COMPARISONS} comparisons failed")), "{f}");
            assert_eq!(check.argmax_mismatches, 0);
            assert_eq!(check.max_scaled_diff_quantised_batch, 0.0);
        }
    }

    #[test]
    fn offset_above_the_quantised_batch_bound_fails_and_names_it() {
        let check = faulty_check(Target::One { fixture: "mixed", case: 5, feed: Feed::Batch }, Fault::Offset(0.06));
        let f = failure(&check);
        assert!(f.starts_with("fixture mixed, sequence 5 (record), batch: logit 7 differs by "), "{f}");
        assert!(f.ends_with(", scaled 6.0000e-2 above the quantised batch bound 5e-2"), "{f}");
        assert_eq!(check.argmax_mismatches, 0);
        assert_eq!(check.max_scaled_diff, 0.0);
        assert!((check.max_scaled_diff_quantised_batch - 0.06).abs() < 1e-6);
    }

    #[test]
    fn offset_just_inside_each_bound_passes() {
        for scaled in [0.018, -0.018] {
            let check = faulty_check(Target::Every, Fault::Offset(scaled));
            assert!(check.passed, "{:?}", check.failure);
            assert_eq!(check.argmax_mismatches, 0);
            for max in [check.max_scaled_diff, check.max_scaled_diff_quantised_batch] {
                assert!(max > 0.85 * BOUND && max <= BOUND, "{max}");
            }
        }
        let check = faulty_check(Target::Mode { fixture: "mixed", feed: Feed::Batch }, Fault::Offset(0.045));
        assert!(check.passed, "{:?}", check.failure);
        assert!((check.max_scaled_diff_quantised_batch - 0.045).abs() < 1e-6);
    }

    #[test]
    fn swapped_top_two_logits_fail_on_argmax() {
        let case = &fixture("mixed").cases[6];
        assert!(case.searched && case.argmax_batch, "sequence 6 of mixed is its first searched case");
        let check = faulty_check(Target::One { fixture: "mixed", case: 6, feed: Feed::Batch }, Fault::SwapTopTwo);
        assert_eq!(check.argmax_mismatches, 1);
        let f = failure(&check);
        assert!(f.starts_with("fixture mixed, sequence 6 (searched), batch: the greedy token is "), "{f}");
        assert!(f.contains(&format!(", the CPU's is {} and logit ", argmax(&case.reference))), "{f}");
        assert!(f.ends_with("above the quantised batch bound 5e-2"), "{f}");
    }

    #[test]
    fn forward_error_fails_with_the_error() {
        let check = faulty_check(Target::One { fixture: "tiny", case: 4, feed: Feed::Stepped }, Fault::Error);
        assert_eq!(check.comparisons, COMPARISONS);
        assert_eq!(
            failure(&check),
            "fixture tiny, sequence 4 (record), stepped: the forward failed: injected fault: command buffer failed"
        );
    }

    #[test]
    fn not_a_number_fails() {
        let check = faulty_check(Target::One { fixture: "mixed", case: 0, feed: Feed::Batch }, Fault::NotANumber);
        assert_eq!(failure(&check), "fixture mixed, sequence 0 (record), batch: logit 7 is not finite (NaN)");
        assert_eq!(check.max_abs_diff, 0.0, "every finite logit still matches");
    }

    #[test]
    fn wrong_logit_count_fails() {
        let check = faulty_check(Target::One { fixture: "tiny", case: 1, feed: Feed::Batch }, Fault::DropLast);
        assert_eq!(failure(&check), "fixture tiny, sequence 1 (record), batch: 259 logits returned, 260 expected");
    }

    #[test]
    fn candidate_that_cannot_be_built_fails() {
        let check = run(shared(), |fixture| {
            if fixture.name == "mixed" {
                Err("no Metal device available on this machine".to_string())
            } else {
                cpu(fixture)
            }
        });
        assert_eq!(check.comparisons as usize, 2 * fixture("tiny").cases.len());
        assert_eq!(
            failure(&check),
            "fixture mixed: the candidate could not be built: no Metal device available on this machine"
        );
        let check = run(shared(), |_| Err::<Cpu<'_>, String>("device creation refused".to_string()));
        assert_eq!(check.comparisons, 0);
        assert_eq!(
            failure(&check),
            "fixture tiny: the candidate could not be built: device creation refused; 2 of 2 fixtures had no candidate"
        );
        // Both kinds of failure are counted.
        let check = run(shared(), |fixture| {
            if fixture.name == "tiny" {
                Err("device creation refused".to_string())
            } else {
                Ok(Faulty { cpu: Cpu { fixture, cache: CpuCache::default() }, target: Target::Every, fault: Fault::Error, resets: 0 })
            }
        });
        let n = 2 * fixture("mixed").cases.len();
        assert_eq!(
            failure(&check),
            format!(
                "fixture tiny: the candidate could not be built: device creation refused; {n} of {n} comparisons failed; \
                 1 of 2 fixtures had no candidate"
            )
        );
    }

    #[test]
    fn no_comparison_does_not_pass() {
        let check = run(&[], cpu);
        assert_eq!(check.comparisons, 0);
        assert_eq!(failure(&check), "no comparison ran");
        let failed = StartupCheck::failed("the fixtures could not be built".to_string());
        assert!(!failed.passed);
        assert_eq!((failed.contract, failed.comparisons), (CONTRACT, 0));
        assert_eq!((failed.bound, failed.bound_quantised_batch), (BOUND, BOUND_QUANTISED_BATCH));
        assert_eq!((failed.max_scaled_diff, failed.max_scaled_diff_quantised_batch), (0.0, 0.0));
    }

    /// The shape metal.rs uses: a fallible builder over a local fixture list
    /// returns a candidate that owns a handle borrowing the fixture bytes.
    struct Core<'a> {
        model: Model,
        data: &'a [u8],
    }

    fn build_core<'x>(model: &Model, data: &'x [u8]) -> Result<Core<'x>> {
        Ok(Core { model: model.clone(), data })
    }

    struct CoreCandidate<'a> {
        cache: CpuCache,
        core: Core<'a>,
    }

    impl Candidate for CoreCandidate<'_> {
        fn reset(&mut self) -> Result<()> {
            self.cache = CpuCache::default();
            Ok(())
        }

        fn feed(&mut self, ids: &[u32]) -> Result<Vec<f32>> {
            forward(&self.core.model, self.core.data, &mut self.cache, ids)
        }
    }

    #[test]
    fn run_takes_candidates_that_borrow_a_local_fixture_list() {
        let fixtures = fixtures().expect("fixtures must build");
        let check = run(&fixtures, |fixture| {
            build_core(&fixture.model, &fixture.data).map(|core| CoreCandidate { cache: CpuCache::default(), core })
        });
        drop(fixtures);
        assert!(check.passed, "{:?}", check.failure);
        assert_eq!(check.comparisons, COMPARISONS);
    }

    #[test]
    fn fixtures_hold_the_claimed_layer_kinds_block_formats_and_bounds() {
        let fixtures = shared();
        let names: Vec<&str> = fixtures.iter().map(|f| f.name).collect();
        assert_eq!(names, ["tiny", "mixed"]);
        for f in fixtures {
            let hp = &f.model.hp;
            let recurrent: Vec<bool> = (0..hp.layers).map(|i| hp.recurrent(i)).collect();
            assert_eq!(recurrent, [true, true, true, false], "{}: three GDN layers, then full attention", f.name);
            for i in 0..3 {
                assert!(f.model.tensors.contains_key(&format!("blk.{i}.ssm_conv1d.weight")), "{}", f.name);
            }
            for name in ["blk.3.attn_q.weight", "blk.3.attn_k.weight", "blk.3.attn_v.weight", "blk.3.attn_output.weight"] {
                assert!(f.model.tensors.contains_key(name), "{}: {name}", f.name);
            }
            assert!(f.cases.iter().all(|c| c.reference.len() == generator::VOCAB));
        }
        let kinds = |f: &Fixture| f.model.tensors.values().map(|t| t.kind).collect::<BTreeSet<u32>>();
        let tiny = fixture("tiny");
        assert_eq!(kinds(tiny), BTreeSet::from([0, 1]), "tiny: F32 with an F16 embedding");
        assert_eq!(tiny.model.tensors["token_embd.weight"].kind, 1);
        assert_eq!((tiny.batch_bound, tiny.stepped_bound), (Bound::Standard, Bound::Standard));
        let mixed = fixture("mixed");
        assert_eq!(kinds(mixed), BTreeSet::from([0, 1, 8, 12, 13, 14, 30]));
        assert_eq!((mixed.batch_bound, mixed.stepped_bound), (Bound::QuantisedBatch, Bound::Standard));
        // Packed blocks inside the recurrent layers and the attention layer.
        let t = &mixed.model.tensors;
        assert_eq!(t["blk.0.attn_qkv.weight"].kind, 13, "Q5_K");
        assert_eq!(t["blk.1.ssm_beta.weight"].kind, 8, "Q8_0");
        assert_eq!(t["blk.2.ffn_gate.weight"].kind, 12, "Q4_K");
        assert_eq!(t["blk.3.attn_q.weight"].kind, 12, "Q4_K");
        assert_eq!(t["blk.3.attn_v.weight"].kind, 14, "Q6_K");
        assert_eq!(t["blk.0.ffn_up.weight"].kind, 30, "BF16");
        assert_eq!(t["blk.0.ffn_gate.weight"].kind, 1, "F16");
    }

    #[test]
    fn argmax_comparisons_are_margin_safe_at_their_own_bound() {
        for (spec, f) in FIXTURES.iter().zip(shared()) {
            assert_eq!(f.cases.len(), RECORD_SEQUENCES.len() + spec.own_record.len() + spec.searched.len());
            let mut argmax_cases = [0; 2];
            for case in &f.cases {
                // A fresh CPU forward, independent of the stored reference.
                let logits = forward(&f.model, &f.data, &mut CpuCache::default(), case.ids).unwrap();
                assert_eq!(logits, case.reference, "{} sequence {}", f.name, case.index);
                let m = Margin::of(&logits);
                for (slot, feed) in [Feed::Batch, Feed::Stepped].into_iter().enumerate() {
                    let bound = f.bound(feed).value();
                    let at = format!(
                        "{} sequence {} {}: margin {} against {}",
                        f.name,
                        case.index,
                        feed.name(),
                        m.margin,
                        m.threshold(bound)
                    );
                    assert_eq!(case.argmax(feed), m.safe(bound), "{at}");
                    // Counted only when safe by more than the guard, so that
                    // another libm's last bits cannot lower the count.
                    if case.argmax(feed) && ratio(&m, bound) > MARGIN_GUARD {
                        argmax_cases[slot] += 1;
                    }
                }
                if case.searched {
                    assert!(case.argmax_batch && case.argmax_stepped);
                }
            }
            for (slot, feed) in [Feed::Batch, Feed::Stepped].into_iter().enumerate() {
                assert!(
                    argmax_cases[slot] >= 4,
                    "{} {}: {} argmax cases above the guard",
                    f.name,
                    feed.name(),
                    argmax_cases[slot]
                );
            }
        }
    }

    #[test]
    fn record_sequences_are_those_of_the_recorded_tests() {
        use generator::{byte_id, byte_ids};
        // `seqs()` of tests/tiny.rs.
        let record: Vec<Vec<u32>> = vec![
            vec![byte_id(b'A')],
            byte_ids(b"hello"),
            byte_ids(b"hello world"),
            vec![generator::IM_START_ID, byte_id(b'u'), byte_id(b's'), byte_id(b'e'), byte_id(b'r'), generator::IM_END_ID],
            (0..17u32).map(|i| (i * 37 + 11) % generator::VOCAB as u32).collect(),
        ];
        assert_eq!(RECORD_SEQUENCES.map(<[u32]>::to_vec).to_vec(), record);
        // `packed_mixed_weights_match_expanded_f32` of tests/tiny.rs.
        assert_eq!(MIXTURE_RECORD_SEQUENCE, byte_ids(b"abcde"));
        for f in shared() {
            for (case, ids) in f.cases.iter().zip(RECORD_SEQUENCES) {
                assert_eq!(case.ids, ids);
                assert!(!case.searched);
            }
        }
        let mixed = &fixture("mixed").cases[5];
        assert_eq!((mixed.ids, mixed.searched), (MIXTURE_RECORD_SEQUENCE, false));
        assert!(fixture("tiny").cases.iter().all(|c| c.ids != MIXTURE_RECORD_SEQUENCE));
    }

    /// The hard-coded searched lists stay honest without re-deriving them by
    /// search (a re-run could flip on a trial within 1e-6 of a threshold on
    /// another machine): each must clear the threshold at the largest bound by
    /// more than the guard on the machine that runs the test.
    #[test]
    fn searched_sequences_clear_the_margin_guard() {
        for (spec, f) in FIXTURES.iter().zip(shared()) {
            let searched: Vec<&Case> = f.cases.iter().filter(|c| c.searched).collect();
            assert_eq!(searched.len(), spec.searched.len());
            for case in searched {
                let r = ratio(&Margin::of(&case.reference), BOUND_QUANTISED_BATCH);
                assert!(case.ids.len() >= 2, "{} sequence {}", f.name, case.index);
                assert!(r > MARGIN_GUARD, "{} sequence {}: ratio {r} at 5e-2", f.name, case.index);
            }
        }
    }

    #[test]
    fn margin_and_argmax_follow_greedy() {
        let m = Margin::of(&[1.0, 3.0, 3.0, -4.0]);
        assert_eq!((m.winner, m.margin, m.max_abs), (1, 0.0, 4.0), "a tie goes to the lowest id, margin 0");
        assert!(!m.safe(BOUND));
        let m = Margin::of(&[0.5, -0.25, 2.0, 1.0]);
        assert_eq!((m.winner, m.margin, m.max_abs), (2, 1.0, 2.0));
        assert_eq!(m.threshold(BOUND), 2.0 * BOUND * 3.0);
        assert!(m.safe(BOUND));
        assert_eq!(argmax(&[-1.0, -1.0]), 0);
    }

    #[test]
    fn contract_names_its_version_rule_and_both_bounds() {
        assert_eq!((BOUND, BOUND_QUANTISED_BATCH), (2e-2, 5e-2));
        // The f32 gates equal the literals of the recorded tests (0.02 / 2e-2 and 0.05).
        assert_eq!(BOUND as f32, 0.02f32);
        assert_eq!(BOUND_QUANTISED_BATCH as f32, 0.05f32);
        assert_eq!((Bound::Standard.value(), Bound::QuantisedBatch.value()), (BOUND, BOUND_QUANTISED_BATCH));
        assert!(CONTRACT.starts_with("qwen35-metal-vs-cpu/1: "), "{CONTRACT}");
        for part in [
            "finite".to_string(),
            "|metal-cpu| <= bound*(1+|cpu|)".to_string(),
            format!("bound {BOUND:e} for tiny batch and stepped and mixed stepped"),
            format!("{BOUND_QUANTISED_BATCH:e} for mixed batch"),
            "greedy argmax".to_string(),
            "2*bound*(1+max|cpu|) at that mode's bound".to_string(),
            "batch and stepped".to_string(),
        ] {
            assert!(CONTRACT.contains(&part), "{part}");
        }
    }
}
