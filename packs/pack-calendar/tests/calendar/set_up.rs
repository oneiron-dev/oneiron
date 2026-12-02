//! The calls every door makes: a vault with the pack installed, an event put, a window read.

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_calendar::forms::{Busy, BusyQuery, EventPut, EventPutOutput, EventRef, EventSeen, ExceptionOf, Occurrences, OccurrencesQuery, OriginSaid, TimeKindSaid, WallClock};
use pack_calendar::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("calendar.door_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A vault with the pack installed by the core's verb and one tick: no step by hand.
pub fn opened() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

pub fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    vault.owner(verb, args, home())
}

pub fn clock(y: i32, mo: u8, d: u8, h: u8, mi: u8) -> WallClock {
    WallClock { y, mo, d, h, mi, s: 0 }
}

pub const BERLIN: &str = "Europe/Berlin";
pub const STANDUP_UID: &str = "standup-0001@example.com";
pub const WEEKLY_ON_MONDAY: &str = "FREQ=WEEKLY;BYDAY=MO";

/// A half-hour event made by hand, zoned in Berlin.
pub fn timed(uid: &str, summary: &str, start: WallClock, end: WallClock) -> EventPut {
    EventPut {
        uid: Some(uid.to_owned()),
        origin: Some(OriginSaid::Native),
        summary: summary.to_owned(),
        description: String::new(),
        time_kind: TimeKindSaid::Zoned,
        free: false,
        start,
        end: Some(end),
        zone: Some(BERLIN.to_owned()),
        rrule: None,
        exception_of: None,
        attendees: Vec::new(),
        meeting_link: None,
        evidence: Vec::new(),
    }
}

/// The weekly stand-up: every Monday from 2 March 2026, 09:00 to 09:30 in Berlin.
pub fn standup() -> EventPut {
    EventPut { rrule: Some(WEEKLY_ON_MONDAY.to_owned()), description: "what each of us does this week".to_owned(), ..timed(STANDUP_UID, "weekly stand-up", clock(2026, 3, 2, 9, 0), clock(2026, 3, 2, 9, 30)) }
}

pub fn put(vault: &mut Vault, event: &EventPut) -> EventPutOutput {
    owner(vault, verbs::EVENT_PUT, event)
}

pub fn read(vault: &mut Vault, event: Id) -> EventSeen {
    owner(vault, verbs::READ, &EventRef { event })
}

/// March 2026, whole, in UNIX seconds.
pub const MARCH: (u64, u64) = (1_772_323_200, 1_775_001_599);

pub fn occurrences(vault: &mut Vault, zone: &str) -> Occurrences {
    owner(vault, verbs::OCCURRENCES, &OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: zone.to_owned(), cursor: None })
}

pub fn busy(vault: &mut Vault, zone: &str) -> Busy {
    owner(vault, verbs::BUSY, &BusyQuery { from_utc: MARCH.0, to_utc: MARCH.1, zone: zone.to_owned(), accounts: Vec::new(), cursor: None })
}

/// The stand-up with the occurrence of 9 March moved to Tuesday 10 March 14:00 and the one of 16 March cancelled.
/// Answers the master, the moved occurrence and the cancelled one.
pub fn standup_with_one_exception_and_one_cancelled_occurrence(vault: &mut Vault) -> (Id, Id, Id) {
    let master = put(vault, &standup()).event;
    let moved = EventPut { exception_of: Some(ExceptionOf { master, original_start_utc: 1_773_043_200 }), ..timed("standup-moved-0001@example.com", "stand-up, moved", clock(2026, 3, 10, 14, 0), clock(2026, 3, 10, 14, 30)) };
    let moved = put(vault, &moved).event;
    let dropped = EventPut { exception_of: Some(ExceptionOf { master, original_start_utc: 1_773_648_000 }), ..timed("standup-dropped-0001@example.com", "stand-up, dropped", clock(2026, 3, 16, 9, 0), clock(2026, 3, 16, 9, 30)) };
    let dropped = put(vault, &dropped).event;
    let _: EventPutOutput = owner(vault, verbs::EVENT_CANCEL, &EventRef { event: dropped });
    (master, moved, dropped)
}

/// Every stored row, after a close; the vault is opened again.
pub fn stored(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

pub fn stored_events(vault: &mut Vault) -> usize {
    stored(vault).into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::EVENT).count()
}

pub fn stored_claims(vault: &mut Vault) -> usize {
    stored(vault).into_iter().filter(|(key, row)| key.table == TABLE_CLAIM && kinds::CLAIMS.contains(&row.kind)).count()
}

pub fn entity_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

/// The name the test's calendar file is imported under.
pub const FILE: &str = "file:team-0001.ics";
pub const REVIEW_UID: &str = "review-0001@example.com";
pub const OFFSITE_UID: &str = "offsite-0001@example.com";

