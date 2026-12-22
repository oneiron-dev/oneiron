// PORTED FROM crates/oneiron/src/calendar/origin.rs @ fc850abbb26
//! An event in the vault: one kind with a required origin, written with its claims in one batch, read back as it
//! was said, cancelled by a status claim.
//!
//! Old code: `crates/oneiron/src/calendar/origin.rs` (one kind, exactly one origin, written with the event:
//! CAL-I1), `door.rs` (the typed creation) and the read half of `query/facts.rs`. The rules kept: a put names its
//! origin or is refused; an event keeps the origin it was made with; one UID in one place is one event (the id
//! is a fingerprint of place and UID, `// CHOICE[CAL-1]`); code reads the origin claim, never whether a field is
//! there; time is kept as it was said.

use super::{Call, bad_value, done, refuse};
use crate::claim_checks::{check_attendee, check_bounded_text, check_meeting_link, check_rrule_text, check_series_exception, check_series_master, check_wall_time};
use crate::claim_text::Fact;
use crate::claim_values::{
    CalendarAttendeeValue, CalendarBusyTransparency, CalendarOrigin, CalendarSeriesExceptionValue, CalendarSeriesMasterValue, CalendarStatus, CalendarStatusBasis, CalendarStatusValue, CalendarTimeKind, CalendarTimeKindValue, CalendarWallTimeValue,
};
use crate::event_facts::{CalendarEventRow, Hold, ProjectedClaim, reduce_event_facts};
use crate::forms::{AttendeeSaid, EventPut, EventPutOutput, EventRef, EventSeen, ExceptionOf, OriginSaid, PassportSeen, StatusBasis, StatusSaid, TimeKindSaid, WallClock};
use crate::series::{civil_rule, civil_start_key};
use crate::tz::{ResolvedTimeZone, WallTime, wall_to_utc};
use crate::{kinds, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, ClaimId, EntityBody, EntityId, Filter, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, WriterClass, claim_key, claim_of_key, record_key, RecordId};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::BTreeMap;

/// One claim about an event that the act's view gives.
#[derive(Clone, Debug)]
pub(crate) struct ClaimSeen {
    pub id: ClaimId,
    pub fact: Fact,
    /// Approved and believed at the act's moment: what a read builds on.
    pub believed: bool,
    /// Waits for approval: read for review and not built on.
    pub proposed: bool,
    /// Stated as an import: what `calendar.review.settle` answers for.
    pub imported: bool,
    /// Stated by a person as their own word: only a person's act closes it (Memory's rule for a claim that is
    /// replaced, kept here for a claim that a write closes).
    pub persons: bool,
    /// Memory approved it at its birth (a claim stated from an admitted account's row) and a revision that still
    /// WAITS names it: it reads as `proposed` and not as `believed` until that revision is settled, so that no read
    /// builds on a fact of a revision before its settle. The pack's own work settles on this verdict.
    pub approved_waits: bool,
}

impl ClaimSeen {
    pub fn stands(&self) -> bool {
        self.believed || self.proposed
    }
}

/// An event as the act's view gives it: its row and its claims.
#[derive(Clone, Debug)]
pub(crate) struct EventState {
    pub id: EntityId,
    pub version: Id,
    /// The place the event's row sits at: inside the call's place, and where every write of the event stays.
    pub place: Place,
    pub body: EntityBody,
    pub claims: Vec<ClaimSeen>,
}

const FIELD_UID: &str = "uid";
const FIELD_REVISION: &str = "revision";
const FIELD_START: &str = "start_utc";
const FIELD_END: &str = "end_utc";

impl EventState {
    pub(crate) fn field(&self, name: &str) -> u64 {
        self.body.fields.get(name).and_then(|value| value.parse().ok()).unwrap_or(0)
    }

    /// The span on the UTC clock the event's row keeps.
    pub fn span(&self) -> (u64, u64) {
        (self.field(FIELD_START), self.field(FIELD_END))
    }

    /// The origin the event was made with, believed or waiting.
    pub fn origin(&self) -> Option<CalendarOrigin> {
        self.claims.iter().find_map(|claim| match &claim.fact {
            Fact::Origin(origin) if claim.stands() => Some(*origin),
            _ => None,
        })
    }

    pub fn uid(&self) -> &str {
        self.body.fields.get(FIELD_UID).map_or("", String::as_str)
    }

    pub fn revision(&self) -> u32 {
        u32::try_from(self.field(FIELD_REVISION)).unwrap_or(u32::MAX)
    }

    /// The facts a read builds on.
    pub fn believed(&self) -> impl Iterator<Item = &Fact> {
        self.claims.iter().filter(|claim| claim.believed).map(|claim| &claim.fact)
    }

    pub fn time_kind(&self) -> Option<CalendarTimeKindValue> {
        self.believed().find_map(|fact| match fact {
            Fact::TimeKind(value) => Some(*value),
            _ => None,
        })
    }

    pub fn wall_time(&self) -> Option<(CalendarWallTimeValue, Option<CalendarWallTimeValue>)> {
        self.believed().find_map(|fact| match fact {
            Fact::WallTime(start, end) => Some((*start, *end)),
            _ => None,
        })
    }

