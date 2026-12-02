//! The meetings pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this build can prove is one test, named as the sentence.
//! Every test runs against a test pack IN THE PLACE OF `calendar` (`calendar_stand_in`), which has not landed.

mod calendar_stand_in;

use calendar_stand_in::ExamplePut;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{ClaimBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_meetings::forms::{BriefSeen, Evidence, EventRef, MeetingReason, MeetingSeen, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeEvidence, OutcomeSeen, OutcomeStated, Watched, WatchRow};
use pack_meetings::{declaration, jobs, kinds, receipts, verbs, words};
use proofs_host::{Build, Vault, done, refused};

const TEST: Purpose = Purpose::new("meetings.real_vault_test");
const MINUTE: u64 = 60;
const HOUR: u64 = 3_600;

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// A rooted vault with the stand-in of `calendar` and the pack, each installed by the core's verb and one tick.
fn vault() -> Vault {
    let build = Build::default().with_pack(calendar_stand_in::declaration(), calendar_stand_in::body()).with_pack(declaration(), pack_meetings::body());
    let mut vault = Vault::open(build);
    vault.install(&calendar_stand_in::declaration());
    vault.install(&declaration());
    vault
}

/// An event starting `in_secs` from now, one hour long, with these attendees.
fn put_event(vault: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let start = vault.now() / 1_000 + in_secs;
    let put = ExamplePut {
        uid: uid.into(),
        summary: "Quarterly review of the orchard lease".into(),
        description: "Bring the pruning figures".into(),
        start_utc: start,
        end_utc: start + HOUR,
        attendees: attendees.iter().map(|a| a.to_string()).collect(),
    };
    vault.owner(calendar_stand_in::PUT, &put, home())
}

/// Every stored row, by the scan after a close; the vault is opened again after it.
fn scan(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

fn rows_of_kind(vault: &mut Vault, kind: &core_pack_api::base::register::Name) -> Vec<(RowKey, Row)> {
    scan(vault).into_iter().filter(|(_, row)| &row.kind == kind).collect()
}

/// The pack's own applied firings of a job, by the word they ended in.
fn fired(receipts: &[Receipt], job: &core_pack_api::base::register::Name, word: &core_pack_api::base::register::Name) -> usize {
    receipts.iter().filter(|r| &r.verb == job && r.end == ReceiptEnd::Applied && r.actor.kind == HolderKind::Pack && r.word.as_ref() == Some(word)).count()
}

fn watch_of(vault: &mut Vault, event: Id) -> Option<WatchRow> {
    let key = RowKey::new(kinds::WATCH, [event.to_stored().as_slice(), b"/watch"].concat());
    scan(vault).into_iter().find(|(k, _)| k == &key).and_then(|(_, row)| row.read_in_form().ok())
}

#[test]
fn an_event_with_an_attendee_outside_the_vault_is_a_meeting_and_one_with_only_the_owner_is_none() {
    let mut vault = vault();
    let meeting = put_event(&mut vault, "uid-meeting", 3 * HOUR, &["ada@example.com"]);
    let solo = put_event(&mut vault, "uid-solo", 3 * HOUR, &[]);
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: meeting }, home());
    assert_eq!((seen.meeting, seen.reasons), (true, vec![MeetingReason::Attendee]), "the attendee is the reason");
    let none: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: solo }, home());
    assert_eq!((none.meeting, none.reasons), (false, vec![]));
    let watched: Watched = vault.owner(verbs::WATCH, &EventRef { event: solo }, home());
    assert_eq!((watched.brief_at, watched.ask_at), (None, None), "nothing is armed for an event with only the owner");
    // The hearing watched the meeting and not the other; a day of ticks fires nothing for the other.
    let receipts = vault.ticks(3);
    assert!(watch_of(&mut vault, meeting).is_some(), "the meeting is watched");
    assert!(watch_of(&mut vault, solo).is_none(), "no row is written for an event with only the owner");
    vault.tick_after(26 * HOUR * 1_000);
    let marker = solo.to_stored();
    let about_solo: Vec<_> = scan(&mut vault).into_iter().filter(|(key, row)| row.kind.as_str().starts_with("meetings.") && (key.key.starts_with(&marker) || row.body.windows(marker.len()).any(|w| w == marker))).collect();
    assert!(about_solo.is_empty(), "no row of this pack is about the event with only the owner: {about_solo:?}");
    assert!(receipts.iter().all(|r| r.end != ReceiptEnd::Refused), "nothing was refused");
}