/// A calendar file with two events: a review on 4 March 10:00 to 11:00 in Berlin, and an offsite on 12 March
/// 09:00 to 17:00 UTC.
pub fn team_file(review_sequence: u32, review_summary: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//team//EN\r\n\
BEGIN:VEVENT\r\nUID:{REVIEW_UID}\r\nSEQUENCE:{review_sequence}\r\nDTSTAMP:20260301T000000Z\r\n\
DTSTART;TZID=Europe/Berlin:20260304T100000\r\nDTEND;TZID=Europe/Berlin:20260304T110000\r\n\
SUMMARY:{review_summary}\r\nDESCRIPTION:bring the figures of the quarter\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:{OFFSITE_UID}\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nDTEND:20260312T170000Z\r\n\
SUMMARY:team offsite\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

pub fn import(vault: &mut Vault, text: Vec<u8>, whole_view: bool) -> pack_calendar::forms::ImportOutput {
    owner(vault, verbs::IMPORT, &pack_calendar::forms::ImportArgs { system: FILE.to_owned(), text, whole_view })
}

/// The Owner reads the list that waits for `system` and answers for that version of it.
pub fn settle_as(vault: &mut Vault, system: &str, accept: bool) -> pack_calendar::forms::SettleOutput {
    let list: pack_calendar::forms::ReviewList = owner(vault, verbs::REVIEW_LIST, &pack_calendar::forms::ReviewRef { system: system.to_owned() });
    owner(vault, verbs::REVIEW_SETTLE, &pack_calendar::forms::SettleArgs { system: system.to_owned(), accept, reviewed: list.version })
}

pub fn settle(vault: &mut Vault, accept: bool) -> pack_calendar::forms::SettleOutput {
    settle_as(vault, FILE, accept)
}

/// The id the pack gives the event of `uid` at `home()`: the rule other packs read in the pack's notes.
pub fn event_of(uid: &str) -> Id {
    let place = postcard::to_allocvec(&home()).expect("plain data");
    let origin = Id::of(pack_calendar::purposes::UID, &[&place, uid.as_bytes()]).to_stored();
    core_pack_api::rows::memory::EntityId::of(&[kinds::EVENT.as_str().as_bytes(), &origin]).0
}

/// True for a key of the pack's tables or of Memory's.
pub fn is_content(key: &RowKey) -> bool {
    key.table.as_str().starts_with("calendar.") || key.table.as_str().starts_with("memory.")
}

/// The key, the body and the version of every stored row of the pack's tables and of Memory's: a row written
/// again with the same bytes has another version.
pub fn stored_content(vault: &mut Vault) -> Vec<(RowKey, Vec<u8>, Id)> {
    stored(vault).into_iter().filter(|(key, _)| is_content(key)).map(|(key, row)| (key, row.body.clone(), row.version())).collect()
}

/// The system the test's account imports under, and its calendar at the service.
pub const TEAM: &str = "caldav:team-0001";

/// A vault with the pack and the tests' filler of `calendar.wire` installed, and one account attached.
pub fn opened_with_an_account() -> (Vault, Id) {
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&declaration());
    vault.install(&filler_declaration);
    let attached: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &pack_calendar::forms::AccountArgs { connector: crate::wire_filler::FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: None });
    (vault, attached.account)
}

/// One event's calendar text as a CalDAV resource holds it: one VCALENDAR, one UID.
pub fn resource(uid: &str, summary: &str, start: &str, end: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//caldav//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:{start}\r\nDTEND:{end}\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n").into_bytes()
}

/// What the far calendar holds from now on.
pub fn far_holds(vault: &mut Vault, login_refused: bool, uids: &[&str]) {
    let resources = uids.iter().map(|uid| (format!("/calendars/team-0001/{uid}.ics"), format!("\"etag-of-{uid}\""), resource(uid, &format!("event {uid}"), "20260312T090000Z", "20260312T100000Z"))).collect();
    let _: crate::wire_filler::Far = owner(vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused, resources });
}

pub fn pull(vault: &mut Vault, account: Id) -> pack_calendar::forms::PullOutput {
    owner(vault, verbs::PULL, &pack_calendar::forms::AccountRef { account })
}

/// One pull of an account the Owner admitted himself, and the tick at which the pack's own work settles what the
/// pull brought, on Memory's verdict: a connected and admitted calendar's events come in one tick after their pull.
pub fn pull_settled(vault: &mut Vault, account: Id) -> pack_calendar::forms::PullOutput {
    let pulled = pull(vault, account);
    vault.ticks(8);
    pulled
}

pub fn settle_system(vault: &mut Vault, system: &str) -> pack_calendar::forms::SettleOutput {
    settle_as(vault, system, true)
}

/// The Owner himself gives the account its standing admission: the import Setting at the account's row, set by
/// the core's own verb in his own act (no verb of the pack can set it).
pub fn admit(vault: &mut Vault, account: Id) {
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    let admission = RowSlotValue { at: RowSlot { key: pack_calendar::keys::IMPORT_SETTLES, kind: kinds::ACCOUNT, row: RowKey::by_id(kinds::ACCOUNT, account), person: None }, value: core_pack_api::decls::setting::Value::Bool(true) };
    let set = vault.owner_answer(SET_AT_ROW, &admission, home());
    vault.done_or_confirmed(set, &SET_AT_ROW);
}

/// The system and the calendar of the tests' account at a collection that keeps sync tokens.
pub const SYNCED: &str = "caldav:synced-0001";

pub fn synced_account() -> pack_calendar::forms::AccountArgs {
    pack_calendar::forms::AccountArgs { connector: crate::wire_filler::FILLER, system: SYNCED.to_owned(), calendar: "/sync/team-0001/".to_owned(), read_only: true, own_address: None }
}

/// A vault with the pack and the tests' filler installed, and one account attached at a collection with sync tokens.
pub fn opened_with_a_synced_account() -> (Vault, Id) {
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&declaration());
    vault.install(&filler_declaration);
    let attached: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &synced_account());
    (vault, attached.account)
}

/// What the collection with sync tokens holds from now on: each event with a mark that makes its revision and its
/// text (the same mark: the same resource, unchanged).
pub fn synced_holds(vault: &mut Vault, events: &[(&str, &str)]) {
    let resources = events.iter().map(|(uid, mark)| (format!("/sync/team-0001/{uid}.ics"), format!("\"etag-{mark}-of-{uid}\""), resource(uid, &format!("event {uid} as of {mark}"), "20260312T090000Z", "20260312T100000Z"))).collect();
    let _: crate::wire_filler::Far = owner(vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources });
}
