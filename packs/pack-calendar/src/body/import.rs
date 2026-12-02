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

use super::event::{ClaimSeen, EventState, Land, SAID_WHOLE, Said, anchored_span, check_uid, claims_by_subject, event_id, event_key, fields_of, load, load_all, occurrence_uid, write_event_from};
use core_pack_api::base::fingerprint::Id;
use super::{Call, bad_value, done, refuse};
use crate::claim_checks::check_series_exception;
use crate::claim_text::{Fact, PassportValue};
use crate::claim_values::{CalendarOrigin, CalendarSeriesExceptionValue, CalendarStatus, CalendarStatusBasis, CalendarStatusValue};
use crate::event_facts::CalendarClaimValue;
use crate::forms::{ImportAnswer, ImportArgs, ImportOutput, ReviewList, ReviewRef, SettleArgs, SettleOutput, SourceTextRow};
use crate::ics::{ParsedVEvent, parse_ics_feed_in_text_order};
use crate::import_values::{check_import_values, import_claim_values};
use crate::passport_decision::{PassportDecision, PassportHead, classify_against_admitted};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimId, EntityId, NewEntity, Source, claim_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, ByteRange, Draft, RowKey};
use std::collections::BTreeSet;

/// The key of the kept calendar text of the ADMITTED revision of `event` from `system`: under the event's stored
/// id, so the event's erase takes it.
pub(crate) fn text_key(event: EntityId, system: &str) -> RowKey {
    // A fingerprint of the system and not its name: a key outlives its row in the mark of an erase.
    let system = core_pack_api::base::fingerprint::Id::of(crate::purposes::TEXT, &[system.as_bytes()]).to_hex();
    RowKey::new(kinds::SOURCE_TEXT, [event.0.to_stored().as_slice(), b"/text/", system.as_bytes()].concat())
}

/// The last part of the key of a revision that waits.
pub(crate) const WAITING: &[u8] = b"/waiting";

/// The key of the revision of `event` from `system` that WAITS for the review: its text and the claims it stated,
/// apart from the admitted revision's text until the decision.
pub(crate) fn waiting_key(event: EntityId, system: &str) -> RowKey {
    let admitted = text_key(event, system);
    RowKey::new(kinds::SOURCE_TEXT, [admitted.key.as_slice(), WAITING].concat())
}

/// The revision of `system` that waits on the event, as the act's view gives it inside the call's place.
pub(crate) fn waiting_row(call: &Call, event: EntityId, system: &str) -> Option<SourceTextRow> {
    let row: Option<SourceTextRow> = call.view.get(&waiting_key(event, system)).filter(|row| row.place.is_inside(&call.cx.place)).and_then(|row| row.read_in_form().ok());
    // A row that states nothing and keeps no text is the terminal state of a revision that was settled ([`end_waiting`]).
    row.filter(|row| !(row.claims.is_empty() && row.kept.is_none()))
}

/// Ends the waiting revision of `system` on the event: its row is put again as a terminal state WITHOUT content (no
/// word, no text, no claim) in place of a delete. A body's plain delete does not travel between machines: the row
/// another machine still held came back at the next exchange, with a declined revision's words and bytes. A put
/// travels, and the bytes go with the last row that used them.
pub(crate) fn end_waiting(call: &Call, event: EntityId, place: Place, system: &str, batch: Batch) -> Result<Batch, Refusal> {
    let ended = SourceTextRow { system: system.to_owned(), start_utc: 0, end_utc: 0, summary: String::new(), description: String::new(), kept: None, claims: Vec::new(), seen_as: None };
    put_text_row(call, waiting_key(event, system), event, place, &ended, batch.delete(waiting_key(event, system)))
}

/// The claims that the waiting revision `row` stated and that still wait: one source's, and no other's.
fn waiting_claims<'e>(event: &'e EventState, row: &SourceTextRow) -> Vec<&'e ClaimSeen> {
    // By the claim's own source class as well as by its id: only what an import or a pull stated is a publisher's
    // word (any holder of Memory's write power can state a claim of these kinds by Memory's own verb).
    // One set of the row's claims, asked once for each claim of the event (an event with thousands of attendees is
    // one pass, as the old source-claim reader was: `ingest/property_claims.rs`).
    let named: BTreeSet<ClaimId> = row.claims.iter().copied().collect();
    event.claims.iter().filter(|claim| claim.proposed && claim.imported && named.contains(&claim.id)).collect()
}

fn ids(claims: &[&ClaimSeen]) -> Vec<ClaimId> {
    claims.iter().map(|claim| claim.id).collect()
}

/// What the waiting revision of `system` stated on the event and that still waits: the one thing a newer word of
/// that system replaces.
pub(crate) fn waiting_stated(call: &Call, event: &EventState, system: &str) -> Vec<ClaimId> {
    waiting_row(call, event.id, system).map_or(Vec::new(), |row| ids(&waiting_claims(event, &row)))
}

/// True when the waiting row states a revision of the event as its system holds it (a passport that is present and
/// inbound): it says the event whole. An absence and the passport of a push state none.
pub(crate) fn states_revision(event: &EventState, row: &SourceTextRow) -> bool {
    waiting_claims(event, row).iter().any(|claim| matches!(&claim.fact, Fact::Passport(value) if value.present && !value.outbound))
}

/// Puts one row of a table of the pack's FROM its event, through Memory's move for a source the same batch may
/// put: the row's readers are the event's, and the event's erase takes it. `batch` is the act's batch so far (the
/// event's own put in it where this act writes the event); it comes back with the row's put in it.
pub(crate) fn put_from_event<R: serde::Serialize>(call: &Call, kind: &core_pack_api::base::register::Name, key: RowKey, event: EntityId, place: Place, row: &R, batch: Batch) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key, kind.clone(), place, row).map_err(|_| text_unreadable("the row does not write as its form"))?;
    let beside = call.core.memory().put_table_row_in_batch(call.view, call.kind(kind), &call.writer(), draft, &[event_key(event)], &batch)?;
    Ok(batch.and(beside))
}

/// Puts one revision's row FROM its event ([`put_from_event`]); the row's large bytes are bound in the same batch.
pub(crate) fn put_text_row(call: &Call, key: RowKey, event: EntityId, place: Place, row: &SourceTextRow, batch: Batch) -> Result<Batch, Refusal> {
    let batch = put_from_event(call, &kinds::SOURCE_TEXT, key.clone(), event, place, row, batch)?;
    Ok(match row.kept {
        Some((bytes, _)) => batch.use_blob(key, bytes),
        None => batch,
    })
}

