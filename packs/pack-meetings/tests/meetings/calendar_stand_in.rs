//! A test pack IN THE PLACE OF `calendar`, kept for the four doors the real pack (landed) cannot make yet: a confirmed
//! status stated by hand, and a cancel or absence imported from an account (a pull needs a filler of `calendar.wire`,
//! not shared by calendar's tests). Where it is NOT the real pack: it answers `calendar.read` at any place (the real
//! pack answers only where the event is shown, `calendar.no_such_event`), and an import from an account the Owner
//! admitted lands settled at birth (the real pack lands it waiting and settles it one tick later, its CHANGED7).
//! It writes rows of the PUBLISHED form of `calendar`
//! (its NAMES at 6d3defae): the kind `calendar.event` (an Entity of Memory's with a text document; its label the
//! summary; its id the entity id of the origin made from the place and the UID; its fields `uid`, `revision`,
//! `start_utc`, `end_utc`), the claims `calendar.time_kind`, `calendar.attendee` and `calendar.status` on it (value
//! forms as published), and the reads `calendar.read` (`EventRef` -> `EventSeen`) and `calendar.occurrences`
//! (asked only in the zone `UTC` here). `calendar.event.put` and `calendar.event.cancel` take and answer the
//! published forms (`EventPut`, `EventRef` -> `EventPutOutput`; absolute time alone here); `calendar.example_absent`
//! is the example's own short way to a status of an absence after an import. Its `AttendeeSaid` and `EventSeen` are
//! ITS OWN copies of calendar's published forms (three fields an attendee, as calendar's branch writes them), not the
//! pack's: the pack's copy is read against them byte for byte.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{ClaimBody, EntityBody, EntityId, Filter, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use core_pack_api::rows::store::DocumentForm;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_meetings::calendar_forms::{ExceptionOf, InstantSeen, OccurrenceSeen, Occurrences, OccurrencesQuery, OriginSaid, PassportSeen, StatusBasis, StatusSaid, TimeKindSaid, WallClock};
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
pub const PUT: Name = Name::new("calendar.event.put");
pub const CANCEL: Name = Name::new("calendar.event.cancel");
/// An absence after an import: `cancelled;imported_absence;<now>` (no explicit cancel).
pub const ABSENT: Name = Name::new("calendar.example_absent");
/// A confirmed status in the Owner's hand: `confirmed;owner;<now>` (the published value form; no cancel).
pub const CONFIRMED: Name = Name::new("calendar.example_confirmed");
/// An explicit cancel an import brings late from a connected account: `cancelled;imported_cancel;<said_at>`, stated
/// `Source::Imported` with the account as its only source (input [`CancelSaid`]), as calendar's sync states it.
pub const IMPORTED_CANCEL: Name = Name::new("calendar.example_imported_cancel");
/// A connected account: an entity of its own kind, the row the Owner admits (input its label, output its id).
pub const ACCOUNT: Name = Name::new("calendar.account");
pub const ACCOUNT_PUT: Name = Name::new("calendar.example_account_put");
/// The import Setting (need CAL-N1, landed): the Owner's own `setting.set_at_row` at an account settles its imports.
pub const IMPORT_SETTLES: Name = Name::new("calendar.import.settles");

/// The input of [`IMPORTED_CANCEL`]: the event, the UNIX second the cancel was said, and the account it came from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CancelSaid {
    pub event: Id,
    pub said_at: u64,
    pub account: Id,
}
const NO_SUCH_EVENT: Name = Name::new("calendar.no_such_event");
const BAD_VALUE: Name = Name::new("calendar.bad_value");
const ORIGIN_REQUIRED: Name = Name::new("calendar.origin_required");
const ROWS: Name = Name::new("calendar.rows");
const UID: Purpose = Purpose::new("calendar.uid");

/// One attendee as calendar's names publish it: three fields, the address as said, the role, the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendeeSaid {
    pub who: String,
    pub role: String,
    pub partstat: String,
}

/// `calendar.read`'s output, field for field as calendar's names publish it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSeen {
    pub event: Id,
    pub version: Id,
    pub uid: String,
    pub revision: u32,
    pub origin: OriginSaid,
    pub summary: String,
    pub description: String,
    pub time_kind: TimeKindSaid,
    pub free: bool,
    pub start: WallClock,
    pub end: Option<WallClock>,
    pub span_utc: Option<(u64, u64)>,
    pub zone: Option<String>,
    pub rrule: Option<String>,
    pub exception_of: Option<ExceptionOf>,
    pub attendees: Vec<AttendeeSaid>,
    pub meeting_link: Option<String>,
    pub status: StatusSaid,
    pub status_basis: Option<StatusBasis>,
    pub proposed: bool,
    pub passports: Vec<PassportSeen>,
    pub attendee_outside: Vec<bool>,
    pub status_said_at: Option<u64>,
}

