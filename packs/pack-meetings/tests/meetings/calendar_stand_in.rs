//! A test pack IN THE PLACE OF `calendar`, which has not landed. It writes rows of the PUBLISHED form of `calendar`
//! (its NAMES at 6d3defae): the kind `calendar.event` (an Entity of Memory's with a text document; its label the
//! summary; its id the entity id of the origin made from the place and the UID; its fields `uid`, `revision`,
//! `start_utc`, `end_utc`), the claims `calendar.time_kind`, `calendar.attendee` and `calendar.status` on it (value
//! forms as published), and the reads `calendar.read` (`EventRef` -> `EventSeen`) and `calendar.occurrences`
//! (asked only in the zone `UTC` here). Its `calendar.example_put` and `calendar.example_cancel` are the example's
//! own short ways to an event and to its cancel, in place of `calendar.event.put` and `calendar.event.cancel`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{ClaimBody, EntityBody, EntityId, Filter, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use core_pack_api::rows::store::DocumentForm;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_meetings::calendar_forms::{EventSeen, InstantSeen, OccurrenceSeen, Occurrences, OccurrencesQuery, OriginSaid, StatusSaid, TimeKindSaid, WallClock};
use pack_meetings::forms::EventRef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PACK: Name = Name::new("calendar");
pub const EVENT: Name = Name::new("calendar.event");
pub const TIME_KIND: Name = Name::new("calendar.time_kind");
pub const ATTENDEE: Name = Name::new("calendar.attendee");
pub const STATUS: Name = Name::new("calendar.status");
pub const READ: Name = Name::new("calendar.read");
pub const OCCURRENCES: Name = Name::new("calendar.occurrences");
pub const PUT: Name = Name::new("calendar.example_put");
pub const CANCEL: Name = Name::new("calendar.example_cancel");
/// An absence after an import: `cancelled;imported_absence;<now>` (no explicit cancel).
pub const ABSENT: Name = Name::new("calendar.example_absent");
const NO_SUCH_EVENT: Name = Name::new("calendar.no_such_event");
const BAD_VALUE: Name = Name::new("calendar.bad_value");
const ROWS: Name = Name::new("calendar.rows");
const UID: Purpose = Purpose::new("calendar.uid");