/// The large bytes of the row at `from`, staged again by this act so that the row it writes can use them: bytes
/// are bound only by the act that staged them.
fn staged_again(call: &Call, from: &RowKey, kept: Option<(core_pack_api::rows::store::BlobHash, u64)>) -> Result<Option<(core_pack_api::rows::store::BlobHash, u64)>, Refusal> {
    let Some((bytes, len)) = kept else { return Ok(None) };
    let text = call.core.read_blob(call.view, from, &bytes, ByteRange { from: 0, len })?;
    Ok(Some((call.core.stage_blob(&text)?, len)))
}

fn text_unreadable(why: impl std::fmt::Display) -> Refusal {
    refuse(words::TEXT_UNREADABLE, why.to_string())
}

/// One event of a text, with what is kept of that text for it, byte for byte as it came: the calendar's opening
/// lines, the zones the event's own lines name, the event's own lines and the calendar's closing line. It reads
/// alone as a calendar text, with the zone rules its times were said under.
pub(crate) struct Came {
    pub event: ParsedVEvent,
    pub raw: Vec<u8>,
    /// The resource the text came as and the service's revision of it, for a text a pull fetched.
    pub seen_as: Option<(String, String)>,
}

/// What is kept of `text` for each of its events ([`Came::raw`]), in the text's order. The opening lines are the
/// calendar's own (its product, its method, the zone it names for itself) up to its first component; a zone is
/// kept with an event when the event's lines name it (`TZID=`), each as the text's own bytes; no line of another
/// event is kept.
fn kept_alone(text: &[u8]) -> Vec<Vec<u8>> {
    let is = |line: &[u8], word: &[u8]| {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        line.strip_suffix(b"\r").unwrap_or(line).eq_ignore_ascii_case(word)
    };
    let (mut head, mut zones, mut zone_begun, mut at) = (None, Vec::new(), None, 0);
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        if head.is_none() && line.len() > 6 && line[..6].eq_ignore_ascii_case(b"BEGIN:") && !is(line, b"BEGIN:VCALENDAR") {
            head = Some(at);
        }
        if zone_begun.is_none() && is(line, b"BEGIN:VTIMEZONE") {
            zone_begun = Some(at);
        } else if let Some(from) = zone_begun.filter(|_| is(line, b"END:VTIMEZONE")) {
            zones.push(&text[from..at + line.len()]);
            zone_begun = None;
        }
        at += line.len();
    }
    let head = &text[..head.unwrap_or(0)];
    let last = text.split_inclusive(|byte| *byte == b'\n').last().filter(|line| is(line, b"END:VCALENDAR")).unwrap_or(b"END:VCALENDAR\r\n");
    // The name a zone's block gives itself: the value of its `TZID` line.
    let name_of = |zone: &[u8]| zone.split(|byte| *byte == b'\n').find_map(|line| line.strip_suffix(b"\r").unwrap_or(line).strip_prefix(b"TZID:").map(<[u8]>::to_vec));
    let names = |event: &[u8], zone: &[u8]| {
        name_of(zone).is_some_and(|name| [[b"TZID=".as_slice(), &name].concat(), [b"TZID=\"".as_slice(), &name, b"\""].concat()].iter().any(|said| event.windows(said.len()).any(|window| window == said.as_slice())))
    };
    own_lines(text).into_iter().map(|event| [head, &zones.iter().filter(|zone| names(event, zone)).flat_map(|zone| zone.iter().copied()).collect::<Vec<u8>>(), event, last].concat()).collect()
}

/// The stretch of `text` of each of its events' own lines, in the text's order: from the line that begins the event to the end
/// of the line that ends it. A folded line begins with a blank, so no continuation of a value is read as either.
fn own_lines(text: &[u8]) -> Vec<&[u8]> {
    let (mut found, mut begun, mut at) = (Vec::new(), None, 0);
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        let word = line.strip_suffix(b"\n").unwrap_or(line);
        let word = word.strip_suffix(b"\r").unwrap_or(word);
        if begun.is_none() && word.eq_ignore_ascii_case(b"BEGIN:VEVENT") {
            begun = Some(at);
        } else if let Some(from) = begun.filter(|_| word.eq_ignore_ascii_case(b"END:VEVENT")) {
            found.push(&text[from..at + line.len()]);
            begun = None;
        }
        at += line.len();
    }
    found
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

/// The revision of `system` that is admitted on the event, as the act's view gives its row inside the call's place.
pub(crate) fn admitted_row(call: &Call, event: EntityId, system: &str) -> Option<SourceTextRow> {
    call.view.get(&text_key(event, system)).filter(|row| row.place.is_inside(&call.cx.place)).and_then(|row| row.read_in_form().ok())
}

