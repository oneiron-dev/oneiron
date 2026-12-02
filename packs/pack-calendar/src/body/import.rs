// PORTED FROM crates/oneiron/src/calendar/ingest/admission.rs @ fc850abbb26
//! The import of calendar text and the review of what it brought.
//!
//! Old code: `crates/oneiron/src/calendar/ingest/admission.rs` (one row of text against the passport of its
//! system and UID), `admission/absence_sweep.rs` (what a whole view no longer carries), `admission/recurrence.rs`
//! (a detached occurrence is an event of its own under its master), `admission/preflight.rs` (one value out of
//! bounds refuses the event) and the old file of the first import's review under `ingest/`. The rules kept:
//! - one UID is one event within one place; a revision that is not newer and whose hash is the same writes
//!   nothing, so a replay of an import writes nothing new (CAL-I2, CAL-I3);
//! - an imported event moves its name, time and properties only when its revision is admitted: a revision that
//!   waits leaves the event as the admitted revision set it, and the approval moves the event in the same write
//!   (CAL-I4, the old pull request 10371);
//! - absence from a WHOLE view ends an event here with the basis "absent", never as the organiser's cancel; an
//!   event seen again is live (CAL-I5). Only the passport of the system that omitted it flips; the event is
//!   cancelled only when EVERY inbound passport that stands reports absence; an absence is the weakest
//!   evidence and replaces no cancel of another basis; a live revision ends an absence's cancel and no other;
//! - a value out of bounds in ANY event of a text refuses the whole text before anything is written: no event
//!   and no claim is left behind by a value refusal, also when a later detached occurrence is the invalid one;
//! - an event with a very large attendee set lands whole or not at all (the old cap of 500 for each pass and its
//!   queue are not carried).
//! What an import brings is stated as an import, so Memory holds every claim of it for approval: the review is
//! Memory's hold at birth and one `calendar.review.settle` for the system, not rows of the pack's own.

use super::event::{ClaimSeen, EventState, Land, SAID_WHOLE, Said, anchored_span, check_uid, claims_by_subject, event_id, fields_of, load, load_all, write_event};
use super::{Call, bad_value, done, refuse};
use crate::claim_checks::check_series_exception;
use crate::claim_text::{Fact, PassportValue};
use crate::claim_values::{CalendarOrigin, CalendarSeriesExceptionValue, CalendarStatus, CalendarStatusBasis, CalendarStatusValue};
use crate::event_facts::CalendarClaimValue;
use crate::forms::{ImportAnswer, ImportArgs, ImportOutput, SettleArgs, SettleOutput, SourceTextRow};
use crate::ics::{ParsedVEvent, parse_ics_feed};
use crate::import_values::{check_import_values, import_claim_values};
use crate::passport_decision::{PassportDecision, PassportHead, classify_against_admitted};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimId, EntityId, NewEntity, Source, claim_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use std::collections::BTreeSet;

/// The key of the kept calendar text of `event` from `system`: under the event's stored id, so the event's erase
/// takes it.
pub(crate) fn text_key(event: EntityId, system: &str) -> RowKey {
    // A fingerprint of the system and not its name: a key outlives its row in the mark of an erase.
    let system = core_pack_api::base::fingerprint::Id::of(crate::purposes::TEXT, &[system.as_bytes()]).to_hex();
    RowKey::new(kinds::SOURCE_TEXT, [event.0.to_stored().as_slice(), b"/text/", system.as_bytes()].concat())
}

fn text_unreadable(why: impl std::fmt::Display) -> Refusal {
    refuse(words::TEXT_UNREADABLE, why.to_string())
}

