//! The meetings pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this build can prove is one test, named as the sentence.
//! Every test runs with the REAL pack `calendar` installed beside this one (`vault`), but four: those run against a
//! test pack in its place (`stand_in_vault`, `calendar_stand_in`), each saying why the real pack cannot make the case.

mod calendar_stand_in;
mod record_place;
mod brief;
mod question;
mod outcomes;
mod hearing;
mod doors;
mod readers;
mod real_calendar;

use pack_calendar::forms::{AttendeeSaid, EventPut, EventPutOutput, OriginSaid, TimeKindSaid, WallClock};
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{ClaimBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_meetings::forms::{EventRef, MeetingSeen, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeSeen, OutcomeStated, WatchRow};
use pack_meetings::{declaration, jobs, kinds, receipts, verbs};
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

/// A UTC instant on calendar's UTC wall.
fn wall(utc: u64) -> WallClock {
    let pack_meetings::calendar_forms::WallClock { y, mo, d, h, mi, s } = calendar_stand_in::wall(utc);
    WallClock { y, mo, d, h, mi, s }
}

/// An event starting `in_secs` from now, one hour long, with these attendees: `calendar.event.put` in calendar's own
/// form (the test pack in its place takes the same bytes).
fn put_event(vault: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let start = vault.now() / 1_000 + in_secs;
    let put = EventPut {
        uid: Some(uid.into()),
        origin: Some(OriginSaid::Native),
        summary: "Quarterly review of the orchard lease".into(),
        description: "Bring the pruning figures".into(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: wall(start),
        end: Some(wall(start + HOUR)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: attendees.iter().map(|who| AttendeeSaid { who: who.to_string(), role: "req-participant".into(), partstat: "needs-action".into() }).collect(),
        meeting_link: None,
        evidence: Vec::new(),
    };
    let put: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &put, home());
    put.event
}

/// The test pack's cancel or absence of the event.
/// The core's word for a claim of a pack's kind taken by the core's generic verbs (need CLAIM-KIND-DOOR, landed).
const PACKS_KIND: &str = "gate.row_of_a_packs_kind";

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
