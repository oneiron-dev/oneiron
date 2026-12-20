//! The declaration and the pure parts. Each ported rule is a property; each numbered fix of an old file a case.

use crate::forms::{CheckpointPin, FilePin, Measure, RunState, Score};
use crate::pure::{self, CutRow, ProbeRead, Trial};
use crate::{declaration, keys, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{Access, Undo};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn verb(name: &Name) -> core_pack_api::VerbDecl {
    declaration().verbs.into_iter().find(|v| &v.name == name).expect("declared")
}

#[test]
fn the_declaration_is_stable_and_marks_its_keys_and_classes_truly() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "the pin is stable");
    // Check the pack's own keys; verb opening keys are checked separately.
    let opening_keys: BTreeSet<Name> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    let risky: Vec<_> = d
        .keys
        .iter()
        .filter(|k| !opening_keys.contains(&k.name))
        .filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky)
        .map(|k| k.name.clone())
        .collect();
    assert_eq!(risky, vec![keys::SOURCES_OTHERS, keys::DATA_RIGHTS_CONFIRMED], "two risky keys, the rest normal");
    // TRAIN-I4: only start.outside leaves the owner's machines, and it is a send; start declares no money.
    assert!(matches!(verb(&verbs::START_OUTSIDE).access, Access::Write { ref class, .. } if class == &OUTBOUND_SEND));
    assert!(matches!(verb(&verbs::START).access, Access::Write { ref class, undo: Undo::ByVerb { ref verb } } if class == &REVERSIBLE_WORK && verb == &verbs::CANCEL));
    assert!(verb(&verbs::START).money.is_none() && verb(&verbs::START).losses.is_empty() && verb(&verbs::START).ports.is_empty());
    // TRAIN-I2: the power of bind is in no role preset.
    assert!(d.words.role_presets.iter().all(|p| !p.powers.contains(&verbs::BIND)));
    assert!(!d.grant_asked.powers.contains(&verbs::BIND), "the pack never asks the power to bind for itself");
}

/// Rulings 1 and 3: a part of a set stays on the machine that cut it, and the outside start says it is one-way (the
/// port has no stop); a local cancel can reach `gpu.order.cancel` under the pack's own Grant.
#[test]
fn a_set_stays_on_the_machine_that_cut_it_and_the_outside_start_is_one_way() {
    let d = declaration();
    let set = d.kinds.iter().find(|k| k.name == crate::kinds::SET).expect("the kind train.set");
    assert!(!set.travels(), "a part of a set does not travel");
    assert!(matches!(verb(&verbs::START_OUTSIDE).access, Access::Write { undo: Undo::OneWay, .. }), "the outside start is one-way");
    assert!(d.grant_asked.powers.contains(&crate::gpu::ORDER_CANCEL));
}

/// The spec names the base by its digest: the same files in another order give the same spec (the second reading).
#[test]
fn the_same_base_files_in_another_order_give_the_same_spec() {
    let file = |name: &str| crate::forms::FilePin { name: name.into(), bytes: 1, hash: core_pack_api::rows::store::BlobHash::of(name.as_bytes()) };
    let base = crate::forms::CheckpointPin { model: "base/small@1".into(), files: vec![file("a.safetensors"), file("b.json")] };
    let reordered = crate::forms::CheckpointPin { files: base.files.iter().rev().cloned().collect(), ..base.clone() };
    let pin = crate::forms::PartPin { hash: core_pack_api::rows::store::BlobHash::of(b"part"), rows: 1, sources: 1 };
    let run = crate::forms::RunRow {
        seat: crate::forms::Seat::Role { role: "chat".into() },
        started_by: core_pack_api::base::fingerprint::Id::of(crate::pure::PURPOSE_RUN, &[b"a person"]),
        made_at: core_pack_api::rows::scope::Moment(1),
        training: pin.clone(),
        held_out: pin,
        others_joined: Vec::new(),
        runs_on: crate::forms::RunsOn::NotYet,
        base: None,
        recipe: String::new(),
        spec: None,
        state: crate::forms::RunState::Prepared,
        checkpoint: None,
        replaced: None,
        sets: Vec::new(),
        probes: None,
        writes: Vec::new(),
    };
    use crate::body::TrainBody;
    assert_eq!(TrainBody::spec_of(&run, &base, "lora-small", None), TrainBody::spec_of(&run, &reordered, "lora-small", None));
}

