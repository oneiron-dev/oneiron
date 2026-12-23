//! Owner-only Events discovery and consent, lead-scoped reads, and scheduled polling.
//! A listing is a snapshot, never a poll.

mod poll;

use super::discover::{self, DriftEvidence, ExchangeError, ExchangeReply};
use super::{
    Stop, ToolsBody, encode, hex, life, modern, put, qualification_is_valid, qualification_key,
    read, refuse, server_key, server_row, under,
};
use crate::bounds::ParseBounds;
use crate::forms::events::*;
use crate::forms::mcp::McpServerRow;
use crate::forms::{DataClass, QualificationRow, ServerRef, ServerRow, ServerState};
use crate::http_call::mcp::{Operation, Reply};
use crate::screening::{self, PhraseLists, ScreenPhrases};
use crate::tool_schema::ResolvedToolSchema;
use crate::{effects, form_names, keys, kinds, ports, slate_forms as slate, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value as SettingValue};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, Declaration, InnerCall, Undo, VerbDecl,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const EVENTS: &str = "io.modelcontextprotocol/events";
/// How often a bound event type is polled while nobody has set another period: five minutes.
const POLL_EVERY_MS: i64 = 300_000;

/// Extends the tools pack declaration with the Events cadence Setting, own poll job,
/// `talk.turn.post` grant request (never `talk.wake.read`), and companion row kinds under
/// `kinds::SERVER` erase lineage.
pub(crate) fn extend(d: &mut Declaration) {
    let companion_kinds = [CHECKPOINT, SEEN, OCCURRENCE, DIAGNOSTIC];
    if let Some(server_kind) = d.kinds.iter_mut().find(|k| k.name == kinds::SERVER) {
        server_kind.erased_with.extend(companion_kinds.clone());
    }
    for kind in companion_kinds {
        d.kinds
            .push(KindDecl::new(kind.clone(), kind, Shape::Table));
    }

    d.keys.push(
        KeyDecl::new(
            EVERY_MS,
            SettingValue::Int(POLL_EVERY_MS),
            SettingValue::Int(0),
            CompareRule::NotComparable,
        )
        .risky(),
    );

    d.jobs.push(
        JobDecl::new(DUE, When::PerArming)
            .at_its_subject()
            .under_power(DUE),
    );

    d.verbs.push(
        VerbDecl::write(
            DUE,
            form_names::NOTHING,
            form_names::NOTHING,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::SERVER_ROWS],
        )
        .calling(ports::EXIT, ports::EXIT_READ),
    );

    d.grant_asked.powers.insert(DUE);
    d.grant_asked.powers.insert(TALK_TURN_POST);

    for purpose in [FILTER_HASH, CURSOR_SCOPE, OCCURRENCE_ID, CONTENT_DIGEST] {
        d.words
            .purposes
            .push(Name::parse(purpose.as_str()).expect("event purpose is a name"));
    }
}

pub(super) fn select_power(
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    pick: &dyn core_pack_api::PowerSelect,
) -> Option<Result<core_pack_api::PowerRequirement, Refusal>> {
    use core_pack_api::PowerRequirement;
    if name == &LIST {
        if pick.called_by_a_body() {
            return Some(Err(refuse(
                words::OWNER_ONLY,
                "listing server events requires a direct call with event setup authority",
            )));
        }
        return Some(
            read::<ServerRef>(args, "the event server").map(|_| PowerRequirement::act_power()),
        );
    }
    if name == &BIND {
        if pick.called_by_a_body() {
            return Some(Err(refuse(
                words::OWNER_ONLY,
                "binding server events requires a direct call with event setup authority",
            )));
        }
        return Some(
            read::<BindArgs>(args, "the event binding").map(|_| PowerRequirement::act_power()),
        );
    }
    if name == &READ {
        if pick.called_by_a_body() {
            return Some(Err(refuse(
                words::OWNER_ONLY,
                "only a direct call with event read authority or a bound lead reads server events",
            )));
        }
        let ServerRef { server } = match read(args, "the event server") {
            Ok(s) => s,
            Err(r) => return Some(Err(r)),
        };
        let now = match current(cx, view, server) {
            Ok(n) => n,
            Err(r) => return Some(Err(r)),
        };
        let mut bound = Vec::new();
        for e in &now.fences.expects {
            if let Expected::Version(v) = e.is {
                bound.push((e.key.clone(), v));
            }
        }
        let is_lead = cx.actor == cx.for_whom
            && cx.actor.person_id().is_some_and(|lead| {
                now.types
                    .keys()
                    .any(|n| binding(&now, n).is_some_and(|(_, active)| active.lead == lead))
            });
        return Some(Ok(if is_lead {
            PowerRequirement::optional_act_power_bound(bound)
        } else {
            PowerRequirement::act_power_bound(bound)
        }));
    }
    None
}

