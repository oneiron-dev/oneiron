//! The meetings pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this build can prove is one test, named as the sentence.
//! Every test runs against a test pack IN THE PLACE OF `calendar` (`calendar_stand_in`), which has not landed.

mod calendar_stand_in;
mod record_place;
mod brief;
mod question;
mod outcomes;
mod hearing;
mod doors;
mod readers;
mod real_calendar;

use calendar_stand_in::{AttendeeSaid, EventPut, EventPutOutput};
use pack_meetings::calendar_forms::{OriginSaid, TimeKindSaid};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{ClaimBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_meetings::forms::{BriefSeen, Evidence, EventRef, MeetingReason, MeetingSeen, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeEvidence, OutcomeSeen, OutcomeStated, WatchRow};
use pack_meetings::{declaration, jobs, kinds, receipts, verbs, words};
use proofs_host::{Build, Vault, done, refused};

const TEST: Purpose = Purpose::new("meetings.real_vault_test");
const MINUTE: u64 = 60;
const HOUR: u64 = 3_600;

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// A rooted vault with the REAL pack `calendar` and this pack, each installed by the core's verb and one tick.
fn vault() -> Vault {
    let build = Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(declaration(), pack_meetings::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_calendar::declaration());
    vault.install(&declaration());
    vault
}

/// A rooted vault with the test pack in the place of `calendar`: only where the real pack cannot make the case (each
/// use says why).
fn stand_in_vault() -> Vault {
    let build = Build::default().with_pack(calendar_stand_in::declaration(), calendar_stand_in::body()).with_pack(declaration(), pack_meetings::body());
    let mut vault = Vault::open(build);
    vault.install(&calendar_stand_in::declaration());
    vault.install(&declaration());
    vault
}

/// An event starting `in_secs` from now, one hour long, with these attendees: `calendar.event.put`'s own form.
fn put_event(vault: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let start = vault.now() / 1_000 + in_secs;
    let put = EventPut {
        uid: Some(uid.into()),
        origin: Some(OriginSaid::Native),
        summary: "Quarterly review of the orchard lease".into(),
        description: "Bring the pruning figures".into(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: calendar_stand_in::wall(start),
        end: Some(calendar_stand_in::wall(start + HOUR)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: attendees.iter().map(|who| AttendeeSaid { who: who.to_string(), role: "req-participant".into(), partstat: "needs-action".into() }).collect(),
        meeting_link: None,
        evidence: Vec::new(),
    };
    let put: EventPutOutput = vault.owner(calendar_stand_in::PUT, &put, home());
    put.event
}

/// The test pack's cancel or absence of the event.
/// The core's word for a claim of a pack's kind taken by the core's generic verbs (need CLAIM-KIND-DOOR, landed).
const PACKS_KIND: &str = "gate.row_of_a_packs_kind";
/// The word for a caller whose Grants hold no power for the verb at the place.
const NO_POWER_WORD: &str = "grant.missing_power";

/// A connected calendar account; when `admitted`, the Owner HIMSELF admits it (page 22: `setting.set_at_row` at the
/// account's row of `calendar.import.settles`), so what calendar imports from it lands settled at birth.
fn account(vault: &mut Vault, label: &str, admitted: bool) -> Id {
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    let account: Id = vault.owner(calendar_stand_in::ACCOUNT_PUT, &label.to_string(), home());
    if admitted {
        let at = RowSlot { key: calendar_stand_in::IMPORT_SETTLES, kind: calendar_stand_in::ACCOUNT, row: RowKey::by_id(TABLE_ENTITY, account), person: None };
        done(vault.owner_answer(SET_AT_ROW, &RowSlotValue { at, value: core_pack_api::decls::setting::Value::Bool(true) }, home()), &SET_AT_ROW);
    }
    account
}

/// The Owner's hex id: an attendee calendar counts as the vault's own.
fn owner_hex(vault: &mut Vault) -> String {
    vault.owner_person().0.to_hex()
}

fn cancel(vault: &mut Vault, verb: core_pack_api::base::register::Name, event: Id) {
    let _: EventPutOutput = vault.owner(verb, &EventRef { event }, home());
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

/// The Owner opts the event in: the watch is armed in the opt-in's own commit (no tick, no call of the watch).
fn opt_in(vault: &mut Vault, event: Id) {
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event, wanted: true }, home());
}

/// An event the Owner opted in: a meeting by the test (MEET-N4: no attendee is shown outside the vault yet).
fn meeting(vault: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let event = put_event(vault, uid, in_secs, attendees);
    vault.ticks(2);
    opt_in(vault, event);
    event
}

/// The key of the believed `calendar.status` claim about the event, as the stand-in wrote it.
fn status_claim(vault: &mut Vault, event: Id) -> RowKey {
    scan(vault).into_iter().find(|(_, row)| row.kind.as_str() == "calendar.status" && row.read::<ClaimBody>().is_some_and(|c| c.subject.0 == event)).map(|(key, _)| key).expect("a status claim")
}

fn watch_of(vault: &mut Vault, event: Id) -> Option<WatchRow> {
    let key = RowKey::new(kinds::WATCH, [event.to_stored().as_slice(), b"/watch"].concat());
    scan(vault).into_iter().find(|(k, _)| k == &key).and_then(|(_, row)| row.read_in_form().ok())
}

/// Sentence 1, against the stand-in of calendar answering `attendee_outside` by calendar's published rule (an Owner's
/// hex id is the vault's own; everyone else is outside): an event whose only attendee is the Owner is no meeting and
/// arms nothing, nothing of this pack is about it, until the Owner opts it in (the watch in the opt-in's own commit);
/// an event with an attendee outside the vault is a meeting by that attendee and is watched with its brief armed.
#[test]
fn an_event_with_an_attendee_outside_the_vault_is_a_meeting_and_the_owner_alone_is_none_until_he_opts_it_in() {
    let mut vault = vault();
    let owner = owner_hex(&mut vault);
    let alone = put_event(&mut vault, "uid-alone", 3 * HOUR, &[owner.as_str()]);
    let outside = put_event(&mut vault, "uid-outside", 3 * HOUR, &[owner.as_str(), "attendee-a@example.org"]);
    let mut receipts = vault.ticks(3);
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: alone }, home());
    assert_eq!((seen.meeting, seen.reasons), (false, vec![]), "the Owner alone is no meeting");
    assert!(watch_of(&mut vault, alone).is_none(), "no watch is written");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: outside }, home());
    assert_eq!((seen.meeting, seen.reasons), (true, vec![MeetingReason::Attendee]), "an attendee outside the vault makes a meeting");
    assert!(watch_of(&mut vault, outside).is_some_and(|w| w.brief_due_ms.is_some()), "it is watched, its brief armed");
    receipts.extend(vault.tick_after(26 * HOUR * 1_000).receipts);
    assert!(receipts.iter().filter(|r| r.verb == jobs::BRIEF_DELIVER || r.verb == jobs::OUTCOME_ASK).count() > 0, "the meeting's jobs fired");
    let marker = alone.to_stored();
    let about: Vec<_> = scan(&mut vault).into_iter().filter(|(key, row)| row.kind.as_str().starts_with("meetings.") && (key.key.starts_with(&marker) || row.body.windows(marker.len()).any(|w| w == marker))).collect();
    assert!(about.is_empty(), "no row of this pack is about the Owner's own event: {about:?}");
    opt_in(&mut vault, alone);
    assert!(watch_of(&mut vault, alone).is_some_and(|w| w.brief_due_ms.is_none()), "the opt-in's own commit wrote the watch");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: alone }, home());
    assert_eq!(seen.reasons, vec![MeetingReason::OptedIn]);
}