/// The lead's group C, line 3 (gpu-jobs' names page, "An order of the scope `train.scope.trainer`"): the trainer's
/// workload names every output to keep (the base's load files, by name) and carries the base pin and the training
/// part's reference in its spec; the held-out part is named nowhere.
#[test]
fn the_trainers_workload_names_its_outputs_and_the_base_and_never_the_held_out_part() {
    let file = |name: &str| crate::forms::FilePin { name: name.into(), bytes: 1, hash: core_pack_api::rows::store::BlobHash::of(name.as_bytes()) };
    let base = crate::forms::CheckpointPin { model: "base/small@1".into(), files: vec![file("model.safetensors"), file("tokenizer.json")] };
    let part = |b: &[u8]| crate::forms::PartPin { hash: core_pack_api::rows::store::BlobHash::of(b), rows: 1, sources: 1 };
    let id = |b: &[u8]| core_pack_api::base::fingerprint::Id::of(crate::pure::PURPOSE_RUN, &[b]);
    let run = crate::forms::RunRow {
        seat: crate::forms::Seat::Role { role: "chat".into() },
        started_by: id(b"a person"),
        made_at: core_pack_api::rows::scope::Moment(1),
        training: part(b"training"),
        held_out: part(b"held out"),
        others_joined: Vec::new(),
        runs_on: crate::forms::RunsOn::Here,
        base: None,
        recipe: String::new(),
        spec: None,
        state: crate::forms::RunState::Prepared,
        checkpoint: None,
        replaced: None,
        sets: vec![id(b"training record"), id(b"held-out record")],
        probes: None,
        writes: Vec::new(),
    };
    let spec = crate::body::TrainBody::spec_of(&run, &base, "lora-small", None);
    let writes = vec![(crate::forms::FileKind::Weights, "adapter_model.safetensors".to_string()), (crate::forms::FileKind::AdapterConfig, "adapter_config.json".to_string())];
    let pin = crate::body::TrainBody::workload_of(&run, spec, &base, "lora-small", crate::forms::gpu::Request { threads: 0, memory_mib: 0, disk_mib: 0, devices: Vec::new(), tools: Vec::new(), whole_machine: false }, &writes);
    assert_eq!(pin.outputs, vec!["adapter_model.safetensors".to_string(), "adapter_config.json".to_string()], "the recipe's files, not the base's");
    let named: crate::forms::TrainerSpec = postcard::from_bytes(&pin.spec).expect("the spec reads as its form");
    assert_eq!((named.spec, named.base, named.training), (spec, base, (run.training.hash, id(b"training record"))));
    let held = run.held_out.hash.to_hex();
    assert!(!pin.args.iter().any(|a| a.contains(&held)) && !pin.spec.windows(32).any(|w| w == run.held_out.hash.0), "the held-out part is named nowhere");
}

/// custody.rs `SourcePin::validate`: a base's revision is immutable and neither part is blank.
#[test]
fn a_base_with_a_moving_or_blank_revision_is_refused() {
    assert!(pure::source_immutable("base/small@1").is_ok());
    for model in ["base/small@main", "base/small@HEAD", "base/small@latest", "base/small@", "@1", "base/small"] {
        assert!(pure::source_immutable(model).is_err(), "{model}");
    }
}

fn row(group: &str, line: &str) -> CutRow {
    CutRow { group: group.as_bytes().to_vec(), line: line.as_bytes().to_vec(), others: None }
}