/// `calendar.event.put`'s input, field for field as calendar's names publish it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventPut {
    pub uid: Option<String>,
    pub origin: Option<OriginSaid>,
    pub summary: String,
    pub description: String,
    pub time_kind: TimeKindSaid,
    pub free: bool,
    pub start: WallClock,
    pub end: Option<WallClock>,
    pub zone: Option<String>,
    pub rrule: Option<String>,
    pub exception_of: Option<ExceptionOf>,
    pub attendees: Vec<AttendeeSaid>,
    pub meeting_link: Option<String>,
    pub evidence: Vec<Id>,
}

/// The answer of `calendar.event.put` and `calendar.event.cancel`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventPutOutput {
    pub event: Id,
    pub revision: u32,
    pub created: bool,
}

/// The UNIX second of a time said on the UTC wall (this test pack takes absolute time alone).
fn unix(w: &WallClock) -> u64 {
    let y = i64::from(w.y) - i64::from(w.mo <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((i64::from(w.mo) + 9) % 12) + 2) / 5 + i64::from(w.d) - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (days * 86_400 + i64::from(w.h) * 3_600 + i64::from(w.mi) * 60 + i64::from(w.s)) as u64
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let claim = |name: Name| KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
    d.kinds = vec![KindDecl::new(EVENT, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }), claim(TIME_KIND), claim(ATTENDEE), claim(STATUS), KindDecl::new(ACCOUNT, TABLE_ENTITY, Shape::Entity { document: None })];
    d.keys = vec![core_pack_api::decls::setting::import_settles_key(IMPORT_SETTLES, &[ACCOUNT])];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |name| VerbDecl::write(name, Name::new("calendar.form.args"), Name::new("calendar.form.out"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![
        write(PUT),
        write(CANCEL),
        write(ABSENT),
        write(CONFIRMED),
        write(IMPORTED_CANCEL),
        write(ACCOUNT_PUT),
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

/// Calendar's counted attendee value: `<n>:<role><m>:<partstat><address as said>`.
fn counted(a: &AttendeeSaid) -> String {
    format!("{}:{}{}:{}{}", a.role.len(), a.role, a.partstat.len(), a.partstat, a.who)
}

/// The attendee of a counted value: read the digits to the first `:`, take that many bytes, once more; the rest is the
/// address. `None` for a value not in that form.
fn uncounted(value: &str) -> Option<AttendeeSaid> {
    fn field(rest: &str) -> Option<(&str, &str)> {
        let (len, rest) = rest.split_once(':')?;
        let len: usize = len.parse().ok()?;
        Some((rest.get(..len)?, rest.get(len..)?))
    }
    let (role, rest) = field(value)?;
    let (partstat, who) = field(rest)?;
    Some(AttendeeSaid { who: who.into(), role: role.into(), partstat: partstat.into() })
}

fn out<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub fn wall(utc: u64) -> WallClock {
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
            let put: EventPut = postcard::from_bytes(&args).map_err(|_| gone())?;
            if put.origin.is_none() {
                return Err(Refusal::new(ORIGIN_REQUIRED, "an event says its origin"));
            }
            let uid = put.uid.clone().unwrap_or_else(|| Id::of(UID, &[&cx.act.to_stored()]).to_hex());
            let (start_utc, end_utc) = (unix(&put.start), put.end.as_ref().map_or(0, unix));
            let origin = Id::of(UID, &[&postcard::to_allocvec(&cx.place).expect("a place encodes"), uid.as_bytes()]).to_stored().to_vec();
            let fields: BTreeMap<String, String> =
                [("uid", uid), ("revision", "1".into()), ("start_utc", start_utc.to_string()), ("end_utc", end_utc.to_string())].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            let new = NewEntity { origin, place: cx.place, label: put.summary, fields, level: level::PRIVATE, document: Some(put.description), source: Source::UserStated, written_from: Vec::new() };
            let EntityId(id) = core_memory::shapes::entity_id(&EVENT, &new.origin);
            let stands = core.memory().read_row(view, &RowKey::by_id(TABLE_ENTITY, id)).and_then(|row| row.read::<EntityBody>());
            let created = stands.is_none();
            let (EntityId(event), batch, revision) = match stands {
                // A put again of the same UID at the same place (a move): the fields change, the claims stand.
                Some(old) => {
                    let revision = old.fields.get("revision").and_then(|r| r.parse::<u32>().ok()).unwrap_or(1) + 1;
                    let fields = NewEntity { fields: new.fields.clone().into_iter().map(|(k, v)| if k == "revision" { (k, revision.to_string()) } else { (k, v) }).collect(), ..new };
                    let (event, batch) = core.memory().put_entity(view, self.kind(&EVENT), &writer, fields)?;
                    (event, batch, revision)
                }
                None => {
                    let claims: Vec<(&KindDecl, NewClaim)> = std::iter::once((self.kind(&TIME_KIND), self.claim(cx, id, &TIME_KIND, "absolute;busy".into())))
                        .chain(put.attendees.iter().enumerate().map(|(i, a)| {
                            let mut claim = self.claim(cx, id, &ATTENDEE, counted(a));
                            claim.origin.extend_from_slice(&(i as u32).to_le_bytes());
                            (self.kind(&ATTENDEE), claim)
                        }))
                        .collect();
                    let (event, _, batch) = core.memory().put_entity_with_claims(view, self.kind(&EVENT), &writer, new, claims)?;
                    (event, batch, 1)
                }
            };
            return Ok(Answer { output: out(&EventPutOutput { event, revision, created }), batch, ..Answer::default() });
        }
        if name == &CANCEL || name == &ABSENT || name == &CONFIRMED {
            let EventRef { event } = postcard::from_bytes(&args).map_err(|_| gone())?;
            let said = if name == &CANCEL { "cancelled;owner" } else if name == &ABSENT { "cancelled;imported_absence" } else { "confirmed;owner" };
            let value = format!("{said};{}", cx.at.0 / 1_000);
            let (_, batch) = core.memory().state_claim(view, self.kind(&STATUS), &writer, self.claim(cx, event, &STATUS, value))?;
            return Ok(Answer { output: out(&EventPutOutput { event, revision: 0, created: false }), batch, ..Answer::default() });
        }
        if name == &IMPORTED_CANCEL {
            let CancelSaid { event, said_at, account } = postcard::from_bytes(&args).map_err(|_| gone())?;
            let claim = NewClaim { source: Source::Imported, written_from: vec![RowKey::by_id(TABLE_ENTITY, account)], ..self.claim(cx, event, &STATUS, format!("cancelled;imported_cancel;{said_at}")) };
            let (_, batch) = core.memory().state_claim(view, self.kind(&STATUS), &writer, claim)?;
            return Ok(Answer { output: out(&EventPutOutput { event, revision: 0, created: false }), batch, ..Answer::default() });
        }
        if name == &ACCOUNT_PUT {
            let label: String = postcard::from_bytes(&args).map_err(|_| gone())?;
            let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label, fields: BTreeMap::new(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
            let (EntityId(account), batch) = core.memory().put_entity(view, self.kind(&ACCOUNT), &writer, new)?;
            return Ok(Answer { output: out(&account), batch, ..Answer::default() });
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
            let listed = Occurrences { zone: "UTC".into(), items, next: None, civil: vec![] };
            return Ok(Answer { output: out(&listed), ..Answer::default() });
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
        let claims: Vec<(RowKey, ClaimBody)> = core
            .memory()
            .read_rows(view, &TABLE_CLAIM, &Filter { kinds: vec![ATTENDEE, STATUS], ..Filter::default() }, 0)
            .into_iter()
            .filter_map(|seen| Some((seen.key, seen.row.read::<ClaimBody>()?)))
            .filter(|(_, c)| c.subject == EntityId(event) && c.believed_at(cx.at))
            .collect();
        let said_at = |c: &ClaimBody| c.value.rsplit(';').next().and_then(|at| at.parse::<u64>().ok());
        let cancelled = claims.iter().any(|(_, c)| c.predicate == STATUS && c.value.starts_with("cancelled;"));
        let status_said_at = claims.iter().filter(|(_, c)| c.predicate == STATUS).filter_map(|(_, c)| said_at(c)).max();
        // Each attendee as calendar says it: three fields, no key, from the counted value of the claims that stand.
        let attendees: Vec<AttendeeSaid> = claims.iter().filter(|(_, c)| c.predicate == ATTENDEE).filter_map(|(_, c)| uncounted(&c.value)).collect();
        // Calendar's rule (old `calendar/prep/home_node.rs`): the vault's own is an Owner's hex id or an attached
        // account's own address; everyone else is outside, also when nothing is known. No account of this stand-in
        // holds an own address, so only an Owner's id is the vault's own here.
        let owners: Vec<String> = core.owners()?.iter().map(Id::to_hex).collect();
        let attendee_outside = attendees.iter().map(|a| !owners.contains(&a.who)).collect();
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
            attendee_outside,
            status_said_at,
        })
    }
}
