//! MCP `2026-07-28` Requests profile wiring: declaration extension, `tools.mcp.status`, July
//! `tools.mcp.bounds`, July tool listing/header screening, July `tools.call.read`, and lifecycle
//! helpers for registration, refresh, cadence, and post-drift recovery.
//!
//! Ruling 0844 Changes 1 & 2:
//! - One request a call: discovery runs ONLY at registration and refresh, NEVER before `tools.call.read`.
//! - A read stays a read: NO Inside port/operation, NO `tools.mcp.read` writer, NO self-power entry.

#[path = "questions.rs"]
pub(crate) mod questions;

use super::call::{outcome_not_taken, verb_of, wrong_class};
use super::discover::{
    self, DiscoverOutcome, DriftEvidence, ExchangeError, ExchangeReply, JULY_PIN, KIND_MCP_SERVER,
    RECEIPT_HELD_FOR_DRIFT, WORD_DRIFT_HELD, WORD_PROTOCOL_DRIFT, WORD_REGISTRATION_REQUIRED,
    companion_row, companion_row_at, hold_drift, is_held, mcp_server_key, verified_server,
};
use super::life::{Stop, stale};
use super::listing::{Listed, Listing, MOST_LISTING_PAGES, endpoint_parts, listed_bytes};
use super::{
    ToolsBody, encode, owner_only, put, qualification, read as read_form, refuse, server_row,
};
use crate::bounds::ParseBounds;
use crate::forms::mcp::{McpDriftEvidence, McpServerRow, McpStatus};
use crate::forms::*;
use crate::http_call::mcp::{self, Operation, Reply};
use crate::{form_names, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value as SettingValue};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, CoreCalls, Declaration, VerbDecl};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Direct Owner read returning redacted live/held status for one server (no discovery addresses).
pub(crate) const VERB_MCP_STATUS: Name = Name::new("tools.mcp.status");

/// Owner-adjustable bounds for the MCP `2026-07-28` path (`list_pages`, `screen_text_bytes`).
pub(crate) const KEY_MCP_BOUNDS: Name = Name::new("tools.mcp.bounds");

/// Form name of `tools.mcp.status` output (`McpStatus`).
pub(crate) const FORM_MCP_STATUS: Name = Name::new("tools.form.mcp_status");

/// Owner-adjustable bounds specific to the July MCP path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct McpBounds {
    pub list_pages: u64,
    pub screen_text_bytes: usize,
}

impl Default for McpBounds {
    fn default() -> Self {
        Self {
            list_pages: MOST_LISTING_PAGES,
            screen_text_bytes: ParseBounds::default().screen_text_bytes,
        }
    }
}

/// Outcome of fetching all `tools/list` pages on the July path.
pub(crate) enum JulyListOutcome {
    Listed(Vec<Listed>),
    Drift(DriftEvidence),
}

/// Outcome of refreshing a verified July server.
pub(crate) enum RefreshJuly {
    Updated(Answer),
    DriftHeld(Answer),
}

/// Extends the pack's declaration with the July MCP companion kind, `tools.mcp.status` read verb,
/// `tools.mcp.bounds` setting, and distinct drift/registration words. Adds NO Inside line, NO
/// `tools.mcp.read` writer, and NO self-power entry.
pub(crate) fn extend(d: &mut Declaration) {
    if let Some(server_kind) = d.kinds.iter_mut().find(|k| k.name == kinds::SERVER) {
        server_kind.erased_with.push(KIND_MCP_SERVER);
    }
    d.kinds.push(KindDecl::new(
        KIND_MCP_SERVER,
        KIND_MCP_SERVER,
        Shape::Table,
    ));
    d.verbs.push(VerbDecl::read(
        VERB_MCP_STATUS,
        form_names::SERVER_REF,
        FORM_MCP_STATUS,
    ));

    let defaults = McpBounds::default();
    let map = SettingValue::Map(BTreeMap::from([
        (
            "list_pages".to_owned(),
            SettingValue::Int(defaults.list_pages as i64),
        ),
        (
            "screen_text_bytes".to_owned(),
            SettingValue::Int(defaults.screen_text_bytes as i64),
        ),
    ]));
    d.keys.push(KeyDecl::new(
        KEY_MCP_BOUNDS,
        map.clone(),
        map,
        CompareRule::NotComparable,
    ));

    d.words.receipt_words.push(RECEIPT_HELD_FOR_DRIFT);
    d.words.error_words.extend([
        WORD_PROTOCOL_DRIFT,
        WORD_DRIFT_HELD,
        WORD_REGISTRATION_REQUIRED,
    ]);
    questions::extend(d);
}