fn rows_strategy() -> impl Strategy<Value = Vec<CutRow>> {
    prop::collection::vec((0u8..12, 0u8..20), 2..60)
        .prop_map(|pairs| pairs.into_iter().map(|(g, l)| row(&format!("g{g}"), &format!("line {l}"))).collect())
}

proptest! {
    /// The same rows give the same cut in any order (export.rs: the family decides, never the order of arrival).
    #[test]
    fn the_same_rows_cut_the_same_in_any_order(rows in rows_strategy(), permille in 100u16..900) {
        let mut reversed = rows.clone();
        reversed.reverse();
        let none = BTreeSet::new();
        prop_assert_eq!(pure::cut(&rows, permille, &none).ok(), pure::cut(&reversed, permille, &none).ok());
    }

    /// The split groups rows by source: no group is on both sides; no line twice on one side; overlaps are counted.
    #[test]
    fn a_source_stays_on_one_side_and_a_line_once_per_side(rows in rows_strategy(), permille in 100u16..900) {
        let Ok(cut) = pure::cut(&rows, permille, &BTreeSet::new()) else { return Ok(()) };
        // The emitted groups: none on both sides, and each on the side its group hashes to.
        let (train_groups, held_groups): (BTreeSet<_>, BTreeSet<_>) = (cut.training.groups.iter().collect(), cut.held_out.groups.iter().collect());
        prop_assert_eq!(train_groups.intersection(&held_groups).count(), 0);
        prop_assert!(train_groups.iter().all(|g| !pure::held_out(g, permille)) && held_groups.iter().all(|g| pure::held_out(g, permille)));
        for part in [&cut.training, &cut.held_out] {
            let lines: Vec<&[u8]> = part.bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).collect();
            let unique: BTreeSet<&[u8]> = lines.iter().copied().collect();
            prop_assert_eq!(lines.len(), unique.len());
            prop_assert_eq!(lines.len() as u32, part.rows);
        }
        let train: BTreeSet<&[u8]> = cut.training.bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).collect();
        let held: BTreeSet<&[u8]> = cut.held_out.bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).collect();
        prop_assert_eq!(train.intersection(&held).count() as u64, cut.exact_overlaps);
    }

    /// A line holds one row: a line end inside the content never splits it.
    #[test]
    fn a_row_with_line_ends_is_one_line(content in prop::collection::vec(any::<u8>(), 0..64)) {
        let line = pure::line_of(&content);
        prop_assert!(!line.contains(&b'\n'));
    }

    /// The trial wins only with quality not worse within the noise and cost and time strictly lower
    /// (question_trials.rs `wins`); an unknown case or an unknown number never wins.
    #[test]
    fn a_trial_with_an_unknown_case_or_number_never_wins(unknown in 1u64..5, low in -1.0f64..1.0, noise in 0.0f64..0.5) {
        let t = Trial { cases: 10, unknown_cases: unknown, quality_low: Some(low), noise: Some(noise), head_cost: 1.0, incumbent_cost: Some(2.0), head_latency_ms: 1.0, incumbent_latency_ms: 2.0 };
        prop_assert!(!pure::trial_wins(&t));
        let t = Trial { unknown_cases: 0, incumbent_cost: None, ..t };
        prop_assert!(!pure::trial_wins(&t));
    }

    /// Overlap refuses a bind whatever the Owner chooses (TRAIN-I5).
    #[test]
    fn an_overlap_is_never_bound(overlaps in 1u64..100, against in any::<bool>(), better in any::<bool>()) {
        prop_assert_eq!(pure::may_bind(&RunState::Scored { better }, overlaps, against), Err(words::OVERLAP));
    }
}

#[test]
fn a_source_of_other_people_enters_only_while_its_entry_is_on() {
    let mut rows: Vec<CutRow> = (0..20).map(|i| row(&format!("own {i}"), &format!("own line {i}"))).collect();
    rows.push(CutRow { others: Some("notes.note".into()), ..row("theirs", "their line") });
    let off = pure::cut(&rows, 300, &BTreeSet::new()).expect("cuts");
    assert_eq!(off.left_out.get(&words::SOURCE_OFF), Some(&1));
    assert_eq!(off.training.rows + off.held_out.rows, 20);
    let on = pure::cut(&rows, 300, &["notes.note".to_string()].into()).expect("cuts");
    assert_eq!((on.training.rows + on.held_out.rows, on.others_joined.clone()), (21, vec!["notes.note".to_string()]));
}