    pub fn has_series(&self) -> bool {
        self.believed().any(|fact| matches!(fact, Fact::SeriesMaster(_)))
    }

    /// The event as a revision that waits would set it: the claims that revision `stated` and that still wait stand
    /// in place of the believed facts a revision says whole and of the believed status, with its span; the other
    /// believed facts stay. The reads never answer it as the event: busy asks it what time a waiting revision holds.
    pub(crate) fn as_waiting(&self, stated: &[ClaimId], span: (u64, u64)) -> EventState {
        let mut held = self.clone();
        let waits = |claim: &ClaimSeen| claim.proposed && stated.contains(&claim.id);
        held.claims.retain(|claim| waits(claim) || (claim.believed && !SAID_WHOLE.contains(&claim.fact.predicate()) && !matches!(claim.fact, Fact::Status(_))));
        held.claims.iter_mut().for_each(|claim| claim.believed = true);
        held.body.fields.insert(FIELD_START.to_owned(), span.0.to_string());
        held.body.fields.insert(FIELD_END.to_owned(), span.1.to_string());
        held
    }

    /// The row the window reads take: the believed facts reduced as the old read lane reduced them. `None` for
    /// an event none of whose facts is believed (a proposed import): no window holds it.
    pub fn row(&self) -> Option<CalendarEventRow> {
        let mut projected: Vec<ProjectedClaim> = self.claims.iter().filter(|claim| claim.believed).map(|claim| ProjectedClaim { id: claim.id, value: Some(claim.fact.projected()), withheld: None, held: false }).collect();
        if projected.is_empty() {
            return None;
        }
        // The event's own UID names its series as a passport's UID does: an event made here has no passport, and
        // its exceptions are keyed by this UID all the same. The vault as a system has no name.
        projected.push(ProjectedClaim { id: ClaimId::of(&[b"the event's own uid"]), value: Some(crate::event_facts::CalendarClaimValue::Passport { system: String::new(), uid: self.uid().to_owned(), live: true }), withheld: None, held: false });
        let facts = reduce_event_facts(&projected, Hold::Raw)?;
        Some(CalendarEventRow::new(self.id, (self.field(FIELD_START), self.field(FIELD_END)), facts))
    }
}

pub(crate) fn event_key(id: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id.0)
}

/// The origin and the id of the event of `uid` at `place`: a fingerprint of the two, so one UID in one place is
/// one event with no index of the pack's own, and one UID in two places is two events.
// CHOICE[CAL-1]: the id is a fingerprint of place and UID.
pub(crate) fn event_id(place: &Place, uid: &str) -> (Vec<u8>, EntityId) {
    let place = postcard::to_allocvec(place).expect("plain data");
    let origin = Id::of(purposes::UID, &[&place, uid.as_bytes()]).to_stored().to_vec();
    let id = EntityId::of(&[kinds::EVENT.as_str().as_bytes(), &origin]);
    (origin, id)
}

/// Every claim of the pack's kinds that the act's view gives inside the call's place, by its subject.
pub(crate) fn claims_by_subject(call: &Call) -> BTreeMap<EntityId, Vec<ClaimSeen>> {
    let filter = Filter { kinds: kinds::CLAIMS.to_vec(), inside: Some(call.cx.place), ..Filter::default() };
    let mut by_subject: BTreeMap<EntityId, Vec<ClaimSeen>> = BTreeMap::new();
    // The claims that a revision which still waits names, each with its event: one pass over the kept texts.
    let mut named_waiting = std::collections::BTreeSet::new();
    for (key, row) in call.view.scan(&kinds::SOURCE_TEXT, &[]) {
        if let (true, Some(event), Ok(text)) = (key.ends_with(super::import::WAITING) && row.place.is_inside(&call.cx.place), key.get(..33).and_then(Id::from_stored), row.read_in_form::<crate::forms::SourceTextRow>()) {
            named_waiting.extend(text.claims.into_iter().map(|claim| (EntityId(event), claim)));
        }
    }
    for seen in call.core.memory().read_rows(call.view, &TABLE_CLAIM, &filter, 0) {
        let (Some((_, id)), Some(claim)) = (claim_of_key(&seen.key), seen.row.read::<ClaimBody>()) else { continue };
        // A claim whose text does not read as its predicate's form carries no fact a read may build on.
        let Some(fact) = Fact::read(&claim.predicate, &claim.value) else { continue };
        let open = claim.belief == BeliefState::Believed;
        let (imported, persons) = (claim.source == Source::Imported, claim.writer.class == WriterClass::Human && claim.source == Source::UserStated);
        let believed = open && claim.believed_at(call.cx.at);
        let approved_waits = believed && named_waiting.contains(&(claim.subject, id));
        by_subject.entry(claim.subject).or_default().push(ClaimSeen { id, fact, believed: believed && !approved_waits, proposed: approved_waits || (open && claim.approval == ApprovalState::Proposed), imported, persons, approved_waits });
    }
    by_subject
}

