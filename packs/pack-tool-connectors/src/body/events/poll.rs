//! Scheduled MCP Events polling, whole-page validation, foreign-field screening,
//! completion-relative timing floors, Owner pause enforcement, and room-turn posting.

use super::super::discover::{self, DriftEvidence, JULY_PIN};
use super::super::listing::{endpoint_parts, endpoint_query, with_login};
use super::super::{Stop, ToolsBody, encode, hex, modern, put, read, refuse, under};
use super::{
    Current, authorize_type, binding, current, findings, phrases, public_filter, type_key,
};
use crate::bounds::ParseBounds;
use crate::forms::events::*;
use crate::forms::mcp::DriftReason;
use crate::http_call::mcp::{self, Operation, Reply};
use crate::qualification_receipt::validate_protocol_revision;
use crate::screening::ScreenPhrases;
use crate::{PACK, VERSION, ports, reply_wire, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{SetBy, Value as SettingValue};
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{EntityBody, Filter, Newest, Seen, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Expected, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, FarAnswer, InnerCall, PlaceFrom, PortCall,
    RequestFrame, Version,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const CLIENT_NAME: &str = "pack-tool-connectors";
const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const MAX_OBSERVED_REVISIONS: usize = 16;
const MAX_OBSERVED_REV_BYTES: usize = 64;
const NOTE_KINDS: [Name; 2] = [Name::new("notes.note"), Name::new("notes.private_note")];
const LIST_VERBS: Name = Name::new("pack.list_verbs");
const TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

/// Canonical sorted-key JSON encoding, independent of `serde_json` map ordering features.
pub(super) fn canonical_json(value: &Value) -> String {
    canonical_value(value).to_string()
}

fn canonical_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            let mut out = serde_json::Map::with_capacity(entries.len());
            for (k, v) in entries {
                out.insert(k.clone(), canonical_value(v));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_value).collect()),
        other => other.clone(),
    }
}

pub(super) fn checkpoint_key(server: Id, name: &str) -> RowKey {
    let id = Id::of(TYPE_NAME, &[name.as_bytes()]);
    RowKey::new(
        CHECKPOINT,
        under(server, format!("/event_cp/{}", hex(&id)).as_bytes()),
    )
}

pub(super) fn seen_key(server: Id, occ_id: Id) -> RowKey {
    RowKey::new(
        SEEN,
        under(server, format!("/event_seen/{}", hex(&occ_id)).as_bytes()),
    )
}

pub(super) fn occ_key(server: Id, occ_id: Id) -> RowKey {
    RowKey::new(
        OCCURRENCE,
        under(server, format!("/event_occ/{}", hex(&occ_id)).as_bytes()),
    )
}

pub(super) fn diagnostic_key(server: Id, name: &str) -> RowKey {
    let id = Id::of(TYPE_NAME, &[name.as_bytes()]);
    RowKey::new(
        DIAGNOSTIC,
        under(server, format!("/event_diag/{}", hex(&id)).as_bytes()),
    )
}

pub(super) fn cursor_scope(subject: Id, filter_json: &str) -> Id {
    let filter_hash = Id::of(FILTER_HASH, &[filter_json.as_bytes()]);
    Id::of(CURSOR_SCOPE, &[subject.as_bytes(), filter_hash.as_bytes()])
}

fn scoped_occurrence_id(server: Id, event_name: &str, event_id: &str) -> Id {
    Id::of(
        OCCURRENCE_ID,
        &[
            server.to_stored().as_slice(),
            event_name.as_bytes(),
            event_id.as_bytes(),
        ],
    )
}

fn content_digest(event_name: &str, timestamp: &str, canonical_data: &str) -> Id {
    Id::of(
        CONTENT_DIGEST,
        &[
            event_name.as_bytes(),
            timestamp.as_bytes(),
            canonical_data.as_bytes(),
        ],
    )
}

/// Verified Owner-set positive cadence from `tools.events.every_ms` (`packs/pack-talk/src/body/carrier.rs:887-899`).
pub(super) fn verified_every_ms(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
) -> Option<u64> {
    let effective = body.setting(cx, &EVERY_MS);
    let SettingValue::Int(ms) = effective else {
        return None;
    };
    let ms = u64::try_from(ms).ok().filter(|n| *n > 0)?;
    let owners = core.owners().ok()?;
    let origin = core.setting_origin(&EVERY_MS).ok()?;
    if origin.value != effective || origin.mark != SetBy::Risky || origin.acts.len() != 1 {
        return None;
    }
    let signer = origin.acts[0].who.person_id()?;
    owners.contains(&signer).then_some(ms)
}