/// True when `row` is a `Requests` server pinned to `2026-07-28`.
pub(crate) fn is_july_requests(row: &ServerRow) -> bool {
    is_july_transport(&row.transport, &row.revision)
}

/// True when `(transport, revision)` selects the MCP `2026-07-28` Requests profile.
pub(crate) fn is_july_transport(transport: &Transport, revision: &str) -> bool {
    matches!(transport, Transport::Requests { .. }) && revision == JULY_PIN
}

/// True when a server is recovering from protocol drift and requires fresh `tools.attest`
/// regardless of `tools.call.unqualified`.
pub(crate) fn requalification_required(view: &dyn View, server: Id) -> bool {
    companion_row(view, server)
        .is_some_and(|comp| comp.hold.is_some() || comp.requalification_required)
}

/// True when an existing server row may be re-registered under the same name (disabled, removed,
/// or an unverified legacy-stored `2026-07-28` row lacking a valid companion binding).
pub(crate) fn can_reregister(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    row: &ServerRow,
) -> bool {
    matches!(row.state, ServerState::Removed | ServerState::Disabled)
        || is_unverified_july_row(cx, view, server, row)
}

/// True when `row` is a `2026-07-28` Requests row without a matching verified companion row.
pub(crate) fn is_unverified_july_row(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    row: &ServerRow,
) -> bool {
    if !is_july_requests(row) {
        return false;
    }
    let Some(at) = view.get(&super::server_key(server)) else {
        return true;
    };
    matches!(
        verified_server(cx, view, server, &at, row),
        Err(refusal) if refusal.word == WORD_REGISTRATION_REQUIRED
    )
}

/// Reads `tools.mcp.bounds` in force for `cx`, defaulting missing entries.
pub(crate) fn mcp_bounds(body: &ToolsBody, cx: &ActContext) -> McpBounds {
    let mut b = McpBounds::default();
    let set = body.setting(cx, &KEY_MCP_BOUNDS);
    let Some(map) = set.as_map() else { return b };
    if let Some(n) = map
        .get("list_pages")
        .and_then(SettingValue::as_int)
        .and_then(|n| u64::try_from(n).ok())
    {
        b.list_pages = n;
    }
    if let Some(n) = map
        .get("screen_text_bytes")
        .and_then(SettingValue::as_int)
        .and_then(|n| usize::try_from(n).ok())
    {
        b.screen_text_bytes = n;
    }
    b
}

/// Returns `ParseBounds` with `tools.mcp.bounds.screen_text_bytes` applied alongside `list_pages`.
pub(crate) fn july_parse_bounds(body: &ToolsBody, cx: &ActContext) -> (ParseBounds, u64) {
    let mut bounds = body.bounds(cx);
    let mcp = mcp_bounds(body, cx);
    bounds.screen_text_bytes = mcp.screen_text_bytes;
    (bounds, mcp.list_pages)
}

