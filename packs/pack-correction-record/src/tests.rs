//! The declaration and the pure parts on their own: each ported rule as a property or a case.

use crate::body::{Standing, id_of, is_voided, prove_settlement, record_id, record_id_after, record_key, standing, strict_decode, void_key, walk};
use crate::declaration::MOVED_PER_MILLE;
use crate::forms::{CaptureArgs, DraftedBy, RecordRow, Settled, VersionRef};
use crate::measure::{MEASURE_VERSION, OpsSummary, measure_texts, posterior_lower_bound_per_mille, size_per_mille};
use crate::tally::{CARRIED_PRIOR_RUNS, Run, model_id, streak_of, tally_of};
use crate::{declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::Access;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Draft, ReaderRule, Row, RowKey, Stamp, View};
use std::collections::BTreeMap;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("correction.unit_test");

fn key(n: &[u8]) -> RowKey {
    RowKey::new(Name::new("documents.fork"), n.to_vec())
}

fn args(final_version: bool) -> CaptureArgs {
    CaptureArgs {
        settlement: key(b"settlement"),
        proposed: VersionRef { row: key(b"proposed"), version: 1 },
        final_version: final_version.then(|| VersionRef { row: key(b"final"), version: 2 }),
        model_pin: "stand-in/model@1".into(),
        task_type: "summary".into(),
    }
}

fn place() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn stamp() -> Stamp {
    let id = Id::of(TEST, &[b"a writer"]);
    Stamp { who: id, when: Moment(7), basis: id, machine: id }
}

/// A record's row as a capture would store it for the settlement `n`.
fn record(n: &[u8], settled: Settled, after_void: Option<Id>) -> RecordRow {
    RecordRow {
        settlement: key(n),
        settled,
        proposed: VersionRef { row: key(b"proposed"), version: 1 },
        final_version: (settled == Settled::Changed).then(|| VersionRef { row: key(b"final"), version: 2 }),
        measured: None,
        drafted_by: DraftedBy { agent: Id::of(TEST, &[b"agent"]), model_pin: "stand-in/model@1".into(), task_type: "summary".into() },
        act_class: "checkin.class.reversible_work".into(),
        settled_at: Moment(5),
        settled_by: Id::of(TEST, &[b"a person"]),
        voids: None,
        after_void,
    }
}

/// The rows a view gives, for the walks that need no vault.
#[derive(Default)]
struct Rows(BTreeMap<RowKey, Row>);

impl Rows {
    fn put(&mut self, key: RowKey, row: &RecordRow) {
        let (key, row) = Draft::in_form(key, kinds::RECORD, place(), row).expect("a record encodes").stamped(&stamp());
        self.0.insert(key, row);
    }
}

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter().filter(|(key, _)| &key.table == table && key.key.starts_with(prefix)).map(|(key, row)| (key.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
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
    assert_eq!((&key(keys::MEASURE_MOVED).default, &key(keys::PAIRS_PAGE).default), (&Value::Int(MOVED_PER_MILLE), &Value::Int(crate::declaration::PAIRS_PAGE)));
    use core_pack_api::decls::setting::SetBy;
    assert!(d.keys.iter().all(|k| k.set_by == SetBy::default()), "no key of the pack stands before a loss: both are normal");
    let undo = |verb| match &d.verbs.iter().find(|v| v.name == verb).expect("declared").access {
        Access::Write { undo, .. } => undo.verb().cloned(),
        Access::Read => None,
    };
    assert_eq!((undo(verbs::CAPTURE), undo(verbs::VOID)), (Some(verbs::VOID), Some(verbs::CAPTURE)), "each write names the other as its way back");
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.words.receipt_words.is_empty(), "no outside request, no port, no receipt word no code ends in");
}