/// The event `id` when the act's view gives it inside the call's place; an event out of reach reads as none.
pub(crate) fn load(call: &Call, id: EntityId, claims: &mut BTreeMap<EntityId, Vec<ClaimSeen>>) -> Option<EventState> {
    let row = call.core.memory().read_row(call.view, &event_key(id))?;
    if row.kind != kinds::EVENT || !row.place.is_inside(&call.cx.place) {
        return None;
    }
    let body = row.read::<EntityBody>()?;
    Some(EventState { id, version: row.version(), place: row.place, body, claims: claims.remove(&id).unwrap_or_default() })
}

pub(crate) fn load_one(call: &Call, id: EntityId) -> Option<EventState> {
    load(call, id, &mut claims_by_subject(call))
}

/// Every event the act's view gives inside the call's place, in order of id.
pub(crate) fn load_all(call: &Call) -> Vec<EventState> {
    let mut claims = claims_by_subject(call);
    let filter = Filter { kinds: vec![kinds::EVENT], inside: Some(call.cx.place), ..Filter::default() };
    let ids: Vec<EntityId> = call.core.memory().read_rows(call.view, &TABLE_ENTITY, &filter, 0).into_iter().filter_map(|seen| Id::from_stored(&seen.key.key).map(EntityId)).collect();
    ids.into_iter().filter_map(|id| load(call, id, &mut claims)).collect()
}

pub(crate) fn no_such_event() -> Refusal {
    refuse(words::NO_SUCH_EVENT, "no event with that id is shown here")
}

/// What is said of an event in one write: its words, the facts the write decides, and its span on the UTC clock
/// (`(0, 0)` for civil time, which names no instant).
pub(crate) struct Said {
    pub summary: String,
    pub description: String,
    pub facts: Vec<Fact>,
    pub span: (u64, u64),
}

/// The predicates one write of an event decides whole: a fact of these that the write does not say is withdrawn.
pub(crate) const SAID_WHOLE: [Name; 8] = [kinds::TIME_KIND, kinds::WALL_TIME, kinds::TZ, kinds::RRULE, kinds::SERIES_MASTER, kinds::SERIES_EXCEPTION, kinds::ATTENDEE, kinds::MEETING_LINK];

fn wall_of(clock: WallClock) -> CalendarWallTimeValue {
    CalendarWallTimeValue { y: clock.y, mo: clock.mo, d: clock.d, h: clock.h, mi: clock.mi, s: clock.s }
}

pub(crate) fn clock_of(wall: CalendarWallTimeValue) -> WallClock {
    WallClock { y: wall.y, mo: wall.mo, d: wall.d, h: wall.h, mi: wall.mi, s: wall.s }
}

fn instant_of(wall: CalendarWallTimeValue, zone: &str) -> Result<u64, Refusal> {
    wall_to_utc(&WallTime { y: wall.y, mo: wall.mo, d: wall.d, h: wall.h, mi: wall.mi, s: wall.s }, zone).map_err(bad_value)
}

/// The inclusive UTC span of an anchored time: its start, and the last second before its end.
pub(crate) fn anchored_span(start: u64, end: Option<u64>) -> (u64, u64) {
    (start, end.filter(|end| *end > start).map_or(start, |end| end - 1))
}

impl Said {
    /// Reads a put by hand: every value is checked by the rules of its claim before anything is written.
    fn of_put(args: &EventPut) -> Result<Said, Refusal> {
        let (start, end) = (wall_of(args.start), args.end.map(wall_of));
        check_wall_time(&start, end.as_ref()).map_err(bad_value)?;
        let kind = match args.time_kind {
            TimeKindSaid::Absolute => CalendarTimeKind::Absolute,
            TimeKindSaid::Zoned => CalendarTimeKind::Zoned,
            TimeKindSaid::Floating => CalendarTimeKind::Floating,
            TimeKindSaid::AllDay => CalendarTimeKind::AllDay,
        };
        if let Some(zone) = &args.zone {
            check_bounded_text(zone).map_err(bad_value)?;
            ResolvedTimeZone::new(zone).map_err(bad_value)?;
        }
        let anchor = match kind {
            CalendarTimeKind::Absolute => Some("UTC"),
            CalendarTimeKind::Zoned => Some(args.zone.as_deref().ok_or_else(|| refuse(words::BAD_VALUE, "a zoned time names its zone"))?),
            CalendarTimeKind::Floating | CalendarTimeKind::AllDay => None,
        };
        let span = match anchor {
            Some(zone) => {
                let (first, last) = (instant_of(start, zone)?, end.map(|end| instant_of(end, zone)).transpose()?);
                if last.is_some_and(|last| last < first) {
                    return Err(refuse(words::BAD_VALUE, "the calendar time is reversed"));
                }
                anchored_span(first, last)
            }
            None => (0, 0),
        };
        let busy_transparency = if args.free { CalendarBusyTransparency::Free } else { CalendarBusyTransparency::Busy };
        let mut facts = vec![Fact::TimeKind(CalendarTimeKindValue { kind, busy_transparency }), Fact::WallTime(start, end)];
        facts.extend(args.zone.clone().map(Fact::Tz));
        if let Some(rule) = &args.rrule {
            check_rrule_text(rule).map_err(bad_value)?;
            facts.push(Fact::Rrule(rule.clone()));
            // The master as the import seeds it (old `ingest/property_claims.rs`): an anchored series steps from
            // its instant in its zone; a civil one on the UTC carrier (FIX 16568).
            let all_day = kind == CalendarTimeKind::AllDay;
            let master = match anchor {
                Some(zone) => CalendarSeriesMasterValue { rrule: rule.clone(), dtstart_utc: span.0, tz: zone.to_owned() },
                None => CalendarSeriesMasterValue { rrule: civil_rule(rule, all_day), dtstart_utc: civil_start_key(start).ok_or_else(|| refuse(words::BAD_VALUE, "the wall time is outside the supported range"))?, tz: "UTC".to_owned() },
            };
            check_series_master(&master).map_err(bad_value)?;
            facts.push(Fact::SeriesMaster(master));
        }
        // Each attendee once, in the order given: one set asked, not the list searched for each.
        let mut said_once = std::collections::BTreeSet::new();
        for attendee in &args.attendees {
            let value = CalendarAttendeeValue { who: attendee.who.clone(), role: attendee.role.clone(), partstat: attendee.partstat.clone() };
            check_attendee(&value).map_err(bad_value)?;
            if said_once.insert((value.who.clone(), value.role.clone(), value.partstat.clone())) {
                facts.push(Fact::Attendee(value));
            }
        }
        if let Some(link) = &args.meeting_link {
            check_meeting_link(link).map_err(bad_value)?;
            facts.push(Fact::MeetingLink(link.clone()));
        }
        Ok(Said { summary: args.summary.clone(), description: args.description.clone(), facts, span })
    }
}