/// Dispatches modern MCP verbs owned by this module (`tools.mcp.status`).
pub(crate) fn dispatch(
    body: &ToolsBody,
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Option<Result<Answer, Refusal>> {
    if name == &VERB_MCP_STATUS {
        return Some(status(cx, view, core, args));
    }
    questions::dispatch(body, name, cx, view, args, core)
}

/// Direct Owner `tools.mcp.status` read: returns redacted status bytes for one server.
fn status(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &[u8],
) -> Result<Answer, Refusal> {
    owner_only(cx, core, "reads MCP server status")?;
    let asked: ServerRef = read_form(args, "the server asked for")?;
    let (_, row) = server_row(cx, view, asked.server)?;
    let comp = companion_row_at(cx, view, asked.server).map(|(_, comp)| comp);
    let (pin, generation, verified, held, drift) = match comp {
        Some(c) => {
            let held = c.hold.is_some();
            let drift = c.hold.map(|h| McpDriftEvidence {
                pinned_revision: h.pinned_revision,
                observed_revisions: h.observed_revisions,
                reason: h.reason,
                detected_at_ms: h.detected_at_ms,
            });
            (c.pin, c.generation, c.verified && !held, held, drift)
        }
        None => (row.revision, 0, false, false, None),
    };
    let report = McpStatus {
        server: asked.server,
        state: row.state,
        pin,
        generation,
        verified,
        held,
        drift,
    };
    Ok(Answer {
        output: encode(&report),
        ..Answer::default()
    })
}

/// Enforces direct Owner authority for July registrations, replacing unverified July rows, and
/// ANY re-registration (including old-pin recovery) over a server held for protocol drift.
pub(crate) fn guard_register(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    server: Id,
    transport: &Transport,
    revision: &str,
) -> Result<(), Refusal> {
    if requalification_required(view, server) {
        owner_only(cx, core, "re-registers a server held for protocol drift")?;
    }
    let replacing_unverified = view
        .get(&super::server_key(server))
        .and_then(|r| r.read_in_form::<ServerRow>().ok())
        .is_some_and(|r| is_unverified_july_row(cx, view, server, &r));
    if replacing_unverified {
        owner_only(cx, core, "re-registers an unverified 2026-07-28 MCP server")?;
    }
    if is_july_transport(transport, revision) {
        owner_only(cx, core, "registers a 2026-07-28 MCP server")?;
    }
    Ok(())
}

/// Enforces verified July companion binding (and drift-hold blocking) for non-registration verbs.
pub(crate) fn guard_live_server(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    at: &Row,
    row: &ServerRow,
) -> Result<(), Refusal> {
    if is_july_requests(row) {
        verified_server(cx, view, server, at, row)?;
        return Ok(());
    }
    if is_held(view, server) {
        return Err(refuse(
            WORD_DRIFT_HELD,
            "server is held for MCP protocol drift; re-register directly as Owner, admit a fresh slate, and attest",
        ));
    }
    Ok(())
}

/// Guards `tools.attest` against held, unverified, or disabled MCP companion rows.
pub(crate) fn guard_attest(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    at: &Row,
    row: &ServerRow,
) -> Result<(), Refusal> {
    guard_live_server(cx, view, server, at, row)?;
    if row.state == ServerState::Disabled && companion_row(view, server).is_some() {
        return Err(refuse(words::NOT_ADMITTED, "the server is switched off"));
    }
    Ok(())
}

/// Runs listing for `tools.register`, routing July Requests through live discovery first.
pub(crate) fn list_for_register(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    server: Id,
    args: &RegisterArgs,
) -> Result<(Listing, Option<bool>), Stop> {
    if let Transport::Requests { endpoint } = &args.transport
        && args.revision == JULY_PIN
    {
        let (listing, cap_tools) =
            discover_and_list_for_register(body, cx, core, server, args.login, endpoint)?;
        return Ok((listing, Some(cap_tools)));
    }
    let listing = body.list(
        cx,
        core,
        server,
        args.login,
        &args.transport,
        None,
        &args.revision,
        &args.document,
    )?;
    Ok((listing, None))
}

/// Runs `server/discover` BEFORE any `tools/list` page for July `tools.register`, refusing without
/// listing or installing on drift or error.
pub(crate) fn discover_and_list_for_register(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    server: Id,
    login: Option<Id>,
    endpoint: &str,
) -> Result<(Listing, bool), Stop> {
    let (bounds, max_pages) = july_parse_bounds(body, cx);
    endpoint_parts(endpoint)?;
    let capabilities_tools = match discover::discover(cx, core, server, login, endpoint, &bounds) {
        Ok(DiscoverOutcome::Confirmed { capabilities_tools }) => capabilities_tools,
        Ok(DiscoverOutcome::Drift(_)) => {
            return Err(refuse(
                WORD_PROTOCOL_DRIFT,
                "live discovery did not confirm pinned MCP revision 2026-07-28",
            )
            .into());
        }
        Err(err) => return Err(listing_error_to_refusal(err).into()),
    };
    let tools = match list_july_tools(cx, core, server, login, endpoint, &bounds, max_pages)? {
        JulyListOutcome::Listed(tools) => tools,
        JulyListOutcome::Drift(_) => {
            return Err(refuse(
                WORD_PROTOCOL_DRIFT,
                "tool listing rejected pinned MCP revision 2026-07-28",
            )
            .into());
        }
    };
    Ok((
        Listing {
            revision: JULY_PIN.to_owned(),
            tools,
            skipped: 0,
        },
        capabilities_tools,
    ))
}

/// Adds or updates the companion row in a registration batch: verified row for July, post-drift
/// recovery guard for old-pin re-registration after drift, or deletes stale non-held row.
pub(crate) fn apply_register_companion(
    mut batch: Batch,
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    place: Place,
    row: &ServerRow,
    capabilities_tools: Option<bool>,
) -> Result<Batch, Refusal> {
    let prev = companion_row(view, server);
    let prev_gen = prev.as_ref().map_or(0, |c| c.generation);
    let needs_requal = prev
        .as_ref()
        .is_some_and(|c| c.hold.is_some() || c.requalification_required);
    if let (Transport::Requests { endpoint }, Some(cap_tools)) =
        (&row.transport, capabilities_tools)
        && row.revision == JULY_PIN
    {
        let comp = McpServerRow {
            server,
            place,
            registration_act: cx.act,
            pin: JULY_PIN.to_owned(),
            transport: row.transport.clone(),
            endpoint: endpoint.clone(),
            login: row.login,
            generation: prev_gen.saturating_add(1),
            verified: true,
            capabilities_tools: cap_tools,
            verified_at_ms: cx.at.0,
            last_refresh_attempt_ms: Some(cx.at.0),
            hold: None,
            requalification_required: needs_requal,
        };
        batch = batch.put(put(mcp_server_key(server), KIND_MCP_SERVER, place, &comp)?);
    } else if needs_requal {
        let marker = McpServerRow {
            server,
            place,
            registration_act: cx.act,
            pin: row.revision.clone(),
            transport: row.transport.clone(),
            endpoint: String::new(),
            login: row.login,
            generation: prev_gen.saturating_add(1),
            verified: false,
            capabilities_tools: false,
            verified_at_ms: cx.at.0,
            last_refresh_attempt_ms: None,
            hold: None,
            requalification_required: true,
        };
        batch = batch.put(put(
            mcp_server_key(server),
            KIND_MCP_SERVER,
            place,
            &marker,
        )?);
    } else if prev.is_some() {
        batch = batch.delete(mcp_server_key(server));
    }
    Ok(batch)
}

/// Clears post-drift `requalification_required` when Owner attests the server (deleting a legacy
/// recovery marker once recovery completes).
pub(crate) fn apply_attest_companion(
    mut batch: Batch,
    view: &dyn View,
    server: Id,
    place: Place,
    row: &ServerRow,
) -> Result<Batch, Refusal> {
    let Some(mut comp) = companion_row(view, server) else {
        return Ok(batch);
    };
    if !comp.requalification_required {
        return Ok(batch);
    }
    if is_july_requests(row) {
        comp.requalification_required = false;
        batch = batch.put(put(mcp_server_key(server), KIND_MCP_SERVER, place, &comp)?);
    } else {
        batch = batch.delete(mcp_server_key(server));
    }
    Ok(batch)
}

/// Bumps companion generation on disable/remove while preserving any active drift hold or
/// post-drift requalification requirement.
pub(crate) fn apply_switch_off_companion(
    mut batch: Batch,
    view: &dyn View,
    server: Id,
    place: Place,
) -> Result<Batch, Refusal> {
    if let Some(mut comp) = companion_row(view, server) {
        comp.generation = comp.generation.saturating_add(1);
        comp.verified = false;
        batch = batch.put(put(mcp_server_key(server), KIND_MCP_SERVER, place, &comp)?);
    }
    Ok(batch)
}

/// Fetches all `tools/list` pages for a July server with strict envelope checks, repeated-cursor
/// guard, `list_pages` ceiling, and cumulative `manifest_bytes` guard.
pub(crate) fn list_july_tools(
    cx: &ActContext,
    core: &dyn CoreCalls,
    server: Id,
    login: Option<Id>,
    endpoint: &str,
    bounds: &ParseBounds,
    max_pages: u64,
) -> Result<JulyListOutcome, Stop> {
    let (mut tools, mut cursor, mut seen, mut bytes) =
        (Vec::new(), None::<String>, BTreeSet::new(), 0usize);
    for number in 1..=max_pages {
        let op = Operation::ListTools {
            cursor: cursor.as_deref(),
        };
        let reply = discover::exchange(cx, core, server, login, endpoint, bounds, &op)
            .map_err(|err| Stop::from(listing_error_to_refusal(err)))?;
        let (raw_tools, next) = match reply {
            ExchangeReply::Drift(evidence) => return Ok(JulyListOutcome::Drift(evidence)),
            ExchangeReply::Reply(Reply::Tools { tools, next_cursor }) => (tools, next_cursor),
            ExchangeReply::Reply(Reply::RpcError { code }) => {
                return Err(refuse(
                    words::LISTING_REFUSED,
                    format!("the server returned JSON-RPC error code {code} while listing tools"),
                )
                .into());
            }
            ExchangeReply::Reply(_) => {
                return Err(refuse(
                    words::LISTING_REFUSED,
                    "the server's listing reply did not match tools/list",
                )
                .into());
            }
        };
        let listed: Vec<Listed> = raw_tools
            .iter()
            .map(parse_july_tool)
            .collect::<Result<_, _>>()?;
        bytes = listed
            .iter()
            .map(listed_bytes)
            .fold(bytes, usize::saturating_add);
        if bytes > bounds.manifest_bytes {
            return Err(refuse(
                words::LISTING_REFUSED,
                format!(
                    "the listing is past manifest_bytes ({}) of the Setting {} at page {number}",
                    bounds.manifest_bytes,
                    keys::PARSE_BOUNDS
                ),
            )
            .into());
        }
        tools.extend(listed);
        match next {
            Some(token) if !seen.insert(token.clone()) => {
                return Err(refuse(
                    words::LISTING_REFUSED,
                    "the server's tools/list cursor repeats",
                )
                .into());
            }
            Some(token) => cursor = Some(token),
            None => return Ok(JulyListOutcome::Listed(tools)),
        }
    }
    Err(refuse(
        words::LISTING_REFUSED,
        format!("the server's tools/list goes on past {max_pages} pages"),
    )
    .into())
}

/// Extracts and validates July `x-mcp-header` declarations from a RESOLVED canonical tool schema
/// using [`mcp::screen_headers`] (same predicate enforced at call time).
pub(crate) fn july_headers(canonical: &Value) -> Result<Vec<String>, ()> {
    let mut names = Vec::new();
    if let Some(props) = canonical.get("properties").and_then(Value::as_object) {
        for prop in props.values() {
            if let Some(decl) = prop.get("x-mcp-header") {
                let raw = decl.as_str().ok_or(())?;
                names.push(raw.to_ascii_lowercase());
            }
        }
    }
    names.sort();
    names.dedup();
    mcp::screen_headers(canonical, &names).map_err(|_| ())?;
    Ok(names)
}

/// Refreshes a verified July server and returns the `Answer` directly for explicit `tools.refresh`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refresh_july_answer(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    server: Id,
    at: &Row,
    row: ServerRow,
    drafts: bool,
) -> Result<Answer, Stop> {
    match refresh_july(body, cx, view, core, server, at, row, drafts)? {
        RefreshJuly::Updated(answer) | RefreshJuly::DriftHeld(answer) => Ok(answer),
    }
}