#[test]
fn a_cut_with_an_empty_side_is_refused() {
    let rows = vec![row("one", "a"), row("one", "b")];
    assert_eq!(pure::cut(&rows, 500, &BTreeSet::new()).err().map(|e| e.0), Some(words::SET_EMPTY));
}

fn file(name: &str, bytes: &[u8]) -> FilePin {
    FilePin { name: name.into(), bytes: bytes.len() as u64, hash: BlobHash::of(bytes) }
}

/// custody.rs `file_name`, `keep_checkpoint`, `verify`: plain relative names, no duplicate, a weight shard.
#[test]
fn a_checkpoint_needs_plain_names_once_each_and_a_weight_shard() {
    let ok = CheckpointPin { model: "m".into(), files: vec![file("model.safetensors", b"w"), file("tokenizer.json", b"t")] };
    assert!(pure::checkpoint_well_formed(&ok).is_ok());
    for bad in ["", "/abs", "a\\b", "a/../b", "a//b", "./a", "a\u{7}"] {
        let pin = CheckpointPin { files: vec![file("model.safetensors", b"w"), file(bad, b"x")], ..ok.clone() };
        assert!(pure::checkpoint_well_formed(&pin).is_err(), "{bad:?}");
    }
    let twice = CheckpointPin { files: vec![file("model.safetensors", b"w"), file("model.safetensors", b"w")], ..ok.clone() };
    assert!(pure::checkpoint_well_formed(&twice).is_err());
    let no_weights = CheckpointPin { files: vec![file("tokenizer.json", b"t")], ..ok.clone() };
    assert!(pure::checkpoint_well_formed(&no_weights).is_err());
    assert_eq!(pure::checkpoint_digest(&ok), pure::checkpoint_digest(&CheckpointPin { files: ok.files.iter().rev().cloned().collect(), ..ok.clone() }), "the digest is of the sorted set");
}

proptest! {
    /// custody.rs `read_pin`: a file is kept only when its length and hash match its pin.
    #[test]
    fn a_file_with_one_byte_changed_does_not_match(bytes in prop::collection::vec(any::<u8>(), 1..256), at in any::<prop::sample::Index>()) {
        let pin = file("model.safetensors", &bytes);
        prop_assert!(pure::file_matches(&pin, &bytes));
        let mut flipped = bytes.clone();
        let i = at.index(flipped.len());
        flipped[i] ^= 1;
        prop_assert!(!pure::file_matches(&pin, &flipped));
        let mut longer = bytes.clone();
        longer.push(0);
        prop_assert!(!pure::file_matches(&pin, &longer));
    }
}

fn probe(id: &str, logits: Vec<f64>) -> ProbeRead {
    let argmax = u64::from(logits[1] > logits[0]);
    ProbeRead { id: id.into(), tokens: [7; 32], logits, argmax }
}

