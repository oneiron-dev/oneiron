//! The issuer's consent ledger. Only the issuer writes it: the AS and every resource
//! worker use this same door. No raw token, PKCE verifier, browser ticket or code here.
//! An HTTP book authenticates a bearer; it never overrules a decision here.
#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;

use super::{args, effects, output, person_of, read, vault_place, words, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{self as ck, classes};
use core_decls::grant::{Holder, powers};
use core_grant::Reach;
use core_pack_api::{ActContext, Undo};
use core_people::PersonId;
use core_project::{ProjectId, ProjectStatus};
use core_rows::memory::{EntityId, read_entity};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const LIST: Name = Name::new("mcp.oauth.list");
pub const APPROVE: Name = Name::new("mcp.oauth.approve");
pub const DENY: Name = Name::new("mcp.oauth.deny");
pub const UPDATE: Name = Name::new("mcp.oauth.update");
pub const REVOKE: Name = Name::new("mcp.oauth.revoke");
pub const ROTATE: Name = Name::new("mcp.oauth.rotate");
pub const CODE: Name = Name::new("mcp.oauth.consent_code");
// The two issuer calls are not alternative public forms for any of the seven verbs.
const BRIDGE: Name = Name::new("mcp.issuer.change");
pub const STATUS: Name = Name::new("mcp.issuer.status");
const TABLE: Name = Name::new("mcp.oauth.ledger");
pub const REFUSED: Name = Name::new("mcp.consent_refused");
const WAIT_MS: u64 = 300_000;
const DAY_MS: u64 = 86_400_000;
const MAX_PENDING: usize = 128;

pub fn kind() -> KindDecl {
    KindDecl::new(TABLE, TABLE, Shape::Table).stays_on_one_machine(
        "the issuer serializes redemptions and revocations; never merge two token authorities",
    )
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Length {
    #[serde(rename = "7d")]
    Week,
    #[default]
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
    #[serde(rename = "until_revoked")]
    Unlimited,
}

impl Length {
    fn end(self, now: u64) -> Option<u64> {
        let days = match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
            Self::Unlimited => return None,
        };
        Some(now.saturating_add(days * DAY_MS))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Selection {
    person: Id,
    projects: Vec<Id>,
    #[serde(default)]
    length: Length,
}
#[derive(Serialize, Deserialize)]
struct Approve {
    request: String,
    person: Id,
    projects: Vec<Id>,
    #[serde(default)]
    length: Length,
}
#[derive(Serialize, Deserialize)]
struct Deny {
    request: String,
}
#[derive(Serialize, Deserialize)]
struct Edit {
    connection: String,
    projects: Vec<Id>,
    length: Length,
}
#[derive(Serialize, Deserialize)]
struct Link {
    connection: String,
}
#[derive(Serialize, Deserialize)]
pub struct Issued {
    pub code: String,
    pub ends_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Active,
    Expired,
    Revoked,
    SignedOut,
}

#[derive(Clone, Serialize, Deserialize)]
struct Connection {
    connection: String,
    client: String,
    client_id: String,
    redirect_host: Option<String>,
    person: Id,
    projects: Vec<Id>,
    length: Length,
    state: State,
    connected_at: u64,
    last_used_at: Option<u64>,
    refreshed_at: Option<u64>,
    expires_at: Option<u64>,
}

impl Connection {
    fn active(&self, now: u64) -> bool {
        self.state == State::Active && self.expires_at.is_none_or(|end| now < end)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Request {
    request: String,
    client: String,
    client_id: String,
    redirect_uri: String,
    resource: String,
    scope: String,
    person: Option<Id>,
    residents: Vec<Id>,
    projects: Vec<Id>,
    length: Option<Length>,
    asked_at: u64,
    ends_at: u64,
    ask: Option<Id>,
}
#[derive(Default, Serialize, Deserialize)]
struct Listing {
    endpoint: Option<String>,
    connections: Vec<Connection>,
    requests: Vec<Request>,
    locked: Vec<Id>,
    resident_projects: BTreeMap<String, Vec<Id>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Seat {
    subject: String,
    key: Id,
    place: Place,
}
#[derive(Serialize, Deserialize)]
struct Registration {
    endpoint: String,
    seats: Vec<Seat>,
}
#[derive(Serialize, Deserialize)]
struct Incoming {
    registration: Registration,
    // Digest of a fresh browser secret and the **entire** validated authorization tuple.
    ticket: String,
    client: String,
    client_id: String,
    redirect_uri: String,
    redirect_host: String,
    scope: String,
}
#[derive(Serialize, Deserialize)]
struct Browser {
    subject: String,
    projects: Vec<Id>,
    length: Length,
    // None only on the Owner door after the AS consumed a local CLI voucher.
    digest: Option<String>,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
enum Event {
    Exchange,
    Refresh,
    Use,
}
#[derive(Serialize, Deserialize)]
enum Change {
    Register(Registration),
    Begin(Incoming),
    Finish {
        ticket: String,
        deny: bool,
        consent: Option<Browser>,
    },
    Token {
        connection: String,
        seat: Seat,
        event: Event,
    },
    End(Link),
    Sweep,
}
#[derive(Serialize, Deserialize)]
pub struct Probe {
    pub ticket: Option<String>,
}
#[derive(Default, Serialize, Deserialize)]
struct Reply {
    ready: bool,
    connection: Option<String>,
    seat: Option<Seat>,
    length: Option<Length>,
    places: Vec<Place>,
    projects: Vec<Tile>,
    residents: Vec<Resident>,
}
#[derive(Serialize, Deserialize)]
struct Tile {
    id: Id,
    name: String,
    locked: bool,
}
#[derive(Serialize, Deserialize)]
struct Resident {
    subject: String,
    name: String,
    #[serde(default)]
    projects: Vec<Id>,
}
#[derive(Serialize, Deserialize)]
struct Session {
    row: Connection,
    seat: Seat,
    resource: String,
}
#[derive(Serialize, Deserialize)]
enum Decision {
    Waiting,
    Approved(String),
    Denied,
}
#[derive(Serialize, Deserialize)]
struct Pending {
    row: Request,
    host: String,
    ticket: String,
    decision: Decision,
}
#[derive(Serialize, Deserialize)]
struct Voucher {
    digest: String,
    ends_at: u64,
    selection: Selection,
}
#[derive(Default, Serialize, Deserialize)]
struct Ledger {
    endpoint: Option<String>,
    seats: Vec<Seat>,
    sessions: Vec<Session>,
    pending: Vec<Pending>,
    codes: Vec<Voucher>,
}

fn refused() -> Refusal {
    Refusal::new(REFUSED, "invalid, unavailable or expired OAuth selection")
}

fn owner(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<(), Refusal> {
    let person = person_of(cx)?;
    let f = facts.folded;
    if cx.actor != cx.for_whom
        || facts.called_by.is_some()
        || !core_grant::is_owner(person, &f.grant, &f.people)
    {
        return Err(Refusal::new(
            words::OWNERS_ONLY,
            "OAuth requires a direct Owner call",
        ));
    }
    Ok(())
}

fn load(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
) -> Result<(Ledger, Expected), Refusal> {
    owner(cx, facts)?;
    match view.get(&key()) {
        Some(row) => Ok((
            row.read::<Ledger>().ok_or_else(refused)?,
            Expected::Version(row.version()),
        )),
        None => Ok((Ledger::default(), Expected::Absent)),
    }
}
fn key() -> RowKey {
    RowKey::new(TABLE, b"issuer".to_vec())
}
fn save<T: Serialize>(book: Ledger, was: Expected, side: Batch, result: &T) -> CoreAnswer {
    CoreAnswer {
        output: output(result),
        batch: side
            .expect(key(), was)
            .put(Draft::of(key(), TABLE, vault_place(), &book)),
        acts: Vec::new(),
    }
}

fn resident(seat: &Seat, facts: &CoreFacts<'_>) -> Option<Id> {
    let f = facts.folded;
    let (_, person) = f
        .people
        .speaking_keys()
        .find(|(key, _)| key.id() == seat.key)?;
    (!core_grant::is_owner(person, &f.grant, &f.people)).then_some(person.0)
}

// No place can be inferred from a display label, a parent or the client's submitted ids.
// Empty scope is never "all". A project must have a current, visible, public entity and
// a live project revision; an explicit slice can only narrow the enrolled seat.
fn public_place(view: &dyn View, id: Id) -> Option<Place> {
    let p = ProjectId(id);
    if core_project::read::root_project(view) == Some(p) {
        return None;
    }
    let entity = RowKey::by_id(core_rows::memory::TABLE_ENTITY, id);
    if view
        .get(&core_memory::marks::mark_key_of(&entity))
        .is_some()
        || core_memory::marks::is_archived(view, &entity)
    {
        return None;
    }
    match core_memory::lineage::lineage_held(view, &entity) {
        core_memory::lineage::Held::Ground => {}
        core_memory::lineage::Held::Lineage(lineage) if lineage.sealed.is_none() => {}
        _ => return None,
    }
    let (row, body) = read_entity(view, &EntityId(id))?;
    let current = core_project::read_in_force(view, p)?;
    let place = current.place;
    if row.place != place
        || place.project != Axis::One(id)
        || row.readers.is_some()
        || body.kind != core_project::KIND_PROJECT
        || body.level != level::PUBLIC
        || ProjectStatus::from_fields(&body.fields) != ProjectStatus::Active
    {
        return None;
    }
    let slice = core_project::read::effective_slice(view, p)?;
    if slice
        .places
        .is_some_and(|places| !places.iter().any(|outer| place.is_inside(outer)))
        || slice.powers.is_some_and(|powers| powers.is_empty())
    {
        return None;
    }
    Some(place)
}

fn permitted(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    seat: &Seat,
    person: Id,
    id: Id,
) -> Option<Place> {
    let place = public_place(view, id)?;
    if !place.is_inside(&seat.place) || resident(seat, facts) != Some(person) {
        return None;
    }
    let p = ProjectId(id);
    let seated = core_project::roster(view, p)?.member(&person).is_some();
    if !seated {
        let table = core_setting::value_in_force(
            view,
            &facts.tables.keys,
            &core_grant::KEY_ROLE_TABLE,
            &core_setting::ReadAt::vault(),
        )
        .ok()?
        .value;
        let chain = core_project::parent_chain(view, p).ok()?;
        if !core_gate_read::judge::judge_with_max_hops_folded(
            facts.folded,
            &facts.tables.keys,
            &Holder::person(person),
            &powers::READ,
            &Reach::At(place),
            &table,
            &chain,
            facts.times.authority,
        )
        .is_yes()
        {
            return None;
        }
    }
    Some(place)
}

fn unique<T>(mut matches: impl Iterator<Item = T>) -> Option<T> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn permitted_places(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    seat: &Seat,
    person: Id,
    projects: &[Id],
) -> Option<Vec<Place>> {
    if resident(seat, facts) != Some(person)
        || projects.is_empty()
        || projects.iter().collect::<BTreeSet<_>>().len() != projects.len()
    {
        return None;
    }
    projects
        .iter()
        .map(|id| permitted(view, facts, seat, person, *id))
        .collect()
}

struct Eligibility<'a> {
    held: Vec<(ProjectId, bool)>,
    seats: Vec<(&'a Seat, Id, Vec<Id>)>,
}

impl Ledger {
    fn seat_by_subject(&self, subject: &str) -> Option<&Seat> {
        unique(self.seats.iter().filter(|s| s.subject == subject))
    }

    fn unique_seats(&self) -> impl Iterator<Item = &Seat> {
        self.seats
            .iter()
            .filter_map(|s| self.seat_by_subject(&s.subject))
    }

    fn usable_seats(&self, facts: &CoreFacts<'_>) -> impl Iterator<Item = (&Seat, Id)> {
        self.unique_seats()
            .filter_map(move |seat| Some((seat, resident(seat, facts)?)))
    }

    fn validate(
        &self,
        view: &dyn View,
        facts: &CoreFacts<'_>,
        person: Id,
        projects: &[Id],
        subject: Option<&str>,
    ) -> Result<(Seat, Vec<Place>), Refusal> {
        let resolve = |seat: &Seat| {
            let places = permitted_places(view, facts, seat, person, projects)?;
            Some((seat.clone(), places))
        };
        match subject {
            Some(subject) => self.seat_by_subject(subject).and_then(resolve),
            // A person alone must have exactly one binding covering the entire selection.
            None => unique(self.unique_seats().filter_map(resolve)),
        }
        .ok_or_else(refused)
    }

    fn session_places(
        &self,
        view: &dyn View,
        facts: &CoreFacts<'_>,
        s: &Session,
        projects: &[Id],
    ) -> Result<Vec<Place>, Refusal> {
        if self.seat_by_subject(&s.seat.subject) != Some(&s.seat) {
            return Err(refused());
        }
        permitted_places(view, facts, &s.seat, s.row.person, projects).ok_or_else(refused)
    }

    fn residents(&self, facts: &CoreFacts<'_>) -> Vec<Id> {
        let mut seen = BTreeSet::new();
        self.usable_seats(facts)
            .map(|(_, person)| person)
            .filter(|person| seen.insert(*person))
            .collect()
    }
    fn eligibility<'a>(&'a self, view: &dyn View, facts: &CoreFacts<'_>) -> Eligibility<'a> {
        let mut seats: Vec<(&Seat, Id, Vec<Id>)> = self
            .usable_seats(facts)
            .map(|(seat, person)| (seat, person, Vec::new()))
            .collect();
        let mut held = Vec::new();
        for p in core_project::read::held_projects(view) {
            let mut unlocked = false;
            for (seat, person, projects) in &mut seats {
                if permitted(view, facts, seat, *person, p.0).is_some() {
                    unlocked = true;
                    projects.push(p.0);
                }
            }
            held.push((p, !unlocked));
        }
        Eligibility { held, seats }
    }
    fn index(&self, connection: &str) -> Result<usize, Refusal> {
        self.sessions
            .iter()
            .position(|s| s.row.connection == connection)
            .ok_or_else(refused)
    }
    fn waiting(&self, request: &str, now: u64) -> Result<usize, Refusal> {
        self.pending
            .iter()
            .position(|p| {
                p.row.request == request
                    && p.row.ends_at > now
                    && matches!(p.decision, Decision::Waiting)
            })
            .ok_or_else(refused)
    }
    fn next(&self) -> Option<u64> {
        self.pending
            .iter()
            .map(|p| p.row.ends_at)
            .chain(self.codes.iter().map(|c| c.ends_at))
            .chain(
                self.sessions
                    .iter()
                    .filter(|s| s.row.state == State::Active)
                    .filter_map(|s| s.row.expires_at),
            )
            .min()
    }
}

fn here(cx: &ActContext, facts: &CoreFacts<'_>) -> ck::Here {
    ck::Here {
        machine: facts.machine,
        copy: facts.copy.storage,
        now: cx.at,
    }
}

fn post(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    person: Id,
    end: u64,
) -> Result<(Id, Batch), Refusal> {
    let f = facts.folded;
    let owners = f
        .people
        .everyone_in()
        .into_iter()
        .filter(|p| core_grant::is_owner(*p, &f.grant, &f.people))
        .collect();
    let ladder = ck::Ladder {
        rungs: vec![ck::Rung {
            kind: ck::RungKind::Owners,
            people: owners,
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    let person = PersonId(person);
    let asker = ck::Asker {
        person,
        kind: f.people.kind(&person).ok_or_else(refused)?,
        lineage: BTreeSet::new(),
        run: None,
        fork: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: Some(Moment(end)),
    };
    let plan = ck::AskPlan {
        to: ck::AskTo::Ladder,
        mode: ck::Mode::AlwaysAsk,
        silence: ck::Silence::Hold,
        proof: ck::ProofWanted {
            answer: Some([ck::ProofKind::HolderKey].into()),
            quorum: None,
            window_ms: None,
        },
        bypassed_by: Vec::new(),
    };
    // A notification for this unique waiting request, not a reusable grant or held verb.
    let act = ck::Act {
        held_act: cx.act,
        effect: cx.act,
        class: classes::REVERSIBLE_WORK,
        reaches: [effects::OAUTH].into(),
        undo: ck::Undo::OneWay,
        reach: Reach::Vault,
        place: vault_place(),
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let (ask, batch) = ck::open(view, &plan, &act, &asker, ladder, &here(cx, facts))?;
    Ok((ask.id.0, batch))
}
fn close(view: &dyn View, row: &Request, here: &ck::Here) -> Result<Batch, Refusal> {
    let id = ck::AskId(row.ask.ok_or_else(refused)?);
    if !ck::read_ask(view, id)?.0.state.is_waiting() {
        return Ok(Batch::new());
    }
    ck::withdraw_by_gate(view, id, ck::GateWithdrawReason::HeldActDropped, here)
}

impl Ledger {
    fn approve(
        &mut self,
        cx: &ActContext,
        view: &dyn View,
        facts: &CoreFacts<'_>,
        i: usize,
        choice: Selection,
        subject: Option<&str>,
    ) -> Result<(Link, Batch), Refusal> {
        let row = &self.pending[i].row;
        if !row.residents.contains(&choice.person)
            || self.endpoint.as_ref() != Some(&row.resource)
            || row.ends_at <= cx.at.0
            || !matches!(self.pending[i].decision, Decision::Waiting)
        {
            return Err(refused());
        }
        let (seat, _) = self.validate(view, facts, choice.person, &choice.projects, subject)?;
        let here_ctx = here(cx, facts);
        let batch = close(view, row, &here_ctx)?;
        let connection = cx.act.to_hex();
        let approved_client_id = row.client_id.clone();
        let resource = row.resource.clone();
        let client = row.client.clone();
        let host = self.pending[i].host.clone();
        // A sign-in always gets a fresh id. Reusing a signed-out id would resurrect old bearers.
        self.sessions.retain(|s| {
            !(s.row.state == State::SignedOut
                && s.row.person == choice.person
                && s.row.client_id == approved_client_id
                && s.resource == resource)
        });
        self.sessions.push(Session {
            seat,
            resource,
            row: Connection {
                connection: connection.clone(),
                client,
                client_id: approved_client_id.clone(),
                redirect_host: Some(host),
                person: choice.person,
                projects: choice.projects,
                length: choice.length,
                state: State::Active,
                connected_at: cx.at.0,
                last_used_at: None,
                refreshed_at: None,
                expires_at: choice.length.end(cx.at.0),
            },
        });
        self.pending[i].decision = Decision::Approved(connection.clone());
        let superseded = self.supersede_waiting(view, &here_ctx, |j, p| {
            j != i && p.row.client_id == approved_client_id
        })?;
        Ok((Link { connection }, batch.and(superseded)))
    }

    fn supersede_waiting(
        &mut self,
        view: &dyn View,
        here_ctx: &ck::Here,
        mut should_supersede: impl FnMut(usize, &Pending) -> bool,
    ) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        for (idx, p) in self.pending.iter_mut().enumerate() {
            if matches!(p.decision, Decision::Waiting) && should_supersede(idx, p) {
                batch = batch.and(close(view, &p.row, here_ctx)?);
                p.decision = Decision::Denied;
            }
        }
        Ok(batch)
    }

    fn token(
        &mut self,
        view: &dyn View,
        facts: &CoreFacts<'_>,
        now: u64,
        connection: String,
        seat: Seat,
        event: Event,
    ) -> Result<Reply, Refusal> {
        let i = self.index(&connection)?;
        let s = &self.sessions[i];
        if s.seat != seat {
            return Err(refused());
        }
        if !s.row.active(now) || self.endpoint.as_ref() != Some(&s.resource) {
            return Err(refused());
        }
        let places = self.session_places(view, facts, s, &s.row.projects)?;
        let row = &mut self.sessions[i].row;
        match event {
            Event::Use => row.last_used_at = Some(now),
            Event::Refresh | Event::Exchange => {
                if matches!(event, Event::Refresh) {
                    row.refreshed_at = Some(now);
                }
                row.expires_at = row.length.end(now);
            }
        }
        Ok(Reply {
            places,
            length: Some(row.length),
            ..Reply::default()
        })
    }
}

fn list(
    cx: &ActContext,
    view: &dyn View,
    _: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    if owner(cx, facts).is_err() {
        return Ok(CoreAnswer {
            output: output(&Listing::default()),
            ..CoreAnswer::default()
        });
    }
    let (book, _) = load(cx, view, facts)?;
    let Eligibility { held, seats } = book.eligibility(view, facts);
    let locked = held
        .into_iter()
        .filter_map(|(p, locked)| locked.then_some(p.0))
        .collect();
    let mut resident_sets: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for (_, person, projects) in seats {
        resident_sets.entry(person).or_default().extend(projects);
    }
    let requests = book
        .pending
        .into_iter()
        .filter(|p| matches!(p.decision, Decision::Waiting) && p.row.ends_at > cx.at.0)
        .map(|mut p| {
            p.row.residents.retain(|id| resident_sets.contains_key(id));
            p.row
        })
        .collect();
    let resident_projects = resident_sets
        .into_iter()
        .map(|(person, projects)| (person.to_hex(), projects.into_iter().collect()))
        .collect();
    let connections = book
        .sessions
        .into_iter()
        .map(|mut s| {
            if s.row.state == State::Active && !s.row.active(cx.at.0) {
                s.row.state = State::Expired;
            }
            s.row
        })
        .collect();
    Ok(CoreAnswer {
        output: output(&Listing {
            endpoint: book.endpoint,
            requests,
            connections,
            locked,
            resident_projects,
        }),
        ..CoreAnswer::default()
    })
}

fn approve(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (mut book, was) = load(cx, view, facts)?;
    let a: Approve = args(&APPROVE, input)?;
    let i = book.waiting(&a.request, cx.at.0)?;
    let (link, batch) = book.approve(
        cx,
        view,
        facts,
        i,
        Selection {
            person: a.person,
            projects: a.projects,
            length: a.length,
        },
        None,
    )?;
    Ok(save(book, was, batch, &link))
}
fn deny(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (mut book, was) = load(cx, view, facts)?;
    let a: Deny = args(&DENY, input)?;
    let i = book.waiting(&a.request, cx.at.0)?;
    let batch = close(view, &book.pending[i].row, &here(cx, facts))?;
    book.pending[i].decision = Decision::Denied;
    Ok(save(book, was, batch, &()))
}
fn update(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (mut book, was) = load(cx, view, facts)?;
    let a: Edit = args(&UPDATE, input)?;
    let i = book.index(&a.connection)?;
    let s = &book.sessions[i];
    if !s.row.active(cx.at.0) {
        return Err(refused());
    }
    book.session_places(view, facts, s, &a.projects)?;
    let row = &mut book.sessions[i].row;
    row.projects = a.projects;
    row.length = a.length;
    row.expires_at = a.length.end(cx.at.0);
    Ok(save(book, was, Batch::new(), &()))
}
fn end(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
    state: State,
) -> Result<CoreAnswer, Refusal> {
    let (mut book, was) = load(cx, view, facts)?;
    let link: Link = args(
        &if state == State::Revoked {
            REVOKE
        } else {
            ROTATE
        },
        input,
    )?;
    let i = book.index(&link.connection)?;
    let row = &mut book.sessions[i].row;
    if state == State::SignedOut && !row.active(cx.at.0) {
        return Err(refused());
    }
    row.state = state;
    Ok(save(book, was, Batch::new(), &()))
}
fn code(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (mut book, was) = load(cx, view, facts)?;
    // The door adds only a digest to the typed arguments. Even a kept call answer
    // contains just the digest. The response adapter swaps it once, after commit.
    let (selection, digest): (Selection, String) = args(&CODE, input)?;
    book.validate(view, facts, selection.person, &selection.projects, None)?;
    if digest.len() != 64 || book.codes.iter().any(|v| v.digest == digest) {
        return Err(refused());
    }
    let ends_at = cx.at.0.saturating_add(WAIT_MS);
    book.codes.push(Voucher {
        digest: digest.clone(),
        ends_at,
        selection,
    });
    Ok(save(
        book,
        was,
        Batch::new(),
        &Issued {
            code: digest,
            ends_at,
        },
    ))
}

fn status(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: Probe = args(&STATUS, input)?;
    if owner(cx, facts).is_err() {
        return Ok(CoreAnswer {
            output: output(&Reply::default()),
            ..CoreAnswer::default()
        });
    }
    let (book, _) = load(cx, view, facts)?;
    let ready = match a.ticket {
        Some(ticket) => {
            let p = book
                .pending
                .iter()
                .find(|p| p.ticket == ticket && p.row.ends_at > cx.at.0)
                .ok_or_else(refused)?;
            !matches!(p.decision, Decision::Waiting)
        }
        None => book.next().is_some_and(|at| at <= cx.at.0),
    };
    let reply = Reply {
        ready,
        ..Reply::default()
    };
    Ok(CoreAnswer {
        output: output(&reply),
        ..CoreAnswer::default()
    })
}

fn change(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (mut book, was) = load(cx, view, facts)?;
    let now = cx.at.0;
    let mut side = Batch::new();
    let mut reply = Reply::default();
    match args::<Change>(&BRIDGE, input)? {
        Change::Register(reg) => {
            book.endpoint = Some(reg.endpoint);
            book.seats = reg.seats;
        }
        Change::Begin(a) => {
            if book.pending.len() >= MAX_PENDING
                || book.pending.iter().any(|p| p.ticket == a.ticket)
            {
                return Err(refused());
            }
            book.endpoint = Some(a.registration.endpoint.clone());
            book.seats = a.registration.seats;
            let residents = book.residents(facts);
            let person = *residents.first().ok_or_else(refused)?;
            let end = now.saturating_add(WAIT_MS);
            let (ask, batch) = post(cx, view, facts, person, end)?;
            let here_ctx = here(cx, facts);
            let superseded = book.supersede_waiting(view, &here_ctx, |_, p| {
                p.row.client_id == a.client_id && p.row.redirect_uri == a.redirect_uri
            })?;
            side = batch.and(superseded);
            let Eligibility { held, seats } = book.eligibility(view, facts);
            reply.projects = held
                .into_iter()
                .map(|(p, locked)| Tile {
                    id: p.0,
                    locked,
                    name: core_project::read_project(view, p)
                        .and_then(|seen| seen.name)
                        .unwrap_or_default(),
                })
                .collect();
            for (seat, id, projects) in seats {
                let name = (facts.person_labels_of)(&PersonId(id))
                    .and_then(|p| p.0)
                    .unwrap_or_default();
                reply.residents.push(Resident {
                    subject: seat.subject.clone(),
                    name,
                    projects,
                });
            }
            book.pending.push(Pending {
                ticket: a.ticket,
                decision: Decision::Waiting,
                host: a.redirect_host,
                row: Request {
                    request: cx.act.to_hex(),
                    client: a.client,
                    client_id: a.client_id,
                    redirect_uri: a.redirect_uri,
                    resource: a.registration.endpoint,
                    scope: a.scope,
                    person: (residents.len() == 1).then_some(person),
                    residents,
                    projects: Vec::new(),
                    length: Some(Length::default()),
                    asked_at: now,
                    ends_at: end,
                    ask: Some(ask),
                },
            });
        }
        Change::Finish {
            ticket,
            deny,
            consent,
        } => {
            let i = book
                .pending
                .iter()
                .position(|p| p.ticket == ticket && p.row.ends_at > now)
                .ok_or_else(refused)?;
            if matches!(book.pending[i].decision, Decision::Waiting) {
                if deny {
                    side = close(view, &book.pending[i].row, &here(cx, facts))?;
                    book.pending[i].decision = Decision::Denied;
                } else {
                    let c = consent.ok_or_else(refused)?;
                    let choice = if let Some(digest) = c.digest {
                        let index = book
                            .codes
                            .iter()
                            .position(|v| v.digest == digest && v.ends_at > now)
                            .ok_or_else(refused)?;
                        book.codes.remove(index).selection
                    } else {
                        // A legacy CLI voucher authorizes its one preconfigured project,
                        // never every project of a world-wide seat, and only the default length.
                        let seat = book.seat_by_subject(&c.subject).ok_or_else(refused)?;
                        let Axis::One(project) = seat.place.project else {
                            return Err(refused());
                        };
                        Selection {
                            person: resident(seat, facts).ok_or_else(refused)?,
                            projects: vec![project],
                            length: Length::default(),
                        }
                    };
                    if choice.length != c.length
                        || choice.projects.len() != c.projects.len()
                        || !choice.projects.iter().all(|id| c.projects.contains(id))
                    {
                        return Err(refused());
                    }
                    side = book
                        .approve(cx, view, facts, i, choice, Some(&c.subject))?
                        .1;
                }
            }
            if let Decision::Approved(id) = book.pending.remove(i).decision {
                // Revocation or loss of the binding before delivery completes as access_denied.
                if let Ok(s) = book.index(&id).map(|i| &book.sessions[i])
                    && s.row.active(now)
                    && book.seat_by_subject(&s.seat.subject) == Some(&s.seat)
                {
                    reply.seat = Some(s.seat.clone());
                    reply.connection = Some(id);
                    reply.length = Some(s.row.length);
                }
            }
            reply.ready = true;
        }
        Change::Token {
            connection,
            seat,
            event,
        } => {
            reply = book.token(view, facts, now, connection, seat, event)?;
        }
        Change::End(link) => {
            if let Ok(i) = book.index(&link.connection)
                && book.sessions[i].row.state == State::Active
            {
                book.sessions[i].row.state = State::Revoked;
            }
        }
        Change::Sweep => {
            for p in &book.pending {
                if p.row.ends_at <= now && matches!(p.decision, Decision::Waiting) {
                    side = side.and(close(view, &p.row, &here(cx, facts))?);
                }
            }
            book.pending.retain(|p| p.row.ends_at > now);
            book.codes.retain(|v| v.ends_at > now);
            for s in &mut book.sessions {
                if s.row.state == State::Active && !s.row.active(now) {
                    s.row.state = State::Expired;
                }
            }
        }
    }
    Ok(save(book, was, side, &reply))
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let mutation = |name: Name, from, to| {
        write(
            name.clone(),
            from,
            to,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[effects::OAUTH, effects::ASKS],
            &[],
            name,
        )
    };
    vec![
        CoreVerb {
            decl: read(LIST, "checkin.nothing", "mcp.listing", LIST),
            run: list,
        },
        CoreVerb {
            decl: mutation(APPROVE, "mcp.approval", "mcp.link"),
            run: approve,
        },
        CoreVerb {
            decl: mutation(DENY, "mcp.denial", "checkin.nothing"),
            run: deny,
        },
        CoreVerb {
            decl: mutation(UPDATE, "mcp.edit", "checkin.nothing"),
            run: update,
        },
        CoreVerb {
            decl: mutation(REVOKE, "mcp.link", "checkin.nothing"),
            run: |cx, v, a, f| end(cx, v, a, f, State::Revoked),
        },
        CoreVerb {
            decl: mutation(ROTATE, "mcp.link", "checkin.nothing"),
            run: |cx, v, a, f| end(cx, v, a, f, State::SignedOut),
        },
        CoreVerb {
            decl: mutation(CODE, "mcp.selection", "mcp.issued"),
            run: code,
        },
        CoreVerb {
            decl: mutation(BRIDGE, "mcp.change", "mcp.reply"),
            run: change,
        },
        CoreVerb {
            decl: read(STATUS, "mcp.probe", "mcp.reply", STATUS),
            run: status,
        },
    ]
}
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<Listing>(Name::new("mcp.listing"));
    w.form::<Approve>(Name::new("mcp.approval"));
    w.form::<Deny>(Name::new("mcp.denial"));
    w.form::<Edit>(Name::new("mcp.edit"));
    w.form::<Link>(Name::new("mcp.link"));
    w.form::<Selection>(Name::new("mcp.selection"));
    w.form::<Issued>(Name::new("mcp.issued"));
    w.form::<Change>(Name::new("mcp.change"));
    w.form::<Probe>(Name::new("mcp.probe"));
    w.form::<Reply>(Name::new("mcp.reply"));
}
