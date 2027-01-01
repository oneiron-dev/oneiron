// SPDX-License-Identifier: Apache-2.0
//! A CPU candidate runs the public startup protocol, with controlled changes
//! after projection so each failure is attributable to one comparison.
use super::tiny;
use neon_decode_qwen35_gguf::{forward, startup_check::*, CpuCache, Result};
use std::{collections::BTreeSet, sync::LazyLock};
use Feed::{Batch, Stepped};

static CASES: LazyLock<Vec<Fixture>> = LazyLock::new(|| fixtures().unwrap());
type Position = (&'static str, usize, Feed);
type Edit<'a> = dyn Fn(Position, &mut Vec<f32>) -> Result<()> + 'a;

struct Cpu<'a> {
    fixture: &'a Fixture,
    cache: CpuCache,
    resets: usize,
    edit: &'a Edit<'a>,
}

impl Candidate for Cpu<'_> {
    fn reset(&mut self) -> Result<()> {
        self.cache = CpuCache::default();
        self.resets += 1;
        Ok(())
    }

    fn feed(&mut self, ids: &[u32]) -> Result<Vec<f32>> {
        let f = self.fixture;
        let mut row = forward(&f.model, &f.data, &mut self.cache, ids)?;
        let n = self.resets - 1;
        (self.edit)((f.name, n / 2, [Batch, Stepped][n % 2]), &mut row)?;
        Ok(row)
    }
}

fn cpu<'a>(fixture: &'a Fixture, edit: &'a Edit<'a>) -> Cpu<'a> {
    Cpu {
        fixture,
        cache: CpuCache::default(),
        resets: 0,
        edit,
    }
}

fn measure(edit: impl Fn(Position, &mut Vec<f32>) -> Result<()>) -> StartupCheck {
    let c = run(&CASES, |f| Ok(cpu(f, &edit)));
    assert_eq!(c.comparisons, 34);
    assert_eq!(c.passed, c.failure.is_none());
    assert_eq!(c.contract, CONTRACT);
    assert_eq!((c.bound, c.bound_quantised_batch), (0.02, 0.05));
    c
}

#[test]
fn local_fixtures_borrowed_by_a_cpu_candidate_pass_exactly() {
    let data = fixtures().unwrap();
    let c = run(&data, |f| Ok(cpu(f, &|_, _| Ok(()))));
    drop(data);
    assert!(c.passed && !c.incomplete, "{c:?}");
    assert_eq!(
        (c.failure, c.argmax_mismatches, c.comparisons),
        (None, 0, 34)
    );
    assert_eq!(c.max_abs_diff, 0.);
    assert_eq!(c.max_scaled_diff, 0.);
    assert_eq!(c.max_scaled_diff_quantised_batch, 0.);
    assert_eq!(
        (c.contract, c.bound, c.bound_quantised_batch),
        (CONTRACT, 0.02, 0.05)
    );
}

fn offset(
    delta: f32,
    active: impl Fn(Position) -> bool,
    standard: f64,
    batch: f64,
) -> Option<String> {
    let c = measure(|at, y| {
        if active(at) {
            y[7] += delta * (1. + y[7].abs());
        }
        Ok(())
    });
    assert!(!c.incomplete);
    assert_eq!(c.argmax_mismatches, 0);
    for (got, want) in [
        (c.max_scaled_diff, standard),
        (c.max_scaled_diff_quantised_batch, batch),
    ] {
        assert_eq!(got == 0., want == 0.);
        assert!((got - want).abs() < 1e-6, "{c:?}");
    }
    c.failure
}

#[test]
fn offsets_are_measured_against_their_own_bound() {
    for delta in [0.018, -0.018] {
        assert_eq!(offset(delta, |_| true, 0.018, 0.018), None);
    }
    for d in [0.035, 0.045] {
        let mixed = |(f, _, m)| (f, m) == ("mixed", Batch);
        assert_eq!(offset(d, mixed, 0., f64::from(d)), None);
    }
    let all = offset(0.03, |_| true, 0.03, 0.03).unwrap();
    assert!(all.starts_with("fixture tiny, sequence 0 (record), batch: logit 7 differs by "));
    assert!(all.ends_with("; 24 of 34 comparisons failed"));
    for (name, feed, n) in [
        ("tiny", Batch, 7),
        ("tiny", Stepped, 7),
        ("mixed", Stepped, 10),
    ] {
        let active = |(f, _, m)| (f, m) == (name, feed);
        let reason = offset(0.035, active, 0.035, 0.).unwrap();
        let prefix = format!(
            "fixture {name}, sequence 0 (record), {}: logit 7 differs by ",
            feed.name()
        );
        let suffix =
            format!(", scaled 3.5000e-2 above the bound 2e-2; {n} of 34 comparisons failed");
        assert!(
            reason.starts_with(&prefix) && reason.ends_with(&suffix),
            "{reason}"
        );
    }
    for (at, delta, origin) in [
        (("tiny", 2, Batch), 0.03, "record"),
        (("mixed", 7, Stepped), -0.03, "searched"),
        (("mixed", 5, Batch), 0.06, "record"),
    ] {
        let (name, index, mode) = at;
        let (a, b, end) = if (name, mode) == ("mixed", Batch) {
            (
                0.,
                0.06,
                ", scaled 6.0000e-2 above the quantised batch bound 5e-2",
            )
        } else {
            (0.03, 0., ", scaled 3.0000e-2 above the bound 2e-2")
        };
        let why = offset(delta, |p| p == at, a, b).unwrap();
        let prefix = format!(
            "fixture {name}, sequence {index} ({origin}), {}: logit 7 differs by ",
            mode.name()
        );
        assert!(why.starts_with(&prefix) && why.ends_with(end), "{why}");
    }
}

