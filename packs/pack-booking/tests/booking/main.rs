//! The booking pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this version can prove is one test, named as the
//! sentence. Every test runs with the REAL pack `calendar` installed beside this one.

mod deposits;
mod doors;
mod hearing;
mod invite;
mod moves;
mod readers;
mod real_calendar;
// The far side's own acts (authorise, the mood, the ledger) stand for the run that opens the money path (G58).
#[allow(dead_code)]
mod teller;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_booking::calendar_forms::WallClock;
use pack_booking::event_type::{EventType, HostHours, RoutingMode, WeeklyWallWindow};
use pack_booking::forms::{ConfirmAsk, Confirmed, EventTypePut, EventTypeStored, Held, HoldAsk, PagePut, PageRef, PageStored, PageTerms, Published, SlotShown, SlotsQuery, SlotsShown};
use pack_booking::{declaration, verbs};
use proofs_host::{Build, Vault};

pub const TEST: Purpose = Purpose::new("booking.real_vault_test");
pub const HOUR: u64 = 3_600;
pub const DAY: u64 = 86_400;
pub const BOOKER: &str = "visitor-ada@example.com";

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// A rooted vault with the REAL pack `calendar` and this pack, each installed by the core's verb and one tick.
pub fn vault() -> Vault {
    let build = Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(declaration(), pack_booking::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_calendar::declaration());
    vault.install(&declaration());
    vault
}

/// A UTC instant on the UTC wall, as a caller's page says it (the page has civil time; the pack has none).
pub fn wall(utc: u64) -> WallClock {
    let days = (utc / 86_400) as i64;
    let secs = utc % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let y = (yoe + era * 400 + i64::from(mo <= 2)) as i32;
    WallClock { y, mo, d, h: (secs / 3_600) as u8, mi: (secs % 3_600 / 60) as u8, s: (secs % 60) as u8 }
}

/// The terms of the tests: one host in UTC, every day 09:00 to 17:00, hours of 60 minutes on the hour.
pub fn terms(key: &str) -> EventType {
    EventType {
        key: key.to_owned(),
        duration_min: 60,
        allowed_durations_min: Vec::new(),
        slot_step_min: 60,
        pre_buffer_min: 0,
        post_buffer_min: 0,
        min_notice_secs: 0,
        booking_window_secs: 30 * DAY,
        daily_cap: None,
        weekly_cap: None,
        routing: RoutingMode::Either,
        hosts: vec![HostHours {
            host_ref: "host-a".to_owned(),
            calendar_refs: vec!["the-host's-own-calendar".to_owned()],
            host_tz: "UTC".to_owned(),
            working_hours: (0..7).map(|weekday| WeeklyWallWindow { weekday, start_minute: 540, end_minute: 1_020 }).collect(),
            preferred_hours: Vec::new(),
        }],
        flex_with_ordinary: false,
        flex_windows: Vec::new(),
        deposit: None,
    }
}

/// A published page that offers one event type: the page's id, its token, the event type's id.
pub struct Page {
    pub page: Id,
    pub token: String,
    pub event_type: Id,
}

pub fn event_type(vault: &mut Vault, terms: &EventType) -> Id {
    let stored: EventTypeStored = vault.owner(verbs::EVENT_TYPE_PUT, &EventTypePut { terms: terms.clone() }, home());
    stored.event_type
}

pub fn publish(vault: &mut Vault, key: &str, event_type: Id) -> Page {
    let terms = PageTerms { key: key.to_owned(), display_name: "Office hours".to_owned(), event_types: vec![event_type], invite_from: None };
    let stored: PageStored = vault.owner(verbs::PAGE_PUT, &PagePut { terms }, home());
    let published: Published = vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: stored.page }, home());
    Page { page: stored.page, token: published.page_token, event_type }
}

pub fn published_page(vault: &mut Vault) -> Page {
    // A key of more than eight bytes: Memory refuses an id made from the row's own words, and the key is not one.
    let event_type = event_type(vault, &terms("intro"));
    publish(vault, "office-hours", event_type)
}

/// 00:00 UTC of the day after the vault's today.
pub fn tomorrow(vault: &Vault) -> u64 {
    (vault.now() / 1_000 / DAY + 1) * DAY
}

pub fn session(name: &str) -> Id {
    Id::of(TEST, &[b"session", name.as_bytes()])
}

pub fn slots(vault: &mut Vault, page: &Page, from_utc: u64, to_utc: u64) -> SlotsShown {
    let query = SlotsQuery { page: page.page, page_token: page.token.clone(), event_type: page.event_type, from_utc, to_utc, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    vault.owner(verbs::SLOTS, &query, home())
}

pub fn hold_ask(page: &Page, who: &str, start_utc: u64) -> HoldAsk {
    HoldAsk { page: page.page, page_token: page.token.clone(), event_type: page.event_type, start_utc, end_utc: start_utc + HOUR, visitor_zone: "UTC".to_owned(), session: session(who) }
}

pub fn hold(vault: &mut Vault, page: &Page, who: &str, start_utc: u64) -> Held {
    vault.owner(verbs::HOLD, &hold_ask(page, who, start_utc), home())
}

pub fn confirm_ask(page: &Page, who: &str, held: &Held, start_utc: u64) -> ConfirmAsk {
    ConfirmAsk { page: page.page, page_token: page.token.clone(), hold_token: held.hold_token.clone(), session: session(who), booker: BOOKER.to_owned(), start_wall: wall(start_utc), end_wall: wall(start_utc + HOUR) }
}

pub fn confirm(vault: &mut Vault, page: &Page, who: &str, held: &Held, start_utc: u64) -> Confirmed {
    vault.owner(verbs::CONFIRM, &confirm_ask(page, who, held, start_utc), home())
}

/// A slot held and confirmed by one session: the answer of the confirm.
pub fn booked(vault: &mut Vault, page: &Page, who: &str, start_utc: u64) -> Confirmed {
    let held = hold(vault, page, who, start_utc);
    confirm(vault, page, who, &held, start_utc)
}

pub fn starts(slots: &[SlotShown]) -> Vec<u64> {
    slots.iter().map(|slot| slot.start_utc).collect()
}

/// Every stored row, by the scan after a close; the vault is opened again after it.
pub fn scan(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

/// The stored rows of the pack's own tables and of its claim kinds.
pub fn own_rows(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    scan(vault).into_iter().filter(|(_, row)| row.kind.as_str().starts_with("booking.")).collect()
}

pub fn tables_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let found = vault.tables_holding(value);
    vault.reopen();
    found
}

pub fn refusal_word(answer: CallAnswer) -> String {
    proofs_host::refused(answer).word.as_str().to_owned()
}
