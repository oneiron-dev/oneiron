//! The declaration and the pure parts on their own: each ported rule as a property or a case.

use crate::body::{record_id, strict_decode, void_key};
use crate::declaration::MOVED_PER_MILLE;
use crate::forms::{CaptureArgs, DraftedBy, Settled, VersionRef};
use crate::measure::{MEASURE_VERSION, OpsSummary, measure_texts, posterior_lower_bound_per_mille, size_per_mille};
use crate::tally::{CARRIED_PRIOR_RUNS, Run, streak_of, tally_of};
use crate::{declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{ReaderRule, RowKey};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("correction.unit_test");

fn args(settled: Settled, final_version: bool) -> CaptureArgs {
    let row = |n: &[u8]| RowKey::new(Name::new("documents.fork"), n.to_vec());
    CaptureArgs {
        settlement: row(b"settlement"),
        settled,
        proposed: VersionRef { row: row(b"proposed"), version: 1 },
        final_version: final_version.then(|| VersionRef { row: row(b"final"), version: 2 }),
        drafted_by: DraftedBy { agent: Id::of(TEST, &[b"agent"]), model_pin: "stand-in/model@1".into(), task_type: "summary".into() },
        act_class: "checkin.class.reversible_work".into(),
    }
}

#[test]
fn the_declaration_is_true_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let kind = d.kinds.iter().find(|k| k.name == kinds::RECORD).expect("the record kind");
    assert_eq!(kind.readers, ReaderRule::ReadersOfSources, "a record is read only by whoever may read its sources");
    for verb in [verbs::CAPTURE, verbs::VOID, verbs::READ, verbs::LIST, verbs::TALLY, verbs::PAIRS, verbs::STREAK] {
        assert!(d.verbs.iter().any(|v| v.name == verb), "{verb} is declared");
    }
    let key = |name| d.keys.iter().find(|k| k.name == name).expect("declared");
    assert_eq!(key(keys::MEASURE_MOVED).default, Value::Int(MOVED_PER_MILLE));
    assert_eq!(key(keys::PAIRS_LEAVE_OUT_WITHHELD).default, Value::Bool(true));
    use core_pack_api::decls::setting::SetBy;
    assert_eq!((key(keys::PAIRS_LEAVE_OUT_WITHHELD).set_by, key(keys::MEASURE_MOVED).set_by), (SetBy::Risky, SetBy::default()), "one risky key, as ruled");
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.hears.is_empty(), "no outside request, no port, nothing heard");
}

fn row(a: &CaptureArgs) -> crate::forms::RecordRow {
    crate::forms::RecordRow { settlement: a.settlement.clone(), settled: a.settled, proposed: a.proposed.clone(), final_version: a.final_version.clone(), measured: None, drafted_by: a.drafted_by.clone(), act_class: a.act_class.clone(), voids: None }
}

#[test]
fn a_record_id_comes_from_the_settlement_and_its_ends_and_its_void_hangs_on_it() {
    let a = row(&args(Settled::Untouched, false));
    let b = crate::forms::RecordRow { settled: Settled::Rejected, ..a.clone() };
    assert_eq!(record_id(&a), record_id(&b), "two machines that capture one settlement name one record");
    let c = crate::forms::RecordRow { proposed: VersionRef { version: 9, ..a.proposed.clone() }, ..a.clone() };
    assert_ne!(record_id(&a), record_id(&c), "other ends after a void are another record");
    let void = void_key(record_id(&a));
    assert!(void.key.starts_with(&record_id(&a).to_stored()) && void.key.ends_with(b"/void"));
}

#[test]
fn the_ends_must_fit_the_settlement() {
    use crate::body::check_capture;
    assert!(check_capture(&args(Settled::Changed, true)).is_ok());
    assert!(check_capture(&args(Settled::Untouched, false)).is_ok());
    assert!(check_capture(&args(Settled::Rejected, false)).is_ok());
    for bad in [args(Settled::Changed, false), args(Settled::Untouched, true), args(Settled::Rejected, true)] {
        assert_eq!(check_capture(&bad).unwrap_err().word, words::ENDS_DO_NOT_FIT);
    }
    let long = CaptureArgs { act_class: "x".repeat(crate::forms::NAME_BYTES + 1), ..args(Settled::Untouched, false) };
    assert_eq!(check_capture(&long).unwrap_err().word, words::OVER_BOUND);
}