/// Refreshes a verified July server: rediscovers first, lists all pages, screens/compares, and
/// commits a disabled drift hold in a successful local batch on positive contradictory revision
/// evidence.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refresh_july(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    server: Id,
    at: &Row,
    row: ServerRow,
    drafts: bool,
) -> Result<RefreshJuly, Stop> {
    let mut comp = verified_server(cx, view, server, at, &row)?;
    let Transport::Requests { endpoint } = &row.transport else {
        return Err(refuse(
            WORD_REGISTRATION_REQUIRED,
            "server is not a Requests server",
        )
        .into());
    };
    let (bounds, max_pages) = july_parse_bounds(body, cx);
    let capabilities_tools =
        match discover::discover(cx, core, server, row.login, endpoint, &bounds) {
            Ok(DiscoverOutcome::Confirmed { capabilities_tools }) => capabilities_tools,
            Ok(DiscoverOutcome::Drift(evidence)) => {
                return Ok(RefreshJuly::DriftHeld(hold_drift(
                    cx, view, core, server, at.place, row, comp, evidence, &bounds,
                )?));
            }
            Err(err) => return Err(listing_error_to_refusal(err).into()),
        };
    let tools = match list_july_tools(cx, core, server, row.login, endpoint, &bounds, max_pages)? {
        JulyListOutcome::Listed(tools) => tools,
        JulyListOutcome::Drift(evidence) => {
            return Ok(RefreshJuly::DriftHeld(hold_drift(
                cx, view, core, server, at.place, row, comp, evidence, &bounds,
            )?));
        }
    };
    let listing = Listing {
        revision: JULY_PIN.to_owned(),
        tools,
        skipped: 0,
    };
    comp.capabilities_tools = capabilities_tools;
    comp.last_refresh_attempt_ms = Some(cx.at.0);
    let extra = Batch::new().put(put(
        mcp_server_key(server),
        KIND_MCP_SERVER,
        at.place,
        &comp,
    )?);
    let answer = body.finish_refresh(
        cx, view, core, server, at.place, row, listing, drafts, true, extra,
    )?;
    Ok(RefreshJuly::Updated(answer))
}