/// A UID as the pack takes one: not empty, within the short field's bound, one line.
/// What stands between the two parts of a detached occurrence's own name: its series' UID, this, the start it
/// replaces. A UID of a text or of a caller is one line with no control character, so no UID spells such a name
/// (the old code named an exception in a domain of its own, apart from every UID).
const OCCURRENCE_OF: char = '\u{1f}';

/// The name of the detached occurrence of `series` that replaces the start `original_start_utc`.
pub(crate) fn occurrence_uid(series: &str, original_start_utc: u64) -> String {
    format!("{series}{OCCURRENCE_OF}{original_start_utc}")
}

/// A UID a put names: a UID, or the name of a detached occurrence as a read gave it (to amend that one instance).
fn check_named_uid(uid: &str) -> Result<(), Refusal> {
    match uid.split_once(OCCURRENCE_OF) {
        Some((series, start)) if !start.is_empty() && start.bytes().all(|byte| byte.is_ascii_digit()) => check_uid(series),
        _ => check_uid(uid),
    }
}

pub(crate) fn check_uid(uid: &str) -> Result<(), Refusal> {
    check_bounded_text(uid).map_err(bad_value)?;
    if uid.trim().is_empty() || uid.chars().any(char::is_control) {
        return Err(refuse(words::BAD_VALUE, "a UID is one line and not empty"));
    }
    Ok(())
}

/// What one write of an event did.
pub(crate) struct Written {
    pub id: EntityId,
    pub revision: u32,
    pub created: bool,
    /// The claims this write stated.
    pub stated: Vec<ClaimId>,
    pub batch: Batch,
}

/// How a write lands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Land {
    /// It decides the event now: its words are written, and a fact it does not say is closed.
    Now,
    /// It waits for a person (an import under review): its facts are stated whole beside what stands, nothing
    /// believed is closed and the event's words stay as the admitted revision set them (the old pull request
    /// 10371). The settle moves the event.
    Proposed,
}

/// The fields of an event's row.
pub(crate) fn fields_of(uid: &str, revision: u32, span: (u64, u64)) -> BTreeMap<String, String> {
    [(FIELD_UID, uid.to_owned()), (FIELD_REVISION, revision.to_string()), (FIELD_START, span.0.to_string()), (FIELD_END, span.1.to_string())].into_iter().map(|(name, value)| (name.to_owned(), value)).collect()
}

/// The source label of what this act writes, by its proved writer: a person states, an agent infers, and what
/// the pack's own job or a machine brings is an import.
pub(crate) fn source_of(call: &Call) -> Source {
    match call.writer().writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Inferred,
        _ => Source::Imported,
    }
}

/// One write of the event of `uid`, whole: the entity, the claims that are new, and the close of each claim that
/// no longer stands, in one batch. `existing`: the event as the act's view gives it (`None`: it is made at the
/// call's place). `said`: the words and the facts this write decides (`None` leaves them as they are); `state`
/// and `withdraw`: facts beside them (a status, a passport).
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_event(call: &Call, existing: Option<&EventState>, uid: &str, origin: CalendarOrigin, said: Option<&Said>, state: Vec<Fact>, mut withdraw: Vec<ClaimId>, source: Source, written_from: Vec<RowKey>, land: Land) -> Result<Written, Refusal> {
    write_event_from(call, existing, uid, origin, said, state, std::mem::take(&mut withdraw), source, written_from, land, &[])
}

