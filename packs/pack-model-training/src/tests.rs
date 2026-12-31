//! The declaration and the pure parts. Each ported rule is a property; each numbered fix of an old file a case.

use crate::forms::{CheckpointPin, FilePin, Measure, RunState, Score};
use crate::pure::{self, CutRow, ProbeRead, Trial};
use crate::{declaration, keys, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::setting::{SeatSlotPrevious, Value};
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
    assert_eq!(risky, vec![keys::DATA_RIGHTS_CONFIRMED], "one risky key, the rest normal");
    // TRAIN-I4: only start.outside leaves the owner's machines, and it is a send; start declares no money.
    assert!(matches!(verb(&verbs::START_OUTSIDE).access, Access::Write { ref class, .. } if class == &OUTBOUND_SEND));
    assert!(matches!(verb(&verbs::START).access, Access::Write { ref class, undo: Undo::ByVerb { ref verb } } if class == &REVERSIBLE_WORK && verb == &verbs::CANCEL));
    assert!(verb(&verbs::START).money.is_none() && verb(&verbs::START).losses.is_empty() && verb(&verbs::START).ports.is_empty());
    // TRAIN-I2: the power of bind is in no role preset.
    assert!(d.words.role_presets.iter().all(|p| !p.powers.contains(&verbs::BIND)));
    assert!(!d.grant_asked.powers.contains(&verbs::BIND), "the pack never asks the power to bind for itself");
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
        receipt: None,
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

    /// Whatever the seat held before a bind, an absence too, the undo gives back that very value, and only while the
    /// seat names the bound offer alone.
    #[test]
    fn an_undo_gives_back_what_the_seat_held_and_only_while_it_names_the_result(
        held in prop_oneof![
            Just(SeatSlotPrevious::SlotAbsent),
            Just(SeatSlotPrevious::RoleAbsent),
            prop::collection::vec("[a-c]{1,2}".prop_map(Value::Text), 0..4)
                .prop_map(SeatSlotPrevious::Offers),
        ],
        seat in prop::collection::vec(prop_oneof![Just("train/ab"), Just("other")], 0..3),
    ) {
        let now: Vec<String> = seat.iter().map(|name| name.to_string()).collect();
        let back = pure::unbind_value(&now, "train/ab", &held);
        prop_assert_eq!(back, (seat == ["train/ab"]).then_some(held));
    }
}

