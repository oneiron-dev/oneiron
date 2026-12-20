//! Owner-only Events discovery and consent. A listing is a snapshot, never a poll.

use super::discover::{self, DriftEvidence, ExchangeError, ExchangeReply};
use super::{
    Stop, ToolsBody, encode, hex, life, modern, owner_only, put, qualification_key, read, refuse,
    server_key, server_row, under,
};
use crate::bounds::ParseBounds;
use crate::declaration::{HIDDEN_INSTRUCTIONS, PARAMETER_INJECTION};
use crate::forms::events::*;
use crate::forms::mcp::McpServerRow;
use crate::forms::{DataClass, QualificationRow, ServerRef, ServerRow, ServerState};
use crate::http_call::mcp::{Operation, Reply};
use crate::screening::{self, ScreenPhrases};
use crate::tool_schema::ResolvedToolSchema;
use crate::{keys, kinds, slate_forms as slate, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const EVENTS: &str = "io.modelcontextprotocol/events";

pub(super) fn dispatch(
    body: &ToolsBody,
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Option<Result<Answer, Refusal>> {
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
    owner_only(cx, core, "lists, reads or binds server events")?;
    if name == &BIND {
        let asked: BindArgs = read(args, "the event binding")?;
        let now = current(cx, view, asked.server)?;
        return bind(body, cx, core, now, asked);
    }
    let ServerRef { server } = read(args, "the event server")?;
    let now = current(cx, view, server)?;
    if name == &LIST {
        return list(body, cx, view, core, now);
    }
    Ok(Answer {
        output: encode(&status(&now)),
        ..Answer::default()
    })
}

fn catalog_key(server: Id) -> RowKey {
    RowKey::new(CATALOG, under(server, b"/events"))
}

fn type_key(server: Id, name: &str) -> RowKey {
    let id = Id::of(TYPE_NAME, &[name.as_bytes()]);
    RowKey::new(
        TYPE,
        under(server, format!("/event/{}", hex(&id)).as_bytes()),
    )
}

fn unavailable() -> Refusal {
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
    subject: Id,
    catalog: Option<EventCatalog>,
    types: BTreeMap<String, EventRow>,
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

fn status(now: &Current) -> EventsRead {
    let catalog = now.catalog.as_ref();
    let types = now
        .types
        .values()
        .map(|t| EventStatus {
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
        })
        .collect();
    EventsRead {
        server: now.registration.server,
        waiting_slate: catalog.and_then(|c| c.proposal).map(|p| p.slate),
        types,
        last_gap_or_hold: catalog.and_then(|c| c.last_gap_or_hold.clone()),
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
            return Ok(discover::hold_drift(
                cx,
                view,
                reg.server,
                cx.place,
                now.server,
                now.registration,
                evidence,
                &bounds,
            )?);
        }
    };
    let phrases = phrases(body, cx)?;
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

fn phrases(body: &ToolsBody, cx: &ActContext) -> Result<ScreenPhrases, Refusal> {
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
    let phrases = ScreenPhrases {
        hidden_instructions: lines(HIDDEN_INSTRUCTIONS),
        parameter_injection: lines(PARAMETER_INJECTION),
        known_bad_patterns,
    };
    phrases.check().map_err(|_| invalid())?;
    Ok(phrases)
}

fn findings(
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
    for name in now.types.keys().filter(|n| !types.contains_key(*n)) {
        batch = batch.delete(type_key(reg.server, name));
    }
    for event in types.into_values() {
        batch = batch.put(put(
            type_key(reg.server, &event.name),
            TYPE,
            reg.place,
            &event,
        )?);
    }
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

/// Rebuild the same ordered description from local rows. A matching name alone (or a
/// different slate for an identical description) is not consent to this shape.
fn authorize(core: &dyn CoreCalls, now: &Current, asked: &BindArgs) -> Result<(), Stop> {
    let proposal = now
        .catalog
        .as_ref()
        .and_then(|c| c.proposal)
        .filter(|p| p.slate == asked.slate)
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
    )?;
    let [seen] = slates.as_slice() else {
        return Err(wrong_slate().into());
    };
    if !accepted(seen, proposal, now.subject) {
        return Err(wrong_slate().into());
    }
    let subject = slate::Subject::Thing(asked.name.clone());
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

fn public_filter(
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
        || !findings(core, &phrases(body, cx)?, &bounds, &value)?.is_empty()
    {
        return Err(invalid());
    }
    let schema: Value = serde_json::from_str(&event.input_schema).map_err(|_| invalid())?;
    let validator = jsonschema::draft202012::new(&schema).map_err(|_| invalid())?;
    if !validator.is_valid(&value) {
        return Err(invalid());
    }
    Ok(value.to_string())
}

fn bind(
    body: &ToolsBody,
    cx: &ActContext,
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
    let permission = match &asked.route {
        Some(route) => {
            authorize(core, &now, &asked)?;
            Permission::Bound(ActiveBinding {
                slate: asked.slate,
                filter_json: public_filter(body, cx, core, event, &route.filter_json)?,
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
    let batch = now.fences.put(put(key, TYPE, cx.place, &event)?);
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}
