//! The push: the event as it stands, written to the calendar of one account through the port `calendar.wire`.
//!
//! Old code: `crates/oneiron/src/calendar/connectors/outbound.rs` (REWRITE: the old code is the list of cases) and
//! `connectors/remote.rs`, `render_component` (what an owner's event renders as). The cases kept:
//! - the pending state is written BEFORE anything is known of the outcome, and a push whose outcome is not known is
//!   never sent again on a guess: a look-up of what the service holds settles it;
//! - the write carries the condition "unchanged since it was read": the vault must have read the text the service
//!   holds (its admitted passport of this system, or its own settled push); a text it has not read is never
//!   written over (the old `EtagMismatch`, "it never overwrites blind");
//! - the UID is the event's own and is used again on every push; the SEQUENCE is raised only when the service
//!   already holds the UID, above every admitted passport's and above the copy the service holds;
//! - the text is rendered from the event's own facts, its time as it was said; it names no attendee (a calendar
//!   service sends invitations of its own to the attendees of a text put to it);
//! - a text that comes back with the SEQUENCE and the content hash of a push is that push's echo: the import
//!   writes nothing for it (the old pull request 10364), also while the push still waits for its look-up.
//! Not carried: the hold-back of cancelled members and the deposit rules (a booking pack's), the write marker (the
//! echo is told by the hash of the pack's own parser), the render over an archived source.

use super::event::{EventState, event_key, load_one, no_such_event};
use super::import::{Came, admitted_row, parsed, put_from_event, put_text_row, text_key, waiting_key, waiting_stated};
use super::wire::{account, account_key, asked, next_pull_secs};
use super::{Call, args, done, refuse};
use crate::claim_text::{Fact, PassportValue};
use crate::claim_values::{CalendarBusyTransparency, CalendarStatus, CalendarTimeKind, CalendarWallTimeValue};
use crate::forms::{AccountRow, PushArgs, PushOutput, PushRow, PushState, SourceTextRow, WireEnd, WireLookUp, WireLookedUp, WirePut, WirePutAnswer};
use crate::ics::{escape_ics_text, ics_utc_timestamp};
use crate::{PACK, keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewClaim, Source, Stake, claim_key};
use core_pack_api::rows::scope::{Moment, Window, level};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, armed_about};

/// The product id of a text the pack renders for a calendar.
const PRODUCT_ID: &str = "-//oneiron//calendar//EN";

pub(crate) fn push_key(event: EntityId, account: Id) -> RowKey {
    RowKey::new(kinds::PUSH_STATE, [event.0.to_stored().as_slice(), account.to_stored().as_slice()].concat())
}

fn push_row(call: &Call, key: &RowKey) -> Option<PushRow> {
    call.view.get(key).filter(|row| row.place == call.cx.place).and_then(|row| row.read_in_form().ok())
}

/// True when a text of `event` that came from `system` with this SEQUENCE and content hash is the echo of a push
/// of the pack's own to an account of that system: pending or settled, it is the text the pack wrote there.
pub(crate) fn is_echo_of_a_push(call: &Call, event: EntityId, system: &str, sequence: u32, content_hash: [u8; 32]) -> bool {
    let pushes = call.view.scan(&kinds::PUSH_STATE, &event.0.to_stored()).into_iter().filter(|(_, row)| row.place == call.cx.place).filter_map(|(_, row)| row.read_in_form::<PushRow>().ok());
    pushes.filter(|push| matches!(push.state, PushState::Asked | PushState::Settled) && push.sequence == sequence && push.content_hash == content_hash).any(|push| account(call, push.account).is_ok_and(|(_, row)| row.system == system))
}

fn date_time(wall: CalendarWallTimeValue) -> String {
    format!("{:04}{:02}{:02}T{:02}{:02}{:02}", wall.y, wall.mo, wall.d, wall.h, wall.mi, wall.s)
}