/// The passports of `system` and `uid` on the event: the ADMITTED head, and the revision that still waits. Of
/// several the newest, so the same claims give the same two whatever their order. A passport is the publisher's
/// word by its source class AND by the row of the pack's own that names it (the admitted revision's, the waiting
/// revision's: rows only the pack's import, pull and settle write), never by its value: a claim of that kind
/// stated through Memory's own verb is neither head, whatever it says.
fn passports_of<'e>(call: &Call, event: &'e EventState, system: &str, uid: Option<&str>) -> (PassportClaim<'e>, PassportClaim<'e>) {
    let named = [admitted_row(call, event.id, system), waiting_row(call, event.id, system)].map(|row| row.map_or(BTreeSet::new(), |row| row.claims.into_iter().collect::<BTreeSet<ClaimId>>()));
    let newest = |waits: bool| {
        let of_source = event.claims.iter().filter(|claim| claim.imported && named[usize::from(waits)].contains(&claim.id) && if waits { claim.proposed } else { claim.believed }).filter_map(|claim| match &claim.fact {
            Fact::Passport(value) if value.system == system && uid.is_none_or(|uid| value.uid == uid) => Some((claim, value)),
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

/// Memory's words for a put at a key an erase closed: the first to a reader who could have seen the erased row, the
/// second to every other. Both say that no row can be made here.
const ROW_ERASED: [&str; 2] = ["memory.row_erased", "memory.not_shown"];

/// `calendar.import`: a file a person hands in. It is a source of its own namespace and never a whole view, so
/// it asserts no attached account's system and ends no event by absence.
pub(crate) fn import(call: &Call, args: ImportArgs) -> Result<Answer, Refusal> {
    if args.whole_view {
        return Err(refuse(words::BAD_VALUE, "a file is never the whole view of a calendar: only the pull of an attached account says what its calendar no longer carries"));
    }
    let source = if args.system.starts_with(FILE_SOURCE) { args.system } else { format!("{FILE_SOURCE}{}", args.system) };
    // A file is no connected account: nobody admitted its source, and what it brings waits for the review.
    let (output, batch) = import_events(call, &source, &parsed(&args.text)?, false, None)?;
    done(&output, batch)
}

/// Reads one calendar text whole, each event with its own lines, or refuses with the pack's word for a text that
/// does not read. A text whose events' own lines cannot be cut out exactly is refused too: a text is kept exact or
/// not at all.
pub(crate) fn parsed(text: &[u8]) -> Result<Vec<Came>, Refusal> {
    // Each event is paired with its own lines IN THE TEXT'S ORDER, and only then the masters are put before the
    // detached occurrences (the parser's own order): one that stands before its master keeps its own bytes. A text
    // is one calendar: the parser refuses a second one, so the opening lines kept are those of the event's own.
    let feed = parse_ics_feed_in_text_order(text).map_err(text_unreadable)?;
    let kept = kept_alone(text);
    if kept.len() != feed.events.len() {
        return Err(text_unreadable("the lines of each event cannot be told apart in the text"));
    }
    let mut came: Vec<Came> = feed.events.into_iter().zip(kept).map(|(event, raw)| Came { event, raw, seen_as: None }).collect();
    came.sort_by_key(|came| came.event.properties.recurrence_id_utc.is_some());
    Ok(came)
}

/// Lands parsed events under `system`, at the call's place. `whole_view`: the events are every event the system
/// holds, so one that is absent is ended on the basis "absent". `admitted_account`: the row of the account the events
/// come from, when the Owner set the import Setting at it: its events land SETTLED, with no review of each (the
/// owner's ruling: a connected calendar syncs by default). With none, and for an event a person wrote (Memory
/// settles no claim against a person's word), each revision waits for the review.
pub(crate) fn import_events(call: &Call, system: &str, events: &[Came], whole_view: bool, admitted_account: Option<&RowKey>) -> Result<(ImportAnswer, Batch), Refusal> {
    import_listed(call, system, events, whole_view, admitted_account, &Listed::default())
}

/// What a pull's listing says of the events it does not hand over: those of resources it names at the revision the
/// vault holds (they are carried by the system, unchanged, and were not fetched), and those the vault holds under a
/// resource that is gone since the listing's cursor, or under a resource whose new text no longer carries them.
/// Each of the last two is ended as the sweep of a whole view ends an event (one the import carries is passed
/// over), on its own basis (old `ingest/admission.rs`, `sweep_resource`): an event whose resource the service
/// says is GONE (a tombstone) is the source's own report of a cancel, basis "imported cancel", which a later live
/// revision does not end; an event that is merely no longer carried is an omission, basis "absent".
#[derive(Default)]
pub(crate) struct Listed {
    pub unchanged: BTreeSet<EntityId>,
    pub gone: Vec<EntityId>,
    /// Those of `gone` whose resource the service says is gone.
    pub tombstoned: BTreeSet<EntityId>,
}

/// The resources of `system` that the vault holds a text of at the call's place, admitted or waiting: each with
/// the service's revision it was fetched at, its events, and whether every text of it is the admitted one at that
/// revision with nothing of the system waiting on its event (a revision or an absence that waits is settled by a
/// look at the text again, so such a resource is fetched whatever its revision).
pub(crate) fn resources_held(call: &Call, system: &str) -> std::collections::BTreeMap<String, (String, BTreeSet<EntityId>, bool)> {
    let mut held: std::collections::BTreeMap<String, (String, BTreeSet<EntityId>, bool)> = std::collections::BTreeMap::new();
    for (key, row) in call.view.scan(&kinds::SOURCE_TEXT, &[]) {
        let (Some(event), Ok(text)) = (key.get(..33).and_then(Id::from_stored).map(EntityId), row.read_in_form::<SourceTextRow>()) else { continue };
        if row.place != call.cx.place || text.system != system {
            continue;
        }
        let Some((resource, revision)) = text.seen_as else { continue };
        let settled = !key.ends_with(WAITING) && waiting_row(call, event, system).is_none();
        let entry = held.entry(resource).or_insert_with(|| (revision.clone(), BTreeSet::new(), true));
        entry.1.insert(event);
        entry.2 &= settled && entry.0 == revision;
    }
    held
}

/// [`import_events`], with what the listing of a pull says of the events it does not hand over.
pub(crate) fn import_listed(call: &Call, system: &str, events: &[Came], whole_view: bool, admitted_account: Option<&RowKey>, listed: &Listed) -> Result<(ImportAnswer, Batch), Refusal> {
    check_uid(system)?;
    let place = call.cx.place;
    let now = call.now_secs();
    let mut claims = claims_by_subject(call);
    let (mut output, mut erased_here, mut batch) = (ImportOutput::default(), 0u32, Batch::new());
    let (mut carried, mut written_here): (BTreeSet<EntityId>, BTreeSet<EntityId>) = (listed.unchanged.clone(), BTreeSet::new());
    // A resource the listing names at the revision the vault holds was not fetched: its events moved nothing.
    output.unchanged += u32::try_from(listed.unchanged.len()).unwrap_or(u32::MAX);
    // Every event's values are checked before anything is written: one value out of bounds refuses the text.
    for Came { event: parsed, .. } in events {
        let exception = parsed.properties.recurrence_id_utc.map(|original| CalendarSeriesExceptionValue { master_ref: event_id(&place, &parsed.uid).1, uid: parsed.uid.clone(), original_start_utc: original });
        check_uid(&parsed.uid)?;
        check_import_values(&import_claim_values(parsed)).map_err(bad_value)?;
        exception.as_ref().map_or(Ok(()), check_series_exception).map_err(bad_value)?;
    }
    // A master before its detached occurrences, in the text's order within each.
    let (masters, detached): (Vec<&Came>, Vec<&Came>) = events.iter().partition(|came| came.event.properties.recurrence_id_utc.is_none());
    for came in masters.into_iter().chain(detached) {
        let parsed = &came.event;
        // A detached occurrence is an event of its own, keyed by its series and the start it replaces.
        let exception = parsed.properties.recurrence_id_utc.map(|original| CalendarSeriesExceptionValue { master_ref: event_id(&place, &parsed.uid).1, uid: parsed.uid.clone(), original_start_utc: original });
        let own_uid = exception.as_ref().map_or(parsed.uid.clone(), |exception| occurrence_uid(&parsed.uid, exception.original_start_utc));
        // Old `ingest/admission/recurrence.rs` ("recurrence exception has no master"): a detached occurrence is admitted
        // under the series its UID resolves. One whose series is neither here nor written by this text makes no event
        // of its own: it is counted as refused, and the rest of the text is imported.
        let series = event_id(&place, &parsed.uid).1;
        let series_stands = || call.core.memory().read_row(call.view, &event_key(series)).is_some_and(|row| row.kind == kinds::EVENT && row.place.is_inside(&place));
        if exception.is_some() && !written_here.contains(&series) && !series_stands() {
            output.refused += 1;
            continue;
        }
        // A second event of one UID and one start in the same text adds nothing to the first.
        if !carried.insert(event_id(&place, &own_uid).1) {
            output.refused += 1;
            continue;
        }
        let id = event_id(&place, &own_uid).1;
        let existing = load(call, id, &mut claims);
        let (admitted, waiting) = existing.as_ref().map_or((None, None), |event| passports_of(call, event, system, Some(&parsed.uid)));
        // What this system's waiting revision stated on the event: the one thing an import of this system replaces.
        let waits = existing.as_ref().and_then(|event| waiting_row(call, event.id, system).map(|row| ids(&waiting_claims(event, &row))));
        // The echo of a push of the pack's own to this system, settled or still waiting for its look-up, is the text
        // the pack wrote there: nothing moves (the old pull request 10364).
        if let Some(event) = existing.as_ref().filter(|_| super::push::is_echo_of_a_push(call, id, system, parsed.sequence, parsed.content_hash)) {
            batch = seen_again_as(call, event, system, false, &came.seen_as, batch)?;
            output.unchanged += 1;
            continue;
        }
        if let PassportDecision::SkipUnchanged { .. } = classify_against_admitted(existing.as_ref().map(|event| event.id), admitted.map(head_of), waiting.map(head_of), parsed.sequence, parsed.content_hash) {
            match (existing.as_ref(), waiting, waits) {
                // The system carries the event again as its admitted revision says it: the absence that still
                // waits is closed, and nothing else moves.
                (Some(event), Some((_, value)), Some(stated)) if !value.present => {
                    let (memory, writer) = (call.core.memory(), call.writer());
                    for claim in stated {
                        batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim))?);
                    }
                    batch = end_waiting(call, event.id, event.place, system, batch)?;
                    output.restored += 1;
                }
                (Some(event), waiting, _) => {
                    // Unchanged, and perhaps at ANOTHER resource or revision of its service: that is remembered.
                    let waits_as_this = waiting.is_some_and(|(_, value)| value.present && (value.revision, value.content_hash) == (parsed.sequence, parsed.content_hash));
                    batch = seen_again_as(call, event, system, waits_as_this, &came.seen_as, batch)?;
                    output.unchanged += 1;
                }
                _ => output.unchanged += 1,
            }
            continue;
        }
        // (CAL-I3: a revision that is older is "unchanged" above: a revision does not go back.)
        let values = import_claim_values(parsed);
        // Each fact once, in the text's order. The text of a claim tells one fact of its predicate from another, so
        // a set of those texts is asked instead of the list (an event with thousands of attendees is one pass).
        let mut said_once = BTreeSet::new();
        let facts: Vec<Fact> = values.into_iter().filter_map(fact_of).chain(exception.map(Fact::SeriesException)).filter(|fact| said_once.insert((fact.predicate(), fact.text()))).collect();
        let span = parsed.starts_at_utc.map_or((0, 0), |start| anchored_span(start, parsed.ends_at_utc));
        // The event's name: its SUMMARY, and its UID where the text gives none or an empty one (old `event_name`).
        let said = Said { summary: parsed.summary.clone().filter(|summary| !summary.is_empty()).unwrap_or_else(|| parsed.uid.clone()), description: parsed.description.clone().unwrap_or_default(), facts, span };
        let mut state = vec![Fact::Passport(PassportValue { system: system.to_owned(), uid: parsed.uid.clone(), revision: parsed.sequence, content_hash: parsed.content_hash, outbound: false, seen_at: now, present: true })];
        // An explicit cancel in the text, unless a believed claim already says exactly that. Never "confirmed".
        let said_already = existing.as_ref().is_some_and(|event| event.claims.iter().any(|claim| claim.believed && matches!(&claim.fact, Fact::Status(value) if value.status == CalendarStatus::Cancelled && value.basis == CalendarStatusBasis::ImportedCancel)));
        if parsed.cancelled && !said_already {
            state.push(Fact::Status(CalendarStatusValue { status: CalendarStatus::Cancelled, basis: CalendarStatusBasis::ImportedCancel, recorded_at: now }));
        }
        // A revision of THIS system that still waits is replaced by this one: the claims it stated are closed. No
        // claim another source stated is touched, waiting or admitted.
        let mut withdraw = waits.clone().unwrap_or_default();
        let origin = existing.as_ref().and_then(EventState::origin).unwrap_or(CalendarOrigin::Imported);
        let settles = admitted_account.filter(|_| !existing.as_ref().is_some_and(written_by_a_person));
        // From an admitted account the revision is settled at its birth, so this act does what an approval does:
        // it closes what the revision replaces (the settle's rule: its own source's facts, its system's passport,
        // the status a cancel or a live revision ends) and writes the event's words.
        let own_claims = settles.and(existing.as_ref()).and_then(|event| admitted_row(call, event.id, system)).map_or(Vec::new(), |own| own.claims);
        let own_set: BTreeSet<ClaimId> = own_claims.iter().copied().collect();
        let replaced: BTreeSet<ClaimId> = match (settles, existing.as_ref()) {
            (Some(_), Some(event)) => event.claims.iter().filter(|claim| claim.believed).filter(|claim| replaced_by_a_revision(claim, system, &parsed.uid, parsed.cancelled && !said_already, &own_set)).map(|claim| claim.id).collect(),
            _ => BTreeSet::new(),
        };
        withdraw.extend(replaced.iter().copied());
        let (land, from) = settles.map_or((Land::Proposed, Vec::new()), |account| (Land::Settled, vec![account.clone()]));
        let written = match write_event_from(call, existing.as_ref(), &own_uid, origin, Some(&said), state, withdraw, Source::Imported, Vec::new(), land, &from) {
            Ok(written) => written,
            // An event erased here stays erased: Memory keeps its key shut. This one event is passed over and the
            // rest of the text is imported. Only Memory's own word says so: a hidden or a stale row never does.
            Err(refusal) if existing.is_none() && ROW_ERASED.contains(&refusal.word.as_str()) => {
                erased_here += 1;
                continue;
            }
            Err(refusal) => return Err(refusal),
        };
        // The event's kept text, exact, as the large bytes of the revision's row; the row is written from the event
        // this batch puts. A revision that waits has its own row; a settled one is its system's admitted row, which
        // names what stands of that system after it.
        let bytes = call.core.stage_blob(&came.raw)?;
        let stands: Vec<ClaimId> = own_claims.into_iter().filter(|claim| !replaced.contains(claim)).chain(written.stated).collect();
        let kept = SourceTextRow { system: system.to_owned(), start_utc: span.0, end_utc: span.1, summary: said.summary.clone(), description: said.description.clone(), kept: Some((bytes, came.raw.len() as u64)), claims: stands, seen_as: came.seen_as.clone() };
        let at = if settles.is_some() { text_key(id, system) } else { waiting_key(id, system) };
        batch = put_text_row(call, at, id, existing.as_ref().map_or(place, |event| event.place), &kept, batch.and(written.batch))?;
        if settles.is_some() && waits.is_some() {
            batch = end_waiting(call, id, existing.as_ref().map_or(place, |event| event.place), system, batch)?;
        }
        written_here.insert(id);
        if written.created {
            output.landed += 1;
        } else {
            output.updated += 1;
        }
        output.proposed += u32::from(settles.is_none());
    }
    {
        // CAL-I5: what a whole view of the system no longer carries is ended here on the basis "absent". The events a
        // listing from a cursor says are gone are ended by the same rule, a tombstone on the basis of the source's
        // own cancel (`Listed`).
        let swept = if whole_view { load_all_with(call, &mut claims) } else { listed.gone.iter().filter_map(|id| load(call, *id, &mut claims)).collect() };
        for event in swept {
            // Only an event whose row sits AT the call's place (the pulled account's own) is this view's to end: an
            // event of a place inside it is another account's there, also under the same system's name.
            if event.place != place || carried.contains(&event.id) {
                continue;
            }
            let (admitted, waiting) = passports_of(call, &event, system, None);
            let carries = |found: PassportClaim| found.is_some_and(|(_, value)| value.present && !value.outbound);
            // A calendar the vault WROTE the event to (its admitted passport of this system is a push's): the
            // service's own report that the resource is gone is the host's delete in their own calendar, and it
            // ends an event no inbound source carries (old `ingest/admission.rs`, the written-to calendar's
            // tombstone). An omission is no such proof; and the tombstone of the pack's own CANCELLED write (a
            // service that keeps a cancelled event as a deleted one) is the pack's own word coming back.
            let host_deleted = listed.tombstoned.contains(&event.id) && admitted.is_some_and(|(_, value)| value.present && value.outbound) && !super::push::wrote_cancelled(call, event.id, system);
            if !carries(admitted) && !carries(waiting) && !host_deleted {
                continue;
            }
            // This system's waiting revision is replaced: the claims it stated are closed, and no other source's.
            let waits = waiting_row(call, event.id, system).map(|row| ids(&waiting_claims(&event, &row)));
            let mut withdraw = waits.clone().unwrap_or_default();
            let settles = admitted_account.filter(|_| !written_by_a_person(&event));
            let origin = event.origin().unwrap_or(CalendarOrigin::Imported);
            let mut state = Vec::new();
            // Only this system's passport flips. The event is cancelled only when no admitted inbound passport of
            // another system still carries it, and never over a cancel that already stands: an absence is the
            // weakest evidence. Of another system only an ADMITTED passport is evidence: one that waits for a review
            // (a file a member handed in) keeps no event alive.
            let carried_elsewhere = event.claims.iter().any(|claim| claim.imported && claim.believed && matches!(&claim.fact, Fact::Passport(other) if other.system != system && other.present && !other.outbound));
            let cancelled_already = event.claims.iter().any(|claim| claim.believed && matches!(&claim.fact, Fact::Status(status) if status.status == CalendarStatus::Cancelled));
            // The admitted passport already says absent: the revision that waited is closed and nothing is stated.
            if let Some((_, value)) = admitted.filter(|_| carries(admitted)).or(waiting.filter(|_| admitted.is_none())) {
                state.push(Fact::Passport(PassportValue { present: false, seen_at: now, ..value.clone() }));
                if !carried_elsewhere && !cancelled_already {
                    let basis = if listed.tombstoned.contains(&event.id) { CalendarStatusBasis::ImportedCancel } else { CalendarStatusBasis::ImportedAbsence };
                    state.push(Fact::Status(CalendarStatusValue { status: CalendarStatus::Cancelled, basis, recorded_at: now }));
                }
            } else if host_deleted && !carried_elsewhere && !cancelled_already {
                // The push's passport does not flip (it is no vote of absence): the host's delete is the cancel.
                state.push(Fact::Status(CalendarStatusValue { status: CalendarStatus::Cancelled, basis: CalendarStatusBasis::ImportedCancel, recorded_at: now }));
            }
            let ended = state.iter().any(|fact| matches!(fact, Fact::Status(_)));
            if let (Some(account), false) = (settles, state.is_empty()) {
                // Settled at its birth: the absent passport takes the place of the system's admitted one, and the
                // admitted row names what stands of the system after it; its kept text stays.
                let own = admitted_row(call, event.id, system);
                // An absent passport takes the place of the system's own; a host's delete states no passport.
                let flips = state.iter().any(|fact| matches!(fact, Fact::Passport(_)));
                let replaced: Vec<ClaimId> = event.claims.iter().filter(|claim| flips && claim.believed && matches!(&claim.fact, Fact::Passport(value) if value.system == system)).map(|claim| claim.id).collect();
                withdraw.extend(replaced.iter().copied());
                let written = write_event_from(call, Some(&event), event.uid(), origin, None, state, withdraw, Source::Imported, Vec::new(), Land::Settled, std::slice::from_ref(account))?;
                let stands: Vec<ClaimId> = own.as_ref().map_or(Vec::new(), |own| own.claims.clone()).into_iter().filter(|claim| !replaced.contains(claim)).chain(written.stated).collect();
                let row = match own {
                    // The system no longer holds the resource: the row forgets it, so the event seen again is fetched.
                    Some(own) => SourceTextRow { kept: staged_again(call, &text_key(event.id, system), own.kept)?, claims: stands, seen_as: None, ..own },
                    None => SourceTextRow { system: system.to_owned(), start_utc: 0, end_utc: 0, summary: String::new(), description: String::new(), kept: None, claims: stands, seen_as: None },
                };
                batch = put_text_row(call, text_key(event.id, system), event.id, event.place, &row, batch.and(written.batch))?;
                if waits.is_some() {
                    batch = end_waiting(call, event.id, event.place, system, batch)?;
                }
                output.cancelled += u32::from(ended);
                continue;
            }
            let written = write_event_from(call, Some(&event), event.uid(), origin, None, state, withdraw, Source::Imported, Vec::new(), Land::Proposed, &[])?;
            batch = batch.and(written.batch);
            if written.stated.is_empty() {
                if waits.is_some() {
                    batch = end_waiting(call, event.id, event.place, system, batch)?;
                }
                continue;
            }
            // The absence is this system's waiting revision now: no text, and the claims it stated.
            let absence = SourceTextRow { system: system.to_owned(), start_utc: 0, end_utc: 0, summary: String::new(), description: String::new(), kept: None, claims: written.stated, seen_as: None };
            batch = put_text_row(call, waiting_key(event.id, system), event.id, event.place, &absence, batch)?;
            output.cancelled += u32::from(ended);
            output.proposed += 1;
        }
    }
    Ok((ImportAnswer { counts: output, erased_here }, batch))
}

/// An event whose text came UNCHANGED, as the resource and the service's revision `seen_as` (a pull's fetch): when
/// the row of that text (the system's waiting revision when `waits`, else its admitted one) names another resource
/// or revision, it is put again naming this one, with the pull's cursor in the same commit. A resource renamed at its
/// service is then known under its new name: a later listing that names it at this revision fetches nothing, and
/// one that says it is gone ends the event. No claim of the event is written.
fn seen_again_as(call: &Call, event: &EventState, system: &str, waits: bool, seen_as: &Option<(String, String)>, batch: Batch) -> Result<Batch, Refusal> {
    let key = if waits { waiting_key(event.id, system) } else { text_key(event.id, system) };
    let row = call.view.get(&key).filter(|row| row.place.is_inside(&call.cx.place)).and_then(|row| row.read_in_form::<SourceTextRow>().ok());
    match (row, seen_as) {
        (Some(row), Some(now)) if row.seen_as.as_ref() != Some(now) && row.kept.is_some() => {
            let row = SourceTextRow { kept: staged_again(call, &key, row.kept)?, seen_as: Some(now.clone()), ..row };
            put_text_row(call, key, event.id, event.place, &row, batch)
        }
        _ => Ok(batch),
    }
}

/// True when a person stated a fact of the event as their own word: Memory settles no imported claim against it,
/// so a revision of such an event waits for the review also when its account is admitted.
fn written_by_a_person(event: &EventState) -> bool {
    event.claims.iter().any(|claim| claim.persons)
}

/// The settle's rule for what an accepted revision of `system` and `uid` replaces among the BELIEVED claims of its
/// event (old `calendar/ingest/property_claims.rs`, `reconcile`): its system's passport of the UID; the status,
/// when the text says a cancel, and an absence's cancel in any case (seen again, the event is live); and of the
/// facts a revision says whole only those its own source's admitted revision stated (`own`).
fn replaced_by_a_revision(claim: &ClaimSeen, system: &str, uid: &str, cancel_said: bool, own: &BTreeSet<ClaimId>) -> bool {
    match &claim.fact {
        Fact::Passport(value) => value.system == system && value.uid == uid,
        Fact::Status(value) => cancel_said || value.basis == CalendarStatusBasis::ImportedAbsence,
        fact => SAID_WHOLE.contains(&fact.predicate()) && own.contains(&claim.id),
    }
}

/// The events not yet taken out of `claims` by this act's loads.
fn load_all_with(call: &Call, claims: &mut std::collections::BTreeMap<EntityId, Vec<ClaimSeen>>) -> Vec<EventState> {
    let subjects: Vec<EntityId> = claims.keys().copied().collect();
    subjects.into_iter().filter_map(|id| load(call, id, claims)).collect()
}

/// What waits for the review of one system at the call's place: each event whose row sits AT that place, with that
/// system's waiting revision. An event of a place inside it is the review of that place: another account may hold
/// the system's name there.
fn review_of(call: &Call, system: &str) -> Vec<(EventState, SourceTextRow)> {
    let waits = |event: EventState| waiting_row(call, event.id, system).filter(|row| !waiting_claims(&event, row).is_empty()).map(|row| (event, row));
    load_all(call).into_iter().filter(|event| event.place == call.cx.place).filter_map(waits).collect()
}

/// What Memory holds as PROPOSED of one system though the pack's own row says "admitted": each event at the call's
/// place whose ADMITTED revision of that system names claims that wait. The pack writes that row on the value of
/// the import Setting; the admission that counts is Memory's own (only the Owner's own set of the Setting admits),
/// and its verdict stands on each claim. The review names these too, so that nothing waits unseen (need CAL-N6).
fn held_back_of(call: &Call, system: &str) -> Vec<(EventState, SourceTextRow)> {
    let held_back = |event: EventState| admitted_row(call, event.id, system).filter(|row| !waiting_claims(&event, row).is_empty()).map(|row| (event, row));
    load_all(call).into_iter().filter(|event| event.place == call.cx.place).filter_map(held_back).collect()
}

/// The version of a review's list: a fingerprint of the system, the events and the claims that wait, in order of
/// id. A revision that arrives, or one that is settled, changes it.
fn version_of<'l>(system: &str, list: impl Iterator<Item = &'l (EventState, SourceTextRow)>) -> Id {
    let mut waiting = Vec::new();
    for (event, row) in list {
        waiting.extend_from_slice(&event.id.0.to_stored());
        let mut claims = ids(&waiting_claims(event, row));
        claims.sort_unstable();
        claims.iter().for_each(|claim| waiting.extend_from_slice(&claim.0.to_stored()));
    }
    Id::of(crate::purposes::REVIEW, &[system.as_bytes(), &waiting])
}