/// [`write_event`], with the rows each CLAIM is stated from: the account's own row for an import of a connected
/// account (it says where the claim comes from and admits nothing), none for every other write.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_event_from(call: &Call, existing: Option<&EventState>, uid: &str, origin: CalendarOrigin, said: Option<&Said>, state: Vec<Fact>, mut withdraw: Vec<ClaimId>, source: Source, written_from: Vec<RowKey>, land: Land, claims_from: &[RowKey]) -> Result<Written, Refusal> {
    let place = existing.map_or(call.cx.place, |event| event.place);
    let (origin_bytes, id) = event_id(&place, uid);
    let mut to_state: Vec<Fact> = Vec::new();
    let believed_origin = existing.is_some_and(|event| event.claims.iter().any(|claim| claim.believed && matches!(claim.fact, Fact::Origin(_))));
    match existing.and_then(EventState::origin) {
        // An event keeps the one origin it was made with (CAL-I1).
        Some(standing) if standing != origin => return Err(refuse(words::BAD_VALUE, "the event has another origin, and an event keeps the one it was made with")),
        // A revision that waits beside another source's waiting revision states the origin itself: each stands
        // or falls with its own source's decision.
        Some(_) if believed_origin || land == Land::Now => {}
        _ => to_state.push(Fact::Origin(origin)),
    }
    match (said, existing.map_or(&[][..], |event| event.claims.as_slice())) {
        (Some(said), standing) if land == Land::Now => {
            let decided = |claim: &&ClaimSeen| SAID_WHOLE.contains(&claim.fact.predicate()) && claim.stands();
            // Asked of two sets of the claims' texts, not of the lists: one pass over each side.
            let text_of = |fact: &Fact| (fact.predicate(), fact.text());
            let said_now: std::collections::BTreeSet<_> = said.facts.iter().map(text_of).collect();
            let stands: std::collections::BTreeSet<_> = standing.iter().filter(decided).map(|claim| text_of(&claim.fact)).collect();
            withdraw.extend(standing.iter().filter(decided).filter(|claim| !said_now.contains(&text_of(&claim.fact))).map(|claim| claim.id));
            to_state.extend(said.facts.iter().filter(|fact| !stands.contains(&text_of(fact))).cloned());
        }
        // A revision that waits states its facts whole beside what stands. What it replaces is named by its
        // caller: the claims its own source's waiting revision stated, and no claim of another source.
        (Some(said), _) => to_state.extend(said.facts.iter().cloned()),
        (None, _) => {}
    }
    to_state.extend(state);
    let (label, span, document) = match (said, existing) {
        (Some(said), _) if land != Land::Proposed => (said.summary.clone(), said.span, Some(said.description.clone())),
        (_, Some(event)) => (event.body.label.clone(), event.span(), None),
        (_, None) => (String::new(), (0, 0), None),
    };
    let words_changed = existing.is_some_and(|event| event.body.label != label || event.span() != span || document.as_ref().is_some_and(|text| call.core.memory().read_document(call.view, id).as_ref() != Some(text)));
    let changed = existing.is_none() || words_changed || !to_state.is_empty() || !withdraw.is_empty();
    let revision = existing.map_or(1, |event| if changed { event.revision().saturating_add(1) } else { event.revision() });
    if !changed {
        return Ok(Written { id, revision, created: false, stated: Vec::new(), batch: Batch::new() });
    }
    let writer = call.writer();
    // What a person stated is replaced only by a person's act (Memory's rule for a claim, kept here for the whole
    // event: its row carries the words and the span, which no claim's approval holds back). A put by an agent over
    // an event a person wrote is refused whole; nothing of it lands.
    if land == Land::Now && said.is_some() && writer.writer.class != WriterClass::Human && existing.is_some_and(|event| event.claims.iter().any(|claim| claim.persons)) {
        return Err(refuse(words::PERSONS_WORD, "the event was written by a person: only a person's act replaces what it says"));
    }
    // Beside a put: a status or a passport written by an agent or by the pack's own job closes no claim a person
    // stated; Memory holds the new claim beside it for approval.
    if writer.writer.class != WriterClass::Human {
        let persons: Vec<ClaimId> = existing.map_or(Vec::new(), |event| event.claims.iter().filter(|claim| claim.persons).map(|claim| claim.id).collect());
        withdraw.retain(|claim| !persons.contains(claim));
    }
    // A claim's origin is the event's revision and the claim's number in it: never its value.
    let claims: Vec<(&core_pack_api::rows::store::KindDecl, NewClaim)> = to_state
        .iter()
        .enumerate()
        .map(|(number, fact)| {
            let new = NewClaim { subject: id, predicate: fact.predicate(), value: fact.text(), holds: Window::ALWAYS, place, source, stake: Stake::Ordinary, level: level::PRIVATE, written_from: claims_from.to_vec(), origin: format!("r{revision}/{number}").into_bytes() };
            (call.kind(&fact.predicate()), new)
        })
        .collect();
    let new = NewEntity { origin: origin_bytes, place, label, fields: fields_of(uid, revision, span), level: level::PRIVATE, document, source, written_from };
    let memory = call.core.memory();
    let mut stated = Vec::new();
    let mut batch = if existing.is_none() {
        let (_, ids, batch) = memory.put_entity_with_claims(call.view, call.kind(&kinds::EVENT), &writer, new, claims)?;
        stated = ids;
        batch
    } else {
        // An event that stands: the entity is put again and each new claim is stated about it, each a move of its
        // own. (One joined move over an entity that stands writes a key of the word index twice, and the Gate's
        // check of a move's batch then refuses the move's own steps: request CAL-N2.)
        let mut batch = memory.put_entity(call.view, call.kind(&kinds::EVENT), &writer, new)?.1;
        for (kind, claim) in claims {
            let (id, stating) = memory.state_claim(call.view, kind, &writer, claim)?;
            stated.push(id);
            batch = batch.and(stating);
        }
        batch
    };
    for claim in withdraw {
        batch = batch.and(memory.withdraw_claim(call.view, &writer, &claim_key(id, claim))?);
    }
    Ok(Written { id, revision, created: existing.is_none(), stated, batch })
}