/// What arrives is data, not proof: a row of another kind is no settlement (the one word a missing row gets), and an
/// ask of Check-in, which a pack cannot read, proves nothing: the capture refuses and takes no caller's word.
#[test]
fn a_row_that_is_no_settlement_is_refused_as_a_missing_one_and_an_ask_the_pack_cannot_read_proves_nothing() {
    let fork = Row::new(Name::new("documents.fork"), place(), stamp(), b"settled".to_vec());
    assert_eq!(prove_settlement(&fork).unwrap_err().word, words::NO_SUCH_SETTLEMENT);
    let ask = Row::new(Name::new("checkin.ask"), place(), stamp(), b"an ask's stored form".to_vec());
    assert_eq!(prove_settlement(&ask).unwrap_err().word, words::SETTLEMENT_NOT_READABLE);
    assert_eq!(strict_decode::<CaptureArgs>(&postcard::to_allocvec(&args(true)).unwrap()).unwrap(), args(true), "the form of a capture names no outcome, agent or class");
}

/// The brief, section 2: the record's id comes from the settlement alone, so two machines that name other ends write
/// the same row. After a void the settlement's next record comes from the settlement and the voided record.
#[test]
fn a_record_id_comes_from_the_settlement_alone_and_after_a_void_from_the_settlement_and_the_voided_record() {
    let a = record(b"settlement", Settled::Untouched, None);
    let other_ends = RecordRow { proposed: VersionRef { row: key(b"another end"), version: 9 }, settled: Settled::Rejected, ..a.clone() };
    assert_eq!((id_of(&a), id_of(&other_ends)), (record_id(&a.settlement), record_id(&a.settlement)), "other ends, the same settlement: the same row");
    assert_ne!(record_id(&key(b"another settlement")), id_of(&a));
    let first = id_of(&a);
    let second = record(b"settlement", Settled::Untouched, Some(first));
    assert_eq!(id_of(&second), record_id_after(&a.settlement, first));
    assert_ne!(id_of(&second), first);
    let void = void_key(first);
    assert!(void.key.starts_with(&first.to_stored()) && void.key.ends_with(b"/void"));
}

/// Sentence 4 and the undo of a void, on the rows alone: a standing record is found by one read by key; a void
/// leaves the first record and makes room for the next; the next record stands; the same rows give the same walk.
#[test]
fn a_settlement_has_one_standing_record_and_a_capture_after_a_void_takes_the_next_record() {
    let (mut rows, settlement) = (Rows::default(), key(b"settlement"));
    let first = record_id(&settlement);
    let next = |rows: &Rows| match standing(&place(), rows, &settlement).unwrap() {
        Standing::Record(id, _) => (id, None, true),
        Standing::Next { record, after_void } => (record, after_void, false),
    };
    assert_eq!(next(&rows), (first, None, false), "no record yet: the first id");
    rows.put(record_key(first), &record(b"settlement", Settled::Untouched, None));
    assert_eq!(next(&rows), (first, None, true), "a second capture meets the standing record and writes nothing");
    rows.put(void_key(first), &RecordRow { voids: Some(first), ..record(b"settlement", Settled::Untouched, None) });
    let second = record_id_after(&settlement, first);
    assert_eq!(next(&rows), (second, Some(first), false), "after the void the settlement takes a new record; the first stays");
    assert!(rows.get(&record_key(first)).is_some());
    rows.put(record_key(second), &record(b"settlement", Settled::Untouched, Some(first)));
    assert_eq!(next(&rows), (second, None, true), "the capture after the void stands: the void is undone");
}

/// The reads walk the table by key, a page of rows at a time, and stop where they are told: no read holds the table.
#[test]
fn a_walk_reads_every_record_once_in_key_order_across_pages_and_starts_after_a_cursor() {
    let mut rows = Rows::default();
    let n = crate::forms::PAGE_ROWS + 3;
    for i in 0..n {
        let name = format!("settlement {i}");
        rows.put(record_key(record_id(&key(name.as_bytes()))), &record(name.as_bytes(), Settled::Untouched, None));
    }
    let mut ids = Vec::new();
    walk(&place(), &rows, b"", |stored| {
        ids.push(id_of(&stored.record));
        true
    });
    assert_eq!(ids.len(), n);
    assert!(ids.windows(2).all(|pair| pair[0].to_stored() < pair[1].to_stored()), "key order, each record once");
    // From a cursor: past that record (and its void), on to the end.
    rows.put(void_key(ids[1]), &RecordRow { voids: Some(ids[1]), ..record(b"voided", Settled::Untouched, None) });
    let from: Vec<u8> = ids[1].to_stored().iter().copied().chain([0xff]).collect();
    let mut after = Vec::new();
    walk(&place(), &rows, &from, |stored| {
        after.push(id_of(&stored.record));
        after.len() < 2
    });
    assert_eq!(after, ids[2..4].to_vec(), "the walk goes on after the cursor and stops when told");
    assert!(is_voided(&place(), &rows, ids[1]) && !is_voided(&place(), &rows, ids[0]));
}