/// `calendar.review.list`: what waits for the review of one system at the call's place, as ids and a count, with
/// the version a settle names.
pub(crate) fn review_list(call: &Call, args: ReviewRef) -> Result<Answer, Refusal> {
    let (list, held_back) = (review_of(call, &args.system), held_back_of(call, &args.system));
    let claims = list.iter().chain(&held_back).map(|(event, row)| waiting_claims(event, row).len()).sum::<usize>();
    // Each event once: with a revision that waits first, then with claims Memory held back of an admitted row.
    let mut once = BTreeSet::new();
    let events = list.iter().chain(&held_back).map(|(event, _)| event.id).filter(|id| once.insert(*id)).map(|id| id.0).collect();
    done(&ReviewList { version: version_of(&args.system, list.iter().chain(&held_back)), events, claims: u32::try_from(claims).unwrap_or(u32::MAX) }, Batch::new())
}

/// `calendar.review.settle`: one answer for the list of one system that the caller reviewed, at the call's place.
/// The settle names the list's version: a list that changed since it was read is refused, and nothing moves.
/// Accepted, each event moves in this commit: the claims its waiting revision stated are believed, the claims they
/// replace are closed, its words are written from the waiting revision's text, and that text becomes the admitted
/// one. Declined, those claims are closed and the waiting row is put again with no content ([`end_waiting`]: a state
/// every machine takes, where a delete would let the declined text come back from another machine); the admitted revision keeps its text and
/// the event stays as it set it. No claim, text or passport of another source is touched.
pub(crate) fn settle(call: &Call, args: SettleArgs) -> Result<Answer, Refusal> {
    let (memory, writer) = (call.core.memory(), call.writer());
    let (mut output, mut batch) = (SettleOutput::default(), Batch::new());
    let (list, held_back) = (review_of(call, &args.system), held_back_of(call, &args.system));
    if version_of(&args.system, list.iter().chain(&held_back)) != args.reviewed {
        return Err(refuse(words::REVIEW_CHANGED, "the list of this system changed since it was read: read calendar.review.list again and settle that version"));
    }
    for (event, row) in &list {
        let waiting = waiting_claims(event, row);
        let own = admitted_row(call, event.id, &args.system);
        // What this source's admitted revision stated and still stands: the one set of facts its approval replaces.
        let own_claims: Vec<ClaimId> = own.as_ref().map_or(Vec::new(), |own| own.claims.clone());
        let own_set: BTreeSet<ClaimId> = own_claims.iter().copied().collect();
        output.events += 1;
        output.claims += u32::try_from(waiting.len()).unwrap_or(u32::MAX);
        batch = end_waiting(call, event.id, event.place, &args.system, batch)?;
        if !args.accept {
            for claim in &waiting {
                batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim.id))?);
            }
            continue;
        }
        // A waiting revision says the event whole: what it replaces is every believed fact a write decides.
        // Each imported revision states its passport as present; an absence states it as absent.
        let revision_waits = states_revision(event, row);
        // The passport of a push waits with the text the service holds: no word of the event moves with its
        // approval, and that text becomes the admitted one of its system.
        let text_waits = revision_waits || waiting.iter().any(|claim| matches!(&claim.fact, Fact::Passport(value) if value.present && value.outbound));
        // A cancel said in the text replaces the status that stands. An absence replaces none: where a cancel of
        // another basis was written since the import, the waiting absence is closed and that cancel stays.
        let cancel_waits = waiting.iter().any(|claim| matches!(&claim.fact, Fact::Status(value) if value.basis == CalendarStatusBasis::ImportedCancel));
        let stronger_stands = event.claims.iter().any(|claim| claim.believed && matches!(&claim.fact, Fact::Status(value) if value.status == CalendarStatus::Cancelled && value.basis != CalendarStatusBasis::ImportedAbsence));
        // The event keeps one origin: a second waiting revision's origin claim is closed, not believed beside it.
        let origin_stands = event.claims.iter().any(|claim| claim.believed && matches!(claim.fact, Fact::Origin(_)));
        let (weak, waiting): (Vec<&ClaimSeen>, Vec<&ClaimSeen>) = waiting.into_iter().partition(|claim| match &claim.fact {
            Fact::Status(value) => stronger_stands && value.basis == CalendarStatusBasis::ImportedAbsence,
            Fact::Origin(_) => origin_stands,
            _ => false,
        });
        let replaced = |claim: &&ClaimSeen| match &claim.fact {
            Fact::Passport(value) => waiting.iter().any(|other| matches!(&other.fact, Fact::Passport(new) if new.system == value.system && new.uid == value.uid)),
            // Seen again, an event an absence ended is live: a live revision ends an absence's cancel and no other.
            Fact::Status(value) => cancel_waits || (revision_waits && value.basis == CalendarStatusBasis::ImportedAbsence),
            // The old `reconcile` of `calendar/ingest/property_claims.rs`: a source's revision retracts only the
            // claims that source holds. A fact another source admitted, or a person stated, stands beside it.
            fact => revision_waits && SAID_WHOLE.contains(&fact.predicate()) && own_set.contains(&claim.id),
        };
        let closed: BTreeSet<ClaimId> = event.claims.iter().filter(|claim| claim.believed).filter(replaced).map(|claim| claim.id).collect();
        // The admitted row of this source names what stands of it after this approval: what it stated before and
        // this approval did not close, and what is accepted now. Accepted with a text, the waiting text becomes the
        // admitted one and the text of the revision before it is replaced.
        let stands: Vec<ClaimId> = own_claims.iter().copied().filter(|claim| !closed.contains(claim)).chain(ids(&waiting)).collect();
        // The row is put again by this act, so its large bytes are staged again by this act: the waiting text's when
        // it becomes the admitted one, else the admitted text's own.
        let admitted = if text_waits {
            SourceTextRow { kept: staged_again(call, &waiting_key(event.id, &args.system), row.kept)?, ..row.clone() }
        } else {
            match own {
                Some(own) => SourceTextRow { kept: staged_again(call, &text_key(event.id, &args.system), own.kept)?, ..own },
                None => SourceTextRow { summary: String::new(), description: String::new(), kept: None, ..row.clone() },
            }
        };
        // An accepted absence forgets the resource the system no longer holds: the event seen again is fetched.
        let admitted = SourceTextRow { claims: stands, seen_as: admitted.seen_as.filter(|_| text_waits), ..admitted };
        let (label, document, span) = if revision_waits { (row.summary.clone(), Some(row.description.clone()), (row.start_utc, row.end_utc)) } else { (event.body.label.clone(), None, event.span()) };
        let new = NewEntity { origin: event_id(&event.place, event.uid()).0, place: event.place, label, fields: fields_of(event.uid(), event.revision().saturating_add(1), span), level: level::PRIVATE, document, source: Source::Imported, written_from: Vec::new() };
        batch = batch.and(memory.put_entity(call.view, call.kind(&kinds::EVENT), &writer, new)?.1);
        // The admitted row, written from the event this batch has just put again.
        batch = put_text_row(call, text_key(event.id, &args.system), event.id, event.place, &admitted, batch)?;
        for claim in &waiting {
            batch = batch.and(memory.accept_claim(call.view, call.kind(&claim.fact.predicate()), &writer, event.id, claim.id)?);
        }
        for claim in closed.into_iter().chain(weak.iter().map(|claim| claim.id)) {
            batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim))?);
        }
    }
    // What Memory held back of a row the pack wrote as admitted: the answer is for exactly these claims. Accepted,
    // Memory believes them; declined, they are closed. The row and the event's words stand as the import wrote them.
    for (event, row) in &held_back {
        let held = waiting_claims(event, row);
        output.events += u32::from(!list.iter().any(|(listed, _)| listed.id == event.id));
        output.claims += u32::try_from(held.len()).unwrap_or(u32::MAX);
        for claim in held {
            batch = batch.and(if args.accept { memory.accept_claim(call.view, call.kind(&claim.fact.predicate()), &writer, event.id, claim.id)? } else { memory.withdraw_claim(call.view, &writer, &claim_key(event.id, claim.id))? });
        }
    }
    done(&output, batch)
}