/// `calendar.event.put`.
pub(crate) fn put(call: &Call, args: EventPut) -> Result<Answer, Refusal> {
    // CAL-I1: every event has exactly one origin, written with it. A put that names none is refused.
    let origin = match args.origin.ok_or_else(|| refuse(words::ORIGIN_REQUIRED, "a put names the event's origin: dreamer, native or imported"))? {
        OriginSaid::Dreamer => CalendarOrigin::Dreamer,
        OriginSaid::Native => CalendarOrigin::Native,
        OriginSaid::Imported => CalendarOrigin::Imported,
    };
    // A UID the caller does not name. An event found in talk is named by its evidence: the set of the records it
    // was found in, in any order, so the same talk found again is the same event and no second one. Any other is
    // named by the act, so a repeat of the act names the same event.
    let uid = match &args.uid {
        Some(uid) => uid.clone(),
        None if origin == CalendarOrigin::Dreamer && !args.evidence.is_empty() => {
            let mut evidence: Vec<_> = args.evidence.iter().map(|record| record.to_stored()).collect();
            evidence.sort_unstable();
            evidence.dedup();
            format!("talk-{}@calendar.invalid", Id::of(crate::purposes::EVIDENCE, &[&evidence.concat()]).to_hex())
        }
        None => format!("{}@calendar.invalid", call.cx.act.to_hex()),
    };
    check_named_uid(&uid)?;
    let mut said = Said::of_put(&args)?;
    if let Some(ExceptionOf { master, original_start_utc }) = args.exception_of {
        // An exception is keyed by its series: the master's UID and the start it replaces.
        let series_uid = load_one(call, EntityId(master)).ok_or_else(no_such_event)?.uid().to_owned();
        let value = CalendarSeriesExceptionValue { master_ref: EntityId(master), uid: series_uid, original_start_utc };
        check_series_exception(&value).map_err(bad_value)?;
        said.facts.push(Fact::SeriesException(value));
    }
    // A put writes a cancelled event confirmed again: the cancel's claim is closed.
    let existing = load_one(call, event_id(&call.cx.place, &uid).1);
    // The rules of the old typed creation (old `origin.rs`, `validate`), each by its origin.
    if args.summary.trim().is_empty() {
        return Err(refuse(words::BAD_VALUE, "the event's name is empty"));
    }
    match origin {
        CalendarOrigin::Dreamer if args.evidence.is_empty() || args.rrule.is_some() => return Err(refuse(words::BAD_VALUE, "an event found in talk names its evidence and has no recurrence")),
        CalendarOrigin::Native if !args.evidence.is_empty() => return Err(refuse(words::BAD_VALUE, "an event made by hand names no evidence")),
        CalendarOrigin::Imported if !args.evidence.is_empty() => return Err(refuse(words::BAD_VALUE, "an imported event names no evidence")),
        // An imported event has a source and the id its source knows it by: `calendar.import` makes it, with its
        // passport. A put writes an imported event that stands (the amendment of one imported instance).
        CalendarOrigin::Imported if existing.is_none() => return Err(refuse(words::BAD_VALUE, "an imported event is made by calendar.import, which names its source")),
        _ => {}
    }
    let cancelled: Vec<ClaimId> = existing.as_ref().map_or(Vec::new(), |event| event.claims.iter().filter(|claim| claim.stands() && matches!(claim.fact, Fact::Status(_))).map(|claim| claim.id).collect());
    let evidence = args.evidence.iter().map(|record| record_key(RecordId(*record))).collect();
    let written = write_event(call, existing.as_ref(), &uid, origin, Some(&said), Vec::new(), cancelled, source_of(call), evidence, Land::Now)?;
    done(&EventPutOutput { event: written.id.0, revision: written.revision, created: written.created }, written.batch)
}

/// The mark an account's row keeps of the address its person is invited by: a fingerprint of the bare address in
/// lower case. Two spellings of one address that differ only in case have one mark.
pub(crate) fn address_mark(address: &str) -> Id {
    Id::of(crate::purposes::OWN_ADDRESS, &[address.to_ascii_lowercase().as_bytes()])
}