fn fault(
    at: Position,
    edit: impl Fn(&mut Vec<f32>) -> Result<()>,
    incomplete: bool,
    swaps: u32,
) -> String {
    let c = measure(|p, row| if at == p { edit(row) } else { Ok(()) });
    assert_eq!(c.incomplete, incomplete);
    assert_eq!(c.argmax_mismatches, swaps);
    if swaps == 0 {
        assert_eq!(c.max_abs_diff, 0.);
    }
    c.failure.expect("candidate was admitted")
}

fn fail(_: &mut Vec<f32>) -> Result<()> {
    Err("injected fault: command buffer failed".into())
}

#[test]
fn only_forward_errors_leave_a_run_incomplete() {
    let nan = fault(
        ("mixed", 0, Batch),
        |y| {
            y[7] = f32::NAN;
            Ok(())
        },
        false,
        0,
    );
    assert_eq!(
        nan,
        "fixture mixed, sequence 0 (record), batch: logit 7 is not finite (NaN)"
    );
    let short = fault(
        ("tiny", 1, Batch),
        |y| {
            y.pop();
            Ok(())
        },
        false,
        0,
    );
    assert_eq!(
        short,
        "fixture tiny, sequence 1 (record), batch: 259 logits returned, 260 expected"
    );
    let error = fault(("tiny", 4, Stepped), fail, true, 0);
    assert_eq!(error, "fixture tiny, sequence 4 (record), stepped: the forward failed: injected fault: command buffer failed");

    let case = &CASES[1].cases[6];
    assert!(case.searched && case.argmax_batch);
    let mut ids: Vec<_> = (0..case.reference.len()).collect();
    ids.sort_by(|&a, &b| case.reference[b].total_cmp(&case.reference[a]));
    let swap = |y: &mut Vec<f32>| {
        y.swap(ids[0], ids[1]);
        Ok(())
    };
    let why = fault(("mixed", 6, Batch), swap, false, 1);
    let prefix = format!("fixture mixed, sequence 6 (searched), batch: the greedy token is {}, the CPU's is {} and logit ", ids[1], ids[0]);
    assert!(why.starts_with(&prefix), "{why}");
    assert!(
        why.ends_with("above the quantised batch bound 5e-2"),
        "{why}"
    );
}

#[test]
fn missing_candidates_count_only_attempted_comparisons() {
    let refused = "device creation refused";
    let offline = "no Metal device available on this machine";
    for (tiny, mixed, comparisons, failure) in [
        (Ok(()), Err(offline), 14, "fixture mixed: the candidate could not be built: no Metal device available on this machine"),
        (Ok(()), Err(refused), 14, "fixture mixed: the candidate could not be built: device creation refused"),
        (Err(refused), Err(refused), 0, "fixture tiny: the candidate could not be built: device creation refused; 2 of 2 fixtures had no candidate"),
        (Err(refused), Ok(()), 20, "fixture tiny: the candidate could not be built: device creation refused; 20 of 20 comparisons failed; 1 of 2 fixtures had no candidate"),
    ] {
        let c = run(&CASES, |f| {
            if f.name == "tiny" {
                tiny?;
                Ok(cpu(f, &|_, _| Ok(())))
            } else {
                mixed?;
                Ok(cpu(f, &|_, row| fail(row)))
            }
        });
        assert!(!c.passed && c.incomplete);
        assert_eq!((c.comparisons, c.failure.as_deref()), (comparisons, Some(failure)));
    }
    let none = run(&[], |f| Ok(cpu(f, &|_, _| Ok(()))));
    assert_eq!(none.failure.as_deref(), Some("no comparison ran"));
    for c in [
        none,
        StartupCheck::failed("the fixtures could not be built".into()),
    ] {
        assert!(c.incomplete && !c.passed);
        assert_eq!((c.contract, c.comparisons), (CONTRACT, 0));
        assert_eq!(
            (c.bound, c.bound_quantised_batch),
            (BOUND, BOUND_QUANTISED_BATCH)
        );
        assert_eq!(
            (c.max_scaled_diff, c.max_scaled_diff_quantised_batch),
            (0., 0.)
        );
    }
}