/// One event's own text as a calendar of its own, so that the settle reads its words again.
fn kept_text(event: &ParsedVEvent) -> Vec<u8> {
    [b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//calendar//kept text//EN\r\n".as_slice(), &event.raw_component, b"END:VCALENDAR\r\n"].concat()
}

fn fact_of(value: CalendarClaimValue) -> Option<Fact> {
    Some(match value {
        CalendarClaimValue::TimeKind(value) => Fact::TimeKind(value),
        CalendarClaimValue::WallTime(start, end) => Fact::WallTime(start, end),
        CalendarClaimValue::Tz(zone) => Fact::Tz(zone),
        CalendarClaimValue::Rrule(rule) => Fact::Rrule(rule),
        CalendarClaimValue::SeriesMaster(value) => Fact::SeriesMaster(value),
        CalendarClaimValue::SeriesException(value) => Fact::SeriesException(value),
        CalendarClaimValue::Attendee(value) => Fact::Attendee(value),
        CalendarClaimValue::MeetingLink(link) => Fact::MeetingLink(link),
        _ => return None,
    })
}

type PassportClaim<'e> = Option<(&'e ClaimSeen, &'e PassportValue)>;

/// The passports of `system` and `uid` on the event: the ADMITTED head, and the revision that still waits. Of
/// several the newest, so the same claims give the same two whatever their order.
fn passports_of<'e>(event: &'e EventState, system: &str, uid: &str) -> (PassportClaim<'e>, PassportClaim<'e>) {
    let newest = |waits: bool| {
        let of_source = event.claims.iter().filter(|claim| if waits { claim.proposed } else { claim.believed }).filter_map(|claim| match &claim.fact {
            Fact::Passport(value) if value.system == system && value.uid == uid => Some((claim, value)),
            _ => None,
        });
        of_source.max_by_key(|(claim, value)| (value.revision, value.seen_at, claim.id))
    };
    (newest(false), newest(true))
}

fn head_of((_, value): (&ClaimSeen, &PassportValue)) -> PassportHead {
    PassportHead { last_sequence: value.revision, content_hash: value.content_hash, present: value.present }
}

/// The namespace of a file's source: no attached account imports under a system that begins so.
pub(crate) const FILE_SOURCE: &str = "file:";

/// Memory's word for a put at a key an erase closed.
const ROW_ERASED: &str = "memory.row_erased";

/// `calendar.import`: a file a person hands in. It is a source of its own namespace and never a whole view, so
/// it asserts no attached account's system and ends no event by absence.
pub(crate) fn import(call: &Call, args: ImportArgs) -> Result<Answer, Refusal> {
    if args.whole_view {
        return Err(refuse(words::BAD_VALUE, "a file is never the whole view of a calendar: only the pull of an attached account says what its calendar no longer carries"));
    }
    let source = if args.system.starts_with(FILE_SOURCE) { args.system } else { format!("{FILE_SOURCE}{}", args.system) };
    let (output, batch) = import_text(call, &source, &args.text, false)?;
    done(&output, batch)
}

/// Closes an absence of `system` that still waits on the event: its passport, and the cancel it proposed unless
/// another system's absence waits beside it.
fn close_waiting_absence(call: &Call, event: &EventState, passport: ClaimId, system: &str) -> Result<Batch, Refusal> {
    let (memory, writer) = (call.core.memory(), call.writer());
    let another_waits = event.claims.iter().any(|claim| claim.proposed && matches!(&claim.fact, Fact::Passport(other) if other.system != system && !other.present && !other.outbound));
    let its_cancel = |claim: &&ClaimSeen| !another_waits && claim.proposed && claim.imported && matches!(&claim.fact, Fact::Status(value) if value.basis == CalendarStatusBasis::ImportedAbsence);
    let mut batch = memory.withdraw_claim(call.view, &writer, &claim_key(event.id, passport))?;
    for claim in event.claims.iter().filter(its_cancel) {
        batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim.id))?);
    }
    Ok(batch)
}

/// Lands the events of one calendar text under `system`, at the call's place, each held for the review.
pub(crate) fn import_text(call: &Call, system: &str, text: &[u8], whole_view: bool) -> Result<(ImportAnswer, Batch), Refusal> {
    // A text that does not read whole fails whole: a parse failure is never read as events removed.
    let feed = parse_ics_feed(text).map_err(text_unreadable)?;
    import_events(call, system, &feed.events, whole_view)
}

/// Reads one calendar text whole, or refuses with the pack's word for a text that does not read.
pub(crate) fn parsed(text: &[u8]) -> Result<Vec<ParsedVEvent>, Refusal> {
    parse_ics_feed(text).map(|feed| feed.events).map_err(text_unreadable)
}