/// Computes the next poll due moment in milliseconds using `event_page::due_ms`, preserving any
/// retained absolute server floor without shortening it, and returning `None` on off or overflow.
pub(super) fn next_due(
    anchor_ms: u64,
    every_ms: u64,
    server_floor_until_ms: Option<u64>,
) -> Option<u64> {
    let rel_floor = server_floor_until_ms.map(|until| until.saturating_sub(anchor_ms));
    crate::event_page::due_ms(anchor_ms, every_ms, rel_floor)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Completion {
    At(u64),
    MissingTiming,
    Overflow,
}

/// Computes completion moment from `cx.at` + upper edge of `act_spent_micros()` (rounded down to
/// whole ms by Gate -> add 1 ms upper edge with checked arithmetic).
fn completion_ms(at_ms: u64, spent_micros: Result<u64, Refusal>) -> Completion {
    let Ok(spent) = spent_micros else {
        return Completion::MissingTiming;
    };
    let Some(upper_ms) = (spent / 1_000).checked_add(1) else {
        return Completion::Overflow;
    };
    match at_ms.checked_add(upper_ms) {
        Some(done) => Completion::At(done),
        None => Completion::Overflow,
    }
}

pub(super) fn load_checkpoint(
    view: &dyn View,
    server: Id,
    place: Place,
    name: &str,
) -> Result<(RowKey, Expected, CheckpointRow), Refusal> {
    let key = checkpoint_key(server, name);
    match view.get(&key) {
        None => Ok((
            key,
            Expected::Absent,
            CheckpointRow {
                name: name.to_owned(),
                cursor_scope: None,
                cursor: None,
                anchor_ms: 0,
                server_floor_until_ms: None,
                last_turn_head: None,
                next_seq: 0,
            },
        )),
        Some(row) => {
            if row.kind != CHECKPOINT || row.place != place {
                return Err(refuse(
                    words::INPUT_UNREADABLE,
                    "event checkpoint row has invalid kind or place",
                ));
            }
            let cp = row.read_in_form::<CheckpointRow>().map_err(|_| {
                refuse(
                    words::INPUT_UNREADABLE,
                    "event checkpoint row is unreadable",
                )
            })?;
            if cp.name != name {
                return Err(refuse(
                    words::INPUT_UNREADABLE,
                    "event checkpoint row does not match event name",
                ));
            }
            Ok((key, Expected::Version(row.version()), cp))
        }
    }
}

fn load_diagnostic_expect(
    view: &dyn View,
    server: Id,
    place: Place,
    name: &str,
) -> Result<(RowKey, Expected), Refusal> {
    let key = diagnostic_key(server, name);
    match view.get(&key) {
        None => Ok((key, Expected::Absent)),
        Some(row) => {
            if row.kind != DIAGNOSTIC || row.place != place {
                return Err(refuse(
                    words::INPUT_UNREADABLE,
                    "event diagnostic row has invalid kind or place",
                ));
            }
            Ok((key, Expected::Version(row.version())))
        }
    }
}

pub(super) fn read_for_owner(view: &dyn View, now: &Current) -> EventsRead {
    let catalog = now.catalog.as_ref();
    let types = now
        .types
        .values()
        .map(|t| super::status_entry(now, t))
        .collect();
    let occurrences = scan_occurrences(view, now.registration.server, now.registration.place, None);
    let last_gap_or_hold =
        latest_diagnostic(view, now.registration.server, now.registration.place, None)
            .or_else(|| catalog.and_then(|c| c.last_gap_or_hold.clone()));
    EventsRead {
        server: now.registration.server,
        waiting_slate: catalog.and_then(|c| c.proposal).map(|p| p.slate),
        types,
        last_gap_or_hold,
        occurrences,
    }
}

pub(super) fn read_for_lead(
    view: &dyn View,
    now: &Current,
    lead: Id,
    bound: &BTreeSet<String>,
) -> EventsRead {
    let catalog = now.catalog.as_ref();
    let types = now
        .types
        .values()
        .filter(|t| bound.contains(&t.name))
        .map(|t| super::status_entry(now, t))
        .collect();
    let occurrences = scan_occurrences(
        view,
        now.registration.server,
        now.registration.place,
        Some((lead, bound)),
    );
    let last_gap_or_hold = latest_diagnostic(
        view,
        now.registration.server,
        now.registration.place,
        Some(bound),
    )
    .or_else(|| catalog.and_then(|c| c.last_gap_or_hold.clone()));
    EventsRead {
        server: now.registration.server,
        waiting_slate: None,
        types,
        last_gap_or_hold,
        occurrences,
    }
}

fn scan_occurrences(
    view: &dyn View,
    server: Id,
    place: Place,
    lead_filter: Option<(Id, &BTreeSet<String>)>,
) -> Vec<EventOccurrence> {
    let mut rows: Vec<OccurrenceRow> = view
        .scan(&OCCURRENCE, &under(server, b"/event_occ/"))
        .into_iter()
        .filter(|(_, row)| row.kind == OCCURRENCE && row.place == place)
        .filter_map(|(_, row)| row.read_in_form::<OccurrenceRow>().ok())
        .filter(|occ| {
            lead_filter.is_none_or(|(lead, bound)| occ.lead == lead && bound.contains(&occ.name))
        })
        .collect();
    rows.sort_by(|a, b| {
        a.recorded_at_ms
            .cmp(&b.recorded_at_ms)
            .then_with(|| a.seq.cmp(&b.seq))
            .then_with(|| a.id.cmp(&b.id))
    });
    rows.into_iter()
        .map(|occ| EventOccurrence {
            id: occ.id,
            name: occ.name,
            timestamp: occ.timestamp,
            data_json: occ.data_json,
            findings: occ.findings,
            truncated: occ.truncated,
        })
        .collect()
}

fn latest_diagnostic(
    view: &dyn View,
    server: Id,
    place: Place,
    names: Option<&BTreeSet<String>>,
) -> Option<String> {
    view.scan(&DIAGNOSTIC, &under(server, b"/event_diag/"))
        .into_iter()
        .filter(|(_, row)| row.kind == DIAGNOSTIC && row.place == place)
        .filter_map(|(_, row)| row.read_in_form::<DiagnosticRow>().ok())
        .filter(|diag| names.is_none_or(|set| set.contains(&diag.name)))
        .max_by(|a, b| {
            a.recorded_at_ms
                .cmp(&b.recorded_at_ms)
                .then_with(|| a.name.cmp(&b.name))
        })
        .map(|diag| diag.message)
}

fn parse_armed_server(about: &RowKey) -> Option<Id> {
    if about.table != TYPE {
        return None;
    }
    let id_len = Id::of(SUBJECT, &[]).to_stored().len();
    let marker = b"/event/";
    if about.key.len() <= id_len + marker.len() {
        return None;
    }
    if &about.key[id_len..id_len + marker.len()] != marker {
        return None;
    }
    Id::from_stored(&about.key[..id_len])
}

/// Screened occurrence payload: makes storing raw bytes alongside non-empty findings unrepresentable.
enum ScreenedPayload {
    Clean(String),
    Quarantined(Vec<String>),
}

/// Room turn notice built ONLY from local `Id`s and fixed words — zero server bytes can enter.
struct TurnNotice {
    text: String,
}

impl TurnNotice {
    fn new(server: Id, clean_occurrence_ids: &[Id]) -> Self {
        let mut lines = Vec::with_capacity(clean_occurrence_ids.len() + 1);
        lines.push(format!(
            "External event batch ready for server {} ({} occurrence(s)). Read via tools.events.read.",
            server.to_hex(),
            clean_occurrence_ids.len()
        ));
        for id in clean_occurrence_ids {
            lines.push(format!("occurrence {}", id.to_hex()));
        }
        Self {
            text: lines.join("\n"),
        }
    }
}

/// Witness constructed ONLY after every pre-network gate has passed.
struct PollAuth {
    about: RowKey,
    now: Current,
    event_name: String,
    input_schema: Value,
    payload_schema: Value,
    arguments: Value,
    room: Id,
    lead: Id,
    every_ms: u64,
    bounds: ParseBounds,
    pages: u64,
    phrases: ScreenPhrases,
    cp_key: RowKey,
    cp_expected: Expected,
    cp: CheckpointRow,
    diag_key: RowKey,
    diag_expected: Expected,
}

enum PreGate {
    Authorized(PollAuth),
    Done(Answer),
}

enum PauseState {
    Clear,
    Paused,
}

/// Entry point for the per-arming own job `tools.events.due`.
pub(super) fn run_due(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Stop> {
    if !cx.is_own_act_of(&PACK) || core.calling_pack().is_some() || core.called_by_a_body() {
        return Err(refuse(
            words::NO_SUCH_ENTRY,
            "tools.events.due is the pack's own job and may not be called directly or nested",
        )
        .into());
    }
    let about: RowKey = read(args, "the armed event row")?;
    match authorize_poll(body, cx, view, core, about)? {
        PreGate::Done(answer) => Ok(answer),
        PreGate::Authorized(auth) => execute_poll(cx, view, core, auth),
    }
}

fn authorize_poll(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    about: RowKey,
) -> Result<PreGate, Stop> {
    let disarm = || {
        Ok(PreGate::Done(
            Answer::default().disarming(DUE, about.clone()),
        ))
    };
    let Some(server) = parse_armed_server(&about) else {
        return disarm();
    };
    let Some(raw_type) = view.get(&about) else {
        return disarm();
    };
    if raw_type.kind != TYPE || raw_type.place != cx.place {
        return disarm();
    }
    let Ok(armed_event) = raw_type.read_in_form::<EventRow>() else {
        return disarm();
    };
    if type_key(server, &armed_event.name) != about {
        return disarm();
    }
    let Ok(now) = current(cx, view, server) else {
        return disarm();
    };
    let Some((event_row, active)) = binding(&now, &armed_event.name) else {
        return disarm();
    };
    if event_row.hash != armed_event.hash
        || event_row.name_flagged
        || !event_row.rules.is_empty()
        || !event_row.delivery.iter().any(|m| m == "poll")
    {
        return disarm();
    }
    let event_name = event_row.name.clone();
    let slate_id = active.slate;
    let filter_json = active.filter_json.clone();
    let room = active.room;
    let lead = active.lead;
    let input_schema_text = event_row.input_schema.clone();
    let payload_schema_text = event_row.payload_schema.clone();

    // Verify exact current approved digest & accepted slate before any network call.
    match authorize_type(core, &now, slate_id, &event_name) {
        Ok(()) => {}
        Err(Stop::Held(h)) => return Err(Stop::Held(h)),
        Err(Stop::Refused(_)) => return disarm(),
    }
    // Re-check filter and schemas locally.
    if public_filter(body, cx, core, event_row, &filter_json).is_err() {
        return disarm();
    }
    let Ok(arguments) = serde_json::from_str::<Value>(&filter_json) else {
        return disarm();
    };
    let Ok(input_schema) = serde_json::from_str::<Value>(&input_schema_text) else {
        return disarm();
    };
    let Ok(payload_schema) = serde_json::from_str::<Value>(&payload_schema_text) else {
        return disarm();
    };
    if jsonschema::draft202012::new(&payload_schema).is_err() {
        return disarm();
    }

    // Live Owner-verified Setting `tools.events.every_ms` (0 or unverified stops).
    let Some(every_ms) = verified_every_ms(body, cx, core) else {
        return disarm();
    };

    // Load checkpoint and diagnostic expectations; corrupt state fails closed.
    let Ok((cp_key, cp_expected, mut cp)) = load_checkpoint(view, server, cx.place, &event_name)
    else {
        return disarm();
    };
    let Ok((diag_key, diag_expected)) = load_diagnostic_expect(view, server, cx.place, &event_name)
    else {
        return disarm();
    };
    let scope = cursor_scope(now.subject, &filter_json);
    if cp.cursor_scope != Some(scope) {
        cp.cursor_scope = Some(scope);
        cp.cursor = None;
    }

    // Recompute against live Setting & retained server floor before any network call.
    let Some(earliest) = next_due(cp.anchor_ms, every_ms, cp.server_floor_until_ms) else {
        return disarm();
    };
    if cx.at.0 < earliest {
        return Ok(PreGate::Done(Answer::default().arming(
            DUE,
            about,
            Moment(earliest),
        )));
    }

    // Owner pause check (Design Ruling 20261221-0939 RULED 1-3).
    let owners = core.owners()?;
    if matches!(
        owner_pause_state(cx, view, core, &owners),
        PauseState::Paused
    ) {
        cp.anchor_ms = cx.at.0;
        let batch = now
            .fences
            .expect(cp_key.clone(), cp_expected)
            .put(put(cp_key, CHECKPOINT, cx.place, &cp)?);
        let answer = Answer {
            batch,
            ..Answer::default()
        };
        return Ok(PreGate::Done(
            match next_due(cx.at.0, every_ms, cp.server_floor_until_ms) {
                Some(recheck) => answer.arming(DUE, about, Moment(recheck)),
                None => answer.disarming(DUE, about),
            },
        ));
    }

    // Verify standing `talk.turn.post` Grant & live `pack-talk` installation before any HTTP request.
    if !has_standing_turn_post_grant(core)? {
        let batch = now.fences.expect(diag_key.clone(), diag_expected).put(put(
            diag_key,
            DIAGNOSTIC,
            cx.place,
            &DiagnosticRow {
                name: event_name,
                message: "event polling stopped: missing talk.turn.post grant".to_owned(),
                recorded_at_ms: cx.at.0,
            },
        )?);
        return Ok(PreGate::Done(
            Answer {
                batch,
                ..Answer::default()
            }
            .disarming(DUE, about),
        ));
    }

    // Verify steady-clock timing evidence exists before any HTTP request (`act_spent_micros`).
    if !matches!(
        completion_ms(cx.at.0, core.act_spent_micros()),
        Completion::At(_)
    ) {
        let batch = now.fences.expect(diag_key.clone(), diag_expected).put(put(
            diag_key,
            DIAGNOSTIC,
            cx.place,
            &DiagnosticRow {
                name: event_name,
                message: "event polling held: missing timing evidence".to_owned(),
                recorded_at_ms: cx.at.0,
            },
        )?);
        return Ok(PreGate::Done(
            Answer {
                batch,
                ..Answer::default()
            }
            .disarming(DUE, about),
        ));
    }

    let (bounds, pages) = modern::july_parse_bounds(body, cx);
    let phrases = match phrases(body, cx) {
        Ok(p) => p,
        Err(_) => return disarm(),
    };

    Ok(PreGate::Authorized(PollAuth {
        about,
        now,
        event_name,
        input_schema,
        payload_schema,
        arguments,
        room,
        lead,
        every_ms,
        bounds,
        pages,
        phrases,
        cp_key,
        cp_expected,
        cp,
        diag_key,
        diag_expected,
    }))
}

/// Owner pause check (Design Ruling 20261221-0939 Reading A):
/// - No visible `"wake-pause"` note at `cx.place` -> Clear.
/// - Visible note -> Clear ONLY when `note.place == cx.place`, `core.wake_pause_current(note.id)`,
///   `note.title == "resumed"`, and `owners.contains(&note.writer)`; else Paused.
fn owner_pause_state(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    owners: &[Id],
) -> PauseState {
    let Some(note) = newest_wake_pause(cx, view, core) else {
        return PauseState::Clear;
    };
    if note.place == cx.place
        && core.wake_pause_current(note.id)
        && note.title == "resumed"
        && owners.contains(&note.writer)
    {
        PauseState::Clear
    } else {
        PauseState::Paused
    }
}

struct WakePauseNote {
    id: Id,
    place: Place,
    title: String,
    tags: Vec<String>,
    written: Moment,
    writer: Id,
}

fn noted_wake_pause(cx: &ActContext, seen: Seen) -> Option<WakePauseNote> {
    if !NOTE_KINDS.contains(&seen.row.kind) || !seen.row.place.is_inside(&cx.place) {
        return None;
    }
    let id = Id::from_stored(&seen.key.key)?;
    let body = seen.row.read::<EntityBody>()?;
    let tags = body
        .fields
        .get("tags")
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    Some(WakePauseNote {
        id,
        place: seen.row.place,
        title: body.label,
        tags,
        written: seen.row.stamp.when,
        writer: seen.row.stamp.who,
    })
}

fn newest_wake_pause(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
) -> Option<WakePauseNote> {
    let has = |n: &WakePauseNote| n.tags.iter().any(|t| t == "wake-pause");
    let at = Newest {
        place: cx.place,
        facet: "\u{2}wake-pause".to_owned(),
        edited: false,
    };
    let mut got: Vec<WakePauseNote> = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    loop {
        let Some((page, next)) = core.memory().newest(view, &at, after.as_deref(), 1) else {
            let filter = Filter {
                kinds: NOTE_KINDS.to_vec(),
                inside: Some(cx.place),
                written: Window::ALWAYS,
            };
            let mut every: Vec<WakePauseNote> = core
                .memory()
                .read_rows(view, &TABLE_ENTITY, &filter, 0)
                .into_iter()
                .filter_map(|seen| noted_wake_pause(cx, seen))
                .filter(has)
                .collect();
            every.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.id.cmp(&b.id)));
            return every.into_iter().next();
        };
        got.extend(
            page.into_iter()
                .filter_map(|seen| noted_wake_pause(cx, seen))
                .filter(has),
        );
        match next {
            Some(next) if got.is_empty() => after = Some(next),
            _ => break,
        }
    }
    got.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.id.cmp(&b.id)));
    got.into_iter().next()
}