#[cfg(test)]
mod tests {
    use super::{kept_alone, own_lines};

    /// The promise of the kept text's envelope: what is kept for an event reads alone as a calendar text and carries
    /// the zone rules its own lines name, byte for byte: the calendar's opening lines, the zone it names and no
    /// other, its own lines, the closing line. No line of another event and no zone it does not name is kept.
    #[test]
    fn what_is_kept_for_an_event_is_the_calendars_opening_lines_the_zones_it_names_its_own_lines_and_the_closing_line() {
        let head = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//zones//EN\r\nX-WR-TIMEZONE:Europe/Berlin\r\n";
        let berlin = "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
        let tokyo = "BEGIN:VTIMEZONE\r\nTZID:Asia/Tokyo\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0900\r\nTZOFFSETTO:+0900\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
        let zoned = "BEGIN:VEVENT\r\nUID:a-0001@example.com\r\nDTSTART;TZID=Europe/Berlin:20260304T100000\r\nEND:VEVENT\r\n";
        let plain = "BEGIN:VEVENT\r\nUID:b-0001@example.com\r\nDTSTART:20260312T090000Z\r\nEND:VEVENT\r\n";
        let text = format!("{head}{berlin}{tokyo}{zoned}{plain}END:VCALENDAR\r\n");
        let kept = kept_alone(text.as_bytes());
        assert_eq!(kept, vec![format!("{head}{berlin}{zoned}END:VCALENDAR\r\n").into_bytes(), format!("{head}{plain}END:VCALENDAR\r\n").into_bytes()]);
        for (alone, uid) in kept.iter().zip(["a-0001@example.com", "b-0001@example.com"]) {
            let read = crate::ics::parse_ics_feed(alone).expect("what is kept reads alone");
            assert_eq!(read.events.iter().map(|event| event.uid.as_str()).collect::<Vec<_>>(), vec![uid]);
        }
    }