/// Intercepts `tools.refresh.due` for July servers and any server held for protocol drift.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_refresh_due(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    about: &RowKey,
    server: Id,
    at: &Row,
    row: &ServerRow,
) -> Option<Result<Answer, Refusal>> {
    if is_july_requests(row) {
        return Some(refresh_due_july(
            body,
            cx,
            view,
            core,
            about.clone(),
            server,
            at,
            row.clone(),
        ));
    }
    if is_held(view, server) {
        return Some(Ok(
            Answer::default().disarming(verbs::REFRESH_DUE, about.clone())
        ));
    }
    None
}

/// Handles a `tools.refresh.due` job firing for a July server: enforces zero-cadence off,
/// slower Owner cadence via persisted `last_refresh_attempt_ms`, drift-hold transition without
/// re-arming, and persists the last attempt on ordinary refusals.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refresh_due_july(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    about: RowKey,
    server: Id,
    at: &Row,
    row: ServerRow,
) -> Result<Answer, Refusal> {
    let Ok(mut comp) = verified_server(cx, view, server, at, &row) else {
        return Ok(Answer::default().disarming(verbs::REFRESH_DUE, about));
    };
    let Some(every_ms) = refresh_every_ms(body, cx, &row) else {
        return Ok(Answer::default().disarming(verbs::REFRESH_DUE, about));
    };
    let last = comp.last_refresh_attempt_ms.unwrap_or(comp.verified_at_ms);
    let earliest = last.saturating_add(every_ms);
    if cx.at.0 < earliest {
        return Ok(Answer::default().arming(verbs::REFRESH_DUE, about, Moment(earliest)));
    }
    let next_due = Moment(cx.at.0.saturating_add(every_ms));
    match refresh_july(body, cx, view, core, server, at, row, false) {
        Ok(RefreshJuly::Updated(mut answer)) => {
            answer.output.clear();
            answer.arms.clear();
            Ok(answer.arming(verbs::REFRESH_DUE, about, next_due))
        }
        Ok(RefreshJuly::DriftHeld(mut answer)) => {
            answer.output.clear();
            Ok(answer)
        }
        Err(Stop::Held(held)) => Ok(Answer::waiting_on(held)),
        Err(Stop::Refused(_)) => {
            comp.last_refresh_attempt_ms = Some(cx.at.0);
            let batch = Batch::new().put(put(
                mcp_server_key(server),
                KIND_MCP_SERVER,
                at.place,
                &comp,
            )?);
            Ok(Answer {
                batch,
                ..Answer::default()
            }
            .arming(verbs::REFRESH_DUE, about, next_due))
        }
    }
}