#[test]
fn at_the_start_less_the_lead_the_brief_is_delivered_once_and_blank_with_nothing_to_say() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-brief", 2 * HOUR, &["ada@example.com", "grace@example.com"]);
    vault.ticks(3);
    assert!(rows_of_kind(&mut vault, &kinds::BRIEF).is_empty(), "no brief row before the job fired");
    let watch = watch_of(&mut vault, event).expect("watched");
    let due_ms = watch.brief_due_ms.expect("the brief is armed");
    assert_eq!(due_ms, watch.start_ms - 45 * MINUTE * 1_000, "the start less the lead of 45 minutes");
    let wait = due_ms - vault.now() + 1_000;
    let mut receipts = vault.tick_after(wait).receipts;
    receipts.extend(vault.ticks(3));
    receipts.extend(vault.tick_after(30 * MINUTE * 1_000).receipts);
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 1, "delivered once");
    let briefs = rows_of_kind(&mut vault, &kinds::BRIEF);
    assert_eq!(briefs.len(), 1);
    let text = String::from_utf8_lossy(&briefs[0].1.body).to_string();
    assert!(text.contains("ada@example.com") && text.contains("grace@example.com"), "the brief names the attendees: {text}");
    // With nothing to say (an opted-in event with no attendee and no promise): blank, no row.
    let quiet = put_event(&mut vault, "uid-quiet", 2 * HOUR, &[]);
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event: quiet, wanted: true }, home());
    let watched: Watched = vault.owner(verbs::WATCH, &EventRef { event: quiet }, home());
    let due = watched.brief_at.expect("an opted-in event gets a brief");
    let blank: BriefSeen = vault.owner(verbs::BRIEF_RENDER, &EventRef { event: quiet }, home());
    assert_eq!((blank.text.as_str(), blank.words), ("", 0), "nothing to say is blank");
    let wait = due - vault.now() + 1_000;
    vault.tick_after(wait);
    vault.ticks(2);
    assert_eq!(rows_of_kind(&mut vault, &kinds::BRIEF).len(), 1, "a blank brief writes no row");
}

#[test]
fn move_the_event_after_the_brief_was_armed_and_the_old_time_delivers_nothing_and_the_new_time_delivers_once() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-move", 2 * HOUR, &["ada@example.com"]);
    vault.ticks(3);
    let old_due = watch_of(&mut vault, event).and_then(|w| w.brief_due_ms).expect("armed");
    // The same UID, two hours later: the hearing arms the brief again.
    let moved = put_event(&mut vault, "uid-move", 4 * HOUR, &["ada@example.com"]);
    assert_eq!(moved, event, "one UID at one place is one event");
    vault.ticks(3);
    let new_due = watch_of(&mut vault, event).and_then(|w| w.brief_due_ms).expect("armed again");
    assert!(new_due > old_due + HOUR * 1_000, "the new time is armed");
    let mut receipts = vault.tick_after(old_due - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 0, "the old time delivers nothing");
    assert!(rows_of_kind(&mut vault, &kinds::BRIEF).is_empty());
    receipts.extend(vault.tick_after(new_due - vault.now() + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 1, "the new time delivers once");
    assert_eq!(rows_of_kind(&mut vault, &kinds::BRIEF).len(), 1);
}