/// parity.rs: tokens, every logit within the tolerance of a finite reference, the same argmax; the coverage is exact,
/// and a tolerance that is not finite matches nothing.
#[test]
fn a_flipped_or_missing_probe_does_not_match() {
    let reference = vec![probe("a", vec![0.1, 0.9]), probe("b", vec![0.8, 0.2])];
    assert_eq!(pure::probes_matched(&reference, &reference, 0.01), 2);
    let flipped = vec![probe("a", vec![0.9, 0.1]), probe("b", vec![0.8, 0.2])];
    assert_eq!(pure::probes_matched(&reference, &flipped, 0.01), 1);
    assert_eq!(pure::probes_matched(&reference, &reference[..1], 0.01), 0, "an export that misses a probe matches none");
    let twice = vec![reference[0].clone(), reference[0].clone(), reference[1].clone()];
    assert_eq!(pure::probes_matched(&reference, &twice, 0.01), 0, "a probe read twice matches none");
    let extra = vec![reference[0].clone(), reference[1].clone(), probe("c", vec![0.5, 0.5])];
    assert_eq!(pure::probes_matched(&reference, &extra, 0.01), 0, "a probe the reference does not hold matches none");
    assert_eq!(pure::probes_matched(&reference, &reference, f64::NAN), 0);
    assert_eq!(pure::probes_matched(&reference, &reference, -1.0), 0);
    let other_tokens = vec![ProbeRead { tokens: [8; 32], ..reference[0].clone() }, reference[1].clone()];
    assert_eq!(pure::probes_matched(&reference, &other_tokens, 0.01), 1);
    let not_finite = vec![probe("a", vec![f64::NAN, 0.9])];
    assert_eq!(pure::probes_matched(&not_finite, &not_finite, 0.01), 0, "a reference that is not finite matches nothing");
}

/// promotion.rs `validate_eval`: the exact checkpoint and split, cases equal to the held-out rows, finite measures.
#[test]
fn a_score_counts_only_for_its_exact_checkpoint_and_held_out_part() {
    let (checkpoint, held_out) = (Id::of(pure::PURPOSE_CHECKPOINT, &[b"c"]), BlobHash::of(b"held"));
    let score = Score { checkpoint, held_out, cases: 6, result: vec![Measure { name: "accuracy".into(), value: 0.9 }], replaced: vec![], probes: 2, probes_matched: 2, passed: true, harness: "h@1".into() };
    assert_eq!(pure::score_counts(&score, checkpoint, held_out, 6), Ok(()));
    assert_eq!(pure::score_counts(&score, Id::of(pure::PURPOSE_CHECKPOINT, &[b"d"]), held_out, 6), Err(words::NOT_THIS_RESULT));
    assert_eq!(pure::score_counts(&score, checkpoint, BlobHash::of(b"other"), 6), Err(words::NOT_THIS_RESULT));
    assert_eq!(pure::score_counts(&score, checkpoint, held_out, 5), Err(words::NOT_THIS_RESULT));
    let nan = Score { result: vec![Measure { name: "accuracy".into(), value: f64::NAN }], ..score.clone() };
    assert_eq!(pure::score_counts(&nan, checkpoint, held_out, 6), Err(words::NOT_FINITE), "intent #8773: not finite is refused, not null");
}

#[test]
fn a_bind_settles_from_the_seat_and_an_unbind_puts_back_only_while_the_seat_names_it() {
    assert_eq!(pure::settle_binding(true, true), RunState::Bound);
    assert_eq!(pure::settle_binding(false, true), RunState::Scored { better: true });
    let offer = pure::offer_of(Id::of(pure::PURPOSE_CHECKPOINT, &[b"c"]));
    let old = vec!["stock".to_string()];
    assert_eq!(pure::unbind_value(std::slice::from_ref(&offer), &offer, &old), Some(old.clone()));
    assert_eq!(pure::unbind_value(&["someone else's".to_string()], &offer, &old), None);
    assert_eq!(pure::may_bind(&RunState::Scored { better: false }, 0, false), Err(words::NOT_BETTER));
    assert_eq!(pure::may_bind(&RunState::Scored { better: false }, 0, true), Ok(()), "the Owner's explicit choice");
    assert_eq!(pure::may_bind(&RunState::Returned, 0, true), Err(words::WRONG_STATE));
}