/// Executes a July `tools.call.read` with point-of-use re-verification of every guard, one
/// stateless POST over `EXIT_READ` (no pre-call discovery, no Inside line, no batch), and strict
/// response decoding.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &CallArgs,
    at: &Row,
    server: &ServerRow,
    tool: &ToolRow,
    class: ToolClass,
) -> Result<Answer, Refusal> {
    // Verify companion binding and every existing call guard BEFORE any network POST.
    let _comp = verified_server(cx, view, args.server, at, server)?;
    verify_call_guards(body, cx, view, args, server, tool, class)?;
    let Transport::Requests { endpoint } = &server.transport else {
        return Err(refuse(
            words::NOT_ADMITTED,
            "server is not a Requests server",
        ));
    };
    let (schema, arguments) = parse_and_screen_read_input(tool, args)?;
    let (host, path) = endpoint_parts(endpoint)?;
    let described = called_as(tool.class, tool.stays_inside);
    if class == ToolClass::Destructive
        && !args.explicit
        && body.switch(cx, &keys::DESTRUCTIVE_PREVIEW)
    {
        let would_send = vec![format!("POST {host}{path}")];
        return Ok(Answer {
            output: encode(&CallAnswer {
                call: cx.act,
                state: CallState::Previewed,
                would_send,
            }),
            ..Answer::default()
        });
    }
    if described != ToolClass::Read {
        return Err(outcome_not_taken(described));
    }
    if ceiling_binds(tool.data_ceiling) {
        return Err(refuse(
            words::CEILING_NOT_ENFORCED,
            format!(
                "the tool is admitted with the data ceiling {:?}, and nothing can hold a call to it yet: it waits for a server as an outside party with a ceiling on what it is shown (the brief's G8); no request is made",
                tool.data_ceiling
            ),
        ));
    }
    // Re-check verified server and approved headers at point of use right before wire construction.
    let _comp = verified_server(cx, view, args.server, at, server)?;
    mcp::screen_headers(&schema, &tool.header_parameters).map_err(|_| {
        refuse(
            words::NOT_ADMITTED,
            "the tool declares a header that is not approved for this call",
        )
    })?;
    let (bounds, _) = july_parse_bounds(body, cx);
    let op = Operation::Read {
        name: &tool.name,
        arguments: &arguments,
        input_schema: &schema,
        approved: &tool.header_parameters,
    };
    let reply = discover::exchange(cx, core, args.server, server.login, endpoint, &bounds, &op)
        .map_err(read_error_to_refusal)?;
    finish_read_reply(reply)
}

