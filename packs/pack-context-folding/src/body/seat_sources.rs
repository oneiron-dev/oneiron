//! Seat-log source verification for `fold.window`, ledger writes, and `fold.write`/`fold.land`.
//!
//! Shared log convention:
//! - Leading consecutive `memory.message` keys grouped in complete Talk turn order (verified against
//!   each turn's `memory.turn` header and contiguous visible `MessageBody::order`s, never reading
//!   empty turn text or splitting a multi-message turn),
//! - followed by one slot per closed seat step (`step_key(run, n, Half::Closed)`), read via
//!   `Declaration::hears` of `loop.step` under `loop.step`'s `ReaderRule::ReadersOfSources`.
//! - Ordinary note-log (`memory.record` / other Memory rows) stays supported unchanged.

use super::{Call, unreadable};
use crate::forms::{
    ClosedStepEnd, ClosedStepProjection, ClosedStepReply, RawItem, RawPosition, SourceIdentity,
    TalkMessageProjection,
};
use crate::{loop_step, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{
    ConversationId, KEPT_TABLES, MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
    fits_its_form, stamped_level, turn_key,
};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{
    ClaimBody, EdgeBody, EntityBody, RecordBody, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY,
    TABLE_RECORD,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------------------------
// Spelled forms of `loop.step` (`packs/pack-agent-loop/src/forms.rs`) for canonical `read_in_form`.
// A pack crate names no other pack crate; tests compare these bytes with `pack-agent-loop`.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StepHalf {
    Opened,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireVersionRef {
    definition: Id,
    version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireContextMade {
    kind: String,
    prefix: Id,
    chain: Vec<WireVersionRef>,
    change: Option<Id>,
    models: Option<Vec<String>>,
    connectors: Vec<String>,
    tools: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireEarlierLines {
    Cold,
    RetainedLog,
    CallerLines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireRequestAction {
    First,
    Retry,
    Continue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireRequestMade {
    digest: Id,
    earlier: WireEarlierLines,
    board_rode: bool,
    action: WireRequestAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireStepOpened {
    frame: Option<Id>,
    fold_epoch: Option<RowKey>,
    request: WireRequestMade,
    calls_at: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
struct WireHealSeen {
    trimmed_transport_whitespace: bool,
    stripped_code_fence: bool,
    stripped_exec_wrapper: bool,
    discarded_console_blocks: u32,
    refusal: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireReplied {
    model: String,
    reply: String,
    heal: WireHealSeen,
    program: Option<String>,
    speech: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireStepEnd {
    Ran,
    Rested,
    Waits { on: Name },
    Cut { settled: Vec<Id> },
    Declined,
    Unreadable,
    NotCarried,
    NotConfirmed,
    Failed { word: Name },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireStepClosed {
    replied: Option<WireReplied>,
    console: String,
    acts: Vec<Id>,
    turn: Option<Id>,
    end: WireStepEnd,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireStepPart {
    Opened(WireStepOpened),
    Closed(WireStepClosed),
    OpenedInContext {
        opened: WireStepOpened,
        context: WireContextMade,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireStepRow {
    run: Id,
    step: u64,
    part: WireStepPart,
}

impl From<WireStepEnd> for ClosedStepEnd {
    fn from(end: WireStepEnd) -> Self {
        match end {
            WireStepEnd::Ran => Self::Ran,
            WireStepEnd::Rested => Self::Rested,
            WireStepEnd::Waits { on } => Self::Waits { on },
            WireStepEnd::Cut { settled } => Self::Cut { settled },
            WireStepEnd::Declined => Self::Declined,
            WireStepEnd::Unreadable => Self::Unreadable,
            WireStepEnd::NotCarried => Self::NotCarried,
            WireStepEnd::NotConfirmed => Self::NotConfirmed,
            WireStepEnd::Failed { word } => Self::Failed { word },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Spelled Talk keeper `kept` payloads (`packs/pack-talk/src/kept_forms.rs`) so incomplete turns
// (`End::Incomplete`) are never treated as complete Talk turns.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireTalkEnd {
    Complete,
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireTurnMark {
    JobEnd,
    Carried,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireOnceScope {
    Author,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOnceFor {
    turn: Id,
    scope: WireOnceScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireAskHow {
    GoOn,
    MakeAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireAskAgain {
    turn: Id,
    how: WireAskHow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireQuoteArgs {
    message: Id,
    start: u32,
    end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireTurnKept {
    room: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addressed_to: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    once_for: Option<WireOnceFor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regenerates: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asks_again: Option<WireAskAgain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_session: Option<Id>,
    end: WireTalkEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<WireTurnMark>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireMessageKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quote: Option<WireQuoteArgs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<WireTalkEnd>,
}

// ---------------------------------------------------------------------------------------------
// Key parsing and validation
// ---------------------------------------------------------------------------------------------

/// True for Memory content tables that `put_table_row`/`put_entity` accept in `written_from`.
pub(crate) fn is_memory_content_table(table: &Name) -> bool {
    const TABLE_DOCUMENT: Name = Name::new("memory.document");
    [
        TABLE_RECORD,
        TABLE_ENTITY,
        TABLE_CLAIM,
        TABLE_EDGE,
        TABLE_DOCUMENT,
    ]
    .contains(table)
        || KEPT_TABLES.contains(table)
}

/// Parses a `loop.step` key (`<run:33>/step/<step:u64_be>/<0|1>`), matching `pack-agent-loop::steps::step_key`.
pub(crate) fn parse_step_key(key: &RowKey) -> Option<(Id, u64, StepHalf)> {
    if key.table != loop_step::STEP || key.key.len() != 33 + 6 + 8 + 2 {
        return None;
    }
    let run = Id::from_stored(&key.key[..33])?;
    if &key.key[33..39] != b"/step/" {
        return None;
    }
    let step = u64::from_be_bytes(key.key[39..47].try_into().ok()?);
    let half = match &key.key[47..49] {
        b"/0" => StepHalf::Opened,
        b"/1" => StepHalf::Closed,
        _ => return None,
    };
    Some((run, step, half))
}

/// Pure key-shape validation of `turns` against the shared seat-log convention (reads no store row,
/// so it never leaks unseen store state):
/// - no open `loop.step` key (`/0`), no malformed or other-run `loop.step` key;
/// - no `memory.message` key after a `loop.step` key.
pub(crate) fn validate_turns_keys(run: Id, turns: &[RowKey]) -> Result<(), Refusal> {
    let mut saw_step = false;
    for key in turns {
        if key.table == loop_step::STEP {
            match parse_step_key(key) {
                Some((krun, _, StepHalf::Closed)) if krun == run => {
                    saw_step = true;
                }
                Some((_, _, StepHalf::Opened)) => {
                    return Err(Refusal::new(
                        words::INPUT_UNREADABLE,
                        "open step keys are not allowed in the fold log vector",
                    ));
                }
                _ => {
                    return Err(Refusal::new(
                        words::INPUT_UNREADABLE,
                        "loop.step key in the fold log vector must be a closed step of this run",
                    ));
                }
            }
        } else if key.table == TABLE_MESSAGE && saw_step {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "Talk memory.message keys must precede closed loop.step keys in the fold log vector",
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Verified closed step and Talk message reads
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VerifiedClosedStep {
    pub key: RowKey,
    pub version: Id,
    pub step: u64,
    pub projection: ClosedStepProjection,
    /// Visibility-checked Memory content rows (`key` + live `version`) that this step was written from.
    pub memory_sources: Vec<SourceIdentity>,
    /// Effective sensitivity band: at least `level::PRIVATE` (never PUBLIC), maxed with sources.
    pub band: u8,
}

/// Reads and verifies one closed `loop.step` row of `run` through the act's narrowed view.
/// Returns `None` when not shown, wrong run/place, not `StepPart::Closed`, or any lineage source is
/// not shown in this act.
pub(crate) fn read_closed_step(
    call: &Call<'_>,
    run: Id,
    key: &RowKey,
) -> Option<VerifiedClosedStep> {
    let (krun, kstep, StepHalf::Closed) = parse_step_key(key)? else {
        return None;
    };
    if krun != run {
        return None;
    }
    let row = call.view.get(key)?;
    if row.kind != loop_step::STEP || !row.place.is_inside(&call.cx.place) {
        return None;
    }
    let stored: WireStepRow = row.read_in_form().ok()?;
    if stored.run != run || stored.step != kstep {
        return None;
    }
    let WireStepPart::Closed(closed) = stored.part else {
        return None;
    };
    let sources_of = call.core.memory().sources_of(call.view, key)?;
    if sources_of.not_shown != 0 || sources_of.shown.is_empty() {
        return None;
    }
    let mut memory_sources = Vec::with_capacity(sources_of.shown.len());
    let mut seen_src = BTreeSet::new();
    let mut band = level::PRIVATE;
    for src in sources_of.shown {
        if !is_memory_content_table(&src.table) {
            return None;
        }
        let src_row = call.view.get(&src)?;
        let src_band = resolved_memory_row_band(call.view, &src, &src_row)?;
        band = band.max(src_band);
        if seen_src.insert(src.clone()) {
            memory_sources.push(SourceIdentity {
                key: src.clone(),
                version: src_row.version(),
            });
        }
        if src.table == TABLE_MESSAGE {
            let msg: MessageBody = src_row.read_in_form().ok()?;
            let tkey = turn_key(msg.conversation, msg.turn);
            let trow = call.view.get(&tkey)?;
            if seen_src.insert(tkey.clone()) {
                memory_sources.push(SourceIdentity {
                    key: tkey,
                    version: trow.version(),
                });
            }
        }
    }
    let reply = closed.replied.map(|replied| ClosedStepReply {
        model: replied.model,
        program: replied.program,
        speech: replied.speech,
        feedback: replied.heal.refusal,
    });
    Some(VerifiedClosedStep {
        key: key.clone(),
        version: row.version(),
        step: kstep,
        projection: ClosedStepProjection {
            step: kstep,
            reply,
            console: closed.console,
            end: closed.end.into(),
        },
        memory_sources,
        band,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TalkMessageSlot {
    pub key: RowKey,
    pub version: Id,
    pub conversation: ConversationId,
    pub turn: TurnId,
    pub turn_key: RowKey,
    pub turn_version: Id,
    pub author: Id,
    pub order: u32,
    pub text: String,
    pub turn_text: String,
    pub msg_band: u8,
    pub turn_band: u8,
    /// Inclusive start and end positions in `turns` when this message belongs to a verified
    /// complete Talk turn group; `None` if incomplete/split/out-of-order.
    pub complete_group: Option<(u64, u64)>,
    /// Maximum band across the turn header and every constituent message of the complete group
    /// (or `max(msg_band, turn_band)` when not in a complete group).
    pub group_band: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SlotKind {
    TalkMessage(TalkMessageSlot),
    ClosedStep(VerifiedClosedStep),
    Record {
        key: RowKey,
        version: Id,
        kind: Name,
        text: String,
        band: u8,
    },
    OtherMemory {
        key: RowKey,
        version: Id,
        kind: Name,
        band: u8,
    },
    Unseen,
}

/// Visibility-checked classification of every position in `turns`.
pub(crate) struct VectorView {
    pub slots: Vec<SlotKind>,
}

impl VectorView {
    pub fn is_shown(&self, pos: u64) -> bool {
        usize::try_from(pos)
            .ok()
            .and_then(|i| self.slots.get(i))
            .is_some_and(|slot| !matches!(slot, SlotKind::Unseen))
    }

    pub fn slot(&self, pos: u64) -> Option<&SlotKind> {
        usize::try_from(pos).ok().and_then(|i| self.slots.get(i))
    }

    /// True when every Talk `memory.message` inside `from..=through` belongs to a verified complete
    /// Talk turn group whose entire span `[g_start..=g_end]` lies inside `from..=through`
    /// (never half a Talk turn).
    pub fn span_has_complete_talk_turns(&self, from: u64, through: u64) -> bool {
        let (Some(start), Some(end)) = (usize::try_from(from).ok(), usize::try_from(through).ok())
        else {
            return false;
        };
        if start > end || end >= self.slots.len() {
            return false;
        }
        for slot in &self.slots[start..=end] {
            if let SlotKind::TalkMessage(msg) = slot {
                let Some((g_start, g_end)) = msg.complete_group else {
                    return false;
                };
                if g_start < from || g_end > through {
                    return false;
                }
            }
        }
        true
    }

    /// Converts one visible position into a typed `RawPosition` for `SeatPlan::raw`.
    pub fn raw_position(&self, pos: u64) -> Option<RawPosition> {
        match self.slot(pos)? {
            SlotKind::TalkMessage(msg) => Some(RawPosition {
                position: pos,
                key: msg.key.clone(),
                version: msg.version,
                item: RawItem::TalkMessage(TalkMessageProjection {
                    conversation: msg.conversation.0,
                    turn: msg.turn.0,
                    turn_key: msg.turn_key.clone(),
                    turn_version: msg.turn_version,
                    author: msg.author,
                    order: msg.order,
                    text: msg.text.clone(),
                    turn_complete: msg.complete_group.is_some(),
                }),
            }),
            SlotKind::ClosedStep(step) => Some(RawPosition {
                position: pos,
                key: step.key.clone(),
                version: step.version,
                item: RawItem::ClosedStep(step.projection.clone()),
            }),
            SlotKind::Record {
                key,
                version,
                kind,
                text,
                ..
            } => Some(RawPosition {
                position: pos,
                key: key.clone(),
                version: *version,
                item: RawItem::Record {
                    kind: kind.clone(),
                    text: text.clone(),
                },
            }),
            SlotKind::OtherMemory {
                key, version, kind, ..
            } => Some(RawPosition {
                position: pos,
                key: key.clone(),
                version: *version,
                item: RawItem::Row { kind: kind.clone() },
            }),
            SlotKind::Unseen => None,
        }
    }

    /// Adds all visibility-checked source identities (`key` + live `version`) for position `pos`
    /// into `out` (never denied keys or counts).
    pub fn collect_sources(&self, pos: u64, out: &mut BTreeSet<SourceIdentity>) {
        let Some(slot) = self.slot(pos) else { return };
        match slot {
            SlotKind::TalkMessage(msg) => {
                out.insert(SourceIdentity {
                    key: msg.key.clone(),
                    version: msg.version,
                });
                out.insert(SourceIdentity {
                    key: msg.turn_key.clone(),
                    version: msg.turn_version,
                });
            }
            SlotKind::ClosedStep(step) => {
                out.insert(SourceIdentity {
                    key: step.key.clone(),
                    version: step.version,
                });
                for src in &step.memory_sources {
                    out.insert(src.clone());
                }
            }
            SlotKind::Record { key, version, .. } | SlotKind::OtherMemory { key, version, .. } => {
                out.insert(SourceIdentity {
                    key: key.clone(),
                    version: *version,
                });
            }
            SlotKind::Unseen => {}
        }
    }

    /// Adds the expected direct Memory `written_from` lineage keys for position `pos` into `out`
    /// (`loop.step` expands to its verified Memory content sources; `memory.message` includes its
    /// parent `memory.turn` header).
    pub fn collect_lineage_keys(&self, pos: u64, out: &mut BTreeSet<RowKey>) {
        let Some(slot) = self.slot(pos) else { return };
        match slot {
            SlotKind::TalkMessage(msg) => {
                out.insert(msg.key.clone());
                out.insert(msg.turn_key.clone());
            }
            SlotKind::ClosedStep(step) => {
                for src in &step.memory_sources {
                    out.insert(src.key.clone());
                }
            }
            SlotKind::Record { key, .. } | SlotKind::OtherMemory { key, .. } => {
                out.insert(key.clone());
            }
            SlotKind::Unseen => {}
        }
    }
}

/// Extracts the message's own `Id` from a validated `memory.message` key (`conv:33 || turn:33 || msg:33`).
fn message_own_id(key: &RowKey) -> Option<Id> {
    if key.table != TABLE_MESSAGE || key.key.len() != 99 {
        return None;
    }
    Id::from_stored(&key.key[66..99])
}

/// Checks whether a Talk turn's `kept` bytes prove a complete, unbroken turn:
/// - Empty `kept` on the turn and every message (synthetic non-Talk rows) returns `Some(false)`
///   meaning completion still requires a matching `View::scan`.
/// - Real `pack-talk` rows (non-empty `kept`) must decode cleanly on the turn header and every
///   message, carry an unbroken `parent` chain (`None` on order 0, `Some(prev_msg_id)` on each
///   later message), and carry `Some(Complete)` ONLY on the final message; returns `Some(true)`.
/// - Returns `None` if corrupt, incomplete, or broken.
fn talk_turn_kept_complete(turn: &TurnBody, keys: &[RowKey], kept_bytes: &[&[u8]]) -> Option<bool> {
    if keys.is_empty() || keys.len() != kept_bytes.len() {
        return None;
    }
    if turn.kept.is_empty() && kept_bytes.iter().all(|k| k.is_empty()) {
        return Some(false);
    }
    if form::decode::<WireTurnKept>(&turn.kept).is_err() {
        return None;
    }
    let mut ends = Vec::with_capacity(kept_bytes.len());
    let mut prev_id: Option<Id> = None;
    for (idx, (key, raw_kept)) in keys.iter().zip(kept_bytes).enumerate() {
        let msg_kept: WireMessageKept = form::decode(raw_kept).ok()?;
        let own_id = message_own_id(key)?;
        if idx == 0 {
            if msg_kept.parent.is_some() {
                return None;
            }
        } else if msg_kept.parent != prev_id {
            return None;
        }
        prev_id = Some(own_id);
        ends.push(msg_kept.end);
    }
    let (last, earlier) = ends.split_last()?;
    (*last == Some(WireTalkEnd::Complete)
        && earlier
            .iter()
            .all(|end| *end != Some(WireTalkEnd::Complete)))
    .then_some(true)
}

/// Inspects every key in `turns` through `call.view` once, classifying Talk message groups,
/// closed `loop.step` slots, and ordinary Memory rows.
pub(crate) fn inspect_vector(
    call: &Call<'_>,
    run: Id,
    turns: &[RowKey],
) -> Result<VectorView, Refusal> {
    validate_turns_keys(run, turns)?;
    let mut slots = Vec::with_capacity(turns.len());
    // Track contiguous Talk turn runs by `(conversation, turn)` to detect split turns and verify completeness.
    let mut talk_runs: BTreeMap<(ConversationId, TurnId), Vec<(usize, usize)>> = BTreeMap::new();
    let mut turn_bodies: BTreeMap<(ConversationId, TurnId), (RowKey, Id, TurnBody, u8)> =
        BTreeMap::new();
    let mut msg_kept_by_idx: BTreeMap<usize, Vec<u8>> = BTreeMap::new();

    for (idx, key) in turns.iter().enumerate() {
        if key.table == loop_step::STEP {
            slots.push(match read_closed_step(call, run, key) {
                Some(step) => SlotKind::ClosedStep(step),
                None => SlotKind::Unseen,
            });
            continue;
        }
        let Some(row) = call.view.get(key) else {
            slots.push(SlotKind::Unseen);
            continue;
        };
        if key.table == TABLE_MESSAGE {
            let Ok(msg) = row.read_in_form::<MessageBody>() else {
                slots.push(SlotKind::Unseen);
                continue;
            };
            if !fits_its_form(key, &row.body) {
                slots.push(SlotKind::Unseen);
                continue;
            }
            let msg_band = stamped_level(&TABLE_MESSAGE, &row.body).unwrap_or(level::SEALED);
            let pair = (msg.conversation, msg.turn);
            let turn_entry = if let Some(cached) = turn_bodies.get(&pair) {
                Some(cached.clone())
            } else {
                let tkey = turn_key(msg.conversation, msg.turn);
                call.view.get(&tkey).and_then(|trow| {
                    if !fits_its_form(&tkey, &trow.body) {
                        return None;
                    }
                    let tbody: TurnBody = trow.read_in_form().ok()?;
                    if tbody.conversation != msg.conversation {
                        return None;
                    }
                    let tband = stamped_level(&TABLE_TURN, &trow.body).unwrap_or(level::SEALED);
                    let val = (tkey, trow.version(), tbody, tband);
                    turn_bodies.insert(pair, val.clone());
                    Some(val)
                })
            };
            let Some((tkey, tver, tbody, tband)) = turn_entry else {
                slots.push(SlotKind::Unseen);
                continue;
            };
            let runs = talk_runs.entry(pair).or_default();
            if let Some(last) = runs.last_mut()
                && last.1 + 1 == idx
            {
                last.1 = idx;
            } else {
                runs.push((idx, idx));
            }
            msg_kept_by_idx.insert(idx, msg.kept);
            slots.push(SlotKind::TalkMessage(TalkMessageSlot {
                key: key.clone(),
                version: row.version(),
                conversation: msg.conversation,
                turn: msg.turn,
                turn_key: tkey,
                turn_version: tver,
                author: tbody.author,
                order: msg.order,
                text: msg.text,
                turn_text: tbody.text,
                msg_band,
                turn_band: tband,
                complete_group: None,
                group_band: msg_band.max(tband),
            }));
            continue;
        }
        if key.table == TABLE_RECORD {
            if let Some(body) = row
                .read_in_form::<RecordBody>()
                .ok()
                .or_else(|| row.read::<RecordBody>())
            {
                slots.push(SlotKind::Record {
                    key: key.clone(),
                    version: row.version(),
                    kind: row.kind,
                    text: body.text,
                    band: body.level,
                });
            } else {
                slots.push(SlotKind::OtherMemory {
                    key: key.clone(),
                    version: row.version(),
                    kind: row.kind,
                    band: level::UNSTAMPED,
                });
            }
            continue;
        }
        let band = single_memory_row_band(call.view, key, &row).unwrap_or(level::UNSTAMPED);
        slots.push(SlotKind::OtherMemory {
            key: key.clone(),
            version: row.version(),
            kind: row.kind,
            band,
        });
    }

    // Verify complete Talk turn groups: single contiguous run per `(conversation, turn)`,
    // contiguous `0..len` message ordinals, unbroken `parent` chain and final `End::Complete`
    // (works even when TALK-N8 hides sub-place rows from `View::scan`), plus `View::scan`
    // cross-check whenever `scan` serves rows for this turn (and required for synthetic rows).
    for ((conv, turn), runs) in talk_runs {
        if runs.len() != 1 {
            continue;
        }
        let (start, end) = runs[0];
        let Some((_, _, tbody, tband)) = turn_bodies.get(&(conv, turn)) else {
            continue;
        };
        let mut group_keys = Vec::with_capacity(end - start + 1);
        let mut group_kept: Vec<&[u8]> = Vec::with_capacity(end - start + 1);
        let mut group_band = *tband;
        let mut orders_ok = true;
        for (offset, idx) in (start..=end).enumerate() {
            let SlotKind::TalkMessage(msg) = &slots[idx] else {
                orders_ok = false;
                break;
            };
            if u32::try_from(offset).ok() != Some(msg.order) {
                orders_ok = false;
                break;
            }
            let Some(kept) = msg_kept_by_idx.get(&idx) else {
                orders_ok = false;
                break;
            };
            group_keys.push(msg.key.clone());
            group_kept.push(kept.as_slice());
            group_band = group_band.max(msg.msg_band);
        }
        if !orders_ok {
            continue;
        }
        let Some(proved_by_kept) = talk_turn_kept_complete(tbody, &group_keys, &group_kept) else {
            continue;
        };
        let prefix = [conv.0.to_stored(), turn.0.to_stored()].concat();
        let mut visible: Vec<(u32, RowKey, u8)> = Vec::new();
        let mut decode_failed = false;
        for (raw_key, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
            let mkey = RowKey::new(TABLE_MESSAGE, raw_key);
            if !fits_its_form(&mkey, &mrow.body) {
                decode_failed = true;
                break;
            }
            let Ok(mbody) = mrow.read_in_form::<MessageBody>() else {
                decode_failed = true;
                break;
            };
            if mbody.conversation != conv || mbody.turn != turn {
                continue;
            }
            let mband = stamped_level(&TABLE_MESSAGE, &mrow.body).unwrap_or(level::SEALED);
            visible.push((mbody.order, mkey, mband));
        }
        if decode_failed {
            continue;
        }
        if !visible.is_empty() {
            visible.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let contiguous_orders = visible
                .iter()
                .enumerate()
                .all(|(i, (ord, ..))| u32::try_from(i).ok() == Some(*ord));
            let expected_keys: Vec<&RowKey> = visible.iter().map(|(_, k, _)| k).collect();
            let actual_keys: Vec<&RowKey> = turns[start..=end].iter().collect();
            if !contiguous_orders || expected_keys != actual_keys {
                continue;
            }
            group_band = visible.iter().map(|(_, _, b)| *b).fold(group_band, u8::max);
        } else if !proved_by_kept {
            continue;
        }
        for slot in &mut slots[start..=end] {
            if let SlotKind::TalkMessage(msg) = slot {
                msg.complete_group = Some((start as u64, end as u64));
                msg.group_band = group_band;
            }
        }
    }

    Ok(VectorView { slots })
}

// ---------------------------------------------------------------------------------------------
// Lineage source resolution and sensitivity band calculation
// ---------------------------------------------------------------------------------------------

/// Resolves positional span keys into Memory content keys suitable for `written_from` in
/// `put_table_row` / `put_entity`:
/// - `loop.step` closed keys expand to their verified underlying Memory content sources (`sources_of`);
/// - `memory.message` keys keep the message key AND append its `memory.turn` header key;
/// - ordinary Memory content keys pass through unchanged.
/// Positional keys stay distinct in stored `PendingRow::sources` / `StubRow::sources`.
pub(crate) fn memory_sources_for_lineage(
    call: &Call<'_>,
    run: Id,
    positional: &[RowKey],
) -> Result<Vec<RowKey>, Refusal> {
    let mut out = Vec::with_capacity(positional.len());
    let mut push_unique = |key: RowKey| {
        if !out.contains(&key) {
            out.push(key);
        }
    };
    for key in positional {
        if key.table == loop_step::STEP {
            match parse_step_key(key) {
                Some((krun, _, StepHalf::Closed)) if krun == run => {}
                _ => {
                    return Err(Refusal::new(
                        words::INPUT_UNREADABLE,
                        "loop.step source must be a closed step key of this run",
                    ));
                }
            }
            let Some(verified) = read_closed_step(call, run, key) else {
                return Err(Refusal::new(
                    words::SOURCE_GONE,
                    "a closed loop.step source or its underlying memory source is not shown to this act",
                ));
            };
            for src in verified.memory_sources {
                push_unique(src.key);
            }
        } else if key.table == TABLE_MESSAGE {
            let Some(row) = call.view.get(key) else {
                return Err(Refusal::new(
                    words::SOURCE_GONE,
                    "a Talk message source is not shown to this act",
                ));
            };
            let Ok(msg) = row.read_in_form::<MessageBody>() else {
                return Err(unreadable("a Talk message source"));
            };
            if !fits_its_form(key, &row.body) {
                return Err(unreadable("a Talk message source"));
            }
            let tkey = turn_key(msg.conversation, msg.turn);
            let Some(trow) = call.view.get(&tkey) else {
                return Err(Refusal::new(
                    words::SOURCE_GONE,
                    "the parent Talk turn header of a message source is not shown to this act",
                ));
            };
            if !fits_its_form(&tkey, &trow.body) || trow.read_in_form::<TurnBody>().is_err() {
                return Err(unreadable(
                    "the parent Talk turn header of a message source",
                ));
            }
            push_unique(key.clone());
            push_unique(tkey);
        } else {
            push_unique(key.clone());
        }
    }
    Ok(out)
}

/// Reads the stamped band of one Memory content row (`Record`, `Entity`, `Claim`, `Edge`, or any
/// conversation table `memory.conversation`/`session`/`turn`/`message`).
pub(crate) fn single_memory_row_band(
    _view: &dyn View,
    key: &RowKey,
    row: &core_pack_api::rows::store::Row,
) -> Option<u8> {
    if KEPT_TABLES.contains(&key.table) {
        return Some(stamped_level(&key.table, &row.body).unwrap_or(level::SEALED));
    }
    match &key.table {
        table if table == &TABLE_RECORD => row
            .read_in_form::<RecordBody>()
            .ok()
            .or_else(|| row.read::<RecordBody>())
            .map(|body| body.level),
        table if table == &TABLE_ENTITY => row
            .read_in_form::<EntityBody>()
            .ok()
            .or_else(|| row.read::<EntityBody>())
            .map(|body| body.level),
        table if table == &TABLE_CLAIM => row
            .read_in_form::<ClaimBody>()
            .ok()
            .or_else(|| row.read::<ClaimBody>())
            .map(|body| body.level),
        table if table == &TABLE_EDGE => row
            .read_in_form::<EdgeBody>()
            .ok()
            .or_else(|| row.read::<EdgeBody>())
            .map(|body| body.level),
        _ => None,
    }
}

/// Like [`single_memory_row_band`], and for `memory.message` also verifies its parent `memory.turn`
/// header (failing closed to `None` if unreadable or absent) and returns the maximum band of both.
pub(crate) fn resolved_memory_row_band(
    view: &dyn View,
    key: &RowKey,
    row: &core_pack_api::rows::store::Row,
) -> Option<u8> {
    if key.table == TABLE_MESSAGE {
        if !fits_its_form(key, &row.body) {
            return None;
        }
        let msg: MessageBody = row.read_in_form().ok()?;
        let msg_band = stamped_level(&TABLE_MESSAGE, &row.body)?;
        let tkey = turn_key(msg.conversation, msg.turn);
        let trow = view.get(&tkey)?;
        if !fits_its_form(&tkey, &trow.body) {
            return None;
        }
        let turn_band = stamped_level(&TABLE_TURN, &trow.body)?;
        return Some(msg_band.max(turn_band));
    }
    single_memory_row_band(view, key, row)
}

/// Computes the highest sensitivity band across `rows`, failing closed on `SEALED`:
/// - Memory records, entities, claims, edges carry their stamped level;
/// - Talk conversation/session/turn/message rows use `stamped_level`, and a `memory.message` row
///   is maxed with its `memory.turn` header's stamped level (SEALED if unreadable or header absent);
/// - `loop.step` rows are never PUBLIC (at least `level::PRIVATE`), maxed with their `sources_of`
///   Memory rows (SEALED if any source is withheld or SEALED).
pub(crate) fn band_of_rows<'a>(
    call: &Call<'_>,
    rows: impl IntoIterator<Item = &'a RowKey>,
) -> Result<u8, Refusal> {
    let mut band: Option<u8> = None;
    for key in rows {
        let row_band = if key.table == loop_step::STEP {
            match call.view.get(key) {
                None => level::UNSTAMPED,
                Some(_) => match call.core.memory().sources_of(call.view, key) {
                    Some(sources) if sources.not_shown == 0 && !sources.shown.is_empty() => {
                        let mut step_band = level::PRIVATE;
                        for src in &sources.shown {
                            let src_band = call
                                .view
                                .get(src)
                                .and_then(|r| resolved_memory_row_band(call.view, src, &r))
                                .unwrap_or(level::SEALED);
                            step_band = step_band.max(src_band);
                        }
                        step_band
                    }
                    _ => level::SEALED,
                },
            }
        } else if key.table == TABLE_MESSAGE {
            match call.view.get(key) {
                None => level::UNSTAMPED,
                Some(row) => {
                    resolved_memory_row_band(call.view, key, &row).unwrap_or(level::SEALED)
                }
            }
        } else {
            call.view
                .get(key)
                .and_then(|row| single_memory_row_band(call.view, key, &row))
                .unwrap_or(level::UNSTAMPED)
        };
        band = Some(band.map_or(row_band, |b| b.max(row_band)));
    }
    let band = band.unwrap_or(level::UNSTAMPED);
    if band == level::SEALED {
        return Err(Refusal::new(
            words::SPAN_SEALED,
            "a row these words come from is sealed: a sealed row is sealed from everyone else, and nothing is written from it",
        ));
    }
    Ok(band)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    fn step_key(run: &Id, step: u64, half: StepHalf) -> RowKey {
        let mut key = run.to_stored().to_vec();
        key.extend_from_slice(b"/step/");
        key.extend_from_slice(&step.to_be_bytes());
        key.extend_from_slice(match half {
            StepHalf::Opened => b"/0",
            StepHalf::Closed => b"/1",
        });
        RowKey::new(loop_step::STEP, key)
    }

    #[test]
    fn open_step_and_wrong_run_keys_are_rejected_without_reading_store() {
        let run = Id::of(Purpose::new("test.seat_sources"), &[b"run-1"]);
        let other = Id::of(Purpose::new("test.seat_sources"), &[b"run-2"]);
        let closed = step_key(&run, 0, StepHalf::Closed);
        let opened = step_key(&run, 0, StepHalf::Opened);
        let foreign = step_key(&other, 0, StepHalf::Closed);
        assert!(validate_turns_keys(run, &[closed.clone()]).is_ok());
        assert_eq!(
            validate_turns_keys(run, &[closed.clone(), opened])
                .unwrap_err()
                .word,
            words::INPUT_UNREADABLE
        );
        assert_eq!(
            validate_turns_keys(run, &[foreign]).unwrap_err().word,
            words::INPUT_UNREADABLE
        );
        let msg = RowKey::new(TABLE_MESSAGE, vec![1u8; 99]);
        assert!(validate_turns_keys(run, &[msg.clone(), closed.clone()]).is_ok());
        assert_eq!(
            validate_turns_keys(run, &[closed, msg]).unwrap_err().word,
            words::INPUT_UNREADABLE
        );
    }

    #[test]
    fn talk_turn_kept_complete_rejects_missing_final_message_even_when_turn_header_is_complete() {
        use core_pack_api::rows::conversation::{MessageId, SessionId, message_key};
        use core_pack_api::rows::scope::Moment;

        let conv = ConversationId(Id::of(Purpose::new("test.talk"), &[b"conv"]));
        let turn_id = TurnId(Id::of(Purpose::new("test.talk"), &[b"turn"]));
        let room = Id::of(Purpose::new("test.talk"), &[b"room"]);
        let author = Id::of(Purpose::new("test.talk"), &[b"author"]);
        let session = SessionId(Id::of(Purpose::new("test.talk"), &[b"session"]));
        let m0_id = MessageId(Id::of(Purpose::new("test.talk"), &[b"m0"]));
        let m1_id = MessageId(Id::of(Purpose::new("test.talk"), &[b"m1"]));
        let m0_key = message_key(conv, turn_id, m0_id);
        let m1_key = message_key(conv, turn_id, m1_id);

        let make_turn = |kept: Vec<u8>| TurnBody {
            conversation: conv,
            session,
            author,
            at: Moment(1),
            follows: None,
            thread: None,
            text: String::new(),
            level: level::PUBLIC,
            kept,
        };
        let encode_turn_kept = |end: WireTalkEnd| {
            form::encode(&WireTurnKept {
                room,
                answers: None,
                addressed_to: Vec::new(),
                once_for: None,
                regenerates: None,
                asks_again: None,
                started_session: None,
                end,
                mark: None,
            })
            .unwrap()
        };
        let encode_msg_kept = |parent: Option<Id>, end: Option<WireTalkEnd>| {
            form::encode(&WireMessageKept {
                parent,
                answers: None,
                quote: None,
                end,
            })
            .unwrap()
        };

        let complete_turn = make_turn(encode_turn_kept(WireTalkEnd::Complete));
        let incomplete_turn = make_turn(encode_turn_kept(WireTalkEnd::Incomplete));
        let k0_none = encode_msg_kept(None, None);
        let k0_inc = encode_msg_kept(None, Some(WireTalkEnd::Incomplete));
        let k0_done = encode_msg_kept(None, Some(WireTalkEnd::Complete));
        let k1_done = encode_msg_kept(Some(m0_id.0), Some(WireTalkEnd::Complete));
        let k1_orphan = encode_msg_kept(None, Some(WireTalkEnd::Complete));

        assert_eq!(
            talk_turn_kept_complete(&complete_turn, &[m0_key.clone()], &[k0_done.as_slice()]),
            Some(true)
        );
        assert_eq!(
            talk_turn_kept_complete(
                &complete_turn,
                &[m0_key.clone(), m1_key.clone()],
                &[k0_none.as_slice(), k1_done.as_slice()],
            ),
            Some(true)
        );
        assert_eq!(
            talk_turn_kept_complete(
                &incomplete_turn,
                &[m0_key.clone(), m1_key.clone()],
                &[k0_inc.as_slice(), k1_done.as_slice()],
            ),
            Some(true)
        );
        // Missing final message (erased/withheld) or broken parent chain must fail closed.
        assert_eq!(
            talk_turn_kept_complete(&complete_turn, &[m0_key.clone()], &[k0_none.as_slice()]),
            None
        );
        assert_eq!(
            talk_turn_kept_complete(&incomplete_turn, &[m0_key.clone()], &[k0_inc.as_slice()]),
            None
        );
        assert_eq!(
            talk_turn_kept_complete(
                &complete_turn,
                &[m0_key.clone(), m1_key.clone()],
                &[k0_none.as_slice(), k1_orphan.as_slice()],
            ),
            None
        );
        assert_eq!(talk_turn_kept_complete(&complete_turn, &[], &[]), None);
        // Synthetic non-Talk rows with empty `kept` need scan corroboration (`Some(false)`).
        assert_eq!(
            talk_turn_kept_complete(&make_turn(Vec::new()), &[m0_key.clone()], &[&[]]),
            Some(false)
        );
        // Corrupt kept bytes and double-Complete fail closed.
        assert_eq!(
            talk_turn_kept_complete(&complete_turn, &[m0_key.clone()], &[&[0xff, 0xff]]),
            None
        );
        assert_eq!(
            talk_turn_kept_complete(
                &complete_turn,
                &[m0_key, m1_key],
                &[k0_done.as_slice(), k1_done.as_slice()],
            ),
            None
        );
    }

    proptest! {
        #[test]
        fn parse_step_key_roundtrips_run_step_and_half(
            step in any::<u64>(),
            is_closed in any::<bool>(),
        ) {
            let bytes = step.to_be_bytes();
            let run = Id::of(Purpose::new("test.seat_sources.prop"), &[bytes.as_slice()]);
            let half = if is_closed {
                StepHalf::Closed
            } else {
                StepHalf::Opened
            };
            let key = step_key(&run, step, half);
            prop_assert_eq!(parse_step_key(&key), Some((run, step, half)));
        }
    }
}