/// Mirror of `core_gate_bodies::core_body::pack::VerbListed` for `pack.list_verbs`.
#[derive(Deserialize)]
struct VerbListedSeen {
    name: Name,
    _owner: Name,
    _input: Name,
    _output: Name,
    _writes: bool,
    _power: Name,
    _effects: Vec<Name>,
    _holds_on_silence: bool,
    granted: bool,
    not_here: Option<NotHereSeen>,
    _opening: Option<OpeningSeen>,
    _class: Option<Name>,
    _spends: bool,
    _place: PlaceFrom,
}

#[derive(Deserialize)]
struct NotHereSeen {
    _in_force: Option<Version>,
    _linked: Option<Version>,
    _waits_on: Option<Name>,
}

#[derive(Deserialize)]
struct OpeningSeen {
    _key: Name,
    _opened: bool,
}

fn has_standing_turn_post_grant(core: &dyn CoreCalls) -> Result<bool, Stop> {
    let input = ActInput {
        args: encode(&()),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(&LIST_VERBS, &input) {
        InnerCall::Done(bytes) => {
            let Ok(verbs) = postcard::from_bytes::<Vec<VerbListedSeen>>(&bytes) else {
                return Ok(false);
            };
            Ok(verbs
                .into_iter()
                .any(|v| v.name == TALK_TURN_POST && v.not_here.is_none() && v.granted))
        }
        InnerCall::Held(h) => Err(Stop::Held(h)),
        InnerCall::Refused(_) | InnerCall::DoneNotAtHand(_) => Ok(false),
    }
}

enum ExchangeOutcome {
    Page {
        events: Vec<Value>,
        cursor: Option<String>,
        truncated: bool,
        has_more: bool,
        next_poll_ms: u64,
    },
    Drift(DriftEvidence),
    Ineligible(&'static str),
    RateLimited {
        wait_ms: Option<u64>,
        overflowed: bool,
        diagnostic: &'static str,
    },
    Failed(&'static str),
}

fn send_poll_page(
    cx: &ActContext,
    core: &dyn CoreCalls,
    auth: &PollAuth,
    cursor: Option<&str>,
) -> Result<(Completion, ExchangeOutcome), Stop> {
    let Ok(random) = core.act_random() else {
        return Ok((
            completion_ms(cx.at.0, core.act_spent_micros()),
            ExchangeOutcome::Ineligible("event polling held: missing act randomness"),
        ));
    };
    let request_id = format!("ev-{}", core_pack_api::base::hex::encode(&random));
    let reg = &auth.now.registration;
    let Ok((host, path)) = endpoint_parts(&reg.endpoint) else {
        return Ok((
            completion_ms(cx.at.0, core.act_spent_micros()),
            ExchangeOutcome::Ineligible("event polling stopped: invalid server endpoint"),
        ));
    };
    let query = endpoint_query(&reg.endpoint);
    let version = format!("{}.{}.{}", VERSION.major, VERSION.minor, VERSION.patch);
    let op = Operation::Poll {
        name: &auth.event_name,
        arguments: &auth.arguments,
        cursor,
        input_schema: &auth.input_schema,
        approved: &[],
    };
    let Ok(post) = mcp::request(&request_id, CLIENT_NAME, &version, &op) else {
        return Ok((
            completion_ms(cx.at.0, core.act_spent_micros()),
            ExchangeOutcome::Ineligible(
                "event polling stopped: poll request blocked by header screen",
            ),
        ));
    };
    let frame = with_login(
        RequestFrame {
            host,
            method: post.method,
            path,
            query,
            headers: post.headers,
            body: post.body,
            ..RequestFrame::default()
        },
        reg.server,
        reg.login,
    );
    let port_reply = core.call_port(
        &PortCall::new(ports::EXIT, ports::EXIT_READ),
        &frame.encode(),
        None,
    );
    let done = completion_ms(cx.at.0, core.act_spent_micros());
    let raw = match port_reply.answered() {
        Ok(bytes) => bytes,
        Err(refusal) => {
            let outcome = if refusal.word.is_under(&Name::new("secret")) {
                ExchangeOutcome::Ineligible(
                    "event polling stopped: bound login unavailable for tools.events.due",
                )
            } else {
                ExchangeOutcome::Failed("event poll failed: transport error")
            };
            return Ok((done, outcome));
        }
    };
    let Some(far) = FarAnswer::read(&raw) else {
        return Ok((
            done,
            ExchangeOutcome::Failed("event poll failed: unreadable response frame"),
        ));
    };
    let now_secs = match done {
        Completion::At(ms) => ms / 1_000,
        _ => cx.at.0 / 1_000,
    };
    let outcome = decode_poll_far_answer(&request_id, &op, &far, &auth.bounds, now_secs);
    Ok((done, outcome))
}

fn decode_poll_far_answer(
    request_id: &str,
    op: &Operation<'_>,
    far: &FarAnswer,
    bounds: &ParseBounds,
    now_secs: u64,
) -> ExchangeOutcome {
    if let Some(wait_secs) = reply_wire::rate_wait(far.status, far.header("retry-after"), now_secs)
    {
        let (wait_ms, overflowed) = match wait_secs {
            None => (None, false),
            Some(secs) => match secs.checked_mul(1_000) {
                Some(ms) => (Some(ms), false),
                None => (None, true),
            },
        };
        return ExchangeOutcome::RateLimited {
            wait_ms,
            overflowed,
            diagnostic: "event poll rate limited",
        };
    }
    let expected = Value::String(request_id.to_owned());
    if far.status == 400 {
        let Ok(envelope) =
            reply_wire::complete_message(far.header("content-type"), &far.body, &expected, bounds)
        else {
            return ExchangeOutcome::Failed("event poll failed: HTTP 400");
        };
        if let Ok(Reply::UnsupportedVersion {
            requested,
            supported,
        }) = mcp::decode(request_id, op, &envelope, &far.headers)
            && requested == JULY_PIN
        {
            return ExchangeOutcome::Drift(DriftEvidence {
                reason: DriftReason::UnsupportedProtocolVersion,
                observed_revisions: sanitize_revisions(supported),
            });
        }
        return ExchangeOutcome::Failed("event poll failed: HTTP 400");
    }
    if far.status != 200 {
        return ExchangeOutcome::Failed("event poll failed: unexpected HTTP status");
    }
    let envelope = match reply_wire::complete_message(
        far.header("content-type"),
        &far.body,
        &expected,
        bounds,
    ) {
        Ok(env) => env,
        Err(reply_wire::ReplyFault::ServerAsked) => {
            return ExchangeOutcome::Failed("event poll failed: unexpected server request");
        }
        Err(reply_wire::ReplyFault::Unreadable) => {
            return ExchangeOutcome::Failed("event poll failed: malformed or truncated response");
        }
    };
    let reply = match mcp::decode(request_id, op, &envelope, &far.headers) {
        Ok(r) => r,
        Err(_) => {
            return ExchangeOutcome::Failed("event poll failed: invalid MCP poll reply");
        }
    };
    match reply {
        Reply::UnsupportedVersion {
            requested,
            supported,
        } => {
            if requested != JULY_PIN {
                return ExchangeOutcome::Failed(
                    "event poll failed: mismatched unsupported version",
                );
            }
            ExchangeOutcome::Drift(DriftEvidence {
                reason: DriftReason::UnsupportedProtocolVersion,
                observed_revisions: sanitize_revisions(supported),
            })
        }
        Reply::RpcError { code } => {
            if code == -32601 {
                ExchangeOutcome::Ineligible(
                    "event polling stopped: server no longer supports events/poll",
                )
            } else {
                ExchangeOutcome::Failed("event poll failed: JSON-RPC error")
            }
        }
        Reply::Poll {
            events,
            cursor,
            truncated,
            has_more,
            next_poll_ms,
        } => {
            match conflicting_meta_version(&envelope) {
                Ok(Some(conflict)) => {
                    return ExchangeOutcome::Drift(DriftEvidence {
                        reason: DriftReason::DiscoveryConflict,
                        observed_revisions: sanitize_revisions(vec![conflict]),
                    });
                }
                Err(()) => {
                    return ExchangeOutcome::Failed(
                        "event poll failed: malformed protocol version metadata",
                    );
                }
                Ok(None) => {}
            }
            ExchangeOutcome::Page {
                events,
                cursor,
                truncated,
                has_more,
                next_poll_ms,
            }
        }
        _ => ExchangeOutcome::Failed("event poll failed: unexpected reply variant"),
    }
}

fn conflicting_meta_version(envelope: &Value) -> Result<Option<String>, ()> {
    let Some(result) = envelope.get("result").and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(meta_val) = result.get("_meta") else {
        return Ok(None);
    };
    let meta = meta_val.as_object().ok_or(())?;
    let Some(ver) = meta.get(META_PROTOCOL_VERSION) else {
        return Ok(None);
    };
    let rev = ver
        .as_str()
        .filter(|s| !s.is_empty() && validate_protocol_revision(s).is_ok())
        .ok_or(())?;
    Ok((rev != JULY_PIN).then(|| rev.to_owned()))
}

fn sanitize_revisions(raw: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for rev in raw {
        if rev.len() <= MAX_OBSERVED_REV_BYTES
            && validate_protocol_revision(&rev).is_ok()
            && seen.insert(rev.clone())
        {
            out.push(rev);
            if out.len() >= MAX_OBSERVED_REVISIONS {
                break;
            }
        }
    }
    out
}

fn commit_drift_hold(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    auth: PollAuth,
    evidence: DriftEvidence,
) -> Result<Answer, Stop> {
    let server = auth.now.registration.server;
    let mut answer = discover::hold_drift(
        cx,
        view,
        core,
        server,
        cx.place,
        auth.now.server,
        auth.now.registration,
        evidence,
        &auth.bounds,
    )?;
    answer.output.clear();
    for expect in auth.now.fences.expects {
        answer.batch = answer.batch.expect(expect.key, expect.is);
    }
    answer.batch = answer
        .batch
        .expect(auth.diag_key.clone(), auth.diag_expected)
        .put(put(
            auth.diag_key,
            DIAGNOSTIC,
            cx.place,
            &DiagnosticRow {
                name: auth.event_name,
                message: "event polling held: MCP protocol version drift".to_owned(),
                recorded_at_ms: cx.at.0,
            },
        )?);
    Ok(answer.disarming(DUE, auth.about))
}

struct ValidatedOccurrence {
    occ_id: Id,
    digest: Id,
    timestamp: String,
    screened: ScreenedPayload,
}

fn execute_poll(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    mut auth: PollAuth,
) -> Result<Answer, Stop> {
    let server = auth.now.registration.server;
    let place = auth.now.registration.place;
    let payload_validator = jsonschema::draft202012::new(&auth.payload_schema).map_err(|_| {
        refuse(
            words::UNRESOLVED_SCHEMA,
            "event payload schema does not compile",
        )
    })?;

    let mut cur_cursor = auth.cp.cursor.clone();
    let mut committed_cursor = auth.cp.cursor.clone();
    let mut seen_cursors: BTreeSet<String> = BTreeSet::new();
    let mut server_floor_until = auth.cp.server_floor_until_ms;
    let mut floor_overflowed = false;
    let mut last_completed_ms: Option<u64> = None;
    let mut in_firing_seen: BTreeMap<Id, Id> = BTreeMap::new();
    let mut existing_seen_expects: BTreeMap<RowKey, Expected> = BTreeMap::new();
    let mut staged_seen: Vec<(RowKey, SeenRow)> = Vec::new();
    let mut staged_occs: Vec<(RowKey, OccurrenceRow)> = Vec::new();
    let mut clean_fresh_ids: Vec<Id> = Vec::new();
    let mut diagnostics: Vec<String> = Vec::new();
    let mut stop_disarm = false;
    let mut available_bytes = auth.bounds.manifest_bytes;
    let mut next_seq = auth.cp.next_seq;

    let mut push_diag = |msg: String| {
        if !diagnostics.contains(&msg) {
            diagnostics.push(msg);
        }
    };

    for _ in 0..auth.pages {
        let (done, outcome) = send_poll_page(cx, core, &auth, cur_cursor.as_deref())?;
        let done_ms = match done {
            Completion::At(ms) => {
                last_completed_ms = Some(ms);
                ms
            }
            Completion::MissingTiming => {
                push_diag("event polling held: missing timing evidence".to_owned());
                stop_disarm = true;
                break;
            }
            Completion::Overflow => {
                push_diag("event polling held: timing arithmetic overflow".to_owned());
                floor_overflowed = true;
                stop_disarm = true;
                break;
            }
        };

        match outcome {
            ExchangeOutcome::Drift(evidence) => {
                return commit_drift_hold(cx, view, core, auth, evidence);
            }
            ExchangeOutcome::Ineligible(msg) => {
                push_diag(msg.to_owned());
                stop_disarm = true;
                break;
            }
            ExchangeOutcome::RateLimited {
                wait_ms,
                overflowed,
                diagnostic,
            } => {
                if overflowed {
                    floor_overflowed = true;
                } else if let Some(w) = wait_ms {
                    match done_ms.checked_add(w) {
                        Some(until) => {
                            server_floor_until = Some(server_floor_until.unwrap_or(0).max(until));
                        }
                        None => floor_overflowed = true,
                    }
                }
                push_diag(diagnostic.to_owned());
                break;
            }
            ExchangeOutcome::Failed(msg) => {
                push_diag(msg.to_owned());
                break;
            }
            ExchangeOutcome::Page {
                events,
                cursor,
                truncated,
                has_more,
                next_poll_ms,
            } => {
                // Always retain server floor from completion, including empty, replay, or failed pages.
                match done_ms.checked_add(next_poll_ms) {
                    Some(until) => {
                        server_floor_until = Some(server_floor_until.unwrap_or(0).max(until));
                    }
                    None => floor_overflowed = true,
                }

                // Validate cursor safety and pagination ambiguity before accepting the page.
                if let Some(ref c) = cursor {
                    let bad_cursor = c.len() > auth.bounds.schema_bytes
                        || c.chars().any(char::is_control)
                        || core.first_secret_pattern(c.as_bytes())?.is_some();
                    if bad_cursor {
                        push_diag("event poll failed: unsafe or invalid cursor".to_owned());
                        break;
                    }
                }
                if has_more {
                    let Some(ref next_c) = cursor else {
                        push_diag("event poll failed: hasMore without advancing cursor".to_owned());
                        break;
                    };
                    if !seen_cursors.insert(next_c.clone()) {
                        push_diag("event poll failed: repeated pagination cursor".to_owned());
                        break;
                    }
                }

                // Validate whole page before accepting any occurrence or advancing cursor.
                let mut page_remaining = available_bytes;
                let mut page_pairs: Vec<(Id, Id)> = Vec::with_capacity(events.len());
                let mut page_raw: Vec<(Id, Id, String, String, &Value)> =
                    Vec::with_capacity(events.len());
                let mut page_error: Option<&'static str> = None;

                for item in &events {
                    let item_bytes = item.to_string().len();
                    let Some(rem) = page_remaining.checked_sub(item_bytes) else {
                        page_error = Some("event poll failed: page exceeds manifest_bytes");
                        break;
                    };
                    page_remaining = rem;
                    if item["name"].as_str() != Some(auth.event_name.as_str()) {
                        page_error = Some("event poll failed: mismatched event name");
                        break;
                    }
                    let Some(event_id) = item["eventId"].as_str().filter(|s| !s.is_empty()) else {
                        page_error = Some("event poll failed: empty eventId");
                        break;
                    };
                    let Some(timestamp) = item["timestamp"].as_str().filter(|s| !s.is_empty())
                    else {
                        page_error = Some("event poll failed: missing timestamp");
                        break;
                    };
                    if !item["data"].is_object() || !payload_validator.is_valid(&item["data"]) {
                        page_error = Some("event poll failed: payload schema mismatch");
                        break;
                    }
                    let canonical_data = canonical_json(&item["data"]);
                    let occ_id = scoped_occurrence_id(server, &auth.event_name, event_id);
                    let digest = content_digest(&auth.event_name, timestamp, &canonical_data);
                    page_pairs.push((occ_id, digest));
                    page_raw.push((occ_id, digest, timestamp.to_owned(), canonical_data, item));
                }
                if let Some(err) = page_error {
                    push_diag(err.to_owned());
                    break;
                }

                // Read existing seen keys strictly: never guess if a seen key is unreadable.
                let mut prior_map: BTreeMap<Id, Id> = BTreeMap::new();
                let mut page_existing_expects: BTreeMap<RowKey, Expected> = BTreeMap::new();
                for &(occ_id, _) in &page_pairs {
                    if prior_map.contains_key(&occ_id) {
                        continue;
                    }
                    if let Some(&d) = in_firing_seen.get(&occ_id) {
                        prior_map.insert(occ_id, d);
                        continue;
                    }
                    let sk = seen_key(server, occ_id);
                    if let Some(row) = view.get(&sk) {
                        if row.kind != SEEN || row.place != place {
                            page_error = Some("event poll failed: unreadable seen record");
                            break;
                        }
                        let Ok(seen) = row.read_in_form::<SeenRow>() else {
                            page_error = Some("event poll failed: unreadable seen record");
                            break;
                        };
                        if seen.id != occ_id {
                            page_error = Some("event poll failed: unreadable seen record");
                            break;
                        }
                        page_existing_expects.insert(sk, Expected::Version(row.version()));
                        prior_map.insert(occ_id, seen.digest);
                    }
                }
                if let Some(err) = page_error {
                    push_diag(err.to_owned());
                    break;
                }

                let fresh = match crate::event_page::fresh_indices(&page_pairs, |k| {
                    prior_map.get(&k).copied()
                }) {
                    Ok(indices) => indices,
                    Err(_) => {
                        push_diag(
                            "event poll failed: conflicting content for seen event".to_owned(),
                        );
                        break;
                    }
                };

                // Screen every fresh occurrence through the pack's foreign-field screen.
                let mut page_validated: Vec<ValidatedOccurrence> = Vec::with_capacity(fresh.len());
                for idx in fresh {
                    let (occ_id, digest, timestamp, canonical_data, item) = &page_raw[idx];
                    let ok = occ_key(server, *occ_id);
                    if view.get(&ok).is_some() {
                        page_error = Some("event poll failed: unexpected existing occurrence row");
                        break;
                    }
                    let rules = match findings(core, &auth.phrases, &auth.bounds, item) {
                        Ok(r) => r,
                        Err(_) => {
                            page_error = Some("event poll failed: foreign screen unavailable");
                            break;
                        }
                    };
                    let screened = if rules.is_empty() {
                        ScreenedPayload::Clean(canonical_data.clone())
                    } else {
                        ScreenedPayload::Quarantined(rules)
                    };
                    page_validated.push(ValidatedOccurrence {
                        occ_id: *occ_id,
                        digest: *digest,
                        timestamp: timestamp.clone(),
                        screened,
                    });
                }
                if let Some(err) = page_error {
                    push_diag(err.to_owned());
                    break;
                }

                // Whole page is valid — stage into firing accumulators.
                available_bytes = page_remaining;
                existing_seen_expects.extend(page_existing_expects);
                for valid in page_validated {
                    let sk = seen_key(server, valid.occ_id);
                    let ok = occ_key(server, valid.occ_id);
                    in_firing_seen.insert(valid.occ_id, valid.digest);
                    staged_seen.push((
                        sk,
                        SeenRow {
                            id: valid.occ_id,
                            name: auth.event_name.clone(),
                            digest: valid.digest,
                        },
                    ));
                    let (data_json, occ_findings) = match valid.screened {
                        ScreenedPayload::Clean(json) => {
                            clean_fresh_ids.push(valid.occ_id);
                            (Some(json), Vec::new())
                        }
                        ScreenedPayload::Quarantined(rules) => {
                            push_diag(format!(
                                "event occurrence quarantined: {}",
                                rules.join("; ")
                            ));
                            (None, rules)
                        }
                    };
                    staged_occs.push((
                        ok,
                        OccurrenceRow {
                            id: valid.occ_id,
                            name: auth.event_name.clone(),
                            lead: auth.lead,
                            room: auth.room,
                            recorded_at_ms: cx.at.0,
                            seq: next_seq,
                            timestamp: valid.timestamp,
                            data_json,
                            findings: occ_findings,
                            truncated,
                        },
                    ));
                    next_seq = next_seq.saturating_add(1);
                }

                if truncated {
                    push_diag("event stream truncated: server reported missed events".to_owned());
                }
                if let Some(c) = cursor {
                    committed_cursor = Some(c.clone());
                    cur_cursor = Some(c);
                }
                if !has_more {
                    break;
                }
            }
        }
    }

    // If >= 1 fresh clean occurrence was staged, post ONE turn into the bound room FIRST.
    // A crash after the inner turn commit and before this outer batch commit may cause a second
    // turn on retry, NEVER a second committed occurrence and NEVER a committed occurrence without
    // a turn.
    if !clean_fresh_ids.is_empty() {
        let notice = TurnNotice::new(server, &clean_fresh_ids);
        let head = room_trunk_head(cx, view, auth.room, auth.cp.last_turn_head);
        match post_room_turn(cx, core, auth.room, head, &notice) {
            PostTurnOutcome::Posted(new_head) => {
                if new_head.is_some() {
                    auth.cp.last_turn_head = new_head;
                }
            }
            PostTurnOutcome::Held(h) => return Ok(Answer::waiting_on(h)),
            PostTurnOutcome::Refused(refusal) => {
                // Never commit occurrences or advance cursor without a room turn.
                let permanent = refusal.word == Name::new("grant.missing_power")
                    || refusal.word == Name::new("pack.not_installed");
                let mut batch = auth
                    .now
                    .fences
                    .expect(auth.cp_key.clone(), auth.cp_expected);
                if let Some(done_ms) = last_completed_ms {
                    auth.cp.anchor_ms = done_ms;
                }
                auth.cp.server_floor_until_ms = server_floor_until;
                batch = batch.put(put(auth.cp_key, CHECKPOINT, cx.place, &auth.cp)?);
                batch = batch
                    .expect(auth.diag_key.clone(), auth.diag_expected)
                    .put(put(
                        auth.diag_key,
                        DIAGNOSTIC,
                        cx.place,
                        &DiagnosticRow {
                            name: auth.event_name,
                            message: "event turn post refused".to_owned(),
                            recorded_at_ms: cx.at.0,
                        },
                    )?);
                let answer = Answer {
                    batch,
                    ..Answer::default()
                };
                if permanent || stop_disarm || floor_overflowed {
                    return Ok(answer.disarming(DUE, auth.about));
                }
                let anchor = last_completed_ms.unwrap_or(cx.at.0);
                return Ok(match next_due(anchor, auth.every_ms, server_floor_until) {
                    Some(due) => answer.arming(DUE, auth.about, Moment(due)),
                    None => answer.disarming(DUE, auth.about),
                });
            }
        }
    }

    // Atomic commit: fences + checkpoint + seen keys + screened occurrences + diagnostics + rearm.
    let mut batch = auth
        .now
        .fences
        .expect(auth.cp_key.clone(), auth.cp_expected);
    for (sk, expected) in existing_seen_expects {
        batch = batch.expect(sk, expected);
    }
    for (sk, seen_row) in staged_seen {
        batch = batch
            .expect(sk.clone(), Expected::Absent)
            .put(put(sk, SEEN, cx.place, &seen_row)?);
    }
    for (ok, occ_row) in staged_occs {
        batch = batch
            .expect(ok.clone(), Expected::Absent)
            .put(put(ok, OCCURRENCE, cx.place, &occ_row)?);
    }
    auth.cp.cursor = committed_cursor;
    auth.cp.server_floor_until_ms = server_floor_until;
    auth.cp.next_seq = next_seq;
    if let Some(done_ms) = last_completed_ms {
        auth.cp.anchor_ms = done_ms;
    }
    batch = batch.put(put(auth.cp_key, CHECKPOINT, cx.place, &auth.cp)?);

    if !diagnostics.is_empty() {
        batch = batch
            .expect(auth.diag_key.clone(), auth.diag_expected)
            .put(put(
                auth.diag_key,
                DIAGNOSTIC,
                cx.place,
                &DiagnosticRow {
                    name: auth.event_name,
                    message: diagnostics.join("; "),
                    recorded_at_ms: cx.at.0,
                },
            )?);
    }

    let answer = Answer {
        batch,
        ..Answer::default()
    };
    if stop_disarm || floor_overflowed {
        return Ok(answer.disarming(DUE, auth.about));
    }
    let anchor = last_completed_ms.unwrap_or(cx.at.0);
    Ok(match next_due(anchor, auth.every_ms, server_floor_until) {
        Some(due) => answer.arming(DUE, auth.about, Moment(due)),
        None => answer.disarming(DUE, auth.about),
    })
}

fn room_trunk_head(
    cx: &ActContext,
    view: &dyn View,
    room: Id,
    preferred: Option<Id>,
) -> Option<Id> {
    let conversation = Id::of(TALK_CONVERSATION, &[room.to_stored().as_slice()]);
    let prefix = conversation.to_stored();
    let id_len = prefix.len();
    let mut trunk: Vec<(Id, Option<Id>, Moment)> = Vec::new();
    let mut followed: BTreeSet<Id> = BTreeSet::new();
    for (key, row) in view.scan(&TABLE_TURN, &prefix) {
        if row.place != cx.place || key.len() != id_len * 2 {
            continue;
        }
        let Some(turn_id) = Id::from_stored(&key[id_len..]) else {
            continue;
        };
        let Ok(body) = row.read_in_form::<TurnBody>() else {
            continue;
        };
        if body.thread.is_some() {
            continue;
        }
        let parent = body.follows.map(|t| t.0);
        if let Some(p) = parent {
            followed.insert(p);
        }
        trunk.push((turn_id, parent, row.stamp.when));
    }
    if trunk.is_empty() {
        return None;
    }
    let leaves: Vec<(Id, Moment)> = trunk
        .iter()
        .filter(|(id, _, _)| !followed.contains(id))
        .map(|(id, _, when)| (*id, *when))
        .collect();
    if let Some(pref) = preferred
        && leaves.iter().any(|(id, _)| *id == pref)
    {
        return Some(pref);
    }
    leaves
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
        .or_else(|| {
            trunk
                .into_iter()
                .max_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)))
                .map(|(id, _, when)| (id, when))
        })
        .map(|(id, _)| id)
}