    /// The second reading's line on the kept text: each event is paired with its OWN lines before the masters are
    /// put first. A detached occurrence that stands before its master keeps its own bytes, and the master its own.
    /// A text of TWO calendars is refused whole by the parser (as the old one did), so no event is ever kept under
    /// the opening lines of another calendar.
    #[test]
    fn a_detached_occurrence_that_stands_before_its_master_keeps_its_own_bytes_and_a_text_of_two_calendars_is_refused_whole() {
        let detached = "BEGIN:VEVENT\r\nUID:series-0001@example.com\r\nRECURRENCE-ID:20260309T080000Z\r\nDTSTART:20260310T130000Z\r\nDTEND:20260310T133000Z\r\nSUMMARY:the moved one\r\nEND:VEVENT\r\n";
        let master = "BEGIN:VEVENT\r\nUID:series-0001@example.com\r\nDTSTART:20260302T080000Z\r\nDTEND:20260302T083000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:the series\r\nEND:VEVENT\r\n";
        let first = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//first//EN\r\n";
        let text = format!("{first}{detached}{master}END:VCALENDAR\r\n");
        let came = super::parsed(text.as_bytes()).expect("the text reads");
        assert_eq!(came.iter().map(|came| came.event.summary.as_deref()).collect::<Vec<_>>(), vec![Some("the series"), Some("the moved one")], "the master comes first");
        let kept: Vec<String> = came.iter().map(|came| String::from_utf8(came.raw.clone()).expect("text")).collect();
        assert_eq!(kept, vec![format!("{first}{master}END:VCALENDAR\r\n"), format!("{first}{detached}END:VCALENDAR\r\n")], "each keeps its own lines");
        let second = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//second//EN\r\nBEGIN:VEVENT\r\nUID:other-0001@example.com\r\nDTSTART:20260312T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let refused = super::parsed(format!("{text}{second}").as_bytes()).err().expect("two calendars in one text do not read");
        assert_eq!(refused.word, crate::words::TEXT_UNREADABLE);
    }

    /// The promise of the kept text: each event's own lines are cut out of a text byte for byte, in the text's order;
    /// a folded line that reads like the end of an event is a part of a value, and what stands between two events
    /// belongs to neither.
    #[test]
    fn the_own_lines_of_each_event_are_cut_out_of_a_text_byte_for_byte() {
        let first = "BEGIN:VEVENT\r\nUID:a-0001@example.com\r\nDESCRIPTION:a line that folds\r\n END:VEVENT\r\nEND:VEVENT\r\n";
        let second = "begin:vevent\nUID:b-0001@example.com\nEND:VEVENT\n";
        let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{first}X-BETWEEN:kept out\r\n{second}END:VCALENDAR\r\n");
        assert_eq!(own_lines(text.as_bytes()), vec![first.as_bytes(), second.as_bytes()]);
    }
}