/// Lands parsed events under `system`, at the call's place, each held for the review. `whole_view`: the events
/// are every event the system holds, so one that is absent is ended on the basis "absent".
pub(crate) fn import_events(call: &Call, system: &str, events: &[ParsedVEvent], whole_view: bool) -> Result<(ImportAnswer, Batch), Refusal> {
    check_uid(system)?;
    let place = call.cx.place;
    let now = call.now_secs();
    let mut claims = claims_by_subject(call);
    let (mut output, mut erased_here, mut batch) = (ImportOutput::default(), 0u32, Batch::new());
    let mut carried: BTreeSet<EntityId> = BTreeSet::new();
    // Every event's values are checked before anything is written: one value out of bounds refuses the text.
    for parsed in events {
        let exception = parsed.properties.recurrence_id_utc.map(|original| CalendarSeriesExceptionValue { master_ref: event_id(&place, &parsed.uid).1, uid: parsed.uid.clone(), original_start_utc: original });
        check_uid(&parsed.uid)?;
        check_import_values(&import_claim_values(parsed)).map_err(bad_value)?;
        exception.as_ref().map_or(Ok(()), check_series_exception).map_err(bad_value)?;
    }
    // A master before its detached occurrences, in the text's order within each.
    let (masters, detached): (Vec<&ParsedVEvent>, Vec<&ParsedVEvent>) = events.iter().partition(|event| event.properties.recurrence_id_utc.is_none());
    for parsed in masters.into_iter().chain(detached) {
        // A detached occurrence is an event of its own, keyed by its series and the start it replaces.
        let exception = parsed.properties.recurrence_id_utc.map(|original| CalendarSeriesExceptionValue { master_ref: event_id(&place, &parsed.uid).1, uid: parsed.uid.clone(), original_start_utc: original });
        let own_uid = exception.as_ref().map_or(parsed.uid.clone(), |exception| format!("{}/{}", parsed.uid, exception.original_start_utc));
        // A second event of one UID and one start in the same text adds nothing to the first.
        if !carried.insert(event_id(&place, &own_uid).1) {
            output.refused += 1;
            continue;
        }
        let id = event_id(&place, &own_uid).1;
        let existing = load(call, id, &mut claims);
        let (admitted, waiting) = existing.as_ref().map_or((None, None), |event| passports_of(event, system, &parsed.uid));
        if let PassportDecision::SkipUnchanged { .. } = classify_against_admitted(existing.as_ref().map(|event| event.id), admitted.map(head_of), waiting.map(head_of), parsed.sequence, parsed.content_hash) {
            match (existing.as_ref(), waiting) {
                // The system carries the event again as its admitted revision says it: the absence that still
                // waits is closed, and nothing else moves.
                (Some(event), Some((claim, value))) if !value.present => {
                    batch = batch.and(close_waiting_absence(call, event, claim.id, system)?);
                    output.restored += 1;
                }
                _ => output.unchanged += 1,
            }
            continue;
        }
        // (CAL-I3: a revision that is older is "unchanged" above: a revision does not go back.)
        let values = import_claim_values(parsed);
        let mut facts: Vec<Fact> = Vec::new();
        for fact in values.into_iter().filter_map(fact_of).chain(exception.map(Fact::SeriesException)) {
            if !facts.contains(&fact) {
                facts.push(fact);
            }
        }
        let span = parsed.starts_at_utc.map_or((0, 0), |start| anchored_span(start, parsed.ends_at_utc));
        let said = Said { summary: parsed.summary.clone().unwrap_or_default(), description: parsed.description.clone().unwrap_or_default(), facts, span };
        let mut state = vec![Fact::Passport(PassportValue { system: system.to_owned(), uid: parsed.uid.clone(), revision: parsed.sequence, content_hash: parsed.content_hash, outbound: false, seen_at: now, present: true })];
        // An explicit cancel in the text, unless a believed claim already says exactly that. Never "confirmed".
        let said_already = existing.as_ref().is_some_and(|event| event.claims.iter().any(|claim| claim.believed && matches!(&claim.fact, Fact::Status(value) if value.status == CalendarStatus::Cancelled && value.basis == CalendarStatusBasis::ImportedCancel)));
        if parsed.cancelled && !said_already {
            state.push(Fact::Status(CalendarStatusValue { status: CalendarStatus::Cancelled, basis: CalendarStatusBasis::ImportedCancel, recorded_at: now }));
        }
        // A revision that still waits is replaced by this one: its passport and its status are closed.
        let stale = |claim: &&ClaimSeen| claim.proposed && matches!(&claim.fact, Fact::Passport(value) if value.system == system) || claim.proposed && matches!(claim.fact, Fact::Status(_));
        let withdraw: Vec<ClaimId> = existing.as_ref().map_or(Vec::new(), |event| event.claims.iter().filter(stale).map(|claim| claim.id).collect());
        let origin = existing.as_ref().and_then(EventState::origin).unwrap_or(CalendarOrigin::Imported);
        let written = match write_event(call, existing.as_ref(), &own_uid, origin, Some(&said), state, withdraw, Source::Imported, Vec::new(), Land::Proposed) {
            Ok(written) => written,
            // An event erased here stays erased: Memory keeps its key shut. This one event is passed over and the
            // rest of the text is imported. Only Memory's own word says so: a hidden or a stale row never does.
            Err(refusal) if existing.is_none() && refusal.word.as_str() == ROW_ERASED => {
                erased_here += 1;
                continue;
            }
            Err(refusal) => return Err(refusal),
        };
        let kept = SourceTextRow { system: system.to_owned(), start_utc: span.0, end_utc: span.1, text: kept_text(parsed) };
        let row = Draft::in_form(text_key(id, system), kinds::SOURCE_TEXT, existing.as_ref().map_or(place, |event| event.place), &kept).map_err(|_| text_unreadable("the kept text does not write as its form"))?;
        batch = batch.and(written.batch).put(row);
        if written.created {
            output.landed += 1;
        } else {
            output.updated += 1;
        }
        output.proposed += 1;
    }
    if whole_view {
        // CAL-I5: what a whole view of the system no longer carries is ended here on the basis "absent".
        for event in load_all_with(call, &mut claims) {
            let Some((passport, value)) = event.claims.iter().filter(|claim| claim.stands()).find_map(|claim| match &claim.fact {
                Fact::Passport(value) if value.system == system && value.present && !value.outbound => Some((claim, value.clone())),
                _ => None,
            }) else {
                continue;
            };
            if carried.contains(&event.id) {
                continue;
            }
            // Only this system's passport flips. The event is cancelled only when no other inbound passport that
            // stands still carries it, and never over a cancel that already stands: an absence is the weakest evidence.
            let carried_elsewhere = event.claims.iter().any(|claim| claim.stands() && matches!(&claim.fact, Fact::Passport(other) if other.system != system && other.present && !other.outbound));
            let cancelled_already = event.claims.iter().any(|claim| claim.believed && matches!(&claim.fact, Fact::Status(status) if status.status == CalendarStatus::Cancelled));
            let mut state = vec![Fact::Passport(PassportValue { present: false, seen_at: now, ..value })];
            if !carried_elsewhere && !cancelled_already {
                state.push(Fact::Status(CalendarStatusValue { status: CalendarStatus::Cancelled, basis: CalendarStatusBasis::ImportedAbsence, recorded_at: now }));
            }
            let ended = state.len() == 2;
            let withdraw = if passport.proposed { vec![passport.id] } else { Vec::new() };
            let origin = event.origin().unwrap_or(CalendarOrigin::Imported);
            batch = batch.and(write_event(call, Some(&event), event.uid(), origin, None, state, withdraw, Source::Imported, Vec::new(), Land::Proposed)?.batch);
            output.cancelled += u32::from(ended);
            output.proposed += 1;
        }
    }
    Ok((ImportAnswer { counts: output, erased_here }, batch))
}