// Mirror of `pack_talk::forms::{PostArgs, TurnPlacing, PartArgs, End, Posted}` in postcard field order.
#[derive(Serialize)]
enum TalkEnd {
    Complete,
    #[allow(dead_code)]
    Incomplete,
}

#[derive(Deserialize)]
enum TalkEndDe {
    Complete,
    Incomplete,
}

#[derive(Serialize)]
struct TalkQuoteArgs {
    message: Id,
    start: u32,
    end: u32,
}

#[derive(Serialize)]
struct TalkPartArgs {
    text: String,
    quote: Option<TalkQuoteArgs>,
}

#[allow(dead_code)]
#[derive(Serialize)]
enum TalkOnceScope {
    Author,
    #[allow(dead_code)]
    All,
}

#[derive(Serialize)]
struct TalkOnceFor {
    turn: Id,
    scope: TalkOnceScope,
}

#[allow(dead_code)]
#[derive(Serialize)]
enum TalkAddressed {
    Person(Id),
    #[allow(dead_code)]
    Handle(String),
}

#[derive(Serialize)]
struct TalkTurnPlacing {
    room: Id,
    thread: Option<Id>,
    head: Option<Id>,
    answers: Option<Id>,
    addressed: Vec<TalkAddressed>,
    once_for: Option<TalkOnceFor>,
    continues: Option<Id>,
    regenerates: Option<Id>,
    started_session: Option<Id>,
}