/// The calendar text of one event as it stands: one VCALENDAR, one VEVENT. Its time as it was said (an all-day
/// event as dates, a floating one as a wall time, a zoned one with its zone, any other on the UTC clock); `DTSTAMP`
/// is the moment the event's row was last written, so the same event renders the same bytes.
fn rendered(event: &EventState, sequence: u32, description: &str, written_at: u64) -> Result<Vec<u8>, Refusal> {
    let bad = |why: &str| refuse(words::BAD_VALUE, why.to_owned());
    let stamp = |at: u64| ics_utc_timestamp(at).map_err(super::bad_value);
    let kind = event.time_kind();
    let zone = event.believed().find_map(|fact| if let Fact::Tz(zone) = fact { Some(zone.as_str()) } else { None }).filter(|zone| *zone != "UTC");
    let mut lines = vec!["BEGIN:VCALENDAR".to_owned(), "VERSION:2.0".to_owned(), format!("PRODID:{PRODUCT_ID}"), "BEGIN:VEVENT".to_owned(), format!("UID:{}", escape_ics_text(event.uid())), format!("DTSTAMP:{}", stamp(written_at)?)];
    let said = |name: &str, wall: CalendarWallTimeValue| match (kind.map(|kind| kind.kind), zone) {
        (Some(CalendarTimeKind::AllDay), _) => Ok(format!("{name};VALUE=DATE:{:04}{:02}{:02}", wall.y, wall.mo, wall.d)),
        (Some(CalendarTimeKind::Floating), _) => Ok(format!("{name}:{}", date_time(wall))),
        // Old `render_component`: a zone that would break the line it stands in is refused, never written.
        (Some(CalendarTimeKind::Zoned), Some(zone)) if zone.contains(['\r', '\n', ';', ':', '"']) => Err(bad("the event's zone does not write as a parameter of a calendar text")),
        (Some(CalendarTimeKind::Zoned), Some(zone)) => Ok(format!("{name};TZID={zone}:{}", date_time(wall))),
        _ => Ok(format!("{name}:{}Z", date_time(wall))),
    };
    match (event.wall_time(), event.span()) {
        (Some((start, end)), _) => {
            lines.push(said("DTSTART", start)?);
            lines.extend(end.map(|end| said("DTEND", end)).transpose()?);
        }
        (None, (0, 0)) => return Err(bad("the event's time is not shown here: a text of it cannot be written")),
        (None, (first, last)) => lines.extend([format!("DTSTART:{}", stamp(first)?), format!("DTEND:{}", stamp(last.saturating_add(1))?)]),
    }
    lines.push(format!("SEQUENCE:{sequence}"));
    lines.push(format!("SUMMARY:{}", escape_ics_text(&event.body.label)));
    if !description.is_empty() {
        lines.push(format!("DESCRIPTION:{}", escape_ics_text(description)));
    }
    let free = kind.is_some_and(|kind| kind.busy_transparency == CalendarBusyTransparency::Free);
    lines.push(format!("TRANSP:{}", if free { "TRANSPARENT" } else { "OPAQUE" }));
    if event.believed().any(|fact| matches!(fact, Fact::Status(status) if status.status == CalendarStatus::Cancelled)) {
        lines.push("STATUS:CANCELLED".to_owned());
    }
    lines.extend(["END:VEVENT".to_owned(), "END:VCALENDAR".to_owned()]);
    Ok(lines.iter().flat_map(|line| [line.as_str(), "\r\n"]).collect::<String>().into_bytes())
}

/// The one event of `uid` in a calendar text, when the text reads and holds it.
fn event_in(text: &[u8], uid: &str) -> Option<Came> {
    parsed(text).ok()?.into_iter().find(|came| came.event.uid == uid && came.event.properties.recurrence_id_utc.is_none())
}