pub(super) fn dispatch(
    body: &ToolsBody,
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Option<Result<Answer, Refusal>> {
    if name == &DUE {
        return Some(life::settled(poll::run_due(body, cx, view, args, core)));
    }
    if ![LIST, READ, BIND].contains(name) {
        return None;
    }
    Some(life::settled(call(body, name, cx, view, args, core)))
}

fn call(
    body: &ToolsBody,
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Stop> {
    if name == &READ {
        return read_events(cx, view, args, core);
    }
    if core.called_by_a_body() || !core.grant_basis().is_granted() {
        return Err(refuse(
            words::OWNER_ONLY,
            "listing or binding server events requires a direct call with event setup authority",
        )
        .into());
    }
    if name == &BIND {
        let asked: BindArgs = read(args, "the event binding")?;
        let now = current(cx, view, asked.server)?;
        return bind(body, cx, view, core, now, asked);
    }
    let ServerRef { server } = read(args, "the event server")?;
    let now = current(cx, view, server)?;
    list(body, cx, view, core, now)
}

fn read_events(
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Stop> {
    if core.called_by_a_body() {
        return Err(refuse(
            words::OWNER_ONLY,
            "only a direct call with event read authority or a bound lead reads server events",
        )
        .into());
    }
    let full_read = core.grant_basis().is_granted();
    if !full_read && (cx.actor != cx.for_whom || cx.actor.person_id().is_none()) {
        return Err(refuse(
            words::OWNER_ONLY,
            "only a holder of event read authority or a bound lead may read server events",
        )
        .into());
    }
    let ServerRef { server } = read(args, "the event server")?;
    let now = current(cx, view, server)?;
    let out = if full_read {
        poll::read_for_owner(view, &now)
    } else {
        let lead = cx.actor.person_id().expect("checked above");
        let bound: BTreeSet<String> = now
            .types
            .keys()
            .filter(|name| binding(&now, name).is_some_and(|(_, active)| active.lead == lead))
            .cloned()
            .collect();
        if bound.is_empty() {
            return Err(refuse(
                words::OWNER_ONLY,
                "caller is not bound as lead on any active event route for this server",
            )
            .into());
        }
        poll::read_for_lead(view, &now, lead, &bound)
    };
    Ok(Answer {
        output: encode(&out),
        ..Answer::default()
    })
}

pub(super) fn catalog_key(server: Id) -> RowKey {
    RowKey::new(CATALOG, under(server, b"/events"))
}

pub(super) fn type_key(server: Id, name: &str) -> RowKey {
    let id = Id::of(TYPE_NAME, &[name.as_bytes()]);
    RowKey::new(
        TYPE,
        under(server, format!("/event/{}", hex(&id)).as_bytes()),
    )
}

pub(super) fn unavailable() -> Refusal {
    refuse(
        words::NOT_ADMITTED,
        "events require an active, qualified server at this place",
    )
}

/// A scoped snapshot for binding and for the poller. Commit any use with these version
/// expectations, including the type rows: withdrawing a route invalidates an in-flight read.
pub(super) struct Current {
    pub(super) registration: McpServerRow,
    pub(super) server: ServerRow,
    pub(super) fences: Batch,
    pub(super) subject: Id,
    pub(super) catalog: Option<EventCatalog>,
    pub(super) types: BTreeMap<String, EventRow>,
}

pub(super) fn current(cx: &ActContext, view: &dyn View, server: Id) -> Result<Current, Refusal> {
    let (at, row) = server_row(cx, view, server)?;
    let registration = discover::verified_server(cx, view, server, &at, &row)?;
    if at.place != cx.place || registration.requalification_required || registration.login.is_none()
    {
        return Err(unavailable());
    }
    let receipt = view
        .get(&qualification_key(server))
        .filter(|r| r.kind == kinds::QUALIFICATION && r.place == cx.place)
        .ok_or_else(unavailable)?;
    let q = receipt
        .read_in_form::<QualificationRow>()
        .map_err(|_| unavailable())?;
    if row.state != ServerState::Active
        || row.slate.is_none()
        || row.qualified_for != Some(row.declaration_hash)
        || q.declaration_hash != row.declaration_hash
        || q.revision != row.revision
        || !qualification_is_valid(&q, &row.name)
    {
        return Err(unavailable());
    }
    let companion = discover::mcp_server_key(server);
    let version = view.get(&companion).ok_or_else(unavailable)?.version();
    let fences = Batch::new()
        .expect(server_key(server), Expected::Version(at.version()))
        .expect(
            qualification_key(server),
            Expected::Version(receipt.version()),
        )
        .expect(companion, Expected::Version(version));
    // A registration act also distinguishes generations separated by a legacy registration.
    let subject = Id::of(
        SUBJECT,
        &[
            server.as_bytes(),
            &registration.generation.to_be_bytes(),
            registration.registration_act.as_bytes(),
        ],
    );
    snapshot(view, registration, row, subject, fences)
}

fn snapshot(
    view: &dyn View,
    registration: McpServerRow,
    server: ServerRow,
    subject: Id,
    mut fences: Batch,
) -> Result<Current, Refusal> {
    let id = registration.server;
    let key = catalog_key(id);
    let mut catalog = None;
    let expected = match view.get(&key) {
        None => Expected::Absent,
        Some(r) => {
            if r.kind != CATALOG || r.place != registration.place {
                return Err(unavailable());
            }
            let stored = r
                .read_in_form::<EventCatalog>()
                .map_err(|_| unavailable())?;
            catalog = (stored.subject == subject).then_some(stored);
            Expected::Version(r.version())
        }
    };
    fences = fences.expect(key, expected);
    let mut types = BTreeMap::new();
    for (key, row) in view.scan(&TYPE, &under(id, b"/event/")) {
        if row.kind != TYPE || row.place != registration.place {
            return Err(unavailable());
        }
        let mut event = row.read_in_form::<EventRow>().map_err(|_| unavailable())?;
        let stored = RowKey::new(TYPE, key);
        if stored != type_key(id, &event.name) {
            return Err(unavailable());
        }
        fences = fences.expect(stored, Expected::Version(row.version()));
        if catalog.is_none() {
            event.permission = Permission::Unavailable;
            event.stale = true;
        }
        types.insert(event.name.clone(), event);
    }
    Ok(Current {
        registration,
        server,
        fences,
        subject,
        catalog,
        types,
    })
}

/// The checked route and the two screened schemas come from the same snapshot.
pub(super) fn binding<'a>(
    now: &'a Current,
    name: &str,
) -> Option<(&'a EventRow, &'a ActiveBinding)> {
    now.catalog.as_ref()?.proposal?;
    let event = now.types.get(name)?;
    match &event.permission {
        Permission::Bound(active) if !event.stale => Some((event, active)),
        _ => None,
    }
}

pub(super) fn status_entry(now: &Current, t: &EventRow) -> EventStatus {
    EventStatus {
        name: if t.name_flagged {
            String::new()
        } else {
            t.name.clone()
        },
        hash: t.hash,
        eligible: !matches!(t.permission, Permission::Unavailable),
        rules: t.rules.clone(),
        binding: binding(now, &t.name).map(|(_, active)| active.clone()),
        stale: t.stale,
    }
}

fn listing_error(why: &str) -> Refusal {
    refuse(words::LISTING_REFUSED, why)
}

enum FetchError {
    Drift(DriftEvidence),
    Refused(Refusal),
}

impl From<ExchangeError> for FetchError {
    fn from(error: ExchangeError) -> Self {
        Self::Refused(match error {
            ExchangeError::Transport(r) => r,
            ExchangeError::ServerAsked => refuse(words::SERVER_ASKED, "unexpected server request"),
            ExchangeError::RateRefused(_) => {
                refuse(words::RATE_REFUSED, "event listing rate limited")
            }
            _ => listing_error("invalid or incomplete event listing"),
        })
    }
}

/// No endpoint or paging authority is taken from discovery metadata.
fn fetch(
    cx: &ActContext,
    core: &dyn CoreCalls,
    reg: &McpServerRow,
    bounds: &ParseBounds,
    pages: u64,
) -> Result<Option<Vec<Value>>, FetchError> {
    let send = |op: Operation<'_>| match discover::exchange(
        cx,
        core,
        reg.server,
        reg.login,
        &reg.endpoint,
        bounds,
        &op,
    )? {
        ExchangeReply::Drift(evidence) => Err(FetchError::Drift(evidence)),
        ExchangeReply::Reply(reply) => Ok(reply),
    };
    let Reply::Discovery { capabilities, .. } = send(Operation::Discover { events: true })? else {
        return Err(FetchError::Refused(listing_error("no live discovery")));
    };
    if !capabilities["extensions"][EVENTS].is_object() {
        return Ok(None);
    }
    let mut seen = BTreeSet::new();
    let mut available = bounds.manifest_bytes;
    let mut cursor = None::<String>;
    let mut all = Vec::new();
    for _ in 0..pages {
        let Reply::Events {
            events,
            next_cursor,
        } = send(Operation::ListEvents {
            cursor: cursor.as_deref(),
        })?
        else {
            return Err(FetchError::Refused(listing_error("no event page")));
        };
        for event in events {
            available = available
                .checked_sub(event.to_string().len())
                .ok_or_else(|| {
                    FetchError::Refused(listing_error("event listing exceeds manifest_bytes"))
                })?;
            all.push(event);
        }
        let Some(next) = next_cursor else {
            return Ok(Some(all));
        };
        if !seen.insert(next.clone()) {
            return Err(FetchError::Refused(listing_error("repeated event cursor")));
        }
        cursor = Some(next);
    }
    Err(FetchError::Refused(listing_error(
        "event listing exceeds list_pages",
    )))
}

fn list(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    now: Current,
) -> Result<Answer, Stop> {
    let (bounds, pages) = modern::july_parse_bounds(body, cx);
    let reg = &now.registration;
    let raw = match fetch(cx, core, reg, &bounds, pages) {
        Ok(listed) => listed,
        Err(FetchError::Refused(r)) => return Err(r.into()),
        Err(FetchError::Drift(evidence)) => {
            let server_id = reg.server;
            let mut answer = discover::hold_drift(
                cx,
                view,
                core,
                server_id,
                cx.place,
                now.server,
                now.registration,
                evidence,
                &bounds,
            )?;
            for name in now.types.keys() {
                answer = answer.disarming(DUE, type_key(server_id, name));
            }
            return Ok(answer);
        }
    };
    let phrases = phrases(body, cx, core)?;
    let mut types = BTreeMap::new();
    let gap = raw
        .is_none()
        .then(|| "Events extension unavailable".to_owned());
    for item in raw.unwrap_or_default() {
        let mut event = screened(core, &phrases, &bounds, item)?;
        if let Some(old) = now.types.get(&event.name) {
            reconcile(&mut event, old);
        }
        if types.insert(event.name.clone(), event).is_some() {
            return Err(listing_error("duplicate event name").into());
        }
    }
    publish(core, now, types, gap)
}

pub(super) fn phrases(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
) -> Result<ScreenPhrases, Refusal> {
    let invalid = || listing_error("invalid screening patterns");
    let patterns = body.setting(cx, &keys::SCREEN_KNOWN_BAD_PATTERNS);
    let known_bad_patterns = patterns
        .as_list()
        .ok_or_else(invalid)?
        .iter()
        .map(|p| p.as_text().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(invalid)?;
    let lines = |text: &str| {
        text.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let lists = PhraseLists::in_force(core)?;
    let phrases = ScreenPhrases {
        hidden_instructions: lines(&lists.hidden_instructions),
        parameter_injection: lines(&lists.parameter_injection),
        known_bad_patterns,
    };
    phrases.check().map_err(|_| invalid())?;
    Ok(phrases)
}

pub(super) fn findings(
    core: &dyn CoreCalls,
    phrases: &ScreenPhrases,
    bounds: &ParseBounds,
    value: &Value,
) -> Result<Vec<String>, Refusal> {
    let secret = |text: &str| !matches!(core.first_secret_pattern(text.as_bytes()), Ok(None));
    let rules = screening::foreign_findings(value, phrases, bounds, &secret)
        .map_err(|_| listing_error("screen unavailable"))?;
    Ok(rules
        .iter()
        .flat_map(|s| s.split("; "))
        .map(str::to_owned)
        .collect())
}

// The wire's tool-header check expects an object input schema. A payload may have
// any root type, but neither schema can declare headers, even in unused branches.
fn has_header(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.contains_key("x-mcp-header") || fields.values().any(has_header)
        }
        Value::Array(items) => items.iter().any(has_header),
        _ => false,
    }
}

/// Resolve independently: failure in one field must not hide findings or erase the other.
fn resolve(schema: &mut Value, bounds: &ParseBounds, rules: &mut Vec<String>) {
    if has_header(schema) {
        rules.push(screening::HEADER_NO_TOOL_CARRIES.to_owned());
    }
    if schema.to_string().len() <= bounds.schema_bytes
        && let Ok(resolved) = ResolvedToolSchema::parse(schema, bounds)
        && resolved.canonical().to_string().len() <= bounds.schema_bytes
    {
        *schema = resolved.canonical().clone();
    } else {
        rules.push(screening::UNRESOLVED.to_owned());
    }
}

fn schema_text(
    core: &dyn CoreCalls,
    value: &Value,
    rules: &mut Vec<String>,
) -> Result<String, Refusal> {
    let text = value.to_string();
    if core.first_secret_pattern(text.as_bytes())?.is_some() {
        rules.push(screening::SECRET_SHAPE_RULE.to_owned());
        // This row cannot be used, but retain a commitment to the prohibited bytes.
        return Ok(hex(&Id::of(TYPE_HASH, &[text.as_bytes()])));
    }
    Ok(text)
}

fn screened(
    core: &dyn CoreCalls,
    phrases: &ScreenPhrases,
    bounds: &ParseBounds,
    mut item: Value,
) -> Result<EventRow, Refusal> {
    let mut name = item["name"]
        .as_str()
        .ok_or_else(|| listing_error("missing event name"))?
        .to_owned();
    let delivery: Vec<String> = serde_json::from_value(item["delivery"].clone())
        .map_err(|_| listing_error("invalid delivery modes"))?;
    // Screen the original, including unused definitions, keys and text of unresolved schemas.
    let mut rules = findings(core, phrases, bounds, &item)?;
    let name_rules = findings(core, phrases, bounds, &item["name"])?;
    let bad_name = !(1..=128).contains(&name.len()) || name.chars().any(char::is_control);
    if bad_name {
        rules.push("invalid event name".into());
    }
    resolve(&mut item["inputSchema"], bounds, &mut rules);
    resolve(&mut item["payloadSchema"], bounds, &mut rules);
    let hash = Id::of(TYPE_HASH, &[item.to_string().as_bytes()]);
    let input_schema = schema_text(core, &item["inputSchema"], &mut rules)?;
    let payload_schema = schema_text(core, &item["payloadSchema"], &mut rules)?;
    let permission = if rules.is_empty() && delivery.iter().any(|m| m == "poll") {
        Permission::Proposed
    } else {
        Permission::Unavailable
    };
    // Secret-shaped bytes must not be copied into a stored row. Keep only their digest.
    if name_rules.iter().any(|r| r == screening::SECRET_SHAPE_RULE) {
        name = hex(&Id::of(TYPE_NAME, &[name.as_bytes()]));
    }
    rules.sort();
    rules.dedup();
    Ok(EventRow {
        name,
        hash,
        delivery,
        input_schema,
        payload_schema,
        rules,
        name_flagged: bad_name || !name_rules.is_empty(),
        permission,
        stale: false,
    })
}

fn reconcile(next: &mut EventRow, old: &EventRow) {
    if next.hash != old.hash || matches!(next.permission, Permission::Unavailable) {
        next.stale = old.stale || !matches!(old.permission, Permission::Unavailable);
        return;
    }
    next.stale = old.stale;
    if let Permission::Bound(active) = &old.permission {
        next.permission = Permission::Bound(active.clone());
    }
}

fn description(subject: Id, types: &BTreeMap<String, EventRow>) -> slate::Description {
    let things = types
        .values()
        .filter(|t| !matches!(t.permission, Permission::Unavailable))
        .map(|t| slate::Thing {
            name: t.name.clone(),
            data_class: DataClass::Public,
            header_parameters: Vec::new(),
            read_only: true,
            destroys: false,
            spends: false,
            sends_outward: false,
            shape: t.hash,
            admitted_by_hand: false,
        })
        .collect();
    slate::Description {
        actor: subject,
        kind: slate::ActorKind::ToolServer,
        things,
        elicitation: false,
        powers: Vec::new(),
    }
}

fn wrong_slate() -> Refusal {
    refuse(
        words::SLATE_NOT_ACCEPTED,
        "the event slate does not authorize this type",
    )
}

fn slate_call<T: DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: Name,
    args: &impl Serialize,
    binds: Vec<RowKey>,
) -> Result<T, Stop> {
    let input = ActInput {
        args: encode(args),
        binds,
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(&verb, &input) {
        InnerCall::Done(bytes) => Ok(read(&bytes, "the event slate")?),
        InnerCall::Held(h) => Err(Stop::Held(h)),
        InnerCall::Refused(r) => Err(r.into()),
        InnerCall::DoneNotAtHand(_) => Err(wrong_slate().into()),
    }
}

// NAMES[grant-slate]: delta::description_hash covers the exact postcard description.
fn description_hash(description: &slate::Description) -> Id {
    Id::of(Purpose::new("slate.description"), &[&encode(description)])
}

fn propose(
    core: &dyn CoreCalls,
    now: &Current,
    description: slate::Description,
) -> Result<Option<Proposal>, Stop> {
    if description.things.is_empty() {
        return Ok(None);
    }
    let hash = description_hash(&description);
    let binds = now
        .fences
        .expects
        .iter()
        .filter(|e| e.is != Expected::Absent)
        .map(|e| e.key.clone())
        .collect();
    let draft: slate::SlateAnswer =
        slate_call(core, slate::DRAFT, &slate::DraftArgs { description }, binds)?;
    if draft.state != slate::SlateState::Drafted || draft.description_hash != hash {
        return Err(wrong_slate().into());
    }
    Ok(Some(Proposal {
        slate: draft.slate,
        description_hash: hash,
    }))
}

fn publish(
    core: &dyn CoreCalls,
    now: Current,
    types: BTreeMap<String, EventRow>,
    gap: Option<String>,
) -> Result<Answer, Stop> {
    let reg = &now.registration;
    let proposal = propose(core, &now, description(now.subject, &types))?;
    let catalog = EventCatalog {
        subject: now.subject,
        proposal,
        last_gap_or_hold: gap,
    };
    let mut batch = now
        .fences
        .put(put(catalog_key(reg.server), CATALOG, reg.place, &catalog)?);
    let mut disarm = Vec::new();
    for name in now.types.keys().filter(|n| !types.contains_key(*n)) {
        let key = type_key(reg.server, name);
        batch = batch.delete(key.clone());
        disarm.push(key);
    }
    for event in types.into_values() {
        let key = type_key(reg.server, &event.name);
        if proposal.is_none() || event.stale || !matches!(event.permission, Permission::Bound(_)) {
            disarm.push(key.clone());
        }
        batch = batch.put(put(key, TYPE, reg.place, &event)?);
    }
    let mut answer = Answer {
        batch,
        ..Answer::default()
    };
    for key in disarm {
        answer = answer.disarming(DUE, key);
    }
    Ok(answer)
}

/// Rebuild the same ordered description from local rows. A matching name alone (or a
/// different slate for an identical description) is not consent to this shape.
pub(super) fn authorize_type(
    core: &dyn CoreCalls,
    now: &Current,
    slate_id: Id,
    name: &str,
) -> Result<(), Stop> {
    let proposal = now
        .catalog
        .as_ref()
        .and_then(|c| c.proposal)
        .filter(|p| p.slate == slate_id)
        .ok_or_else(wrong_slate)?;
    let local = description(now.subject, &now.types);
    if description_hash(&local) != proposal.description_hash {
        return Err(wrong_slate().into());
    }
    let slate::ReadAnswer::Slates(slates) = slate_call(
        core,
        slate::READ,
        &slate::ReadArgs::Slate {
            slate: proposal.slate,
        },
        Vec::new(),
    )?
    else {
        return Err(wrong_slate().into());
    };
    let [seen] = slates.as_slice() else {
        return Err(wrong_slate().into());
    };
    if !accepted(seen, proposal, now.subject) {
        return Err(wrong_slate().into());
    }
    let subject = slate::Subject::Thing(name.to_owned());
    let mut rows = seen.rows.iter().filter(|r| r.subject == subject);
    let row = rows.next().ok_or_else(wrong_slate)?;
    if rows.next().is_some()
        || row.mode != Some(slate::Mode::AlwaysAllow)
        || row.shown != DataClass::Public
        || row.admitted_shape.is_some()
    {
        return Err(wrong_slate().into());
    }
    Ok(())
}

fn authorize(core: &dyn CoreCalls, now: &Current, asked: &BindArgs) -> Result<(), Stop> {
    authorize_type(core, now, asked.slate, &asked.name)
}

fn accepted(seen: &slate::SlateSeen, proposal: Proposal, subject: Id) -> bool {
    seen.slate == proposal.slate
        && seen.actor == subject
        && seen.kind == slate::ActorKind::ToolServer
        && seen.description_hash == proposal.description_hash
        && seen.powers.is_empty()
        && seen.state == slate::SlateState::Accepted
        && seen.words == slate::WordsState::Read
}

fn literal(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().all(|(key, v)| {
            !matches!(
                key.to_ascii_lowercase().as_str(),
                "_meta" | "x-mcp-header" | "callback" | "callbackurl" | "webhook"
            ) && !key.starts_with('$')
                && literal(v)
        }),
        Value::Array(items) => items.iter().all(literal),
        Value::String(s) => {
            !s.contains("://") && !s.contains("${") && !s.starts_with('$') && !s.contains("{{")
        }
        _ => true,
    }
}