proptest! {
    /// calibration.rs: the fitted temperature is positive and finite, never worse than T=1 on the training side, and
    /// T=1 wins a tie; Brier and ECE lie in [0, 1].
    #[test]
    fn the_fitted_temperature_is_positive_finite_and_never_worse_than_one(rows in prop::collection::vec(((-8.0f64..8.0, -8.0f64..8.0), any::<bool>()), 1..40)) {
        let rows: Vec<([f64; 2], bool)> = rows.into_iter().map(|((a, b), yes)| ([a, b], yes)).collect();
        let fit = crate::calibration::fit(&rows);
        prop_assert!(fit.temperature.is_finite() && fit.temperature > 0.0);
        prop_assert!(fit.mean_nll <= fit.uncalibrated_mean_nll);
        let probabilities: Vec<(f64, bool)> = rows.iter().map(|(l, y)| (crate::calibration::yes_probability(*l, fit.temperature), *y)).collect();
        let (brier, ece) = crate::calibration::metrics(&probabilities);
        prop_assert!((0.0..=1.0).contains(&brier) && (0.0..=1.0).contains(&ece));
    }
}

#[test]
fn rows_with_no_margin_keep_the_neutral_temperature() {
    let fit = crate::calibration::fit(&[([0.5, 0.5], true), ([1.0, 1.0], false)]);
    assert_eq!(fit.temperature, 1.0);
}

/// The lead's group B, line 10: one ceiling over the bytes a cut collects, the escaped form counted, checked while
/// collecting: lines whose raw bytes fit are refused when their escaped form passes it, by the ceiling's name.
#[test]
fn the_bytes_a_cut_collects_are_counted_escaped_and_refused_past_the_ceiling_by_its_name() {
    use crate::pure::{Collected, SET_BYTES_MAX};
    let half = vec![b'\\'; (SET_BYTES_MAX / 4) as usize];
    let mut collected = Collected::default();
    assert!(collected.add(&half).is_ok(), "a quarter of the ceiling raw is half of it escaped, with its line end");
    let (word, why) = collected.add(&half).expect_err("the escaped bytes pass the ceiling");
    assert_eq!(word, crate::words::TOO_LARGE);
    assert!(why.contains("SET_BYTES_MAX"), "{why}");
}

mod timeline {
    //! The cases of old `crates/oneiron/tests/training_data_timeline.rs`: a restart names its reason and an earlier
    //! checkpoint; a phase that goes on starts where a completed one ended, never after a failed one; a mixture
    //! names each source with a finite weight, not all zero; planned phases start at rising steps.
    use crate::timeline::*;
    use std::collections::BTreeMap;

    fn mixture(weight: f64) -> MixturePin {
        MixturePin { definition: [1; 32], weights: BTreeMap::from([("notes.note".to_string(), weight)]) }
    }
    fn at(step: u64) -> TrainingBoundary {
        TrainingBoundary { step, tokens: step * 100 }
    }
    fn phase(from: u64, to: u64, outcome: PhaseOutcome) -> ExecutedPhase {
        ExecutedPhase { from: at(from), to: at(to), mixture: mixture(1.0), parent: None, outcome }
    }
    fn restart(from: u64, reason: &str, parent_step: u64) -> ExecutedPhase {
        ExecutedPhase { parent: Some(ParentCheckpoint { step: parent_step, hash: [2; 32], reason: reason.into() }), ..phase(from, from + 10, PhaseOutcome::Completed) }
    }
    fn of(executed: Vec<ExecutedPhase>) -> DataTimeline {
        DataTimeline { planned: Vec::new(), executed }
    }

    #[test]
    fn a_mixture_change_and_a_restart_with_its_reason_are_kept() {
        let timeline = of(vec![phase(0, 10, PhaseOutcome::Completed), phase(10, 20, PhaseOutcome::Failed), restart(15, "loss spiked", 10)]);
        assert_eq!(timeline.validate(), Ok(()));
    }

    #[test]
    fn a_restart_without_a_reason_or_from_a_later_checkpoint_is_refused() {
        assert!(of(vec![phase(0, 10, PhaseOutcome::Completed), restart(10, "  ", 5)]).validate().is_err());
        assert!(of(vec![phase(0, 10, PhaseOutcome::Completed), restart(10, "why", 11)]).validate().is_err());
    }