/// The account a push writes to, at the call's own place: attached, both ways and in service.
fn pushed_to(call: &Call, id: Id) -> Result<AccountRow, Refusal> {
    let (stored, row) = account(call, id)?;
    if !row.attached {
        return Err(refuse(words::NO_SUCH_ACCOUNT, "the account is detached"));
    }
    if stored.place != call.cx.place {
        return Err(refuse(words::ACCOUNT_ELSEWHERE, "the account sits at another place inside this one: push at its own place"));
    }
    if row.read_only {
        return Err(refuse(words::ACCOUNT_READ_ONLY, "the account is attached read only: attach it both ways to push to its calendar"));
    }
    if row.paused {
        return Err(refuse(words::ACCOUNT_PAUSED, "the account is paused: its attach takes it up again"));
    }
    Ok(row)
}

fn seen(row: &PushRow) -> PushOutput {
    PushOutput { event: row.event, account: row.account, sequence: row.sequence, state: row.state }
}

/// `calendar.push`: asks the wire what the service holds under the event's UID, and when the vault has read that
/// (or the service holds nothing and the vault knows of nothing there) hands the event's text to the connector
/// with that condition. It writes the push's row as asked and arms the look-up that settles it; it states no
/// passport: only the look-up knows what the service holds.
pub(crate) fn push(call: &Call, named: PushArgs) -> Result<Answer, Refusal> {
    let to = pushed_to(call, named.account)?;
    let event = load_one(call, EntityId(named.event)).filter(|event| event.place == call.cx.place).ok_or_else(no_such_event)?;
    // NOT DONE: a series goes to a service as ONE text with its exceptions; this build writes single events.
    if event.has_series() || event.believed().any(|fact| matches!(fact, Fact::SeriesException(_))) {
        return Err(refuse(words::BAD_VALUE, "a series and a detached occurrence are not pushed by this build"));
    }
    let key = push_key(event.id, named.account);
    let before = push_row(call, &key);
    if before.as_ref().is_some_and(|row| row.state == PushState::Asked) {
        return Err(refuse(words::PUSH_PENDING, "the outcome of the push before is not known yet: calendar.push.settle looks it up"));
    }
    let uid = event.uid().to_owned();
    let look_up = WireLookUp { account: named.account, calendar: to.calendar.clone(), uid: uid.clone() };
    let held: WireLookedUp = match asked(call, &to.connector, ports::LOOK_UP, &look_up)? {
        Ok(held) => held,
        Err(waits) => return Ok(waits),
    };
    match held.end {
        WireEnd::Done => {}
        WireEnd::LoginRefused => return Err(refuse(words::LOGIN_REFUSED, "the connector's login was refused: nothing was pushed")),
        _ => return Err(refuse(words::WIRE_LATER, "the connector could not tell what the service holds: nothing was pushed")),
    }
    // What the vault has read of this system: its admitted passport of the UID, and its own settled push.
    let admitted: Vec<&PassportValue> = event.claims.iter().filter(|claim| claim.believed && claim.imported).filter_map(|claim| if let Fact::Passport(value) = &claim.fact { Some(value) } else { None }).collect();
    let own = admitted.iter().copied().filter(|value| value.system == to.system && value.uid == uid && value.present).max_by_key(|value| (value.revision, value.seen_at));
    let settled = before.as_ref().filter(|row| row.state == PushState::Settled);
    let there = held.found.as_ref().map(|found| (found, event_in(&found.text, &uid)));
    let behind = || refuse(words::REVISION_BEHIND, "the service holds a text of this event that the vault has not read, or holds none where the vault read one: pull the account, then push");
    let (resource, unchanged_since, floor) = match &there {
        None if own.is_none() && settled.is_none() => (None, None, None),
        None => return Err(behind()),
        Some((found, Some(came))) => {
            let read = |sequence: u32, hash: [u8; 32]| came.event.sequence == sequence && came.event.content_hash == hash;
            if !(own.is_some_and(|value| read(value.revision, value.content_hash)) || settled.is_some_and(|row| read(row.sequence, row.content_hash))) {
                return Err(behind());
            }
            (Some(found.resource.clone()), Some(found.revision.clone()), Some(came.event.sequence))
        }
        Some((_, None)) => return Err(behind()),
    };
    // The SEQUENCE is raised only when the service already holds the UID.
    let highest = admitted.iter().filter(|value| value.uid == uid).map(|value| value.revision).chain(floor).max().unwrap_or(0);
    let sequence = if floor.is_some() { highest.checked_add(1).ok_or_else(|| refuse(words::BAD_VALUE, "the event's SEQUENCE cannot be raised"))? } else { highest };
    let written_at = call.core.memory().read_row(call.view, &event_key(event.id)).map_or(0, |row| row.stamp.when.0 / 1000);
    let text = rendered(&event, sequence, &call.core.memory().read_document(call.view, event.id).unwrap_or_default(), written_at)?;
    let content_hash = event_in(&text, &uid).ok_or_else(|| refuse(words::TEXT_UNREADABLE, "the text rendered for the event does not read back as one event"))?.event.content_hash;
    let put = WirePut { account: named.account, calendar: to.calendar.clone(), uid, resource, unchanged_since, text };
    let answer: WirePutAnswer = match asked(call, &to.connector, ports::PUT, &put)? {
        Ok(answer) => answer,
        Err(waits) => return Ok(waits),
    };
    match answer.end {
        // Whatever the answer names, what the service holds now is looked up: an answer is no proof of it.
        WireEnd::Done | WireEnd::Later => {}
        WireEnd::LoginRefused => return Err(refuse(words::LOGIN_REFUSED, "the connector's login was refused: nothing was pushed")),
        WireEnd::Changed | WireEnd::NotThere => return Err(behind()),
    }
    let row = PushRow { event: event.id.0, account: named.account, sequence, content_hash, state: PushState::Asked, asked_at: call.cx.at.0, settled_at: None };
    let batch = put_from_event(call, &kinds::PUSH_STATE, key.clone(), event.id, event.place, &row, Batch::new())?;
    let due = Moment(call.cx.at.0 + next_pull_secs(call, named.account) * 1000);
    done(&seen(&row), batch).map(|answer| answer.arming(verbs::PUSH_SETTLE, key, due))
}