/// The passports that stand on the event, admitted or waiting, as a read tells them.
fn passports_seen(event: &EventState) -> Vec<PassportSeen> {
    let stands = event.claims.iter().filter(|claim| claim.stands());
    stands.filter_map(|claim| if let Fact::Passport(value) = &claim.fact { Some(PassportSeen { system: value.system.clone(), uid: value.uid.clone(), revision: value.revision, content_hash: value.content_hash, outbound: value.outbound, seen_at: value.seen_at, present: value.present, admitted: claim.believed }) } else { None }).collect()
}

/// `calendar.passport.read`: how each system knows the event, and nothing else of it. An event the act's view does
/// not give inside the call's place reads as none.
pub(crate) fn passports(call: &Call, args: EventRef) -> Result<Answer, Refusal> {
    let event = load_one(call, EntityId(args.event)).ok_or_else(no_such_event)?;
    done(&crate::forms::PassportsSeen { event: event.id.0, revision: event.revision(), passports: passports_seen(&event) }, Batch::new())
}

/// `calendar.event.cancel`: a status claim; the row and every other claim stay.
pub(crate) fn cancel(call: &Call, args: EventRef) -> Result<Answer, Refusal> {
    let event = load_one(call, EntityId(args.event)).ok_or_else(no_such_event)?;
    let written = set_status(call, &event, CalendarStatus::Cancelled, CalendarStatusBasis::Owner, source_of(call))?;
    done(&EventPutOutput { event: written.id.0, revision: written.revision, created: false }, written.batch)
}

/// Writes the event's status with its basis: the status claims that stand are closed and the new one is stated,
/// unless the event already has that status on that basis.
pub(crate) fn set_status(call: &Call, event: &EventState, status: CalendarStatus, basis: CalendarStatusBasis, source: Source) -> Result<Written, Refusal> {
    let standing: Vec<&ClaimSeen> = event.claims.iter().filter(|claim| claim.stands() && matches!(claim.fact, Fact::Status(_))).collect();
    if standing.iter().any(|claim| matches!(&claim.fact, Fact::Status(value) if value.status == status && value.basis == basis)) {
        return Ok(Written { id: event.id, revision: event.revision(), created: false, stated: Vec::new(), batch: Batch::new() });
    }
    let origin = event.origin().ok_or_else(|| refuse(words::NO_SUCH_EVENT, "the event's origin is not shown here"))?;
    let state = vec![Fact::Status(CalendarStatusValue { status, basis, recorded_at: call.now_secs() })];
    write_event(call, Some(event), event.uid(), origin, None, state, standing.iter().map(|claim| claim.id).collect(), source, Vec::new(), Land::Now)
}

/// The address of an attendee as it is compared: `mailto:` taken off, trimmed; none for a text with no at sign
/// (old `calendar/prep/home_node.rs`, `own_address_in_txn`).
pub(crate) fn address_of(who: &str) -> Option<&str> {
    let who = who.trim();
    let address = match who.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &who[7..],
        _ => who,
    };
    address.contains('@').then_some(address)
}