    #[test]
    fn a_phase_that_goes_on_after_a_failed_one_or_from_elsewhere_is_refused() {
        assert!(of(vec![phase(0, 10, PhaseOutcome::Failed), phase(10, 20, PhaseOutcome::Completed)]).validate().is_err());
        assert!(of(vec![phase(0, 10, PhaseOutcome::Completed), phase(11, 20, PhaseOutcome::Completed)]).validate().is_err());
        assert!(of(vec![phase(1, 10, PhaseOutcome::Completed)]).validate().is_err(), "the first phase starts at the run's start");
        assert!(of(vec![phase(10, 5, PhaseOutcome::Completed)]).validate().is_err(), "a phase ends at or after its start");
        assert!(of(vec![]).validate().is_err(), "at least one executed phase");
    }

    #[test]
    fn a_mixture_of_zero_or_unnamed_or_not_finite_weights_and_planned_phases_out_of_order_are_refused() {
        for bad in [mixture(0.0), mixture(f64::NAN), mixture(-1.0), MixturePin { weights: BTreeMap::from([(" ".to_string(), 1.0)]), ..mixture(1.0) }] {
            assert!(of(vec![ExecutedPhase { mixture: bad, ..phase(0, 10, PhaseOutcome::Completed) }]).validate().is_err());
        }
        let planned = vec![PlannedPhase { from: at(10), mixture: mixture(1.0) }, PlannedPhase { from: at(10), mixture: mixture(1.0) }];
        assert!(DataTimeline { planned, executed: vec![phase(0, 10, PhaseOutcome::Completed)] }.validate().is_err());
    }
}

/// The old ask: a role's result is shown only at zero overlap, with its custody and score passed on the run's
/// harness, with eight measures at most (sorted by name) and the rest counted; a question's head is not shown.
#[test]
fn a_result_is_shown_for_binding_only_when_every_check_passed_with_eight_measures_at_most() {
    use crate::forms::Seat;
    let measures: Vec<Measure> = (0..11).rev().map(|i| Measure { name: format!("m{i:02}"), value: f64::from(i) }).collect();
    let score = Score { checkpoint: Id::of(pure::PURPOSE_CHECKPOINT, &[b"c"]), held_out: BlobHash::of(b"h"), cases: 3, result: measures, replaced: vec![], probes: 1, probes_matched: 1, passed: true, harness: "h@1".into() };
    let role = Seat::Role { role: "chat".into() };
    let shown = pure::shown_for_binding(&role, 0, true, &score, "h@1").expect("shown");
    assert_eq!((shown.measures.len(), shown.more, shown.measures[0].name.as_str()), (8, 3, "m00"));
    assert!(pure::shown_for_binding(&role, 1, true, &score, "h@1").is_none(), "an overlap");
    assert!(pure::shown_for_binding(&role, 0, false, &score, "h@1").is_none(), "a failed custody");
    assert!(pure::shown_for_binding(&role, 0, true, &Score { passed: false, ..score.clone() }, "h@1").is_none(), "a score that did not pass");
    assert!(pure::shown_for_binding(&role, 0, true, &score, "h@2").is_none(), "another harness");
    assert!(pure::shown_for_binding(&Seat::Question { question: "q".into() }, 0, true, &score, "h@1").is_none(), "a question's head");
}

mod drafter {
    //! The drafter's comparison (old `models/drafter_evaluator.rs`): the first divergence, and a tie only between the
    //! target's own top two within the tolerance.
    use crate::drafter::*;

    fn pass(phase: &str, ids: &[u32]) -> Pass {
        Pass { phase: phase.into(), ids: ids.to_vec() }
    }

    #[test]
    fn the_first_divergence_is_found_by_pass_and_position_or_as_a_shape() {
        let reference = vec![pass("think", &[1, 2]), pass("answer", &[3, 4, 5])];
        assert_eq!(first_divergence(&reference, &reference), Divergence::None);
        assert_eq!(first_divergence(&reference, &[pass("think", &[1, 2]), pass("answer", &[3, 9, 5])]), Divergence::At { pass: 1, position: 1 });
        assert_eq!(first_divergence(&reference, &[pass("think", &[1, 2]), pass("answer", &[3, 4])]), Divergence::Shape, "a shorter pass");
        assert_eq!(first_divergence(&reference, &[pass("plan", &[1, 2]), pass("answer", &[3, 4, 5])]), Divergence::Shape, "another phase");
        assert_eq!(first_divergence(&reference, &reference[..1]), Divergence::Shape, "a pass missing");
    }