/// NOT PASSED (G9): no typed question reaches the owner. What is proved: the job fires after the grace, once more
/// the next morning, then rests with no ask left, exactly twice across a close, a reopen and a tick.
#[test]
fn with_no_evidence_the_question_is_asked_after_the_grace_once_more_the_next_morning_and_then_rests() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-ask", MINUTE, &["ada@example.com"]);
    let mut receipts = vault.ticks(3);
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    receipts.extend(vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "asked after the grace");
    vault.reopen();
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "a close, a reopen and a tick ask nothing more");
    // The vault's clock starts on the first day of the epoch at about 01:30 UTC (an event with no zone): the next
    // morning's 09:00 is the second day's. Not yet at 08:00 of it; asked once more by 09:00.
    let first_ask_at = receipts.iter().find(|r| r.verb == jobs::OUTCOME_ASK && r.word.as_ref() == Some(&receipts::ASKED)).map(|r| r.at.0).expect("asked");
    let morning_ms = (first_ask_at / 86_400_000 + 1) * 86_400_000 + 9 * HOUR * 1_000;
    receipts.extend(vault.tick_after(morning_ms - HOUR * 1_000 - vault.now()).receipts);
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "not before the morning's hour");
    receipts.extend(vault.tick_after(HOUR * 1_000 + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 2, "once more the next morning");
    receipts.extend(vault.tick_after(25 * HOUR * 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 2, "exactly twice");
    let watch = watch_of(&mut vault, event).expect("watched");
    assert!(watch.settled && watch.asks == 2, "no ask is left open: {watch:?}");
    let outcome: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!((outcome.head, outcome.head_claim), (Outcome::Unknown, None), "silence is unknown, never held");
}

#[test]
fn the_owner_answers_no_show_a_day_later_over_a_machines_held_and_the_machines_claim_is_still_read() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-dispute", MINUTE, &["ada@example.com"]);
    vault.ticks(2);
    vault.tick_after(2 * HOUR * 1_000);
    // NAMES[source-import]: the landed session would be the evidence; the event's own row stands in for a cited row.
    let evidence = RowKey::by_id(TABLE_ENTITY, event);
    let none = refused(vault.owner_answer(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::Transcript, sources: vec![] }, home()));
    assert_eq!(none.word, words::NO_EVIDENCE, "a machine's outcome cites evidence");
    let held: OutcomeStated = vault.owner(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::Transcript, sources: vec![evidence] }, home());
    assert_eq!(held.head, Outcome::Held);
    vault.tick_after(24 * HOUR * 1_000);
    let answered: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::NoShow }, home());
    assert_eq!(answered.head, Outcome::NoShow, "the owner's answer is the head");
    let seen: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(seen.head, Outcome::NoShow);
    assert_eq!(seen.disputing.iter().map(|c| (c.claim, c.value.outcome)).collect::<Vec<_>>(), vec![(held.claim, Outcome::Held)], "the machine's claim is still read");
    // A later machine claim does not take the head from the owner's answer.
    vault.tick_after(HOUR * 1_000);
    let later: OutcomeStated = vault.owner(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::JoinTelemetry, sources: vec![RowKey::by_id(TABLE_ENTITY, event)] }, home());
    assert_eq!(later.head, Outcome::NoShow);
}

/// NOT PASSED (NAMES[recall-ranking]) for "a reader who may not see a note gets a brief without it". Proved: a member
/// with no power at the event's place reads no outcome and no brief.
#[test]
fn a_member_with_no_power_at_the_events_place_reads_no_outcome_brief_or_draft() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-member", MINUTE, &["ada@example.com"]);
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Held }, home());
    let bob = vault.let_in("Bob", Some(home()));
    for verb in [verbs::OUTCOME_READ, verbs::BRIEF_RENDER, verbs::IS_MEETING] {
        match vault.call_as(&bob.key, verb.clone(), &EventRef { event }, home()) {
            CallAnswer::Refused { .. } => {}
            other => panic!("{verb}: a member with no power is refused, not {other:?}"),
        }
    }
    let owners: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(owners.head, Outcome::Held, "the Owner reads what the member does not");
}