#[derive(Serialize)]
struct TalkPostArgs {
    placing: TalkTurnPlacing,
    parts: Vec<TalkPartArgs>,
    end: TalkEnd,
    level: Option<u8>,
}

#[derive(Deserialize)]
struct TalkPosted {
    turn: Id,
    _messages: Vec<Id>,
    _session: Id,
    head: Option<Id>,
    _head_moved: bool,
    _end: TalkEndDe,
}

enum PostTurnOutcome {
    Posted(Option<Id>),
    Held(core_pack_api::HeldAct),
    Refused(Refusal),
}

fn post_room_turn(
    cx: &ActContext,
    core: &dyn CoreCalls,
    room: Id,
    head: Option<Id>,
    notice: &TurnNotice,
) -> PostTurnOutcome {
    let args = TalkPostArgs {
        placing: TalkTurnPlacing {
            room,
            thread: None,
            head,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![TalkPartArgs {
            text: notice.text.clone(),
            quote: None,
        }],
        end: TalkEnd::Complete,
        level: None,
    };
    let input = ActInput {
        args: encode(&args),
        place: Some(cx.place),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(&TALK_TURN_POST, &input) {
        InnerCall::Done(bytes) => {
            let head = postcard::from_bytes::<TalkPosted>(&bytes)
                .ok()
                .map(|p| p.head.unwrap_or(p.turn));
            PostTurnOutcome::Posted(head)
        }
        InnerCall::Held(held) => PostTurnOutcome::Held(held),
        InnerCall::Refused(refusal) => PostTurnOutcome::Refused(refusal),
        InnerCall::DoneNotAtHand(_) => PostTurnOutcome::Refused(refuse(
            words::INPUT_UNREADABLE,
            "talk.turn.post completed without answer at hand",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn completion_uses_upper_edge_and_checks_overflow() {
        assert_eq!(completion_ms(1_000, Ok(0)), Completion::At(1_001));
        assert_eq!(completion_ms(1_000, Ok(5_000)), Completion::At(1_006));
        assert_eq!(
            completion_ms(1_000, Err(refuse(words::INPUT_UNREADABLE, "no clock"))),
            Completion::MissingTiming
        );
        assert_eq!(completion_ms(u64::MAX, Ok(0)), Completion::Overflow);
        assert_eq!(completion_ms(u64::MAX - 1, Ok(1_000)), Completion::Overflow);
        assert_eq!(completion_ms(u64::MAX - 1, Ok(0)), Completion::At(u64::MAX));
    }

    #[test]
    fn canonical_json_is_independent_of_object_key_order() {
        let a: Value =
            serde_json::from_str(r#"{"z":1,"a":{"d":2,"b":[3,{"y":4,"x":5}]}}"#).unwrap();
        let b: Value =
            serde_json::from_str(r#"{"a":{"b":[3,{"x":5,"y":4}],"d":2},"z":1}"#).unwrap();
        assert_eq!(canonical_json(&a), canonical_json(&b));
        assert_eq!(
            canonical_json(&a),
            r#"{"a":{"b":[3,{"x":5,"y":4}],"d":2},"z":1}"#
        );
    }

    #[test]
    fn turn_notice_contains_only_fixed_words_and_local_ids() {
        let srv = Id::of(SUBJECT, &[b"server"]);
        let occ = Id::of(OCCURRENCE_ID, &[b"occ"]);
        let notice = TurnNotice::new(srv, &[occ]);
        assert!(notice.text.contains(&srv.to_hex()));
        assert!(notice.text.contains(&occ.to_hex()));
        assert!(notice.text.contains("tools.events.read"));
    }

    #[test]
    fn content_digest_ignores_mutable_cursor() {
        let d1 = content_digest(
            "notes",
            "2026-12-21T10:00:00Z",
            &canonical_json(&json!({"b":2,"a":1})),
        );
        let d2 = content_digest(
            "notes",
            "2026-12-21T10:00:00Z",
            &canonical_json(&json!({"a":1,"b":2})),
        );
        assert_eq!(d1, d2);
        let d3 = content_digest(
            "notes",
            "2026-12-21T10:00:01Z",
            &canonical_json(&json!({"a":1,"b":2})),
        );
        assert_ne!(d1, d3);
    }

    proptest! {
        #[test]
        fn next_due_never_shortens_retained_server_floor_and_handles_overflow(
            anchor in any::<u64>(),
            every in any::<u64>(),
            floor_until in proptest::option::of(any::<u64>()),
        ) {
            let got = next_due(anchor, every, floor_until);
            if every == 0 {
                prop_assert_eq!(got, None);
            } else {
                let want_cadence = u128::from(anchor) + u128::from(every);
                let want_floor = floor_until.map(u128::from).unwrap_or(0);
                let want = want_cadence.max(want_floor);
                let expected = u64::try_from(want).ok();
                prop_assert_eq!(got, expected);
                if let (Some(due), Some(floor)) = (got, floor_until) {
                    prop_assert!(due >= floor);
                }
            }
        }
    }
}