fn verify_call_guards(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    args: &CallArgs,
    server: &ServerRow,
    tool: &ToolRow,
    class: ToolClass,
) -> Result<(), Refusal> {
    let not_admitted = |why: String| refuse(words::NOT_ADMITTED, why);
    if !matches!(server.state, ServerState::Stamped | ServerState::Active) {
        return Err(not_admitted(
            "the server has no accepted slate, or it is switched off".into(),
        ));
    }
    if tool.state != ToolState::Admitted {
        return Err(not_admitted(
            "the tool is not admitted by an accepted slate".into(),
        ));
    }
    if tool.hash != args.hash {
        return Err(stale(&tool.hash));
    }
    let qualified = qualification(view, args.server).is_some_and(|q| q.shapes.contains(&tool.hash));
    let must_qualify = requalification_required(view, args.server);
    if !qualified && (must_qualify || !body.switch(cx, &keys::CALL_UNQUALIFIED)) {
        return Err(not_admitted(format!(
            "neither the probes nor the Owner vouched for this tool as it stands ({}); the Setting {} lets a call through without",
            verbs::ATTEST,
            keys::CALL_UNQUALIFIED
        )));
    }
    if tool.price_micros.is_some() {
        return Err(not_admitted(
            concat!(
                "the tool states a price, and no payer's line can hold it before the request ",
                "yet (the pack's need TOOLS-N1)"
            )
            .into(),
        ));
    }
    if tool.accepted_mode != Some(crate::slate_forms::Mode::AlwaysAllow) {
        let mode = tool.accepted_mode.map_or_else(
            || "of its class (its row names none and keeps its ask)".to_owned(),
            |m| format!("{m:?}"),
        );
        return Err(refuse(
            words::MODE_NOT_HONOURED,
            format!(
                "the tool was accepted under the mode {mode}, which no call of one tool can be held to yet: it waits for a Check-in mode row that names one tool (the trial's CR-connectors-1); nothing is planned and nothing is sent"
            ),
        ));
    }
    let described = called_as(tool.class, tool.stays_inside);
    if described != class {
        return Err(wrong_class(described, None));
    }
    let _ = verb_of(class);
    Ok(())
}

fn parse_and_screen_read_input(tool: &ToolRow, args: &CallArgs) -> Result<(Value, Value), Refusal> {
    let unreadable = |why: &str| refuse(words::INPUT_UNREADABLE, why);
    let schema: Value = serde_json::from_str(&tool.input_schema)
        .map_err(|_| unreadable("the tool's schema does not read"))?;
    mcp::screen_headers(&schema, &tool.header_parameters).map_err(|_| {
        refuse(
            words::NOT_ADMITTED,
            "the tool declares a header that is not approved for this tool",
        )
    })?;
    let arguments: Value = serde_json::from_str(&args.arguments)
        .map_err(|_| unreadable("the call's arguments are not JSON"))?;
    if !arguments.is_object() {
        return Err(unreadable("the call's arguments are not a JSON object"));
    }
    Ok((schema, arguments))
}

fn finish_read_reply(reply: ExchangeReply) -> Result<Answer, Refusal> {
    match reply {
        ExchangeReply::Reply(Reply::Read {
            content,
            structured_content,
            is_error,
        }) => {
            let reply = CallReply {
                content: serde_json::to_string(&Value::Array(content)).expect("JSON value encodes"),
                structured_content: structured_content
                    .as_ref()
                    .map(|v| serde_json::to_string(v).expect("JSON value encodes")),
                is_error,
            };
            Ok(Answer {
                output: encode(&reply),
                ..Answer::default()
            })
        }
        ExchangeReply::Reply(Reply::InputRequired { .. }) => Err(refuse(
            words::SERVER_ASKED,
            "the server asked for additional input inside the read reply, which this build does not answer; nothing was released or stored",
        )),
        ExchangeReply::Drift(_) => Err(refuse(
            WORD_PROTOCOL_DRIFT,
            "the server rejected or contradicted the pinned MCP protocol revision 2026-07-28; nothing was stored",
        )),
        ExchangeReply::Reply(Reply::RpcError { code }) => Err(refuse(
            words::REPLY_UNREADABLE,
            format!("the server returned JSON-RPC error code {code}"),
        )),
        ExchangeReply::Reply(_) => Err(refuse(
            words::REPLY_UNREADABLE,
            "the server's reply is no tools/call answer",
        )),
    }
}

