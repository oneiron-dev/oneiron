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
    done_as(vault.owner_answer(verb, args, home()))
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