/// The events not yet taken out of `claims` by this act's loads.
fn load_all_with(call: &Call, claims: &mut std::collections::BTreeMap<EntityId, Vec<ClaimSeen>>) -> Vec<EventState> {
    let subjects: Vec<EntityId> = claims.keys().copied().collect();
    subjects.into_iter().filter_map(|id| load(call, id, claims)).collect()
}

/// `calendar.review.settle`: one answer for every fact of one system's events that waits at the call's place.
/// Accepted, each event moves in this commit: its waiting claims are believed, the claims they replace are
/// closed and its words are written from the kept text. Declined, the waiting claims are closed and the kept
/// text of the declined revision is deleted; the event stays as the admitted revision set it.
pub(crate) fn settle(call: &Call, args: SettleArgs) -> Result<Answer, Refusal> {
    let (memory, writer) = (call.core.memory(), call.writer());
    let (mut output, mut batch) = (SettleOutput::default(), Batch::new());
    for event in load_all(call) {
        let of_system = event.claims.iter().any(|claim| claim.stands() && matches!(&claim.fact, Fact::Passport(value) if value.system == args.system));
        // Only what an import stated: a claim that waits for another reason (an agent's word beside a person's) is
        // not this review's to answer.
        let waiting: Vec<&ClaimSeen> = event.claims.iter().filter(|claim| claim.proposed && claim.imported).collect();
        if !of_system || waiting.is_empty() {
            continue;
        }
        output.events += 1;
        output.claims += u32::try_from(waiting.len()).unwrap_or(u32::MAX);
        let kept_key = text_key(event.id, &args.system);
        let kept = call.view.get(&kept_key).filter(|row| row.place.is_inside(&call.cx.place));
        if !args.accept {
            for claim in &waiting {
                batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim.id))?);
            }
            // The words of a declined revision do not stay; an event with an admitted revision keeps nothing of
            // the declined one, and its own words are in its row.
            if kept.is_some() {
                batch = batch.delete(kept_key);
            }
            continue;
        }
        // A waiting revision says the event whole: what it replaces is every believed fact a write decides.
        // Each imported revision states its passport as present; an absence states it as absent.
        let revision_waits = waiting.iter().any(|claim| matches!(&claim.fact, Fact::Passport(value) if value.system == args.system && value.present && !value.outbound));
        // A cancel said in the text replaces the status that stands. An absence replaces none: where a cancel of
        // another basis was written since the import, the waiting absence is closed and that cancel stays.
        let cancel_waits = waiting.iter().any(|claim| matches!(&claim.fact, Fact::Status(value) if value.basis == CalendarStatusBasis::ImportedCancel));
        let stronger_stands = event.claims.iter().any(|claim| claim.believed && matches!(&claim.fact, Fact::Status(value) if value.status == CalendarStatus::Cancelled && value.basis != CalendarStatusBasis::ImportedAbsence));
        let (weak, waiting): (Vec<&ClaimSeen>, Vec<&ClaimSeen>) = waiting.into_iter().partition(|claim| stronger_stands && matches!(&claim.fact, Fact::Status(value) if value.basis == CalendarStatusBasis::ImportedAbsence));
        let replaced = |claim: &&ClaimSeen| match &claim.fact {
            Fact::Passport(value) => waiting.iter().any(|other| matches!(&other.fact, Fact::Passport(new) if new.system == value.system && new.uid == value.uid)),
            // Seen again, an event an absence ended is live: a live revision ends an absence's cancel and no other.
            Fact::Status(value) => cancel_waits || (revision_waits && value.basis == CalendarStatusBasis::ImportedAbsence),
            fact => revision_waits && SAID_WHOLE.contains(&fact.predicate()),
        };
        let closed: Vec<ClaimId> = event.claims.iter().filter(|claim| claim.believed).filter(replaced).map(|claim| claim.id).collect();
        let (label, document, span) = if revision_waits {
            let row = kept.and_then(|row| row.read_in_form::<SourceTextRow>().ok()).ok_or_else(|| text_unreadable("the kept text of the waiting revision is not shown here"))?;
            let feed = parse_ics_feed(&row.text).map_err(text_unreadable)?;
            let parsed = feed.events.first().ok_or_else(|| text_unreadable("the kept text holds no event"))?;
            (parsed.summary.clone().unwrap_or_default(), Some(parsed.description.clone().unwrap_or_default()), (row.start_utc, row.end_utc))
        } else {
            (event.body.label.clone(), None, event.span())
        };
        let new = NewEntity { origin: event_id(&event.place, event.uid()).0, place: event.place, label, fields: fields_of(event.uid(), event.revision().saturating_add(1), span), level: level::PRIVATE, document, source: Source::Imported, written_from: Vec::new() };
        batch = batch.and(memory.put_entity(call.view, call.kind(&kinds::EVENT), &writer, new)?.1);
        for claim in &waiting {
            batch = batch.and(memory.accept_claim(call.view, call.kind(&claim.fact.predicate()), &writer, event.id, claim.id)?);
        }
        for claim in closed.into_iter().chain(weak.iter().map(|claim| claim.id)) {
            batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim))?);
        }
    }
    done(&output, batch)
}