/// `calendar.push.settle`: the look-up of one push whose outcome is not known. The job's firing names the push by
/// the row it was armed for; a call by hand names it in its arguments. The service holds the pushed text: the push
/// is settled and its passport is stated, with the text the service holds kept beside it. It holds another text or
/// none: the push is over and says so; nothing is sent again. It cannot tell: the look-up is armed again.
pub(crate) fn settle(call: &Call, input: &[u8], frame_args: &[u8]) -> Result<Answer, Refusal> {
    let key = if call.cx.is_own_act_of(&PACK) {
        armed_about(input).ok().filter(|about| about.table == kinds::PUSH_STATE).ok_or_else(|| refuse(words::NO_SUCH_PUSH, "the firing is about no push"))?
    } else {
        let named = args::<PushArgs>(frame_args)?;
        push_key(EntityId(named.event), named.account)
    };
    // A push that is settled, or whose event or account is gone or detached, is looked up no more.
    let nothing_to_do = |row: &PushRow| done(&seen(row), Batch::new()).map(|answer| answer.disarming(verbs::PUSH_SETTLE, key.clone()));
    let mut row = push_row(call, &key).ok_or_else(|| refuse(words::NO_SUCH_PUSH, "no push of that event to that account is shown here"))?;
    let (Some(event), Ok((_, to))) = (load_one(call, EntityId(row.event)).filter(|event| event.place == call.cx.place), account(call, row.account)) else { return nothing_to_do(&row) };
    if row.state != PushState::Asked || !to.attached {
        return nothing_to_do(&row);
    }
    let look_up = WireLookUp { account: row.account, calendar: to.calendar.clone(), uid: event.uid().to_owned() };
    let held: WireLookedUp = match asked(call, &to.connector, ports::LOOK_UP, &look_up)? {
        Ok(held) => held,
        Err(waits) => return Ok(waits),
    };
    if held.end != WireEnd::Done {
        // The service could not tell: nothing is known, nothing is written, and the look-up is asked again.
        let again = Moment(call.cx.at.0 + next_pull_secs(call, row.account) * 1000);
        return done(&seen(&row), Batch::new()).map(|answer| answer.arming(verbs::PUSH_SETTLE, key, again));
    }
    let there = held.found.as_ref().map(|found| event_in(&found.text, event.uid()));
    (row.state, row.settled_at) = (
        match &there {
            None => PushState::NotThere,
            Some(Some(came)) if came.event.sequence == row.sequence && came.event.content_hash == row.content_hash => PushState::Settled,
            Some(_) => PushState::Differs,
        },
        Some(call.cx.at.0),
    );
    let mut batch = put_from_event(call, &kinds::PUSH_STATE, key.clone(), event.id, event.place, &row, Batch::new())?;
    if let (PushState::Settled, Some(Some(came))) = (row.state, &there) {
        let (memory, writer) = (call.core.memory(), call.writer());
        // The passport of the system for what it holds now: the pack's own text. It replaces what a revision of
        // this system that still waits here stated (the service no longer holds that revision).
        let waited = waiting_stated(call, &event, &to.system);
        // The account's standing admission (the import Setting at its row, set by the Owner himself): with it the
        // passport is stated from the account's row and Memory settles it at its birth, so it takes the place of
        // the system's admitted passport now; without it the passport waits for the review, as every import does.
        let account_row = account_key(row.account);
        let admitted = call.core.setting_at_row(&keys::IMPORT_SETTLES, &kinds::ACCOUNT, &account_row, None).ok().and_then(|value| value.as_bool()).unwrap_or(false);
        let own = admitted.then(|| admitted_row(call, event.id, &to.system)).flatten().map_or(Vec::new(), |own| own.claims);
        let replaced: Vec<_> = event.claims.iter().filter(|claim| admitted && claim.believed && matches!(&claim.fact, Fact::Passport(value) if value.system == to.system)).map(|claim| claim.id).collect();
        for claim in waited.iter().chain(&replaced) {
            batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, *claim))?);
        }
        let passport = Fact::Passport(PassportValue { system: to.system.clone(), uid: event.uid().to_owned(), revision: row.sequence, content_hash: row.content_hash, outbound: true, seen_at: call.now_secs(), present: true });
        let origin = [b"push/".as_slice(), &row.account.to_stored(), b"/", row.sequence.to_string().as_bytes()].concat();
        let new = NewClaim { subject: event.id, predicate: passport.predicate(), value: passport.text(), holds: Window::ALWAYS, place: event.place, source: Source::Imported, stake: Stake::Ordinary, level: level::PRIVATE, written_from: if admitted { vec![account_row] } else { Vec::new() }, origin };
        let (claim, stating) = memory.state_claim(call.view, call.kind(&kinds::PASSPORT), &writer, new)?;
        batch = batch.and(stating);
        // The text the service holds, exact, with the claim it is the evidence of: the system's admitted text when
        // the passport is settled at its birth, else its revision that waits, whose approval admits both.
        let kept = Some((call.core.stage_blob(&came.raw)?, came.raw.len() as u64));
        let stands = own.into_iter().filter(|claim| !replaced.contains(claim)).chain([claim]).collect();
        // The resource and the revision the look-up named: a later listing that names them again fetches nothing.
        let seen_as = held.found.as_ref().map(|found| (found.resource.clone(), found.revision.clone()));
        let text = SourceTextRow { system: to.system.clone(), start_utc: 0, end_utc: 0, summary: String::new(), description: String::new(), kept, claims: stands, seen_as };
        let at = if admitted { text_key(event.id, &to.system) } else { waiting_key(event.id, &to.system) };
        batch = put_text_row(call, at, event.id, event.place, &text, batch)?;
        if admitted && !waited.is_empty() {
            batch = batch.delete(waiting_key(event.id, &to.system));
        }
    }
    let word = if row.state == PushState::Settled { words::PUSHED } else { words::CONFLICT };
    done(&seen(&row), batch).map(|answer| answer.ending_in(word).disarming(verbs::PUSH_SETTLE, key))
}
