//! The place of an Owner's `meetings.outcome.record` (the second reading of meetings-6, HIGH and MED at
//! body/writes.rs 64) and of `meetings.watch` (its twin, line M7-1): the record is stated at the cited status row's
//! place and the watch written at the event's, the places the hearing writes the same id and key at, never at the
//! place the Owner called from.

use super::*;
use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SeenRow};
use core_pack_api::decls::grant::{Holder, powers};

/// The record of calendar's cancel, citing its status claim, called by the Owner at `place`.
fn record_at(vault: &mut Vault, event: Id, status: &RowKey, place: Place) -> CallAnswer {
    vault.owner_answer(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::CancelReceived, sources: vec![status.clone()] }, place)
}

/// The HIGH: the Owner records calendar's cancel at a started project inside the event's place, before the hearing
/// runs and before any watch stands (no tick since the event was put). The record is not stated where he called: the
/// real `calendar.read` shows no event at that project (`calendar.no_such_event`), so the body refuses
/// `meetings.no_such_event` before it writes (the core's own `gate.outside_the_place` stands behind it, reached only
/// by a stand-in that answered across places); the hearing of the same evidence then ends done, is refused by no
/// word of its own, and the stretch is not told again.
#[test]
fn an_owners_record_at_another_place_leaves_the_hearing_done_once_and_its_stretch_not_told_again() {
    let mut vault = vault();
    let inner = vault.start_project("inner", home().world);
    let event = put_event(&mut vault, "uid-record-place", 2 * HOUR, &["attendee-a@example.org"]);
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, event);
    let status = status_claim(&mut vault, event);
    assert_eq!(refused(record_at(&mut vault, event, &status, inner)).word.as_str(), "meetings.no_such_event", "not stated where he called");
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "the hearing is not refused: {refusals:?}");
    assert!(receipts.iter().any(|r| r.verb == jobs::HEARD && r.end == ReceiptEnd::Applied), "the hearing ends done");
    let (_, again) = vault.ticks_and_refusals(3);
    assert!(again.iter().all(|r| r.word.as_str() == "store.feed_gap"), "the stretch is not told again: {again:?}");
    let outcomes = rows_of_kind(&mut vault, &kinds::OUTCOME);
    assert_eq!(outcomes.len(), 1, "the hearing states the cancel once: {outcomes:?}");
    assert!(outcomes.iter().all(|(_, row)| row.place == home()), "at the event's place");
}

/// The MED: a reader whose Grant reaches only the project the Owner called from is not shown the event, and reads no
/// outcome by its kind or by its key: the record called there is not stated, the one called at the event's place is
/// stated there.
#[test]
fn a_reader_of_the_callers_place_not_shown_the_event_reads_no_recorded_outcome() {
    let mut vault = vault();
    let inner = vault.start_project("inner", home().world);
    let event = put_event(&mut vault, "uid-record-reader", 2 * HOUR, &["attendee-a@example.org"]);
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, event);
    let status = status_claim(&mut vault, event);
    // Both records before any tick: the hearing has not stated its claim at the same id yet.
    let at_his_place = record_at(&mut vault, event, &status, inner);
    let at_the_events: OutcomeStated = vault.owner(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::CancelReceived, sources: vec![status.clone()] }, home());
    assert_eq!(refused(at_his_place).word.as_str(), "meetings.no_such_event", "not stated where he called");
    let outcomes = rows_of_kind(&mut vault, &kinds::OUTCOME);
    assert_eq!(outcomes.len(), 1, "the record called at the event's place is stated, once: {outcomes:?}");
    assert!(outcomes[0].0.key.ends_with(&at_the_events.claim.to_stored()), "the claim its answer names");
    assert!(outcomes.iter().all(|(_, row)| row.place == home()), "at the event's place");
    let reader = vault.let_in("reader", None);
    vault.give(Holder::person(reader.person), None, &[powers::READ], core_grant::Reach::At(inner));
    let shown: Option<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_ROW, &RowKey::by_id(TABLE_ENTITY, event), inner);
    assert!(shown.is_none(), "the reader is not shown the event");
    let by_kind: Vec<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_BY_KIND, &KindSelection { kind: kinds::OUTCOME, limit: 0 }, inner);
    assert!(by_kind.is_empty(), "no outcome by its kind");
    for (key, _) in &outcomes {
        let row: Option<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_ROW, key, inner);
        assert!(row.is_none(), "no outcome by its key");
    }
}

/// The twin of the record's place (the last run's line M7-1, `meetings.watch` at body/jobs.rs 35): the watch row is
/// written at the EVENT's place, the place the hearing writes the same key at, never at the caller's. The Owner's
/// watch called at a started project inside the event's place is refused before anything is written: the real
/// `calendar.read` shows no event at that project, so the body refuses `meetings.no_such_event` (the Gate's
/// `gate.outside_the_place` stands behind it); called at the event's place it stands there, the hearing finds that one row, and a
/// reader of the project who is not shown the event reads no watch.
#[test]
fn a_watch_is_written_at_the_events_place_and_a_reader_of_the_callers_place_reads_none() {
    let mut vault = vault();
    let inner = vault.start_project("inner", home().world);
    let event = put_event(&mut vault, "uid-watch-place", 2 * HOUR, &["attendee-a@example.org"]);
    let watch = EventRef { event };
    assert_eq!(refused(vault.owner_answer(verbs::WATCH, &watch, inner)).word.as_str(), "meetings.no_such_event", "not written where he called");
    assert!(rows_of_kind(&mut vault, &kinds::WATCH).is_empty(), "nothing written");
    let _: pack_meetings::forms::Watched = vault.owner(verbs::WATCH, &watch, home());
    vault.ticks(2);
    let watches = rows_of_kind(&mut vault, &kinds::WATCH);
    assert_eq!(watches.len(), 1, "the hearing finds the one watch row: {watches:?}");
    assert!(watches.iter().all(|(_, row)| row.place == home()), "at the event's place");
    let reader = vault.let_in("reader", None);
    vault.give(Holder::person(reader.person), None, &[powers::READ], core_grant::Reach::At(inner));
    let shown: Option<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_ROW, &RowKey::by_id(TABLE_ENTITY, event), inner);
    assert!(shown.is_none(), "the reader is not shown the event");
    let by_kind: Vec<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_BY_KIND, &KindSelection { kind: kinds::WATCH, limit: 0 }, inner);
    assert!(by_kind.is_empty(), "no watch by its kind");
    let row: Option<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_ROW, &watches[0].0, inner);
    assert!(row.is_none(), "no watch by its key");
}