/// The Owner switches `calendar` (the test pack in its place) off or on, with the core's verb at the vault's log.
fn switch_calendar(vault: &mut Vault, verb: core_pack_api::base::register::Name) {
    done(vault.owner_answer(verb.clone(), &calendar_stand_in::PACK, core_vault::log::log_place()), &verb);
}

/// The second reading's MED line on the opt-in: an opt-out right after an opt-in (the same moment of the vault's
/// clock) leaves one opt-in claim believed, the newest, and the event is no meeting with no watch.
#[test]
fn an_opt_out_right_after_an_opt_in_withdraws_it_and_leaves_no_watch() {
    let mut vault = vault();
    let owner = owner_hex(&mut vault);
    let event = meeting(&mut vault, "uid-opt-out", 2 * HOUR, &[owner.as_str()]);
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event, wanted: false }, home());
    let now = core_pack_api::rows::scope::Moment(vault.now());
    let believed: Vec<String> = rows_of_kind(&mut vault, &kinds::OPT_IN).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event && c.believed_at(now)).map(|c| c.value).collect();
    assert_eq!(believed, vec!["off".to_string()], "the opt-out alone is believed");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event }, home());
    assert!(!seen.meeting && watch_of(&mut vault, event).is_none(), "no meeting, no watch");
}

/// The first HIGH of the third reading: `calendar.read`'s answer in calendar's published form (three fields an
/// attendee; the test pack's own copy, as calendar's branch writes it) reads in the pack's form field for field, with
/// two attendees and the fields after the list. A fourth field of the pack's own would misread every such answer.
#[test]
fn calendars_published_answer_with_attendees_reads_field_for_field_in_the_packs_form() {
    use pack_meetings::calendar_forms::{EventSeen, StatusBasis, StatusSaid};
    let attendee = |who: &str, partstat: &str| AttendeeSaid { who: who.into(), role: "req-participant".into(), partstat: partstat.into() };
    let said = calendar_stand_in::EventSeen {
        event: Id::of(TEST, &[b"event"]),
        version: Id::of(TEST, &[b"version"]),
        uid: "uid-published".into(),
        revision: 3,
        origin: OriginSaid::Imported,
        summary: "Quarterly review of the orchard lease".into(),
        description: String::new(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: calendar_stand_in::wall(1_800_000_000),
        end: Some(calendar_stand_in::wall(1_800_003_600)),
        span_utc: Some((1_800_000_000, 1_800_003_599)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: vec![attendee("mailto:ada@example.com", "accepted"), attendee("grace@example.com", "needs-action")],
        meeting_link: Some("https://meet.example.com/orchard".into()),
        status: StatusSaid::Cancelled,
        status_basis: Some(StatusBasis::ImportedCancel),
        proposed: true,
        passports: Vec::new(),
        attendee_outside: vec![true, false],
        status_said_at: Some(1_799_999_000),
    };
    let read: EventSeen = postcard::from_bytes(&postcard::to_allocvec(&said).expect("plain data")).expect("calendar's answer reads in the pack's form");
    let triples: Vec<(String, String, String)> = read.attendees.iter().map(|a| (a.who.clone(), a.role.clone(), a.partstat.clone())).collect();
    let said_triples: Vec<(String, String, String)> = said.attendees.iter().map(|a| (a.who.clone(), a.role.clone(), a.partstat.clone())).collect();
    assert_eq!(triples, said_triples, "every attendee, field for field");
    assert_eq!((read.meeting_link, read.status, read.status_basis, read.proposed), (said.meeting_link, said.status, said.status_basis, said.proposed), "the fields after the list");
    assert_eq!((read.attendee_outside, read.status_said_at), (said.attendee_outside, said.status_said_at), "the two fields calendar added at the end");
}