pub(super) fn public_filter(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    event: &EventRow,
    text: &str,
) -> Result<String, Refusal> {
    let invalid = || {
        refuse(
            words::INPUT_UNREADABLE,
            "expected a public literal filter matching the event schema",
        )
    };
    let (bounds, _) = modern::july_parse_bounds(body, cx);
    if text.len() > bounds.manifest_bytes {
        return Err(invalid());
    }
    let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    if !value.is_object()
        || !literal(&value)
        || !findings(core, &phrases(body, cx, core)?, &bounds, &value)?.is_empty()
    {
        return Err(invalid());
    }
    let schema: Value = serde_json::from_str(&event.input_schema).map_err(|_| invalid())?;
    let validator = jsonschema::draft202012::new(&schema).map_err(|_| invalid())?;
    if !validator.is_valid(&value) {
        return Err(invalid());
    }
    Ok(poll::canonical_json(&value))
}

fn bind(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    mut now: Current,
    asked: BindArgs,
) -> Result<Answer, Stop> {
    let event = now.types.get(&asked.name).ok_or_else(wrong_slate)?;
    if asked.place != cx.place
        || event.hash != asked.hash
        || matches!(event.permission, Permission::Unavailable)
    {
        return Err(wrong_slate().into());
    }
    let mut new_filter: Option<String> = None;
    let permission = match &asked.route {
        Some(route) => {
            authorize(core, &now, &asked)?;
            let filter_json = public_filter(body, cx, core, event, &route.filter_json)?;
            new_filter = Some(filter_json.clone());
            Permission::Bound(ActiveBinding {
                slate: asked.slate,
                filter_json,
                room: route.room,
                lead: route.lead,
            })
        }
        None => {
            let (_, active) = binding(&now, &asked.name).ok_or_else(wrong_slate)?;
            if active.slate != asked.slate {
                return Err(wrong_slate().into());
            }
            Permission::Proposed
        }
    };
    let mut event = now.types.remove(&asked.name).ok_or_else(wrong_slate)?;
    event.permission = permission;
    event.stale = false;
    let key = type_key(asked.server, &asked.name);
    let mut batch = now.fences.put(put(key.clone(), TYPE, cx.place, &event)?);
    match new_filter {
        Some(filter_json) => {
            let (cp_key, cp_expected, mut cp) =
                poll::load_checkpoint(view, asked.server, cx.place, &asked.name)?;
            let scope = poll::cursor_scope(now.subject, &filter_json);
            if cp.cursor_scope != Some(scope) {
                cp.cursor_scope = Some(scope);
                cp.cursor = None;
            }
            cp.anchor_ms = cx.at.0;
            batch = batch
                .expect(cp_key.clone(), cp_expected)
                .put(put(cp_key, CHECKPOINT, cx.place, &cp)?);
            let answer = Answer {
                batch,
                ..Answer::default()
            };
            let armed = poll::period_ms(body, cx)
                .and_then(|every_ms| poll::next_due(cx.at.0, every_ms, cp.server_floor_until_ms));
            Ok(match armed {
                Some(due) => answer.arming(DUE, key, Moment(due)),
                None => answer.disarming(DUE, key),
            })
        }
        None => Ok(Answer {
            batch,
            ..Answer::default()
        }
        .disarming(DUE, key)),
    }
}