/// `calendar.read`: the event as it stands, its time as it was said.
pub(crate) fn read(call: &Call, args: EventRef) -> Result<Answer, Refusal> {
    let event = load_one(call, EntityId(args.event)).ok_or_else(no_such_event)?;
    // Believed facts first; a fact that only waits for approval is given for the review and marked.
    let pick = |want: &dyn Fn(&Fact) -> bool| event.claims.iter().filter(|claim| claim.believed && want(&claim.fact)).chain(event.claims.iter().filter(|claim| claim.proposed && want(&claim.fact))).map(|claim| claim.fact.clone()).next();
    let unreadable = || refuse(words::NO_SUCH_EVENT, "the event's facts are not shown here");
    let Some(Fact::Origin(origin)) = pick(&|fact| matches!(fact, Fact::Origin(_))) else { return Err(unreadable()) };
    // An event with no time kind said is an instant on the UTC clock that blocks time, as the reduction reads it.
    let kind = match pick(&|fact| matches!(fact, Fact::TimeKind(_))) {
        Some(Fact::TimeKind(kind)) => kind,
        _ => CalendarTimeKindValue { kind: CalendarTimeKind::Absolute, busy_transparency: CalendarBusyTransparency::Busy },
    };
    // The wall time as it was said; a time said as a UTC instant has none, and is read from the row's span.
    // A revision that waits has not moved the row yet: its span is read from its kept text, for the review.
    let waiting_span = || {
        let kept = call.view.scan(&kinds::SOURCE_TEXT, &event.id.0.to_stored()).into_iter().filter(|(key, row)| key.ends_with(super::import::WAITING) && row.place.is_inside(&call.cx.place));
        kept.filter_map(|(_, row)| row.read_in_form::<crate::forms::SourceTextRow>().ok()).map(|row| (row.start_utc, row.end_utc)).find(|span| *span != (0, 0))
    };
    let span = Some(event.span()).filter(|span| *span != (0, 0)).or_else(|| event.claims.iter().any(|claim| claim.proposed).then(waiting_span).flatten());
    let utc_clock = |at: u64| crate::tz::utc_to_wall(at, "UTC").map(|wall| WallClock { y: wall.y, mo: wall.mo, d: wall.d, h: wall.h, mi: wall.mi, s: wall.s }).map_err(bad_value);
    let (start, end) = match (pick(&|fact| matches!(fact, Fact::WallTime(..))), span) {
        (Some(Fact::WallTime(start, end)), _) => (clock_of(start), end.map(clock_of)),
        (_, Some((first, last))) => (utc_clock(first)?, Some(utc_clock(last.saturating_add(1))?)),
        _ => return Err(unreadable()),
    };
    let zone = pick(&|fact| matches!(fact, Fact::Tz(_))).and_then(|fact| if let Fact::Tz(zone) = fact { Some(zone) } else { None });
    let rrule = pick(&|fact| matches!(fact, Fact::Rrule(_))).and_then(|fact| if let Fact::Rrule(rule) = fact { Some(rule) } else { None });
    let meeting_link = pick(&|fact| matches!(fact, Fact::MeetingLink(_))).and_then(|fact| if let Fact::MeetingLink(link) = fact { Some(link) } else { None });
    let exception_of = pick(&|fact| matches!(fact, Fact::SeriesException(_))).and_then(|fact| if let Fact::SeriesException(value) = fact { Some(ExceptionOf { master: value.master_ref.0, original_start_utc: value.original_start_utc }) } else { None });
    let status = event.believed().filter_map(|fact| if let Fact::Status(value) = fact { Some(*value) } else { None }).max_by_key(|value| value.recorded_at);
    let attendees: Vec<AttendeeSaid> = event.claims.iter().filter(|claim| claim.stands()).filter_map(|claim| if let Fact::Attendee(value) = &claim.fact { Some(AttendeeSaid { who: value.who.clone(), role: value.role.clone(), partstat: value.partstat.clone() }) } else { None }).collect();
    // The vault's own: an Owner by id, or the own address of an attached account here. Everyone else is outside,
    // also when the core tells of no Owners.
    let owners = call.core.owners().unwrap_or_default();
    let accounts = call.view.scan(&kinds::ACCOUNT, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&call.cx.place)).filter_map(|(_, row)| row.read_in_form::<crate::forms::AccountRow>().ok());
    let own_addresses: Vec<Id> = accounts.filter(|account| account.attached).filter_map(|account| account.own_address).collect();
    let own = |who: &str| owners.iter().any(|owner| owner.to_hex().eq_ignore_ascii_case(who.trim())) || address_of(who).is_some_and(|address| own_addresses.contains(&address_mark(address)));
    let attendee_outside = attendees.iter().map(|attendee| !own(&attendee.who)).collect();
    let passports = passports_seen(&event);
    let seen = EventSeen {
        event: event.id.0,
        version: event.version,
        uid: event.uid().to_owned(),
        revision: event.revision(),
        origin: match origin {
            CalendarOrigin::Dreamer => OriginSaid::Dreamer,
            CalendarOrigin::Native => OriginSaid::Native,
            CalendarOrigin::Imported => OriginSaid::Imported,
        },
        summary: event.body.label.clone(),
        description: call.core.memory().read_document(call.view, event.id).unwrap_or_default(),
        time_kind: match kind.kind {
            CalendarTimeKind::Absolute => TimeKindSaid::Absolute,
            CalendarTimeKind::Zoned => TimeKindSaid::Zoned,
            CalendarTimeKind::Floating => TimeKindSaid::Floating,
            CalendarTimeKind::AllDay => TimeKindSaid::AllDay,
        },
        free: kind.busy_transparency == CalendarBusyTransparency::Free,
        start,
        end,
        span_utc: span,
        zone,
        rrule,
        exception_of,
        attendees,
        meeting_link,
        status: if status.is_some_and(|value| value.status == CalendarStatus::Cancelled) { StatusSaid::Cancelled } else { StatusSaid::Confirmed },
        status_basis: status.map(|value| match value.basis {
            CalendarStatusBasis::ImportedCancel => StatusBasis::ImportedCancel,
            CalendarStatusBasis::ImportedAbsence => StatusBasis::ImportedAbsence,
            CalendarStatusBasis::Owner => StatusBasis::Owner,
            CalendarStatusBasis::Booking => StatusBasis::Booking,
        }),
        proposed: event.claims.iter().any(|claim| claim.proposed),
        passports,
        attendee_outside,
        status_said_at: status.map(|value| value.recorded_at),
    };
    done(&seen, Batch::new())
}

/// The systems of the named accounts, for a read that names calendars. No account named: every calendar.
pub(crate) fn systems_of(call: &Call, accounts: &[Id]) -> Result<Vec<String>, Refusal> {
    accounts
        .iter()
        .map(|account| {
            let row = call.view.get(&RowKey::by_id(kinds::ACCOUNT, *account)).filter(|row| row.place.is_inside(&call.cx.place));
            row.and_then(|row| row.read_in_form::<crate::forms::AccountRow>().ok()).map(|row| row.system).ok_or_else(|| refuse(words::NO_SUCH_ACCOUNT, "no calendar account with that id is shown here"))
        })
        .collect()
}
