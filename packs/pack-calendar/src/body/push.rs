//! The push: the event as it stands, written to the calendar of one account through the port `calendar.wire`.
//!
//! Old code: `crates/oneiron/src/calendar/connectors/outbound.rs` (REWRITE: the old code is the list of cases) and
//! `connectors/remote.rs`, `render_component` (what an owner's event renders as). The cases kept:
//! - THE INTENT STANDS BEFORE THE WRITE (old `outbound.rs`, the outbox staged first): `calendar.push` commits the
//!   push's row, pending and bound to the event's approved version, and enqueues ONE piece of the pack's own work;
//!   a try of that work hands the text to the connector. Whatever the try hears (an answer, one that does not
//!   read, none at hand, a refusal), the intent stands and no second write starts: a push whose outcome is not
//!   known is never sent again on a guess, and a look-up of what the service holds settles it;
//! - the approval names what it approves: the event's version and the revision the destination holds. A push
//!   approved after either changed hands nothing over;
//! - the write carries the condition "unchanged since it was read": the vault must have read the text the service
//!   holds (its admitted passport of this system, or its own settled push); a text it has not read is never
//!   written over (the old `EtagMismatch`, "it never overwrites blind");
//! - the UID is the event's own and is used again on every push; the SEQUENCE is raised only when the service
//!   already holds the UID, above every admitted passport's and above the copy the service holds;
//! - the text is rendered from the event's own facts, its time as it was said; it names no attendee (a calendar
//!   service sends invitations of its own to the attendees of a text put to it);
//! - a text that comes back with the SEQUENCE and the content hash of a push is that push's echo: the import
//!   writes nothing for it (the old pull request 10364), also while the push still waits for its look-up, and
//!   also AFTER the push ended as a conflict: the row keeps the write it handed over, and the writes before it.
//! Not carried: the hold-back of cancelled members and the deposit rules (a booking pack's), the write marker (the
//! echo is told by the hash of the pack's own parser), the render over an archived source.

use super::event::{EventState, event_key, load_one, no_such_event};
use super::import::{Came, admitted_row, parsed, put_from_event, put_text_row, text_key, waiting_key, waiting_stated};
use super::wire::{account, account_key, asked, next_pull_secs};
use super::{Call, args, done, refuse};
use crate::claim_text::{Fact, PassportValue};
use crate::claim_values::{CalendarBusyTransparency, CalendarStatus, CalendarTimeKind, CalendarWallTimeValue};
use crate::forms::{AccountRow, PushArgs, PushOutput, PushRef, PushRow, PushState, SourceTextRow, WireEnd, WireLookUp, WireLookedUp, WirePut};
use crate::ics::{escape_ics_text, ics_utc_timestamp};
use crate::{PACK, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewClaim, Source, Stake, claim_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, BoundEnvelope, PortAnswer, PortCall, WorkTry, armed_about};

/// The product id of a text the pack renders for a calendar.
const PRODUCT_ID: &str = "-//oneiron//calendar//EN";

pub(crate) fn push_key(event: EntityId, account: Id) -> RowKey {
    RowKey::new(kinds::PUSH_STATE, [event.0.to_stored().as_slice(), account.to_stored().as_slice()].concat())
}

fn push_row(call: &Call, key: &RowKey) -> Option<PushRow> {
    call.view.get(key).filter(|row| row.place == call.cx.place).and_then(|row| row.read_in_form().ok())
}

/// True when a text of `event` that came from `system` with this SEQUENCE and content hash is the echo of a push
/// of the pack's own to an account of that system: the text the pack wrote there. The evidence is the write the
/// push's row names once it was handed to the connector, WHATEVER the push's state since (pending, settled, or
/// ended as a conflict: a late copy of a write that lost to another writer is still the pack's own text and no
/// word of the organiser), and each earlier write the row keeps.
pub(crate) fn is_echo_of_a_push(call: &Call, event: EntityId, system: &str, sequence: u32, content_hash: [u8; 32]) -> bool {
    let pushes = call.view.scan(&kinds::PUSH_STATE, &event.0.to_stored()).into_iter().filter(|(_, row)| row.place == call.cx.place).filter_map(|(_, row)| row.read_in_form::<PushRow>().ok());
    let wrote = |push: &PushRow| (push.handed_at.is_some() && (push.sequence, push.content_hash) == (sequence, content_hash)) || push.earlier.contains(&(sequence, content_hash));
    pushes.filter(wrote).any(|push| account(call, push.account).is_ok_and(|(_, row)| row.system == system))
}