/// The example's own input of a put: one absolute event, its attendees' addresses as said.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExamplePut {
    pub uid: String,
    pub summary: String,
    pub description: String,
    pub start_utc: u64,
    pub end_utc: u64,
    pub attendees: Vec<String>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let claim = |name: Name| KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
    d.kinds = vec![KindDecl::new(EVENT, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }), claim(TIME_KIND), claim(ATTENDEE), claim(STATUS)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |name| VerbDecl::write(name, Name::new("calendar.form.args"), Name::new("calendar.form.out"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![
        write(PUT),
        write(CANCEL),
        write(ABSENT),
        VerbDecl::read(READ, Name::new("calendar.form.event_ref"), Name::new("calendar.form.event_seen")),
        VerbDecl::read(OCCURRENCES, Name::new("calendar.form.occurrences_query"), Name::new("calendar.form.occurrences")),
    ];
    d.words.error_words = vec![NO_SUCH_EVENT, BAD_VALUE];
    d
}

pub fn body() -> CalendarStandIn {
    CalendarStandIn(declaration())
}

pub struct CalendarStandIn(Declaration);

fn out<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn wall(utc: u64) -> WallClock {
    let days = (utc / 86_400) as i64;
    let secs = utc % 86_400;
    // Days to a civil date (the proleptic Gregorian calendar), for the UTC wall.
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

impl CalendarStandIn {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.0.kinds.iter().find(|k| &k.name == name).expect("a kind of the example")
    }

    fn claim(&self, cx: &ActContext, event: Id, kind: &Name, value: String) -> NewClaim {
        let _ = kind;
        NewClaim {
            subject: EntityId(event),
            predicate: kind.clone(),
            value,
            holds: Window::ALWAYS,
            place: cx.place,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: [cx.act.to_stored().as_slice(), kind.as_str().as_bytes()].concat(),
        }
    }
}

impl CompiledBody for CalendarStandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = self.0.verbs.iter().find(|v| &v.name == name).expect("a verb of the example");
        let args = read_input(decl, &cx.place, input)?.args;
        let gone = || Refusal::new(NO_SUCH_EVENT, "no such event");
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        if name == &PUT {
            let put: ExamplePut = postcard::from_bytes(&args).map_err(|_| gone())?;
            let origin = Id::of(UID, &[&postcard::to_allocvec(&cx.place).expect("a place encodes"), put.uid.as_bytes()]).to_stored().to_vec();
            let fields: BTreeMap<String, String> =
                [("uid", put.uid.clone()), ("revision", "1".into()), ("start_utc", put.start_utc.to_string()), ("end_utc", put.end_utc.to_string())].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            let new = NewEntity { origin, place: cx.place, label: put.summary, fields, level: level::PRIVATE, document: Some(put.description), source: Source::UserStated, written_from: Vec::new() };
            let EntityId(id) = core_memory::shapes::entity_id(&EVENT, &new.origin);
            let stands = core.memory().read_row(view, &RowKey::by_id(TABLE_ENTITY, id)).and_then(|row| row.read::<EntityBody>());
            let (EntityId(event), batch) = match stands {
                // A put again of the same UID at the same place (a move): the fields change, the claims stand.
                Some(old) => {
                    let revision = old.fields.get("revision").and_then(|r| r.parse::<u32>().ok()).unwrap_or(1) + 1;
                    let fields = NewEntity { fields: new.fields.clone().into_iter().map(|(k, v)| if k == "revision" { (k, revision.to_string()) } else { (k, v) }).collect(), ..new };
                    core.memory().put_entity(view, self.kind(&EVENT), &writer, fields)?
                }
                None => {
                    let claims: Vec<(&KindDecl, NewClaim)> = std::iter::once((self.kind(&TIME_KIND), self.claim(cx, id, &TIME_KIND, "absolute;busy".into())))
                        .chain(put.attendees.iter().enumerate().map(|(i, who)| {
                            let mut claim = self.claim(cx, id, &ATTENDEE, format!("req-participant;needs-action;{who}"));
                            claim.origin.extend_from_slice(&(i as u32).to_le_bytes());
                            (self.kind(&ATTENDEE), claim)
                        }))
                        .collect();
                    let (event, _, batch) = core.memory().put_entity_with_claims(view, self.kind(&EVENT), &writer, new, claims)?;
                    (event, batch)
                }
            };
            return Ok(Answer { output: out(&event), batch, ..Answer::default() });
        }
        if name == &CANCEL || name == &ABSENT {
            let EventRef { event } = postcard::from_bytes(&args).map_err(|_| gone())?;
            let basis = if name == &CANCEL { "owner" } else { "imported_absence" };
            let value = format!("cancelled;{basis};{}", cx.at.0 / 1_000);
            let (_, batch) = core.memory().state_claim(view, self.kind(&STATUS), &writer, self.claim(cx, event, &STATUS, value))?;
            return Ok(Answer { output: out(&event), batch, ..Answer::default() });
        }
        if name == &OCCURRENCES {
            let query: OccurrencesQuery = postcard::from_bytes(&args).map_err(|_| gone())?;
            if query.zone != "UTC" {
                return Err(Refusal::new(BAD_VALUE, "the example answers in UTC only"));
            }
            let seen = self.seen(cx, view, core, query.event.ok_or_else(gone)?)?;
            let (start, end) = seen.span_utc.ok_or_else(gone)?;
            let instant = |utc| InstantSeen { utc, wall: wall(utc), offset_minutes: 0 };
            let items = vec![OccurrenceSeen { event: seen.event, start: instant(start), end: instant(end), all_day: false }];
            return Ok(Answer { output: out(&Occurrences { zone: "UTC".into(), items, next: None }), ..Answer::default() });
        }
        let EventRef { event } = postcard::from_bytes(&args).map_err(|_| gone())?;
        Ok(Answer { output: out(&self.seen(cx, view, core, event)?), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

impl CalendarStandIn {
    /// `calendar.read`: the event as the act's view gives it, with its believed claims.
    fn seen(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, event: Id) -> Result<EventSeen, Refusal> {
        let gone = || Refusal::new(NO_SUCH_EVENT, "no such event");
        let row = core.memory().read_row(view, &RowKey::by_id(TABLE_ENTITY, event)).ok_or_else(gone)?;
        let body = row.read::<EntityBody>().ok_or_else(gone)?;
        let field = |name: &str| body.fields.get(name).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let (start, end) = (field("start_utc"), field("end_utc"));
        let claims: Vec<ClaimBody> = core
            .memory()
            .read_rows(view, &TABLE_CLAIM, &Filter { kinds: vec![ATTENDEE, STATUS], ..Filter::default() }, 0)
            .into_iter()
            .filter_map(|seen| seen.row.read::<ClaimBody>())
            .filter(|c| c.subject == EntityId(event) && c.believed_at(cx.at))
            .collect();
        let cancelled = claims.iter().any(|c| c.predicate == STATUS && c.value.starts_with("cancelled;"));
        let attendees = claims
            .iter()
            .filter(|c| c.predicate == ATTENDEE)
            .map(|c| {
                let mut parts = c.value.splitn(3, ';');
                let (role, partstat, who) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
                pack_meetings::calendar_forms::AttendeeSaid { who: who.into(), role: role.into(), partstat: partstat.into() }
            })
            .collect();
        Ok(EventSeen {
            event,
            version: row.version(),
            uid: body.fields.get("uid").cloned().unwrap_or_default(),
            revision: field("revision") as u32,
            origin: OriginSaid::Native,
            summary: body.label.clone(),
            description: core.memory().read_document(view, EntityId(event)).unwrap_or_default(),
            time_kind: TimeKindSaid::Absolute,
            free: false,
            start: wall(start),
            end: Some(wall(end)),
            span_utc: Some((start, end)),
            zone: None,
            rrule: None,
            exception_of: None,
            attendees,
            meeting_link: None,
            status: if cancelled { StatusSaid::Cancelled } else { StatusSaid::Confirmed },
            status_basis: None,
            proposed: false,
            passports: Vec::new(),
        })
    }
}
