//! Training contracts and the public scoring, calibration and custody laws.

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

#[test]
fn the_declaration_is_stable_and_marks_its_keys_and_classes_truly() {
    let d = declaration();
    let verb = |name: &Name| d.verbs.iter().find(|v| &v.name == name).unwrap();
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

#[test]
fn the_trainers_workload_names_its_outputs_and_the_base_and_never_the_held_out_part() {
    use crate::forms::{FileKind, PartPin, RunRow, RunsOn, Seat, TrainerSpec, gpu};
    use core_pack_api::rows::scope::Moment;
    use crate::TrainBody;

    let base = CheckpointPin {
        model: "base/small@1".into(),
        files: vec![file("model.safetensors", b"weights"), file("tokenizer.json", b"tokens")],
    };
    let part = |b: &[u8]| PartPin { hash: BlobHash::of(b), rows: 1, sources: 1 };
    let id = |b: &[u8]| Id::of(pure::PURPOSE_RUN, &[b]);
    let run = RunRow {
        seat: Seat::Role { role: "chat".into() },
        started_by: id(b"a person"),
        made_at: Moment(1),
        training: part(b"training"),
        held_out: part(b"held out"),
        others_joined: Vec::new(),
        runs_on: RunsOn::Here,
        base: None,
        recipe: String::new(),
        spec: None,
        state: RunState::Prepared,
        checkpoint: None,
        replaced: None,
        sets: vec![id(b"training record"), id(b"held-out record")],
        probes: None,
        writes: Vec::new(),
        receipt: None,
    };
    let spec = TrainBody::spec_of(&run, &base, "lora-small", None);
    let writes = [
        (FileKind::Weights, "adapter_model.safetensors".into()),
        (FileKind::AdapterConfig, "adapter_config.json".into()),
    ];
    let pin = TrainBody::workload_of(&run, spec, &base, "lora-small", gpu::Request::default(), &writes);
    assert_eq!(pin.outputs, ["adapter_model.safetensors", "adapter_config.json"]);
    let named: TrainerSpec = postcard::from_bytes(&pin.spec).unwrap();
    assert_eq!((named.spec, named.base, named.training), (spec, base, (run.training.hash, id(b"training record"))));
    let held = run.held_out.hash;
    assert!(!pin.args.iter().any(|a| a.contains(&held.to_hex())));
    assert!(!pin.spec.windows(32).any(|w| w == held.0));
    let record = run.sets[1].to_stored();
    assert!(!pin.spec.windows(record.len()).any(|w| w == record));
}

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
    #[test]
    fn a_source_stays_on_one_side_and_a_line_once_per_side(mut rows in rows_strategy(), permille in 100u16..900) {
        let cut = |rows: &[CutRow]| pure::cut(rows, permille, &BTreeSet::new());
        let result = cut(&rows);
        rows.reverse();
        prop_assert_eq!(&result, &cut(&rows));
        let [training, held] = [false, true].map(|held| {
            rows.iter().filter(|r| pure::held_out(&r.group, permille) == held)
                .map(|r| r.line.as_slice()).collect::<BTreeSet<_>>()
        });
        if training.is_empty() || held.is_empty() {
            prop_assert_eq!(result.unwrap_err().0, words::SET_EMPTY);
            return Ok(());
        }
        let cut = result.unwrap();
        prop_assert!(cut.others_joined.is_empty());
        prop_assert_eq!(training.intersection(&held).count() as u64, cut.exact_overlaps);
        for (part, expected, side) in [(&cut.training, training, false), (&cut.held_out, held, true)] {
            prop_assert!(part.groups.iter().all(|g| pure::held_out(g, permille) == side));
            let mut lines: Vec<_> = part.bytes.split(|b| *b == b'\n').collect();
            prop_assert_eq!(lines.pop(), Some(&b""[..]));
            prop_assert_eq!(lines.len(), expected.len());
            prop_assert_eq!(lines.len(), part.rows as usize);
            prop_assert_eq!(lines.into_iter().collect::<BTreeSet<_>>(), expected);
        }
    }

    #[test]
    fn a_row_with_line_ends_is_one_line(content in prop::collection::vec(any::<u8>(), 0..64)) {
        let line = pure::line_of(&content);
        prop_assert!(!line.contains(&b'\n'));
    }

    #[test]
    fn a_trial_with_an_unknown_case_or_number_never_wins(unknown in 1u64..5, low in -1.0f64..1.0, noise in 0.0f64..0.5) {
        let t = Trial {
            cases: 10, unknown_cases: unknown, quality_low: Some(low), noise: Some(noise),
            head_cost: 1.0, incumbent_cost: Some(2.0), head_latency_ms: 1.0, incumbent_latency_ms: 2.0,
        };
        prop_assert!(!pure::trial_wins(&t));
        let t = Trial { unknown_cases: 0, incumbent_cost: None, ..t };
        prop_assert!(!pure::trial_wins(&t));
    }

    /// Overlap refuses a bind whatever the Owner chooses (TRAIN-I5).
    #[test]
    fn an_overlap_is_never_bound(overlaps in 1u64..100, against in any::<bool>(), better in any::<bool>()) {
        prop_assert_eq!(pure::may_bind(&RunState::Scored { better }, overlaps, against), Err(words::OVERLAP));
    }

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

fn file(name: &str, bytes: &[u8]) -> FilePin {
    FilePin { name: name.into(), bytes: bytes.len() as u64, hash: BlobHash::of(bytes) }
}

#[test]
fn a_checkpoint_needs_plain_names_once_each_and_a_weight_shard() {
    let ok = CheckpointPin { model: "m".into(), files: vec![file("model.safetensors", b"w"), file("tokenizer.json", b"t")] };
    assert!(pure::checkpoint_well_formed(&ok).is_ok());
    for bad in ["", "/abs", "a\\b", "a/../b", "a//b", "./a", "a\u{7}"] {
        let pin = CheckpointPin { files: vec![file("model.safetensors", b"w"), file(bad, b"x")], ..ok.clone() };
        assert!(pure::checkpoint_well_formed(&pin).is_err(), "{bad:?}");
    }
    let mut pin = ok.clone();
    pin.files.reverse();
    assert_eq!(pure::checkpoint_digest(&ok), pure::checkpoint_digest(&pin));
    let weights = pin.files.pop().unwrap();
    assert!(pure::checkpoint_well_formed(&pin).is_err(), "no weights");
    pin.files = vec![weights; 2];
    assert!(pure::checkpoint_well_formed(&pin).is_err(), "duplicate weights");
}

proptest! {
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
        assert!(!card.can_auto_approve);
        input.auto_approve_enabled = true;
        for (price, saving, payback, auto) in [
            (10.0, 5.0, Some(3.0), true),
            (15.0, 0.0, None, true),
            (16.0, -1.0, None, false),
        ] {
            input.cost.candidate_monthly_usd = Some(price);
            let card = summarize_offer(&input);
            let terms = (card.monthly_saving_usd, card.payback_months, card.can_auto_approve);
            assert_eq!(terms, (Some(saving), payback, auto));
        }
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