#[test]
fn erase_the_event_and_its_outcome_and_opt_in_go_in_the_erases_commit() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-erase", MINUTE, &["ada@example.com"]);
    vault.ticks(2);
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event, wanted: true }, home());
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::NoShow }, home());
    let ours = |vault: &mut Vault| -> usize {
        scan(vault)
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::OUTCOME || row.kind == kinds::OPT_IN || row.kind == kinds::WATCH)
            .filter(|(key, row)| row.kind == kinds::WATCH || row.read::<ClaimBody>().is_some_and(|c| c.subject.0 == event) || key.key.starts_with(&event.to_stored()))
            .count()
    };
    assert_eq!(ours(&mut vault), 3, "the outcome, the opt-in and the watch stand before the erase");
    // The erase reaches everything with the pack's body switched off (the core's verbs, at the vault's log).
    let switch = |vault: &mut Vault, verb: core_pack_api::base::register::Name| done(vault.owner_answer(verb.clone(), &pack_meetings::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, event), home());
    let (_, refusals) = vault.ticks_and_refusals(8);
    // Only the core's own word for a hearing told nothing across a close and an open (its need C-3) is allowed.
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal: {refusals:?}");
    assert_eq!(ours(&mut vault), 0, "the erase took the outcome, the opt-in and the watch");
    let marker = event.to_stored();
    let left: Vec<_> = scan(&mut vault).into_iter().filter(|(_, row)| row.kind.as_str().starts_with("meetings.") && row.body.windows(marker.len()).any(|w| w == marker)).collect();
    assert!(left.is_empty(), "no row of this pack names the erased event: {left:?}");
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    // Switched on again, past the brief's lapse and the question's moment: no firing about the erased row is refused.
    vault.tick_after(3 * HOUR * 1_000);
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal after the switch on: {refusals:?}");
}

/// The hearing (the brief, section 2): a cancel said before the start states `cancelled_pre_start` on the machine's
/// basis, its source the status claim, and no question is asked and no brief delivered for that meeting. NEED
/// MEET-N1: the claim the pack's own job states lands proposed (an outside writer may label only a tool's output or
/// an import, both held for approval), so the head reads it only after a person accepts it; not asserted here.
#[test]
fn a_cancel_heard_before_the_start_states_cancelled_pre_start_from_the_status_claim_and_no_question_is_asked() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-cancel", 2 * HOUR, &["ada@example.com"]);
    vault.ticks(2);
    let _: Id = vault.owner(calendar_stand_in::CANCEL, &EventRef { event }, home());
    let mut receipts = vault.ticks(3);
    let stated: Vec<String> = scan(&mut vault)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::OUTCOME)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|c| c.subject.0 == event)
        .map(|c| c.value.split(';').take(2).collect::<Vec<_>>().join(";"))
        .collect();
    assert_eq!(stated, vec!["cancelled_pre_start;machine".to_string()], "one outcome, on the machine's basis");
    receipts.extend(vault.tick_after(4 * HOUR * 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 0, "no question for a cancelled meeting");
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 0, "no brief for a cancelled meeting");
    assert!(watch_of(&mut vault, event).is_none(), "the watch went with the cancel");
}

/// Only the pack's own firing counts an ask or delivers a brief: the Owner's call by hand of either job, with the
/// watch row's key, writes nothing (sentence 5 counts the asks).
#[test]
fn a_call_by_hand_of_the_jobs_counts_no_ask_and_delivers_no_brief() {
    let mut vault = vault();
    // Two hours ahead: a delivery by hand would find the meeting not started and a brief to say.
    let event = put_event(&mut vault, "uid-hand", 2 * HOUR, &["ada@example.com"]);
    vault.ticks(2);
    vault.tick_after(10 * MINUTE * 1_000);
    let key = RowKey::new(kinds::WATCH, [event.to_stored().as_slice(), b"/watch"].concat());
    let asked: pack_meetings::forms::AskDone = vault.owner(jobs::OUTCOME_ASK, &key, home());
    let briefed: pack_meetings::forms::BriefDelivered = vault.owner(jobs::BRIEF_DELIVER, &key, home());
    assert_eq!((asked.asked, briefed.brief), (false, None));
    let watch = watch_of(&mut vault, event).expect("watched");
    assert_eq!((watch.asks, watch.brief), (0, None), "nothing was counted or delivered");
}