    #[test]
    fn a_tie_is_allowed_only_between_the_targets_top_two_within_the_tolerance() {
        assert!(allowed_tie((7, 1.00, 9, 0.99), 7, 9, 0.05));
        assert!(allowed_tie((9, 1.00, 7, 0.99), 7, 9, 0.05), "either order");
        assert!(!allowed_tie((7, 1.00, 9, 0.80), 7, 9, 0.05), "past the tolerance");
        assert!(!allowed_tie((7, 1.00, 8, 0.99), 7, 9, 0.05), "not the top two");
        assert!(!allowed_tie((7, 1.00, 7, 1.00), 7, 7, 0.05), "the same token is no tie");
        assert!(!allowed_tie((7, 1.00, 9, 0.99), 7, 9, f64::NAN));
    }
}

mod scoring {
    //! The role's score (old `ai_host/training_pack/role_evaluation.rs`): "passed" is the plan's criterion; a zero
    //! margin is a miss; one finite margin per row, naming it; the temperature is fitted on the training side only.
    use crate::scoring::*;

    #[test]
    fn passed_is_the_plans_criterion_and_a_zero_margin_is_a_miss() {
        let held = [1.0, 0.0, -0.5, 2.0];
        let none = role_score(&[], &held, Criterion::default(), false).expect("scored");
        assert_eq!((none.accuracy, none.passed), (0.5, true), "no floor is implicit");
        let floor = role_score(&[], &held, Criterion::new(Some(0.6)).expect("a floor"), false).expect("scored");
        assert!(!floor.passed);
        assert!(Criterion::new(Some(1.5)).is_err() && Criterion::new(Some(f64::NAN)).is_err());
        assert!(role_score(&[], &[], Criterion::default(), false).is_none());
    }

    /// Old `role_evaluation.rs` lines 578 to 591: finite margins whose sum overflows are refused, not scored infinite.
    #[test]
    fn finite_margins_whose_sum_overflows_are_not_scored() {
        assert!(role_score(&[], &[f64::MAX, f64::MAX], Criterion::default(), false).is_none());
    }

    #[test]
    fn each_margin_names_its_row_and_is_finite() {
        let rows = [[1u8; 32], [2u8; 32]];
        let read = vec![MarginRead { row: [1; 32], margin: 0.3 }, MarginRead { row: [2; 32], margin: -0.1 }];
        assert_eq!(part_margins(&read, &rows), Ok(vec![0.3, -0.1]));
        assert!(part_margins(&read[..1], &rows).is_err(), "a margin missing");
        assert!(part_margins(&[read[1].clone(), read[0].clone()], &rows).is_err(), "out of order");
        assert!(part_margins(&[read[0].clone(), MarginRead { row: [2; 32], margin: f64::INFINITY }], &rows).is_err());
    }

    #[test]
    fn a_probability_seat_fits_its_temperature_on_the_training_margins_only() {
        let training = [3.0, 2.5, 4.0, -0.5];
        let a = role_score(&training, &[1.0, -1.0], Criterion::default(), true).expect("scored");
        let b = role_score(&training, &[9.0, -9.0], Criterion::default(), true).expect("scored");
        assert_eq!(a.calibration.map(|c| c.0), b.calibration.map(|c| c.0), "the held-out margins do not move the temperature");
        assert!(role_score(&training, &[1.0], Criterion::default(), false).expect("scored").calibration.is_none());
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 03d4a83dbec9d8fce48d0cf7bea9a3b7888daef49e58b7a2ab69bb4e2f96bccb",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