fn parse_july_tool(tool: &Value) -> Result<Listed, Refusal> {
    let refused = |why: &str| refuse(words::LISTING_REFUSED, why);
    let obj = tool
        .as_object()
        .ok_or_else(|| refused("a listed MCP tool is not a JSON object"))?;
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| refused("a listed MCP tool has no name"))?
        .to_owned();
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let annotations = match obj.get("annotations") {
        None => None,
        Some(Value::Object(map)) => Some(map),
        Some(_) => return Err(refused("a listed MCP tool has non-object annotations")),
    };
    let hint = |field: &str| -> Result<Option<bool>, Refusal> {
        match annotations.and_then(|map| map.get(field)) {
            None => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(refused(
                "a listed MCP tool has a non-boolean annotation hint",
            )),
        }
    };
    let read_only = hint("readOnlyHint")?;
    let destructive = hint("destructiveHint")?;
    let open_world = hint("openWorldHint")?;
    let class = if read_only == Some(true) {
        ToolClass::Read
    } else if destructive == Some(false) {
        ToolClass::Write
    } else {
        ToolClass::Destructive
    };
    let input_schema = obj.get("inputSchema").cloned().unwrap_or(Value::Null);
    let mut header_parameters: Vec<String> =
        crate::http_call::declared_header_arguments(&input_schema)
            .map(|pairs| pairs.into_iter().map(|(_, alias)| alias).collect())
            .unwrap_or_default();
    header_parameters.sort();
    header_parameters.dedup();
    Ok(Listed {
        name,
        description,
        input_schema,
        output_schema: obj.get("outputSchema").cloned(),
        header_parameters,
        class,
        data_ceiling: DataClass::Public,
        price_micros: None,
        http: None,
        stays_inside: open_world == Some(false),
    })
}

fn refresh_every_ms(body: &ToolsBody, cx: &ActContext, row: &ServerRow) -> Option<u64> {
    if matches!(row.state, ServerState::Removed | ServerState::Disabled) {
        return None;
    }
    let every = body
        .setting(cx, &keys::REFRESH_EVERY_S)
        .as_int()
        .and_then(|s| u64::try_from(s).ok())
        .filter(|s| *s > 0)?;
    Some(every.saturating_mul(1000))
}

fn listing_error_to_refusal(err: ExchangeError) -> Refusal {
    match err {
        ExchangeError::Transport(refusal) => refusal,
        ExchangeError::RateRefused(wait) => refuse(
            words::RATE_REFUSED,
            format!(
                "the server refused for its rate; it names a wait of {} s",
                wait.unwrap_or(0)
            ),
        ),
        ExchangeError::ServerAsked => refuse(
            words::SERVER_ASKED,
            "the server asked something of its own inside its reply, which this build does not answer; nothing was sent for it",
        ),
        ExchangeError::HttpStatus(status) => refuse(
            words::LISTING_REFUSED,
            format!("the server answered the MCP request with HTTP status {status}"),
        ),
        ExchangeError::RpcError(code) => refuse(
            words::LISTING_REFUSED,
            format!("the server returned JSON-RPC error code {code}"),
        ),
        ExchangeError::InputInvalid(why) => refuse(words::INPUT_UNREADABLE, why),
        ExchangeError::Unreadable => refuse(
            words::LISTING_REFUSED,
            "the server's MCP reply is malformed or incomplete",
        ),
    }
}

fn read_error_to_refusal(err: ExchangeError) -> Refusal {
    match err {
        ExchangeError::Transport(refusal) => refusal,
        ExchangeError::RateRefused(wait) => refuse(
            words::RATE_REFUSED,
            format!(
                "the server refused for its rate; it names a wait of {} s",
                wait.unwrap_or(0)
            ),
        ),
        ExchangeError::ServerAsked => refuse(
            words::SERVER_ASKED,
            "the server asked something of its own inside its reply, which this build does not answer; nothing was sent for it",
        ),
        ExchangeError::HttpStatus(status) => refuse(
            words::REPLY_UNREADABLE,
            format!("the server answered the read request with HTTP status {status}"),
        ),
        ExchangeError::RpcError(code) => refuse(
            words::REPLY_UNREADABLE,
            format!("the server returned JSON-RPC error code {code}"),
        ),
        ExchangeError::InputInvalid(_) => refuse(
            words::INPUT_UNREADABLE,
            "the call's arguments or headers cannot be encoded for MCP 2026-07-28",
        ),
        ExchangeError::Unreadable => refuse(
            words::REPLY_UNREADABLE,
            "the server's MCP reply is malformed or incomplete",
        ),
    }
}