#[test]
fn the_ends_must_fit_the_outcome_the_settlement_proves() {
    use crate::body::{check_capture, ends_fit};
    let end = VersionRef { row: key(b"final"), version: 2 };
    assert!(ends_fit(Settled::Changed, Some(&end)).is_ok() && ends_fit(Settled::Untouched, None).is_ok() && ends_fit(Settled::Rejected, None).is_ok());
    for (settled, end) in [(Settled::Changed, None), (Settled::Untouched, Some(&end)), (Settled::Rejected, Some(&end))] {
        assert_eq!(ends_fit(settled, end).unwrap_err().word, words::ENDS_DO_NOT_FIT);
    }
    let long = CaptureArgs { task_type: "x".repeat(crate::forms::NAME_BYTES + 1), ..args(false) };
    assert_eq!(check_capture(&long).unwrap_err().word, words::OVER_BOUND);
    // The caller's model pin is a label with the same bound until the pin is read from the receipt (CORR-MADE-WITH).
    let long = CaptureArgs { model_pin: "x".repeat(crate::forms::NAME_BYTES + 1), ..args(false) };
    assert_eq!(check_capture(&long).unwrap_err().word, words::OVER_BOUND);
}

proptest! {
    /// No caller hands in a size: any byte past the capture's form refuses the call.
    #[test]
    fn a_capture_with_any_byte_past_its_form_is_refused(extra in proptest::collection::vec(any::<u8>(), 1..16)) {
        let mut bytes = postcard::to_allocvec(&args(true)).unwrap();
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
    let prior = t.carried.clone().expect("a model with no own changed runs reads a carried prior");
    assert_eq!(prior.from_model, model_id("old/a@1"), "at the same latest moment the smaller name wins");
    assert_eq!((prior.weight_runs, prior.mean_size_per_mille, prior.untested), (CARRIED_PRIOR_RUNS, 300, true));
    assert_eq!((t.mean_size_per_mille, t.left_out_of_mean), (Some(300), 0));
    // Sentence 6, "no text": the encoded answer holds no byte run of any model's pin, also of the carried one.
    let bytes = postcard::to_allocvec(&t).unwrap();
    for pin in ["old/a@1", "old/b@1", "new/c@1", "old/", "new/"] {
        assert!(!bytes.windows(pin.len()).any(|window| window == pin.as_bytes()), "the tally holds no text of the pin {pin}");
    }
    // Its own runs reach the weight: no prior, and the carried runs stay the other model's evidence.
    let mut own = runs.clone();
    own.push(run(Settled::Changed, "new/c@1", 100, 40));
    own.push(run(Settled::Changed, "new/c@1", 100, 41));
    let t = tally_of(&own, Some("new/c@1"), 200);
    assert_eq!((t.carried, t.mean_size_per_mille, t.changed), (None, Some(100), 2));
    // An unknown model carries nothing; a measure of another weight is another version and is not mixed in.
    assert_eq!(tally_of(&runs, Some(""), 200).carried, None);
    let other_weight = tally_of(&runs, None, 100);
    assert_eq!((other_weight.changed, other_weight.mean_size_per_mille, other_weight.left_out_of_mean), (3, None, 3), "no mean is absent, never 0, and the records left out are counted");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 4ef20fc164f51279c042798d58b298390c8c08e79dbfe2ed8a20c3654fb48eef");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