#[test]
fn startup_contract_includes_both_feed_modes_and_bounds() {
    assert_eq!((BOUND, BOUND_QUANTISED_BATCH), (2e-2, 5e-2));
    assert_eq!(Bound::Standard.value(), BOUND);
    assert_eq!(Bound::QuantisedBatch.value(), BOUND_QUANTISED_BATCH);
    assert_eq!(CONTRACT, "qwen35-metal-vs-cpu/1: every logit finite and |metal-cpu| <= bound*(1+|cpu|), \
        bound 2e-2 for tiny batch and stepped and mixed stepped, 5e-2 for mixed batch (the quantised GEMM); \
        equal greedy argmax where the cpu margin exceeds 2*bound*(1+max|cpu|) at that mode's bound; batch and stepped");
}

#[test]
fn fixture_formats_feed_modes_and_margin_guards_match_the_record() {
    use Bound::{QuantisedBatch, Standard};
    let fixtures = &*CASES;
    assert_eq!(
        fixtures.iter().map(|f| f.name).collect::<Vec<_>>(),
        ["tiny", "mixed"]
    );
    let record = tiny::record_sequences();
    let mixture = tiny::byte_ids(b"abcde");
    const MARGIN_GUARD: f64 = 1.05;

    for (f, batch, records, searched) in [
        (&fixtures[0], Standard, 5, 2),
        (&fixtures[1], QuantisedBatch, 6, 4),
    ] {
        assert_eq!((f.batch_bound, f.stepped_bound), (batch, Standard));
        let h = &f.model.hp;
        let layers: Vec<_> = (0..h.layers).map(|i| h.recurrent(i)).collect();
        assert_eq!(layers, [true, true, true, false]);
        let t = &f.model.tensors;
        for i in 0..3 {
            assert!(t.contains_key(&format!("blk.{i}.ssm_conv1d.weight")));
        }
        for k in ["q", "k", "v", "output"] {
            assert!(t.contains_key(&format!("blk.3.attn_{k}.weight")));
        }
        assert_eq!(f.cases.len(), records + searched);
        let mut safe = [0; 2];
        for (index, case) in f.cases.iter().enumerate() {
            assert_eq!((case.index, case.searched), (index, index >= records));
            assert_eq!(case.reference.len(), tiny::VOCAB);
            if !case.searched {
                assert_eq!(
                    case.ids,
                    record.get(index).map_or(mixture.as_slice(), Vec::as_slice)
                );
            }
            if f.name == "tiny" {
                assert_ne!(case.ids, mixture.as_slice());
            }
            let mut logits =
                forward(&f.model, &f.data, &mut CpuCache::default(), case.ids).unwrap();
            assert_eq!(logits, case.reference);
            logits.sort_by(|a, b| b.total_cmp(a));
            let gap = f64::from(logits[0]) - f64::from(logits[1]);
            let abs = logits[0].abs().max(logits.last().unwrap().abs());
            let ratio = |bound| gap / (2.0 * bound * (1.0 + f64::from(abs)));
            for (slot, mode) in [Batch, Stepped].into_iter().enumerate() {
                let r = ratio(f.bound(mode).value());
                assert_eq!(case.argmax(mode), r > 1.);
                safe[slot] += usize::from(r > MARGIN_GUARD);
            }
            if case.searched {
                assert!(case.ids.len() >= 2 && case.argmax_batch && case.argmax_stepped);
                assert!(ratio(BOUND_QUANTISED_BATCH) > MARGIN_GUARD);
            }
        }
        assert!(safe.into_iter().all(|n| n >= 4), "{} {safe:?}", f.name);
    }
    let kinds = |f: &Fixture| {
        f.model
            .tensors
            .values()
            .map(|t| t.kind)
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(kinds(&fixtures[0]), BTreeSet::from([0, 1]));
    assert_eq!(fixtures[0].model.tensors["token_embd.weight"].kind, 1);
    assert_eq!(
        kinds(&fixtures[1]),
        BTreeSet::from([0, 1, 8, 12, 13, 14, 30])
    );
    let t = &fixtures[1].model.tensors;
    for (key, kind) in [
        ("blk.0.attn_qkv.weight", 13),
        ("blk.1.ssm_beta.weight", 8),
        ("blk.2.ffn_gate.weight", 12),
        ("blk.3.attn_q.weight", 12),
        ("blk.3.attn_v.weight", 14),
        ("blk.0.ffn_up.weight", 30),
        ("blk.0.ffn_gate.weight", 1),
    ] {
        assert_eq!(t[key].kind, kind, "{key}");
    }
}