/// The setting this name speaks of is gone (`train.sources.others`): another writer's readable row enters as the
/// caller's own do, with nothing switched on, and its source is named in the cut.
#[test]
fn a_source_of_other_people_enters_only_while_its_entry_is_on() {
    let mut rows: Vec<CutRow> = (0..20).map(|i| row(&format!("own {i}"), &format!("own line {i}"))).collect();
    let own = pure::cut(&rows, 300, &BTreeSet::new()).expect("cuts");
    assert_eq!(own.training.rows + own.held_out.rows, 20);
    assert!(own.others_joined.is_empty(), "the caller's own rows name nobody else's source");
    let theirs: BTreeSet<String> = ["notes.note".to_string()].into();
    rows.push(CutRow { others: Some(theirs.into()), ..row("theirs", "their line") });
    let with = pure::cut(&rows, 300, &BTreeSet::new()).expect("cuts");
    assert_eq!(with.left_out.len(), 0, "no row is left out for whose it is");
    assert_eq!(with.training.rows + with.held_out.rows, 21);
    assert_eq!(with.others_joined, vec!["notes.note".to_string()]);
    let holding = |part: &pure::Side| {
        let lines = part.bytes.split(|b| *b == b'\n');
        lines.filter(|line| *line == b"their line").count()
    };
    let held = holding(&with.training) + holding(&with.held_out);
    assert_eq!(held, 1, "their words are in one part, once");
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

mod scoring {
    //! The role's score (old `ai_host/training_pack/role_evaluation.rs`): "passed" is the plan's criterion; a zero
    //! margin is a miss; the temperature is fitted on the training side only.
    use crate::scoring::*;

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
        "0.16.0 75853fef8cf390a440e8e6bd16161d1755bcfef230a6525232eaa143f26f456c",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

/// What a start by a skill adds when it names files of the machine's own disk or its checkpoints (`OnDisk`): a start of
/// its own form after the bytes of a start by a skill, and a field at the end of the trainer's spec, of the pin and of
/// the inputs' answer. Each is left out when it is empty, so a start that names nothing there has the bytes and the spec
/// of before; one that is begun is read whole or not at all.
mod on_disk_forms {
    use crate::forms::{
        Base, CheckpointPin, Destination, DiskData, DiskStart, FileKind, FilePin, InputsSeen, Layout,
        OnDisk, PinDispatchArgs, PinnedPlan, PinnedVersion, ProbePlan, RunsOn, SkillStart, StartArgs,
        StartInput, StartPlan, TrainerSpec, gpu,
    };
    use crate::pure;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::store::BlobHash;
    use proptest::prelude::*;
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    fn id(of: &[u8]) -> Id {
        Id::of(pure::PURPOSE_RUN, &[of])
    }

    fn plan() -> StartPlan {
        StartPlan {
            argv: ["python3", "count.py", "settings.json"].map(String::from).to_vec(),
            settings: b"{\"to\":3}".to_vec(),
            base: Base::Scratch,
            layout: Layout {
                nodes: 1,
                processes: 1,
                rows: "rows.jsonl".into(),
                settings: "settings.json".into(),
                base: None,
            },
            resources: gpu::Request {
                threads: 1,
                memory_mib: 64,
                disk_mib: 64,
                devices: Vec::new(),
                tools: Vec::new(),
                whole_machine: false,
            },
            placement: Vec::new(),
            destination: Destination::Here,
            evaluation: ProbePlan {
                harness: "count/exact@1".into(),
                settings: Vec::new(),
                cases: Vec::new(),
            },
            writes: vec![(FileKind::Weights, "count.safetensors".into())],
        }
    }

    fn pinned() -> PinnedPlan {
        let version = |of: &[u8], hash: &str| PinnedVersion {
            version: id(of),
            hash: hash.repeat(64),
        };
        let entry = FilePin {
            name: "count.py".into(),
            bytes: 3,
            hash: BlobHash::of(b"pass"),
        };
        PinnedPlan {
            skill: version(b"skill", "a"),
            program: version(b"program", "b"),
            entry,
            plan: plan(),
        }
    }

    fn on_disk_strategy() -> impl Strategy<Value = OnDisk> {
        let pin = ("[a-z]{1,8}\\.bin", any::<u64>(), any::<[u8; 32]>()).prop_map(|(name, bytes, hash)| {
            FilePin {
                name,
                bytes,
                hash: BlobHash(hash),
            }
        });
        let fetch = prop::option::of("https://[a-z]{1,8}\\.example/[a-z]{1,8}");
        let data = ("/[a-z]{1,8}/[a-z]{1,8}", prop::collection::vec(pin, 1..4), fetch)
            .prop_map(|(folder, files, fetch)| DiskData { folder, files, fetch });
        let checkpoints = prop::collection::vec("[a-z]{1,8}\\.ckpt", 0..3);
        (prop::option::of(data), checkpoints)
            .prop_map(|(data, checkpoints)| OnDisk { data, checkpoints })
            .prop_filter("names something", |on_disk| {
                on_disk.data.is_some() || !on_disk.checkpoints.is_empty()
            })
    }

    fn bytes(value: &impl Serialize) -> Vec<u8> {
        postcard::to_allocvec(value).expect("plain data")
    }

    /// Read to its very end, or not at all.
    fn whole<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
        match postcard::take_from_bytes(bytes) {
            Ok((value, [])) => Some(value),
            _ => None,
        }
    }

    /// The bytes of a form with its trailing field are those without it, then the field's; without it, they read back
    /// as the form without it, and no cut of the field reads back as the whole.
    fn trails<T>(without: &T, with: &T)
    where
        T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let (before, after) = (bytes(without), bytes(with));
        assert!(after.len() > before.len() && after.starts_with(&before));
        assert_eq!(whole::<T>(&before).as_ref(), Some(without));
        assert_eq!(whole::<T>(&after).as_ref(), Some(with));
        for end in before.len() + 1..after.len() {
            let cut = postcard::from_bytes::<T>(&after[..end]);
            assert!(cut.is_err(), "a field that is begun is read whole");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// A start that names the disk is a start by a skill, then what it names there: each reads back as its own
        /// form from its bytes and from its words, and a start that names nothing there reads as before.
        #[test]
        fn a_start_names_the_disk_after_the_bytes_of_a_start_by_a_skill(on_disk in on_disk_strategy()) {
            let (run, skill) = (id(b"run"), id(b"skill"));
            let skill = SkillStart { run, skill, program: None, plan: plan() };
            let disk = DiskStart { run, skill: skill.skill, program: None, plan: plan(), on_disk };
            prop_assert!(bytes(&disk).starts_with(&bytes(&skill)));
            type Start = StartInput<StartArgs>;
            let read = |of: &[u8]| postcard::from_bytes::<Start>(of).expect("a start");
            prop_assert_eq!(read(&bytes(&skill)), StartInput::Skill(Box::new(skill.clone())));
            prop_assert_eq!(read(&bytes(&disk)), StartInput::OnDisk(Box::new(disk.clone())));
            let said = |of| serde_json::from_value::<Start>(of).expect("a start");
            let (by_skill, by_disk) = (serde_json::json!(skill), serde_json::json!(disk));
            prop_assert_eq!(said(by_skill), StartInput::Skill(Box::new(skill.clone())));
            prop_assert_eq!(said(by_disk), StartInput::OnDisk(Box::new(disk.clone())));
            let told = on_disk_of(&bytes(&disk));
            prop_assert_eq!(disk.split(), (skill, told));
        }

        /// The trainer's spec, the pin and the inputs' answer: what the disk adds trails each, and is left out when
        /// there is none.
        #[test]
        fn what_the_disk_adds_trails_each_form_and_is_left_out_when_there_is_none(on_disk in on_disk_strategy()) {
            let base = CheckpointPin { model: String::new(), files: Vec::new() };
            let spec = TrainerSpec {
                spec: id(b"spec"),
                training: (BlobHash::of(b"rows"), id(b"record")),
                base: base.clone(),
                recipe: "a".repeat(64),
                plan: Some(pinned()),
                on_disk: None,
            };
            trails(&spec, &TrainerSpec { on_disk: Some(on_disk.clone()), ..spec.clone() });
            let pin = PinDispatchArgs {
                run: id(b"run"),
                runs_on: RunsOn::Here,
                base,
                recipe: "a".repeat(64),
                workload: Some(id(b"workload")),
                probes: None,
                writes: Vec::new(),
                plan: Some(pinned()),
                on_disk: None,
            };
            trails(&pin, &PinDispatchArgs { on_disk: Some(on_disk.clone()), ..pin.clone() });
            if let Some(data) = on_disk.data {
                let (manifest, bytes) = (Vec::new(), Vec::new());
                let seen = InputsSeen { spec: id(b"spec"), manifest, bytes, data: None };
                trails(&seen, &InputsSeen { data: Some(data), ..seen.clone() });
            }
        }

        /// The spec of a plan that names nothing on the disk is the spec of the plan alone; any change of what it names
        /// there is a change of the spec.
        #[test]
        fn the_spec_is_made_of_the_plan_and_of_what_it_names_on_the_disk(on_disk in on_disk_strategy(), at in any::<prop::sample::Index>()) {
            let training = BlobHash::of(b"rows");
            let plan = pinned();
            let alone = pure::spec_of_plan(&training, &plan);
            prop_assert_eq!(pure::spec_of_pinned(&training, &plan, None), alone);
            let spec = pure::spec_of_pinned(&training, &plan, Some(&on_disk));
            prop_assert_ne!(spec, alone);
            let mut changed = on_disk.clone();
            match changed.data.as_mut() {
                Some(data) => {
                    let file = at.index(data.files.len());
                    data.files[file].hash.0[0] ^= 1;
                }
                None => {
                    let name = at.index(changed.checkpoints.len());
                    changed.checkpoints[name].push('x');
                }
            }
            prop_assert_ne!(pure::spec_of_pinned(&training, &plan, Some(&changed)), spec);
        }
    }

    /// What a start's bytes name on the disk, read back from its end.
    fn on_disk_of(start: &[u8]) -> OnDisk {
        let Ok(StartInput::<StartArgs>::OnDisk(disk)) = postcard::from_bytes(start) else {
            panic!("a start that names the disk")
        };
        disk.on_disk
    }
}

/// What a start by a skill adds when it names build steps (`BuildStep`, the build cache's `Step` as it stands): a start
/// of its own form after the bytes of a start that names the disk, and, once each step is keyed and looked up, the
/// pinned steps before the fields of the pin and of the trainer's spec. A start with none has the bytes, the pin, the
/// trainer's spec and the run's spec of before; one with some is read whole or not at all.
mod build_forms {
    use crate::forms::buildcache::{InputValue, NamedInput, ReapiDigest, Step};
    use crate::forms::{
        Base, BuildStart, BuildStep, BuiltSpec, CheckpointPin, Destination, DiskStart, FileKind,
        FilePin, Layout, OnDisk, PinDispatchArgs, PinnedPlan, PinnedStep, PinnedVersion, Pinning,
        ProbePlan, RunsOn, SkillStart, StartArgs, StartInput, StartPlan, StepMade, TOOL,
        TrainerSpec, gpu, request_of,
    };
    use crate::pure;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::store::BlobHash;
    use proptest::prelude::*;
    use serde::Serialize;

    fn id(of: &[u8]) -> Id {
        Id::of(pure::PURPOSE_RUN, &[of])
    }

    fn plan() -> StartPlan {
        StartPlan {
            argv: ["python3", "run.py", "settings.json"].map(String::from).to_vec(),
            settings: b"{\"to\":3}".to_vec(),
            base: Base::Scratch,
            layout: Layout {
                nodes: 1,
                processes: 1,
                rows: "rows.jsonl".into(),
                settings: "settings.json".into(),
                base: None,
            },
            resources: gpu::Request {
                threads: 1,
                memory_mib: 64,
                disk_mib: 64,
                devices: Vec::new(),
                tools: vec![gpu::Tool {
                    name: "python3".into(),
                    version: "3".into(),
                }],
                whole_machine: false,
            },
            placement: Vec::new(),
            destination: Destination::Here,
            evaluation: ProbePlan {
                harness: "run/exact@1".into(),
                settings: Vec::new(),
                cases: Vec::new(),
            },
            writes: vec![(FileKind::Weights, "result.safetensors".into())],
        }
    }

    fn pinned_plan() -> PinnedPlan {
        let version = |of: &[u8], hash: &str| PinnedVersion {
            version: id(of),
            hash: hash.repeat(64),
        };
        let entry = FilePin {
            name: "run.py".into(),
            bytes: 4,
            hash: BlobHash::of(b"pass"),
        };
        PinnedPlan {
            skill: version(b"skill", "a"),
            program: version(b"program", "b"),
            entry,
            plan: plan(),
        }
    }

    /// Steps of a command over files of the program, each with its platform, its outputs and its inputs by digest.
    fn steps_strategy() -> impl Strategy<Value = Vec<BuildStep>> {
        let argv = prop::collection::vec("[a-z0-9./_-]{1,12}", 1..5);
        let env = prop::collection::vec(("[A-Z_]{1,8}", "[a-z0-9/:]{0,8}"), 0..3);
        let platform = prop::collection::vec(("(tool\\.)?[a-z]{1,8}", "[a-z0-9._-]{1,8}"), 0..4);
        let outputs = prop::collection::vec("out/[a-z]{1,8}\\.bin", 1..3);
        let input = ("src/[a-z]{1,8}\\.txt", any::<[u8; 32]>(), any::<u64>());
        let inputs = prop::collection::vec(input, 0..3);
        let step = (argv, env, platform, outputs, inputs, any::<bool>()).prop_map(
            |(argv, env, platform, declared_outputs, inputs, build_again)| {
                let inputs = inputs.into_iter().map(|(name, hash, size_bytes)| NamedInput {
                    name,
                    value: InputValue::Digest(ReapiDigest { hash, size_bytes }),
                });
                let inputs = inputs.collect();
                let step = Step {
                    argv,
                    env,
                    platform,
                    declared_outputs,
                    inputs,
                };
                BuildStep { step, build_again }
            },
        );
        prop::collection::vec(step, 1..4)
    }

    /// Each step keyed, and served by a result of its declared outputs or built, as `served` says.
    fn pinned_steps(steps: &[BuildStep], served: &[bool]) -> Vec<PinnedStep> {
        let pin = |step: &BuildStep, at: usize, served: bool| {
            let key = ReapiDigest {
                hash: [at as u8; 32],
                size_bytes: 140 + at as u64,
            };
            let outputs = step.step.declared_outputs.iter().map(|name| FilePin {
                name: name.clone(),
                bytes: name.len() as u64,
                hash: BlobHash::of(name.as_bytes()),
            });
            let made = match served {
                true => StepMade::Served {
                    result: id(&[at as u8]),
                    outputs: outputs.collect(),
                },
                false => StepMade::Built,
            };
            let step = step.step.clone();
            PinnedStep { step, key, made }
        };
        let at = steps.iter().enumerate();
        let served = |at: usize| served.get(at).copied().unwrap_or(false);
        at.map(|(at, step)| pin(step, at, served(at))).collect()
    }

    fn bytes(value: &impl Serialize) -> Vec<u8> {
        postcard::to_allocvec(value).expect("plain data")
    }

    fn pin() -> PinDispatchArgs {
        PinDispatchArgs {
            run: id(b"run"),
            runs_on: RunsOn::Here,
            base: CheckpointPin {
                model: String::new(),
                files: Vec::new(),
            },
            recipe: "a".repeat(64),
            workload: Some(id(b"workload")),
            probes: Some(plan().evaluation),
            writes: plan().writes,
            plan: Some(pinned_plan()),
            on_disk: None,
        }
    }

    fn trainer_spec() -> TrainerSpec {
        TrainerSpec {
            spec: id(b"spec"),
            training: (BlobHash::of(b"rows"), id(b"record")),
            base: CheckpointPin {
                model: String::new(),
                files: Vec::new(),
            },
            recipe: "a".repeat(64),
            plan: Some(pinned_plan()),
            on_disk: None,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// A start with build steps is a start that names the disk (what names nothing there names none), then the
        /// steps: it reads back as its own form from its bytes and from its words, with or without `on_disk`, and
        /// splits into the start by a skill, what it names on the disk, and its steps.
        #[test]
        fn a_start_with_build_steps_trails_a_start_that_names_the_disk(steps in steps_strategy(), names in any::<bool>()) {
            let (run, skill) = (id(b"run"), id(b"skill"));
            let on_disk = match names {
                true => OnDisk { data: None, checkpoints: vec!["state.ckpt".into()] },
                false => OnDisk::default(),
            };
            let by_skill = SkillStart { run, skill, program: None, plan: plan() };
            let disk = DiskStart {
                run, skill, program: None, plan: plan(), on_disk: on_disk.clone(),
            };
            let build = BuildStart {
                run, skill, program: None, plan: plan(), on_disk, build_steps: steps.clone(),
            };
            prop_assert!(bytes(&build).starts_with(&bytes(&disk)));
            type Start = StartInput<StartArgs>;
            let read = |of: &[u8]| postcard::from_bytes::<Start>(of).expect("a start");
            prop_assert_eq!(read(&bytes(&build)), StartInput::Build(Box::new(build.clone())));
            prop_assert_eq!(read(&bytes(&disk)), StartInput::OnDisk(Box::new(disk.clone())));
            let said = |of| serde_json::from_value::<Start>(of).expect("a start");
            let whole = StartInput::Build(Box::new(build.clone()));
            prop_assert_eq!(said(serde_json::json!(build)), whole);
            if !names {
                let mut words = serde_json::json!(build);
                words.as_object_mut().expect("fields").remove("on_disk");
                prop_assert_eq!(said(words), StartInput::Build(Box::new(build.clone())));
            }
            let told = names.then(|| disk.on_disk.clone());
            prop_assert_eq!(build.split(), (by_skill, told, steps));
        }

        /// The pin and the trainer's spec of a start with no steps are the bytes of before; with steps, each is the
        /// steps, then its fields, read back whole, and no cut of it reads back at all.
        #[test]
        fn the_pin_and_the_trainers_spec_keep_their_bytes_with_no_step_and_read_whole_with_some(steps in steps_strategy(), served in prop::collection::vec(any::<bool>(), 0..4)) {
            let build = pinned_steps(&steps, &served);
            let alone = Pinning::from(pin());
            prop_assert_eq!(alone.bytes(), bytes(&pin()));
            prop_assert_eq!(Pinning::read(&bytes(&pin())), Some(alone));
            let pinning = Pinning { pin: pin(), build: build.clone() };
            let with = pinning.bytes();
            prop_assert_eq!(Pinning::read(&with), Some(pinning.clone()));
            prop_assert_eq!(postcard::from_bytes::<Pinning>(&with).ok(), Some(pinning.clone()));
            let said = serde_json::to_value(&pinning).expect("words");
            prop_assert_eq!(serde_json::from_value::<Pinning>(said).ok(), Some(pinning));
            for end in 0..with.len() {
                prop_assert_eq!(Pinning::read(&with[..end]), None);
            }
            let spec = BuiltSpec { spec: trainer_spec(), build: Vec::new() };
            prop_assert_eq!(spec.bytes(), bytes(&trainer_spec()));
            prop_assert_eq!(BuiltSpec::read(&spec.bytes()), Some(spec));
            let spec = BuiltSpec { spec: trainer_spec(), build };
            let with = spec.bytes();
            prop_assert_eq!(BuiltSpec::read(&with), Some(spec));
            for end in 0..with.len() {
                prop_assert_eq!(BuiltSpec::read(&with[..end]), None);
            }
        }

        /// The spec of a plan with no build step is the spec of before; each step's key and how the cache made it are
        /// part of it.
        #[test]
        fn the_spec_is_made_of_the_plan_and_of_its_build_steps(steps in steps_strategy(), at in any::<prop::sample::Index>()) {
            let training = BlobHash::of(b"rows");
            let plan = pinned_plan();
            let alone = pure::spec_of_pinned(&training, &plan, None);
            prop_assert_eq!(pure::spec_of_built(&training, &plan, None, &[]), alone);
            let build = pinned_steps(&steps, &[]);
            let spec = pure::spec_of_built(&training, &plan, None, &build);
            prop_assert_ne!(spec, alone);
            let step = at.index(build.len());
            let mut keyed = build.clone();
            keyed[step].key.hash[0] ^= 1;
            prop_assert_ne!(pure::spec_of_built(&training, &plan, None, &keyed), spec);
            let served = pinned_steps(&steps, &vec![true; steps.len()]);
            prop_assert_ne!(pure::spec_of_built(&training, &plan, None, &served), spec);
        }
    }

    /// The request of the run's one order is the plan's, with each tool the platform of a step that runs in the unit
    /// names, once; a step the cache serves asks for nothing.
    #[test]
    fn the_request_names_the_tools_of_the_steps_that_run_in_the_unit() {
        let step = |tool: &str, version: &str| BuildStep {
            step: Step {
                argv: vec!["cc".into()],
                platform: vec![
                    (format!("{TOOL}{tool}"), version.into()),
                    ("device".into(), "class-a".into()),
                ],
                declared_outputs: vec!["out/a.bin".into()],
                ..Step::default()
            },
            build_again: false,
        };
        let steps = [step("cc", "14"), step("ld", "2"), step("cc", "14"), step("python3", "3")];
        let build = pinned_steps(&steps, &[false, true, false, false]);
        let resources = plan().resources;
        let asked = request_of(&resources, &build);
        let named = |name: &str, version: &str| gpu::Tool {
            name: name.into(),
            version: version.into(),
        };
        assert_eq!(asked.tools, [named("python3", "3"), named("cc", "14")]);
        let rest = gpu::Request {
            tools: resources.tools.clone(),
            ..asked
        };
        assert_eq!(rest, resources, "the plan's request is otherwise as it was");
        let served = pinned_steps(&steps, &[true; 4]);
        assert_eq!(request_of(&resources, &served), resources);
    }
}

/// The verdict's law (`verdict.rs`): a number judged with the two versions' sides swapped is found the other way round,
/// by every statistic and margin, and a number nobody can judge is unknown, never better, whatever its values.
mod verdict_law {
    use crate::forms::{Better, Found, GoalNumber, Margin, RecordOf, Statistic, Verdict};
    use crate::verdict::{judge_number, verdict};
    use proptest::prelude::*;

    fn statistic() -> impl Strategy<Value = Statistic> {
        let bar = (1u32..500).prop_map(|significance_thousandths| Statistic::MeanUnderBar {
            significance_thousandths,
        });
        prop_oneof![Just(Statistic::Mean), Just(Statistic::Worst), bar]
    }

    fn margin() -> impl Strategy<Value = Margin> {
        prop_oneof![
            Just(Margin::Noise),
            (0u32..2_000).prop_map(Margin::Thousandths)
        ]
    }

    proptest! {
        #[test]
        fn a_verdict_turns_with_its_sides_and_what_cannot_be_judged_is_never_better(
            pairs in prop::collection::vec((-1e6f64..1e6, -1e6f64..1e6), 1..8),
            statistic in statistic(),
            lower in any::<bool>(),
            margin in margin(),
        ) {
            let better = if lower { Better::Lower } else { Better::Higher };
            let name = "held_out_loss".to_string();
            let (of, timed) = (RecordOf::Evaluation, false);
            let number = GoalNumber { of, name, better, timed, margin };
            let (incumbent, challenger): (Vec<f64>, Vec<f64>) = pairs.into_iter().unzip();
            let (was, is) = (incumbent.clone(), challenger.clone());
            let ahead = judge_number(&number, statistic, was.clone(), is.clone(), None);
            let behind = judge_number(&number, statistic, is, was, None);
            let turned = match ahead.found.clone() {
                Found::Better => Found::Worse,
                Found::Worse => Found::Better,
                found => found,
            };
            prop_assert_eq!(turned, behind.found);
            let why = Some("a second process was on the card".to_string());
            let unknown = judge_number(&number, statistic, incumbent, challenger, why);
            let cannot_tell = matches!(unknown.found, Found::Unknown { .. });
            prop_assert!(cannot_tell, "{:?}", unknown.found);
            prop_assert_eq!(verdict(&unknown, &[]), Verdict::Unknown);
            prop_assert_eq!(verdict(&ahead, &[unknown]), Verdict::Unknown);
        }
    }
}

mod drafter {
    use crate::drafter::DrafterVerdict::{Better, NotBetter, Unknown};
    use crate::drafter::*;
    use proptest::prelude::*;

    #[test]
    fn the_exl3_target_needs_both_exact_pins() {
        let mut pin = DrafterTarget {
            model: "vault@1".into(),
            tokenizer: "tokens@2".into(),
            runtime: "exl3".into(),
        };
        assert!(fits_target(&pin, "vault@1", Some("tokens@2")));
        assert!(!fits_target(&pin, "vault@2", Some("tokens@2")));
        assert!(!fits_target(&pin, "vault@1", None));
        assert!(!fits_target(&pin, "vault@1", Some("tokens@1")));
        pin.runtime = "other".into();
        assert!(!fits_target(&pin, "vault@1", Some("tokens@2")));
        pin.runtime = EXL3_DRAFTER_RUNTIME.into();
        pin.tokenizer.clear();
        assert!(!fits_target(&pin, "vault@1", Some("")));
        pin.tokenizer = "tokens@2".into();
        pin.model.clear();
        assert!(!fits_target(&pin, "", Some("tokens@2")));
    }

    #[test]
    fn load_names_are_single_plain_files() {
        assert!(plain_load_file("1-A_b.safetensors"));
        assert!(plain_load_file(&"a".repeat(255)));
        assert!(!plain_load_file(&"a".repeat(256)));
        for bad in ["", "-a", "_a", ".a", "a..b", "a/b", r"a\b", "a b", "aé"] {
            assert!(!plain_load_file(bad), "{bad}");
        }
    }

    fn case(id: &str, source: &str, accepted: f64, quality: f64, divergences: u32) -> DrafterCase {
        DrafterCase {
            case_id: id.into(),
            source_family: source.into(),
            accepted_tokens: accepted,
            quality_score: quality,
            divergences,
            unknown: false,
        }
    }

    #[test]
    fn families_count_once_and_the_divergence_cap_applies_to_each_turn() {
        let candidate = [
            case("a", "book", 2.0, 0.0, 7),
            case("b", "book", 6.0, 1.0, 1),
            case("c", "mail", 6.0, 1.0, 5),
        ];
        let incumbent = candidate.clone().map(|mut c| {
            c.accepted_tokens = 1.0;
            c.quality_score = 0.5;
            c.divergences = 0;
            c
        });
        // Family gains 3 and 5; quality deltas 0 and 0.5 give a lower bound of -0.25.
        let mut config = DrafterEvalConfig::default();
        let NotBetter(mut metrics) = evaluate_drafter_pair(&incumbent, &candidate, &config) else {
            panic!("the quality bound is below zero");
        };
        assert_eq!((metrics.cases, metrics.families), (3, 2));
        assert_eq!(metrics.mean_accepted_gain, 4.0);
        assert_eq!(metrics.accepted_gain_noise, 1.0);
        assert_eq!(metrics.quality_low, -0.25);
        assert_eq!(
            (metrics.divergences_seen, metrics.divergences_followed),
            (13, 13)
        );
        assert_eq!(metrics.seed, EVALUATION_SEED);
        config.not_worse_margin = 0.25;
        config.followed_divergences_max = Some(2);
        metrics.divergences_followed = 5;
        assert_eq!(
            evaluate_drafter_pair(&incumbent, &candidate, &config),
            Better(metrics)
        );
    }

    #[test]
    fn a_tie_or_a_gain_no_larger_than_twice_its_noise_does_not_win() {
        let turns = |a, b| [case("a", "x", a, 1.0, 0), case("b", "y", b, 1.0, 0)];
        let baseline = turns(0.0, 0.0);
        for pair in [turns(0.0, 0.0), turns(1.0, 3.0), turns(0.0, 4.0)] {
            let verdict = evaluate_drafter_pair(&baseline, &pair, &DrafterEvalConfig::default());
            assert!(matches!(verdict, NotBetter(_)));
        }
    }

    proptest! {
        #[test]
        fn swapping_a_uniform_gain_with_equal_quality_turns_the_verdict(
            values in prop::collection::vec((0u16..100, 0u8..100), 2..24),
            gain in 1u16..100,
        ) {
            let before: Vec<_> = values.iter().enumerate().map(|(i, &(tokens, quality))| {
                let family = if i % 2 == 0 { "x" } else { "y" };
                case(&i.to_string(), family, tokens.into(), quality.into(), 0)
            }).collect();
            let mut after = before.clone();
            for turn in &mut after {
                turn.accepted_tokens += f64::from(gain);
            }
            let config = DrafterEvalConfig::default();
            let forward = evaluate_drafter_pair(&before, &after, &config);
            let reverse = evaluate_drafter_pair(&after, &before, &config);
            prop_assert!(matches!(forward, Better(_)));
            prop_assert!(matches!(reverse, NotBetter(_)));
        }
    }

    #[test]
    fn a_missing_pair_or_an_unknown_score_cannot_elect_a_drafter() {
        let turns = [case("a", "x", 0.0, 1.0, 0), case("b", "y", 0.0, 1.0, 0)];
        let config = DrafterEvalConfig::default();
        let unknown = |a: &[DrafterCase], b: &[DrafterCase], cfg: &DrafterEvalConfig| {
            assert!(matches!(evaluate_drafter_pair(a, b, cfg), Unknown { .. }));
        };
        unknown(&[], &[], &config);
        unknown(&turns, &turns[..1], &config);
        for fault in [
            case("b", "x", 0.0, 1.0, 0), // duplicate id
            case("", "x", 0.0, 1.0, 0),
            case("a", "", 0.0, 1.0, 0),
        ] {
            let pair = [fault, turns[1].clone()];
            unknown(&pair, &pair, &config);
        }
        for fault in [
            case("c", "x", 3.0, 1.0, 0),
            case("a", "z", 3.0, 1.0, 0),
            case("a", "x", f64::NAN, 1.0, 0),
            case("a", "x", 3.0, f64::INFINITY, 0),
            DrafterCase {
                unknown: true,
                ..turns[0].clone()
            },
        ] {
            let pair = [fault, turns[1].clone()];
            unknown(&turns, &pair, &config);
            unknown(&pair, &turns, &config);
        }
        let one = [turns[0].clone(), case("b", "x", 0.0, 1.0, 0)];
        let mut config = DrafterEvalConfig {
            min_families: 1,
            ..config
        };
        unknown(&one, &one, &config);
        config.min_families = 3;
        unknown(&turns, &turns, &config);
        config.min_families = 2;
        for margin in [-1.0, f64::NAN, f64::INFINITY] {
            config.not_worse_margin = margin;
            unknown(&turns, &turns, &config);
        }
    }

    fn switch() -> OfferInput {
        OfferInput {
            seat: "drafter".into(),
            kind: OfferKind::Switch,
            place: OfferPlace::NamedConnector {
                connector: "trainshop".into(),
                destination: "office".into(),
            },
            cost: OfferCostInput {
                incumbent_monthly_usd: Some(15.0),
                candidate_monthly_usd: Some(10.0),
                pilot_cost_usd: Some(10.0),
                migration_cost_usd: Some(3.0),
                reembed_cost_usd: Some(2.0),
                candidate_tokenizer_projected: true,
            },
            evidence: OfferEvidence {
                training_rows: 30,
                held_out_rows: 10,
                source_families: 2,
                period_days: 7,
                verdict_not_worse: true,
                ..OfferEvidence::default()
            },
            incumbent_score: Some(0.75),
            candidate_score: Some(0.75),
            ..OfferInput::default()
        }
    }

    #[test]
    fn the_offer_keeps_the_baseline_and_pays_back_only_from_avoidable_savings() {
        let mut input = switch();
        let card = summarize_offer(&input);
        assert_eq!(card.seat, "drafter");
        assert_eq!(card.place, input.place);
        assert_eq!((card.training_rows, card.held_out_rows), (30, 10));
        assert_eq!((card.source_families, card.period_days), (2, 7));
        assert_eq!(card.do_nothing_baseline.monthly_usd, Some(15.0));
        assert_eq!(card.do_nothing_baseline.score, Some(0.75));
        assert_eq!(card.one_off_cost_usd, Some(15.0));
        assert_eq!(card.monthly_saving_usd, Some(5.0));
        assert_eq!(card.payback_months, Some(3.0));
        assert!(!card.can_auto_approve);
        input.auto_approve_enabled = true;
        assert!(summarize_offer(&input).can_auto_approve);
        input.cost.candidate_monthly_usd = Some(15.0);
        let even = summarize_offer(&input);
        assert_eq!(even.monthly_saving_usd, Some(0.0));
        assert_eq!(even.payback_months, None);
        assert!(even.can_auto_approve);
        input.cost.candidate_monthly_usd = Some(16.0);
        let pricier = summarize_offer(&input);
        assert_eq!(pricier.monthly_saving_usd, Some(-1.0));
        assert_eq!(pricier.payback_months, None);
        assert!(!pricier.can_auto_approve);
    }

    #[test]
    fn an_unpriced_or_unprojected_offer_never_approves_itself() {
        let mut input = switch();
        input.auto_approve_enabled = true;
        for bad in [None, Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
            let mut quote = input.clone();
            quote.cost.migration_cost_usd = bad;
            let card = summarize_offer(&quote);
            assert_eq!(card.one_off_cost_usd, None);
            assert_eq!(card.payback_months, None);
            assert!(!card.can_auto_approve);
            let mut quote = input.clone();
            quote.cost.candidate_monthly_usd = bad;
            let card = summarize_offer(&quote);
            assert_eq!(card.candidate_monthly_usd, None);
            assert_eq!(card.monthly_saving_usd, None);
            assert_eq!(card.payback_months, None);
            assert!(!card.can_auto_approve);
        }
        input.cost.candidate_tokenizer_projected = false;
        let card = summarize_offer(&input);
        assert_eq!(card.monthly_saving_usd, None);
        assert!(!card.can_auto_approve);
    }

    #[test]
    fn training_downloads_and_unverified_switches_always_ask() {
        let mut input = switch();
        input.auto_approve_enabled = true;
        for kind in [OfferKind::TrainOnOneiron, OfferKind::SelfTrain] {
            let training = OfferInput {
                kind,
                ..input.clone()
            };
            assert!(!summarize_offer(&training).can_auto_approve);
        }
        input.requires_new_download = true;
        assert!(!summarize_offer(&input).can_auto_approve);
        input.requires_new_download = false;
        let verified = input.evidence.clone();
        for evidence in [
            OfferEvidence {
                unknown_cases: 1,
                ..verified
            },
            OfferEvidence {
                held_out_rows: 0,
                ..verified
            },
            OfferEvidence {
                source_families: 1,
                ..verified
            },
            OfferEvidence {
                verdict_not_worse: false,
                ..verified
            },
        ] {
            input.evidence = evidence;
            assert!(!summarize_offer(&input).can_auto_approve);
        }
    }
}