proptest! {
    /// No caller hands in a size: any byte past the capture's form refuses the call.
    #[test]
    fn a_capture_with_any_byte_past_its_form_is_refused(extra in proptest::collection::vec(any::<u8>(), 1..16)) {
        let mut bytes = postcard::to_allocvec(&args(Settled::Changed, true)).unwrap();
        prop_assert!(strict_decode::<CaptureArgs>(&bytes).is_ok());
        bytes.extend_from_slice(&extra);
        prop_assert_eq!(strict_decode::<CaptureArgs>(&bytes).unwrap_err().word, words::INPUT_UNREADABLE);
    }

    /// The size is the old `d_norm` at the ratified tenth, in whole per mille, and stays in `[0, 1000]`.
    #[test]
    fn the_size_is_the_old_d_norm_in_per_mille(ins in 0u32..5000, del in 0u32..5000, moved in 0u32..5000, lb in 0u32..20000, la in 0u32..20000) {
        let ops = OpsSummary { ins, del, kept: 0, moved, approx: false };
        let size = size_per_mille(ops, lb, la, MOVED_PER_MILLE as u32);
        prop_assert!(size <= 1000);
        let old = (ops.d_norm(lb, la) * 1000.0).floor() as i64;
        prop_assert!((i64::from(size) - old).abs() <= 1, "size {} old {}", size, old);
        if lb == 0 && la == 0 { prop_assert_eq!(size, 0); }
    }

    /// The text lane's score does not depend on which text is called `before` (old `myers_line_diff`: both directions
    /// are measured and the cheaper kept; on a tie the counts are the forward direction's).
    #[test]
    fn the_text_lane_is_the_same_both_ways(a in "[a-c ]{0,40}", b in "[a-c ]{0,40}") {
        let (forward, backward) = (measure_texts(&a, &b, 200), measure_texts(&b, &a, 200));
        prop_assert_eq!(forward.size_per_mille, backward.size_per_mille);
    }

    /// Twelve untouched in a row read as twelve; with any one of them erased, as eleven.
    #[test]
    fn a_streak_counts_untouched_from_the_newest_and_an_erase_takes_one(n in 1usize..40, gone in 0usize..40, corrections in 0usize..5) {
        let gone = gone % n;
        let mut settled = vec![Settled::Untouched; n];
        settled.extend(std::iter::repeat_n(Settled::Changed, corrections));
        prop_assert_eq!(streak_of(&settled).untouched_in_a_row as usize, n);
        prop_assert_eq!(streak_of(&settled).corrections as usize, corrections);
        settled.remove(gone);
        prop_assert_eq!(streak_of(&settled).untouched_in_a_row as usize, n - 1);
    }

    /// The guard's bound rises with the streak and falls with the corrections (old `posterior.rs`).
    #[test]
    fn the_lower_bound_rises_with_wins_and_falls_with_losses(wins in 0u32..200, losses in 0u32..200) {
        let here = posterior_lower_bound_per_mille(wins, losses);
        prop_assert!(here <= 1000);
        prop_assert!(posterior_lower_bound_per_mille(wins + 1, losses) >= here);
        prop_assert!(posterior_lower_bound_per_mille(wins, losses + 1) <= here);
    }
}

#[test]
fn the_text_lane_reads_layout_as_no_edit_and_a_rewrite_as_the_whole() {
    assert_eq!(measure_texts("a b  c\n d", "a b c d", 200).size_per_mille, 0, "re-spacing is not an edit");
    assert_eq!(measure_texts("", "", 200).size_per_mille, 0);
    assert_eq!(measure_texts("alpha beta gamma", "zzzzz yyyyy xxxxx", 200).size_per_mille, 1000, "a full rewrite scores the whole");
    let typo = measure_texts("the quick brown fox jumps over the lazy dog", "the quick brown fox jumps over the lazy dot", 200);
    assert_eq!((typo.counts.added, typo.counts.removed), (1, 1), "a typo charges its character, not the line");
    let moved = measure_texts("first line here\nsecond line here\nthird line", "second line here\nfirst line here\nthird line", 200);
    assert!(moved.counts.moved > 0, "a moved line is a move, not two edits: {moved:?}");
    assert!(moved.size_per_mille < measure_texts("first line here\nsecond line here\nthird line", "second line here\nthird line", 200).size_per_mille * 2);
    assert_eq!(typo.measure_version, MEASURE_VERSION);
}

fn run(settled: Settled, model: &str, size: u32, at: u64) -> Run {
    Run { settled, model_pin: model.into(), size_per_mille: (settled == Settled::Changed).then_some((MEASURE_VERSION, 200, size)), at }
}

#[test]
fn the_tally_counts_outcomes_beside_the_mean_and_carries_a_weak_prior_from_the_latest_other_model() {
    let runs = vec![
        run(Settled::Changed, "old/a@1", 400, 10),
        run(Settled::Changed, "old/a@1", 200, 20),
        run(Settled::Changed, "old/b@1", 900, 20),
        run(Settled::Untouched, "new/c@1", 0, 30),
        run(Settled::Rejected, "new/c@1", 0, 31),
    ];
    let t = tally_of(&runs, Some("new/c@1"), 200);
    assert_eq!((t.untouched, t.changed, t.rejected), (1, 0, 1), "task outcomes beside the cost (FIX 7828)");
    let prior = t.carried.expect("a model with no own changed runs reads a carried prior");
    assert_eq!(prior.from_model_pin, "old/a@1", "at the same latest moment the smaller name wins");
    assert_eq!((prior.weight_runs, prior.mean_size_per_mille, prior.untested), (CARRIED_PRIOR_RUNS, 300, true));
    assert_eq!(t.mean_size_per_mille, 300);
    // Its own runs reach the weight: no prior, and the carried runs stay the other model's evidence.
    let mut own = runs.clone();
    own.push(run(Settled::Changed, "new/c@1", 100, 40));
    own.push(run(Settled::Changed, "new/c@1", 100, 41));
    let t = tally_of(&own, Some("new/c@1"), 200);
    assert_eq!((t.carried, t.mean_size_per_mille, t.changed), (None, 100, 2));
    // An unknown model carries nothing; a measure of another weight is another version and is not mixed in.
    assert_eq!(tally_of(&runs, Some(""), 200).carried, None);
    assert_eq!(tally_of(&runs, None, 100).mean_size_per_mille, 0);
}