/// True when the pack's own write of `event` to an account of `system`, handed to its connector, says the event is
/// cancelled: a tombstone of that resource is then the echo of the pack's own write (old `ingest/admission.rs`:
/// "unless it is the engine's own cancelled write coming back").
pub(crate) fn wrote_cancelled(call: &Call, event: EntityId, system: &str) -> bool {
    let pushes = call.view.scan(&kinds::PUSH_STATE, &event.0.to_stored()).into_iter().filter(|(_, row)| row.place == call.cx.place).filter_map(|(_, row)| row.read_in_form::<PushRow>().ok());
    pushes.filter(|push| push.says_cancelled && push.handed_at.is_some()).any(|push| account(call, push.account).is_ok_and(|(_, row)| row.system == system))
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
    if says_cancelled(event) {
        lines.push("STATUS:CANCELLED".to_owned());
    }
    lines.extend(["END:VEVENT".to_owned(), "END:VCALENDAR".to_owned()]);
    Ok(lines.iter().flat_map(|line| [line.as_str(), "\r\n"]).collect::<String>().into_bytes())
}

fn says_cancelled(event: &EventState) -> bool {
    event.believed().any(|fact| matches!(fact, Fact::Status(status) if status.status == CalendarStatus::Cancelled))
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

/// `calendar.push`: checks that the event and the destination stand as the approval names them, asks the wire what
/// the service holds under the event's UID (a read), and when the vault has read that (or the service holds nothing
/// and the vault knows of nothing there) COMMITS THE INTENT: the push's row, pending, with the SEQUENCE and the
/// content hash of the text, the event's approved version and the condition of the write. It hands nothing to the
/// connector itself: it enqueues the one piece of work that does ([`write`]) and arms the look-up that settles it.
/// It states no passport: only the look-up knows what the service holds.
pub(crate) fn push(call: &Call, named: PushArgs) -> Result<Answer, Refusal> {
    let to = pushed_to(call, named.account)?;
    let event = load_one(call, EntityId(named.event)).filter(|event| event.place == call.cx.place).ok_or_else(no_such_event)?;
    // The approval names the version it approves: an event that changed since is not the one that was approved.
    if event.version != named.version {
        return Err(refuse(words::EVENT_CHANGED, "the event changed since it was read: read it again and name that version"));
    }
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
    let (over, floor) = match &there {
        None if own.is_none() && settled.is_none() => (None, None),
        None => return Err(behind()),
        Some((found, Some(came))) => {
            let read = |sequence: u32, hash: [u8; 32]| came.event.sequence == sequence && came.event.content_hash == hash;
            if !(own.is_some_and(|value| read(value.revision, value.content_hash)) || settled.is_some_and(|row| read(row.sequence, row.content_hash))) {
                return Err(behind());
            }
            (Some((found.resource.clone(), found.revision.clone())), Some(came.event.sequence))
        }
        Some((_, None)) => return Err(behind()),
    };
    // The destination's revision as the approval names it: what stands there is what the caller saw there.
    if floor != named.destination_revision {
        return Err(refuse(words::DESTINATION_CHANGED, "the destination holds another revision of the event than the push names: read the event's passports again"));
    }
    // The SEQUENCE is raised only when the service already holds the UID.
    let highest = admitted.iter().filter(|value| value.uid == uid).map(|value| value.revision).chain(floor).max().unwrap_or(0);
    let sequence = if floor.is_some() { highest.checked_add(1).ok_or_else(|| refuse(words::BAD_VALUE, "the event's SEQUENCE cannot be raised"))? } else { highest };
    let content_hash = text_of(call, &event, sequence)?.1;
    // One approved act is one write: the work is named by the push's key and by this act, so the act run again
    // enqueues the same piece, and a later push of the same event is another.
    let work = Id::of(purposes::PUSH_WORK, &[&key.key, &call.cx.act.to_stored()]);
    // The evidence of the writes before this one that were handed over and did not settle: a late copy of one of
    // them is still the pack's own text (the old pull request 10364).
    let mut earlier = before.as_ref().map_or(Vec::new(), |row| row.earlier.clone());
    earlier.extend(before.as_ref().filter(|row| row.state != PushState::Settled && row.handed_at.is_some()).map(|row| (row.sequence, row.content_hash)));
    let row = PushRow { event: event.id.0, account: named.account, sequence, content_hash, state: PushState::Asked, asked_at: call.cx.at.0, settled_at: None, event_version: Some(event.version), over, work: Some(work), handed_at: None, earlier, says_cancelled: says_cancelled(&event) };
    let batch = put_from_event(call, &kinds::PUSH_STATE, key.clone(), event.id, event.place, &row, Batch::new())?;
    let due = super::wire::after_secs(call, next_pull_secs(call, named.account))?;
    let about = postcard::to_allocvec(&PushRef { event: event.id.0, account: named.account }).expect("plain data");
    done(&seen(&row), batch).map(|answer| answer.enqueuing(verbs::PUSH_WRITE, &work.to_stored(), about).arming(verbs::PUSH_SETTLE, key, due))
}

/// The text of the event as it stands, at `sequence`, and its content hash as the pack's own parser reads it.
fn text_of(call: &Call, event: &EventState, sequence: u32) -> Result<(Vec<u8>, [u8; 32]), Refusal> {
    let written_at = call.core.memory().read_row(call.view, &event_key(event.id)).map_or(0, |row| row.stamp.when.0 / 1000);
    let text = rendered(event, sequence, &call.core.memory().read_document(call.view, event.id).unwrap_or_default(), written_at)?;
    let content_hash = event_in(&text, event.uid()).ok_or_else(|| refuse(words::TEXT_UNREADABLE, "the text rendered for the event does not read back as one event"))?.event.content_hash;
    Ok((text, content_hash))
}

/// `calendar.push.write`: one try of the work of one committed push, the pack's own act. It finds the intent its
/// work was enqueued for and hands the event's text to the connector, bound to the event's row at the approved
/// version, with the condition the push's look-up found. It hands nothing over when the intent is no longer
/// pending, and it WITHDRAWS the intent when the event or the account no longer stand as they were approved.
/// Whatever the connector answers, this try is the work's last: the intent stands and the look-up settles it. A
/// connector's entry that is held for an ask fails the try (`gate.work_entry_guarded`); the next try makes the
/// same request and finds that same held entry, and its answer after the yes: no second request is made.
pub(crate) fn write(call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
    let work = WorkTry::read(input)?;
    let about: PushRef = args(&work.bytes)?;
    let key = push_key(EntityId(about.event), about.account);
    let nothing = || done(&(), Batch::new());
    let Some(mut row) = push_row(call, &key).filter(|row| row.state == PushState::Asked && row.work.is_some_and(|id| id.to_stored().as_slice() == work.key.as_slice())) else { return nothing() };
    // An event that is gone took its push's row with it; one out of this act's reach is left as it stands.
    let Some(event) = load_one(call, EntityId(row.event)).filter(|event| event.place == call.cx.place) else { return nothing() };
    let stands = pushed_to(call, row.account).ok().filter(|_| row.event_version == Some(event.version));
    let text = stands.as_ref().and_then(|_| text_of(call, &event, row.sequence).ok()).filter(|(_, hash)| *hash == row.content_hash);
    let (Some(to), Some((text, _))) = (stands, text) else {
        // Not what was approved any more: nothing is handed over, and the look-up has nothing to look up.
        (row.state, row.settled_at) = (PushState::Withdrawn, Some(call.cx.at.0));
        let batch = put_from_event(call, &kinds::PUSH_STATE, key.clone(), event.id, event.place, &row, Batch::new())?;
        return done(&(), batch).map(|answer| answer.ending_in(words::PUSH_WITHDRAWN).disarming(verbs::PUSH_SETTLE, key));
    };
    let (resource, unchanged_since) = row.over.clone().unzip();
    let put = WirePut { account: row.account, calendar: to.calendar.clone(), uid: event.uid().to_owned(), resource, unchanged_since, text };
    let bound = BoundEnvelope::of_row(event_key(event.id), event.version, call.cx.actor.id);
    let to_put = PortCall::new(ports::WIRE, ports::PUT).filled_by(to.connector.clone());
    if let PortAnswer::Held(held) = call.core.call_port(&to_put, &postcard::to_allocvec(&put).expect("plain data"), Some(&bound)) {
        return Ok(Answer::waiting_on(held));
    }
    // Asked. An answer is no proof of what the service holds, and no answer is no proof that it holds nothing.
    row.handed_at = Some(call.cx.at.0);
    done(&(), put_from_event(call, &kinds::PUSH_STATE, key, event.id, event.place, &row, Batch::new())?)
}

/// `calendar.push.settle`: the look-up of one push whose outcome is not known. The job's firing names the push by
/// the row it was armed for; a call by hand names it in its arguments. The service holds the pushed text: the push
/// is settled and its passport is stated, with the text the service holds kept beside it. It holds another text or
/// none: the push is over and says so; nothing is sent again. It cannot tell: the look-up is armed again.
pub(crate) fn settle(call: &Call, input: &[u8], frame_args: &[u8]) -> Result<Answer, Refusal> {
    let key = if call.cx.is_own_act_of(&PACK) {
        armed_about(input).ok().filter(|about| about.table == kinds::PUSH_STATE).ok_or_else(|| refuse(words::NO_SUCH_PUSH, "the firing is about no push"))?
    } else {
        let named = args::<PushRef>(frame_args)?;
        push_key(EntityId(named.event), named.account)
    };
    // A push that is settled, or whose event or account is gone or detached, is looked up no more.
    let nothing_to_do = |row: &PushRow| done(&seen(row), Batch::new()).map(|answer| answer.disarming(verbs::PUSH_SETTLE, key.clone()));
    let mut row = push_row(call, &key).ok_or_else(|| refuse(words::NO_SUCH_PUSH, "no push of that event to that account is shown here"))?;
    let (Some(event), Ok((_, to))) = (load_one(call, EntityId(row.event)).filter(|event| event.place == call.cx.place), account(call, row.account)) else { return nothing_to_do(&row) };
    if row.state != PushState::Asked || !to.attached {
        return nothing_to_do(&row);
    }
    let again = super::wire::after_secs(call, next_pull_secs(call, row.account))?;
    // Nothing was handed to the connector yet (the work's try has not run): there is no outcome to look up.
    if row.handed_at.is_none() && row.work.is_some() {
        return done(&seen(&row), Batch::new()).map(|answer| answer.arming(verbs::PUSH_SETTLE, key, again));
    }
    let look_up = WireLookUp { account: row.account, calendar: to.calendar.clone(), uid: event.uid().to_owned() };
    let held: WireLookedUp = match asked(call, &to.connector, ports::LOOK_UP, &look_up)? {
        Ok(held) => held,
        Err(waits) => return Ok(waits),
    };
    if held.end != WireEnd::Done {
        // The service could not tell: nothing is known, nothing is written, and the look-up is asked again.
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
            batch = super::import::end_waiting(call, event.id, event.place, &to.system, batch)?;
        }
    }
    let word = if row.state == PushState::Settled { words::PUSHED } else { words::CONFLICT };
    done(&seen(&row), batch).map(|answer| answer.ending_in(word).disarming(verbs::PUSH_SETTLE, key))
}
