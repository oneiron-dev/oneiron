//! `host-swarm-history`: the read-only timeline projector behind the Time Travel / Swarm History lens.
//!
//! It joins values a caller has already read under its own sight — Gate receipts
//! (`core_gate::types::Receipt`), talk turns (`forms_talk::TurnSeen` with optional exchange runs),
//! dispatch wakes and runs (`forms_dispatch::WakeShown` / `SeatRun`), artifact versions
//! (`forms_artifacts::VersionSeen`, paired with the artifact row key they were asked for) and
//! experiment verdicts (`forms_experiment_loop::VerdictShown`) — into one deterministic causal
//! snapshot: `events`, `clusters`, `edges`, plus `artifact_heads_at(T)` and
//! `experiment_heads_at(T)` queries. The wire shape is fixed by `CONTRACT.md` in this crate
//! (wire version 1); the TypeScript client must match it exactly.
//!
//! Why a host-layer crate: a core crate may not name a crate of published forms, and a pack may
//! name only `core-pack-api` plus forms crates, so neither can adapter on both the forms types
//! and the Gate receipt type. A host library can name both (the precedent is `host-door-client`,
//! a library of layer `host`; `host-node` reads `core_gate::types::Receipt` the same way here).
//! This crate declares no verb, links no pack and opens no endpoint: a future pack or host
//! adapter calls [`project`] with values it already read. Sight, Grant and Check-in decisions
//! stay outside; the projector only names fork/restore targets.
//!
//! Rules it keeps: no writes, no clock, no I/O, no threads. Output ordering is fully
//! deterministic for a given input slice order: events sort by `(at, id)`, duplicate event ids
//! keep the first occurrence, and every derived collection is sorted before it is returned.

use core_base::fingerprint::Id;
use core_decls::grant::HolderKind;
use core_gate::types::{Receipt, ReceiptEnd};
use core_rows::scope::Moment;
use core_rows::store::RowKey;
use forms_artifacts::VersionSeen;
use forms_dispatch::{MessageClass, RunRef, SeatRun, WakeShown};
use forms_experiment_loop::{AxisKind, VerdictShown, VerdictWord};
use forms_talk::{End, ExchangeKind, ExchangeRole, ExchangeRun, TurnMark, TurnSeen};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// The version of the wire contract in `CONTRACT.md`.
pub const TIMELINE_WIRE_VERSION: u8 = 1;

/// Exchange payload text is previewed up to this many Unicode scalar values.
const PREVIEW_CHARS: usize = 200;

// --- Wire types (CONTRACT.md section 2 and 3; serde names must stay snake_case) ---

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    GateReceipt,
    TalkTurn,
    DispatchWake,
    DispatchRun,
    ArtifactVersion,
    ExperimentVerdict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Marker {
    Promotion,
    Rollback,
    ArtifactVersion,
    ExperimentWinner,
    ExperimentLoser,
    JobEnd,
    HostEnded,
    Carried,
    Refused,
    Held,
    Voided,
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClusterKind {
    Room,
    Agent,
    Artifact,
    Campaign,
    Gate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Follows,
    Answers,
    Thread,
    Regenerates,
    StartedSession,
    WakeCause,
    CarriedWake,
    BeforeVersion,
    MadeFrom,
    CandidateVsIncumbent,
    ReceiptChanged,
    ReceiptOuter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptEndWire {
    Applied,
    Refused,
    Held,
    Dropped,
    IntentWritten,
    OutcomeRecorded,
    FirstCommit,
    Received,
    ReadLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HolderKindWire {
    Person,
    Machine,
    Pack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TalkEnd {
    Complete,
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TalkMark {
    JobEnd,
    Carried,
    HostEnded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageClassWire {
    Interrupt,
    Steer,
    FollowUp,
    Digest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictWordWire {
    Better,
    NotBetter,
    Tradeoff,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisKindWire {
    Primary,
    Floor,
    Cost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeRoleWire {
    External,
    Lead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeKindWire {
    Text,
    ToolCall,
    ToolResult,
    ImageRef,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RowKeyWire {
    pub table: String,
    pub key_hex: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateRefs {
    pub receipt: String,
    pub call: String,
    pub verb: String,
    pub word: Option<String>,
    pub end: ReceiptEndWire,
    pub actor_kind: HolderKindWire,
    pub for_whom: String,
    pub for_whom_kind: HolderKindWire,
    pub machine: String,
    pub place_world: String,
    pub changed: Vec<RowKeyWire>,
    pub outer_call: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangePartWire {
    pub kind: ExchangeKindWire,
    pub name: Option<String>,
    pub call_id: Option<String>,
    pub payload_preview: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeWire {
    pub role: ExchangeRoleWire,
    pub parts: Vec<ExchangePartWire>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TalkRefs {
    pub room: String,
    pub turn: String,
    pub session: String,
    pub author: String,
    pub follows: Option<String>,
    pub thread: Option<String>,
    pub answers: Option<String>,
    pub addressed_to: Vec<String>,
    pub regenerates: Option<String>,
    pub started_session: Option<String>,
    pub end: TalkEnd,
    pub mark: Option<TalkMark>,
    pub exchange: Vec<ExchangeWire>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchRefs {
    pub wake: Option<String>,
    pub agent: String,
    pub cause_kind: String,
    pub cause_row: Option<RowKeyWire>,
    pub cls: Option<MessageClassWire>,
    pub run_label: Option<String>,
    pub session: Option<String>,
    pub definition: Option<String>,
    pub run_id: Option<String>,
    pub child: Option<String>,
    pub carried_wakes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeFromWire {
    pub artifact: RowKeyWire,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRefs {
    pub artifact: RowKeyWire,
    pub version: u64,
    pub hash: String,
    pub bytes: u64,
    pub before: Option<u64>,
    pub made_from: Option<MadeFromWire>,
    pub name: String,
    pub media_type: String,
    pub archived: bool,
    pub writer: String,
    pub written: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisWire {
    pub name: String,
    pub kind: AxisKindWire,
    pub before_ppm: u32,
    pub after_ppm: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentRefs {
    pub campaign: String,
    pub verdict: String,
    pub candidate: String,
    pub incumbent: String,
    pub word: VerdictWordWire,
    pub voided: bool,
    pub target_filler: String,
    pub target_thing: RowKeyWire,
    pub goal: RowKeyWire,
    pub goal_revision: u64,
    pub axes: Vec<AxisWire>,
    pub cases: u32,
    pub scored: u32,
}

/// The per-kind reference block of a [`TimelineEvent`]. Serialized untagged: the
/// TypeScript side discriminates by `TimelineEvent.kind`, as fixed in CONTRACT.md.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EventRefs {
    Gate(GateRefs),
    Talk(TalkRefs),
    Dispatch(DispatchRefs),
    Artifact(ArtifactRefs),
    Experiment(ExperimentRefs),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEvent {
    pub id: String,
    pub kind: EventKind,
    pub at: u64,
    pub cluster_id: String,
    pub actor: Option<String>,
    pub title: String,
    pub summary: Option<String>,
    pub markers: Vec<Marker>,
    pub refs: EventRefs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineCluster {
    pub id: String,
    pub kind: ClusterKind,
    pub label: String,
    pub room: Option<String>,
    pub agent: Option<String>,
    pub artifact: Option<RowKeyWire>,
    pub campaign: Option<String>,
    pub machine: Option<String>,
    pub first_at: Option<u64>,
    pub last_at: Option<u64>,
    pub event_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEdge {
    pub id: String,
    pub kind: EdgeKind,
    pub from_event: Option<String>,
    pub to_event: Option<String>,
    pub from_cluster: String,
    pub to_cluster: String,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineMarkerRef {
    pub event_id: String,
    pub at: u64,
    pub kind: Marker,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InputCounts {
    pub receipts: u64,
    pub turns: u64,
    pub wakes: u64,
    pub runs: u64,
    pub artifact_versions: u64,
    pub verdicts: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineRange {
    pub from: Option<u64>,
    pub through: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineSnapshot {
    pub wire_version: u8,
    pub range: TimelineRange,
    pub input_counts: InputCounts,
    pub events: Vec<TimelineEvent>,
    pub clusters: Vec<TimelineCluster>,
    pub edges: Vec<TimelineEdge>,
    pub markers: Vec<TimelineMarkerRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactHead {
    pub artifact: RowKeyWire,
    pub version: u64,
    pub hash: String,
    pub name: String,
    pub media_type: String,
    pub archived: bool,
    pub writer: String,
    pub written: u64,
    pub event_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentHead {
    pub campaign: String,
    pub candidate: String,
    pub incumbent: String,
    pub word: VerdictWordWire,
    pub voided: bool,
    pub verdict: String,
    pub at: u64,
    pub event_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotAt {
    pub at: u64,
    pub events: Vec<TimelineEvent>,
    pub clusters: Vec<TimelineCluster>,
    pub edges: Vec<TimelineEdge>,
    pub artifact_heads: Vec<ArtifactHead>,
    pub experiment_heads: Vec<ExperimentHead>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactTarget {
    pub artifact: RowKeyWire,
    pub version: u64,
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkRestoreTarget {
    pub event_id: String,
    pub at: u64,
    pub artifact: Option<ArtifactTarget>,
}

// --- Inputs: actual engine read types, paired only where the actual shape forces it ---

/// One talk turn plus the exchange runs the caller was sighted for (`&[]` when none).
pub struct TurnInput<'a> {
    pub seen: &'a TurnSeen,
    pub exchange: &'a [ExchangeRun],
}

/// A wake does not repeat the agent named in the caller's `InboxArgs`.
pub struct WakeInput<'a> {
    pub shown: &'a WakeShown,
    pub agent: Id,
}

/// One dispatch run plus the moment the caller sighted or landed it (`SeatRun` carries none).
pub struct RunInput<'a> {
    pub run: &'a SeatRun,
    pub at: Moment,
}

/// The versions of one artifact (`VersionSeen` carries no artifact key of its own).
pub struct ArtifactVersions<'a> {
    pub artifact: &'a RowKey,
    pub versions: &'a [VersionSeen],
}

/// Every input of one projection. Slices are borrowed; the caller bounds them.
pub struct TimelineInputs<'a> {
    pub receipts: &'a [Receipt],
    pub turns: &'a [TurnInput<'a>],
    pub wakes: &'a [WakeInput<'a>],
    pub runs: &'a [RunInput<'a>],
    pub artifacts: &'a [ArtifactVersions<'a>],
    pub verdicts: &'a [VerdictShown],
}

impl<'a> TimelineInputs<'a> {
    pub fn empty() -> Self {
        TimelineInputs {
            receipts: &[],
            turns: &[],
            wakes: &[],
            runs: &[],
            artifacts: &[],
            verdicts: &[],
        }
    }
}

// --- Small helpers ---

fn id_hex(id: Id) -> String {
    id.to_hex()
}

fn rowkey_wire(key: &RowKey) -> RowKeyWire {
    RowKeyWire {
        table: key.table.as_str().to_owned(),
        key_hex: core_base::hex::encode(&key.key),
    }
}

fn rowkey_str(key: &RowKeyWire) -> String {
    format!("{}:{}", key.table, key.key_hex)
}

fn short12(hex: &str) -> String {
    hex.chars().take(12).collect()
}

fn payload_preview(payload: &str) -> String {
    payload.chars().take(PREVIEW_CHARS).collect()
}

fn marker_str(marker: Marker) -> &'static str {
    match marker {
        Marker::Promotion => "promotion",
        Marker::Rollback => "rollback",
        Marker::ArtifactVersion => "artifact_version",
        Marker::ExperimentWinner => "experiment_winner",
        Marker::ExperimentLoser => "experiment_loser",
        Marker::JobEnd => "job_end",
        Marker::HostEnded => "host_ended",
        Marker::Carried => "carried",
        Marker::Refused => "refused",
        Marker::Held => "held",
        Marker::Voided => "voided",
        Marker::Incomplete => "incomplete",
    }
}

fn edge_kind_str(kind: EdgeKind) -> &'static str {
    match kind {
        EdgeKind::Follows => "follows",
        EdgeKind::Answers => "answers",
        EdgeKind::Thread => "thread",
        EdgeKind::Regenerates => "regenerates",
        EdgeKind::StartedSession => "started_session",
        EdgeKind::WakeCause => "wake_cause",
        EdgeKind::CarriedWake => "carried_wake",
        EdgeKind::BeforeVersion => "before_version",
        EdgeKind::MadeFrom => "made_from",
        EdgeKind::CandidateVsIncumbent => "candidate_vs_incumbent",
        EdgeKind::ReceiptChanged => "receipt_changed",
        EdgeKind::ReceiptOuter => "receipt_outer",
    }
}

fn gate_end_str(end: ReceiptEndWire) -> &'static str {
    match end {
        ReceiptEndWire::Applied => "applied",
        ReceiptEndWire::Refused => "refused",
        ReceiptEndWire::Held => "held",
        ReceiptEndWire::Dropped => "dropped",
        ReceiptEndWire::IntentWritten => "intent_written",
        ReceiptEndWire::OutcomeRecorded => "outcome_recorded",
        ReceiptEndWire::FirstCommit => "first_commit",
        ReceiptEndWire::Received => "received",
        ReceiptEndWire::ReadLeft => "read_left",
    }
}

fn talk_end_str(end: TalkEnd) -> &'static str {
    match end {
        TalkEnd::Complete => "complete",
        TalkEnd::Incomplete => "incomplete",
    }
}

fn talk_mark_str(mark: TalkMark) -> &'static str {
    match mark {
        TalkMark::JobEnd => "job_end",
        TalkMark::Carried => "carried",
        TalkMark::HostEnded => "host_ended",
    }
}

fn message_class_str(cls: MessageClassWire) -> &'static str {
    match cls {
        MessageClassWire::Interrupt => "interrupt",
        MessageClassWire::Steer => "steer",
        MessageClassWire::FollowUp => "follow_up",
        MessageClassWire::Digest => "digest",
    }
}

fn verdict_word_str(word: VerdictWordWire) -> &'static str {
    match word {
        VerdictWordWire::Better => "better",
        VerdictWordWire::NotBetter => "not_better",
        VerdictWordWire::Tradeoff => "tradeoff",
        VerdictWordWire::Unknown => "unknown",
    }
}

fn finish_markers(mut markers: Vec<Marker>) -> Vec<Marker> {
    markers.sort_by_key(|marker| marker_str(*marker));
    markers.dedup();
    markers
}

// --- Enum mapping from the actual engine types ---

fn map_receipt_end(end: ReceiptEnd) -> ReceiptEndWire {
    match end {
        ReceiptEnd::Applied => ReceiptEndWire::Applied,
        ReceiptEnd::Refused => ReceiptEndWire::Refused,
        ReceiptEnd::Held => ReceiptEndWire::Held,
        ReceiptEnd::Dropped => ReceiptEndWire::Dropped,
        ReceiptEnd::IntentWritten => ReceiptEndWire::IntentWritten,
        ReceiptEnd::OutcomeRecorded => ReceiptEndWire::OutcomeRecorded,
        ReceiptEnd::FirstCommit => ReceiptEndWire::FirstCommit,
        ReceiptEnd::Received => ReceiptEndWire::Received,
        ReceiptEnd::ReadLeft => ReceiptEndWire::ReadLeft,
    }
}

fn map_holder_kind(kind: HolderKind) -> HolderKindWire {
    match kind {
        HolderKind::Person => HolderKindWire::Person,
        HolderKind::Machine => HolderKindWire::Machine,
        HolderKind::Pack => HolderKindWire::Pack,
    }
}

fn map_talk_end(end: End) -> TalkEnd {
    match end {
        End::Complete => TalkEnd::Complete,
        End::Incomplete => TalkEnd::Incomplete,
    }
}

fn map_talk_mark(mark: TurnMark) -> TalkMark {
    match mark {
        TurnMark::JobEnd => TalkMark::JobEnd,
        TurnMark::Carried => TalkMark::Carried,
        TurnMark::HostEnded => TalkMark::HostEnded,
    }
}

fn map_message_class(cls: MessageClass) -> MessageClassWire {
    match cls {
        MessageClass::Interrupt => MessageClassWire::Interrupt,
        MessageClass::Steer => MessageClassWire::Steer,
        MessageClass::FollowUp => MessageClassWire::FollowUp,
        MessageClass::Digest => MessageClassWire::Digest,
    }
}

fn map_verdict_word(word: VerdictWord) -> VerdictWordWire {
    match word {
        VerdictWord::Better => VerdictWordWire::Better,
        VerdictWord::NotBetter => VerdictWordWire::NotBetter,
        VerdictWord::Tradeoff => VerdictWordWire::Tradeoff,
        VerdictWord::Unknown => VerdictWordWire::Unknown,
    }
}

fn map_axis_kind(kind: AxisKind) -> AxisKindWire {
    match kind {
        AxisKind::Primary => AxisKindWire::Primary,
        AxisKind::Floor => AxisKindWire::Floor,
        AxisKind::Cost => AxisKindWire::Cost,
    }
}

// --- Adapters: one actual engine value in, one timeline event out ---

/// Promotion and rollback are marked only from the verb the Gate reported on the receipt:
/// promotion for exactly `lane.arm.promote` / `asr.adapter.promote`, rollback for exactly
/// `asr.adapter.back` or a verb with a dot-segment `rollback`. A talk `job_end`, an artifact
/// publish or an experiment advance never imply either marker (CONTRACT.md section 4).
fn verb_markers(verb: &str) -> Vec<Marker> {
    let mut markers = Vec::new();
    if verb == "lane.arm.promote" || verb == "asr.adapter.promote" {
        markers.push(Marker::Promotion);
    }
    if verb == "asr.adapter.back" || verb.split('.').any(|segment| segment == "rollback") {
        markers.push(Marker::Rollback);
    }
    markers
}

pub fn event_from_receipt(receipt: &Receipt) -> TimelineEvent {
    let end = map_receipt_end(receipt.end);
    let verb = receipt.verb.as_str().to_owned();
    let mut markers = if end == ReceiptEndWire::Applied {
        verb_markers(&verb)
    } else {
        Vec::new()
    };
    if end == ReceiptEndWire::Refused {
        markers.push(Marker::Refused);
    }
    if end == ReceiptEndWire::Held {
        markers.push(Marker::Held);
    }
    let summary = match &receipt.word {
        Some(word) => Some(word.as_str().to_owned()),
        None => Some(gate_end_str(end).to_owned()),
    };
    TimelineEvent {
        id: format!("gate_receipt:{}", receipt.id.id().to_hex()),
        kind: EventKind::GateReceipt,
        at: receipt.at.0,
        cluster_id: format!("gate:{}", id_hex(receipt.machine)),
        actor: Some(id_hex(receipt.actor.id)),
        title: verb.clone(),
        summary,
        markers: finish_markers(markers),
        refs: EventRefs::Gate(GateRefs {
            receipt: receipt.id.id().to_hex(),
            call: receipt.call.id().to_hex(),
            verb,
            word: receipt.word.as_ref().map(|word| word.as_str().to_owned()),
            end,
            actor_kind: map_holder_kind(receipt.actor.kind),
            for_whom: id_hex(receipt.for_whom.id),
            for_whom_kind: map_holder_kind(receipt.for_whom.kind),
            machine: id_hex(receipt.machine),
            place_world: id_hex(receipt.place.world),
            changed: receipt.changed.iter().map(rowkey_wire).collect(),
            outer_call: receipt.outer.map(|call| call.id().to_hex()),
        }),
    }
}

pub fn event_from_turn_seen(seen: &TurnSeen, exchange: &[ExchangeRun]) -> TimelineEvent {
    let row = &seen.row;
    let turn_hex = id_hex(seen.turn);
    let end = map_talk_end(seen.end);
    let mark = row.mark.map(map_talk_mark);
    let mut markers = Vec::new();
    match mark {
        Some(TalkMark::JobEnd) => markers.push(Marker::JobEnd),
        Some(TalkMark::Carried) => markers.push(Marker::Carried),
        Some(TalkMark::HostEnded) => markers.push(Marker::HostEnded),
        None => {}
    }
    if end == TalkEnd::Incomplete {
        markers.push(Marker::Incomplete);
    }
    let summary = match mark {
        Some(mark) => Some(talk_mark_str(mark).to_owned()),
        None => Some(talk_end_str(end).to_owned()),
    };
    let exchange_wire = exchange
        .iter()
        .map(|run| ExchangeWire {
            role: match run.role {
                ExchangeRole::External => ExchangeRoleWire::External,
                ExchangeRole::Lead => ExchangeRoleWire::Lead,
            },
            parts: run
                .parts
                .iter()
                .map(|part| ExchangePartWire {
                    kind: match part.kind {
                        ExchangeKind::Text => ExchangeKindWire::Text,
                        ExchangeKind::ToolCall => ExchangeKindWire::ToolCall,
                        ExchangeKind::ToolResult => ExchangeKindWire::ToolResult,
                        ExchangeKind::ImageRef => ExchangeKindWire::ImageRef,
                    },
                    name: part.name.clone(),
                    call_id: part.call_id.clone(),
                    payload_preview: Some(payload_preview(&part.payload)),
                })
                .collect(),
        })
        .collect();
    TimelineEvent {
        id: format!("talk_turn:{turn_hex}"),
        kind: EventKind::TalkTurn,
        at: row.at.0,
        cluster_id: format!("room:{}", id_hex(row.room)),
        actor: Some(id_hex(row.author)),
        title: format!("turn {}", short12(&turn_hex)),
        summary,
        markers: finish_markers(markers),
        refs: EventRefs::Talk(TalkRefs {
            room: id_hex(row.room),
            turn: turn_hex,
            session: id_hex(row.session),
            author: id_hex(row.author),
            follows: row.follows.map(id_hex),
            thread: row.thread.map(id_hex),
            answers: row.answers.map(id_hex),
            addressed_to: row.addressed_to.iter().map(|id| id_hex(*id)).collect(),
            regenerates: row.regenerates.map(id_hex),
            started_session: row.started_session.map(id_hex),
            end,
            mark,
            exchange: exchange_wire,
        }),
    }
}

pub fn event_from_wake(wake: &WakeShown, agent: Id) -> TimelineEvent {
    let cls = map_message_class(wake.class);
    TimelineEvent {
        id: format!("dispatch_wake:{}", id_hex(wake.wake)),
        kind: EventKind::DispatchWake,
        at: wake.at.0,
        cluster_id: format!("agent:{}", id_hex(agent)),
        actor: Some(id_hex(agent)),
        title: wake.cause.kind.as_str().to_owned(),
        summary: Some(message_class_str(cls).to_owned()),
        markers: Vec::new(),
        refs: EventRefs::Dispatch(DispatchRefs {
            wake: Some(id_hex(wake.wake)),
            agent: id_hex(agent),
            cause_kind: wake.cause.kind.as_str().to_owned(),
            cause_row: Some(rowkey_wire(&wake.cause.row)),
            cls: Some(cls),
            run_label: None,
            session: None,
            definition: None,
            run_id: None,
            child: None,
            carried_wakes: Vec::new(),
        }),
    }
}

pub fn run_label(run: &SeatRun) -> String {
    match &run.run {
        RunRef::OfAgent { n, .. } => format!("agent-{n}"),
        RunRef::Child { child, .. } => format!("child-{}", short12(&id_hex(*child))),
    }
}

pub fn event_from_run(run: &SeatRun, at: Moment) -> TimelineEvent {
    let label = run_label(run);
    let agent_hex = id_hex(run.agent);
    TimelineEvent {
        id: format!("dispatch_run:{}", id_hex(run.id)),
        kind: EventKind::DispatchRun,
        at: at.0,
        cluster_id: format!("agent:{agent_hex}"),
        actor: Some(agent_hex),
        title: format!("run {label}"),
        summary: None,
        markers: Vec::new(),
        refs: EventRefs::Dispatch(DispatchRefs {
            wake: None,
            agent: id_hex(run.agent),
            cause_kind: String::new(),
            cause_row: None,
            cls: None,
            run_label: Some(label),
            session: None,
            definition: run.child.as_ref().map(|child| id_hex(child.definition)),
            run_id: Some(id_hex(run.id)),
            child: match &run.run {
                RunRef::Child { child, .. } => Some(id_hex(*child)),
                RunRef::OfAgent { .. } => None,
            },
            carried_wakes: run.wakes.iter().map(|wake| id_hex(wake.wake)).collect(),
        }),
    }
}

pub fn event_from_artifact_version(artifact: &RowKey, version: &VersionSeen) -> TimelineEvent {
    let artifact_wire = rowkey_wire(artifact);
    TimelineEvent {
        id: format!(
            "artifact_version:{}:v{}",
            rowkey_str(&artifact_wire),
            version.number
        ),
        kind: EventKind::ArtifactVersion,
        at: version.written.0,
        cluster_id: format!("artifact:{}", rowkey_str(&artifact_wire)),
        actor: Some(id_hex(version.writer)),
        title: version.name.clone(),
        summary: Some(version.media_type.clone()),
        markers: vec![Marker::ArtifactVersion],
        refs: EventRefs::Artifact(ArtifactRefs {
            artifact: artifact_wire,
            version: version.number,
            hash: version.hash.to_hex(),
            bytes: version.bytes,
            before: version.before,
            made_from: version.made_from.as_ref().map(|made| MadeFromWire {
                artifact: rowkey_wire(&made.artifact),
                version: made.version,
            }),
            name: version.name.clone(),
            media_type: version.media_type.clone(),
            archived: version.archived,
            writer: id_hex(version.writer),
            written: version.written.0,
        }),
    }
}

pub fn event_from_verdict(verdict: &VerdictShown) -> TimelineEvent {
    let campaign_hex = id_hex(verdict.campaign);
    let word = map_verdict_word(verdict.word);
    let mut markers = Vec::new();
    if verdict.voided {
        markers.push(Marker::Voided);
    } else if word == VerdictWordWire::Better {
        markers.push(Marker::ExperimentWinner);
    } else {
        markers.push(Marker::ExperimentLoser);
    }
    TimelineEvent {
        id: format!("experiment_verdict:{}", id_hex(verdict.verdict)),
        kind: EventKind::ExperimentVerdict,
        at: verdict.at.0,
        cluster_id: format!("campaign:{campaign_hex}"),
        actor: None,
        title: format!("verdict {}", verdict_word_str(word)),
        summary: Some(short12(&campaign_hex)),
        markers: finish_markers(markers),
        refs: EventRefs::Experiment(ExperimentRefs {
            campaign: campaign_hex,
            verdict: id_hex(verdict.verdict),
            candidate: core_base::hex::encode(&verdict.candidate),
            incumbent: core_base::hex::encode(&verdict.incumbent),
            word,
            voided: verdict.voided,
            target_filler: verdict.target.filler.as_str().to_owned(),
            target_thing: rowkey_wire(&verdict.target.thing),
            goal: rowkey_wire(&verdict.goal),
            goal_revision: verdict.goal_revision,
            axes: verdict
                .axes
                .iter()
                .map(|axis| AxisWire {
                    name: axis.name.clone(),
                    kind: map_axis_kind(axis.kind),
                    before_ppm: axis.before,
                    after_ppm: axis.after,
                })
                .collect(),
            cases: verdict.cases,
            scored: verdict.scored,
        }),
    }
}

// --- Clusters ---

fn build_clusters(events: &[TimelineEvent]) -> Vec<TimelineCluster> {
    let mut clusters: BTreeMap<String, TimelineCluster> = BTreeMap::new();
    let mut artifact_best: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for event in events {
        let cluster =
            clusters
                .entry(event.cluster_id.clone())
                .or_insert_with(|| match &event.refs {
                    EventRefs::Gate(refs) => TimelineCluster {
                        id: event.cluster_id.clone(),
                        kind: ClusterKind::Gate,
                        label: format!("gate {}", short12(&refs.machine)),
                        room: None,
                        agent: None,
                        artifact: None,
                        campaign: None,
                        machine: Some(refs.machine.clone()),
                        first_at: None,
                        last_at: None,
                        event_count: 0,
                    },
                    EventRefs::Talk(refs) => TimelineCluster {
                        id: event.cluster_id.clone(),
                        kind: ClusterKind::Room,
                        label: format!("room {}", short12(&refs.room)),
                        room: Some(refs.room.clone()),
                        agent: None,
                        artifact: None,
                        campaign: None,
                        machine: None,
                        first_at: None,
                        last_at: None,
                        event_count: 0,
                    },
                    EventRefs::Dispatch(refs) => TimelineCluster {
                        id: event.cluster_id.clone(),
                        kind: ClusterKind::Agent,
                        label: format!("agent {}", short12(&refs.agent)),
                        room: None,
                        agent: Some(refs.agent.clone()),
                        artifact: None,
                        campaign: None,
                        machine: None,
                        first_at: None,
                        last_at: None,
                        event_count: 0,
                    },
                    EventRefs::Artifact(refs) => TimelineCluster {
                        id: event.cluster_id.clone(),
                        kind: ClusterKind::Artifact,
                        label: refs.name.clone(),
                        room: None,
                        agent: None,
                        artifact: Some(refs.artifact.clone()),
                        campaign: None,
                        machine: None,
                        first_at: None,
                        last_at: None,
                        event_count: 0,
                    },
                    EventRefs::Experiment(refs) => TimelineCluster {
                        id: event.cluster_id.clone(),
                        kind: ClusterKind::Campaign,
                        label: format!("campaign {}", short12(&refs.campaign)),
                        room: None,
                        agent: None,
                        artifact: None,
                        campaign: Some(refs.campaign.clone()),
                        machine: None,
                        first_at: None,
                        last_at: None,
                        event_count: 0,
                    },
                });
        cluster.first_at = Some(match cluster.first_at {
            Some(first) => first.min(event.at),
            None => event.at,
        });
        cluster.last_at = Some(match cluster.last_at {
            Some(last) => last.max(event.at),
            None => event.at,
        });
        cluster.event_count += 1;
        if let EventRefs::Artifact(refs) = &event.refs {
            let key = (refs.written, refs.version);
            let best = artifact_best.entry(event.cluster_id.clone()).or_insert(key);
            if key > *best {
                *best = key;
                cluster.label = refs.name.clone();
            }
        }
    }
    clusters.into_values().collect()
}

// --- Edges ---

/// Both the edge token and the optional event id come from the same endpoint.
/// An external reference names a key, never an event the caller didn't supply.
struct Endpoint<'a> {
    token: Cow<'a, str>,
    event: Option<&'a str>,
    cluster: &'a str,
}

impl<'a> Endpoint<'a> {
    fn event(event: &'a TimelineEvent) -> Self {
        Self {
            token: Cow::Borrowed(&event.id),
            event: Some(&event.id),
            cluster: &event.cluster_id,
        }
    }

    fn external(key: impl std::fmt::Display, cluster: &'a str) -> Self {
        Self {
            token: Cow::Owned(format!("ext:{key}")),
            event: None,
            cluster,
        }
    }
}

fn edge(kind: EdgeKind, from: Endpoint<'_>, to: Endpoint<'_>, at: u64) -> TimelineEdge {
    TimelineEdge {
        id: format!("{}:{}->{}", edge_kind_str(kind), from.token, to.token),
        kind,
        from_event: from.event.map(str::to_owned),
        to_event: to.event.map(str::to_owned),
        from_cluster: from.cluster.to_owned(),
        to_cluster: to.cluster.to_owned(),
        at,
    }
}

fn build_edges(events: &[TimelineEvent]) -> Vec<TimelineEdge> {
    let mut turns = BTreeMap::new();
    let mut calls = BTreeMap::new();
    let mut wakes = BTreeMap::new();
    let mut versions = BTreeMap::new();
    let mut artifacts = BTreeMap::new();
    for event in events {
        match &event.refs {
            EventRefs::Talk(refs) => {
                turns.insert(&refs.turn, event);
            }
            EventRefs::Gate(refs) => {
                calls.entry(&refs.call).or_insert(event);
            }
            EventRefs::Dispatch(refs) => {
                if let Some(wake) = &refs.wake {
                    wakes.insert(wake, event);
                }
            }
            EventRefs::Artifact(refs) => {
                versions.insert((&refs.artifact, refs.version), event);
                artifacts.insert(&refs.artifact, event.cluster_id.as_str());
            }
            EventRefs::Experiment(_) => {}
        }
    }

    let mut candidates = BTreeMap::new();
    let mut out = Vec::new();
    for event in events {
        let here = || Endpoint::event(event);
        let external = |key: &str| Endpoint::external(key, &event.cluster_id);
        let row = |key: &RowKeyWire| {
            let cluster = artifacts.get(key).copied().unwrap_or(&event.cluster_id);
            Endpoint::external(format_args!("row:{}:{}", key.table, key.key_hex), cluster)
        };
        let version = |key: &RowKeyWire, number| {
            versions
                .get(&(key, number))
                .copied()
                .map(Endpoint::event)
                .unwrap_or_else(|| {
                    let cluster = artifacts.get(key).copied().unwrap_or(&event.cluster_id);
                    Endpoint::external(
                        format_args!("{}:{}:v{number}", key.table, key.key_hex),
                        cluster,
                    )
                })
        };
        match &event.refs {
            EventRefs::Talk(refs) => {
                for (kind, id) in [
                    (EdgeKind::Follows, refs.follows.as_ref()),
                    (
                        EdgeKind::Thread,
                        refs.thread.as_ref().filter(|root| *root != &refs.turn),
                    ),
                    (EdgeKind::Regenerates, refs.regenerates.as_ref()),
                ] {
                    if let Some(id) = id {
                        let source = turns
                            .get(id)
                            .copied()
                            .map(Endpoint::event)
                            .unwrap_or_else(|| external(id));
                        out.push(edge(kind, source, here(), event.at));
                    }
                }
                if let Some(answers) = &refs.answers {
                    out.push(edge(EdgeKind::Answers, here(), external(answers), event.at));
                }
                if let Some(session) = &refs.started_session {
                    out.push(edge(
                        EdgeKind::StartedSession,
                        here(),
                        external(session),
                        event.at,
                    ));
                }
            }
            EventRefs::Dispatch(refs) => {
                for wake in &refs.carried_wakes {
                    let source = wakes
                        .get(wake)
                        .copied()
                        .map(Endpoint::event)
                        .unwrap_or_else(|| external(wake));
                    out.push(edge(EdgeKind::CarriedWake, source, here(), event.at));
                }
                if let Some(cause_row) = &refs.cause_row {
                    out.push(edge(EdgeKind::WakeCause, row(cause_row), here(), event.at));
                }
            }
            EventRefs::Artifact(refs) => {
                if let Some(before) = refs.before {
                    let source = version(&refs.artifact, before);
                    out.push(edge(EdgeKind::BeforeVersion, source, here(), event.at));
                }
                if let Some(made) = &refs.made_from {
                    let source = version(&made.artifact, made.version);
                    out.push(edge(EdgeKind::MadeFrom, source, here(), event.at));
                }
            }
            EventRefs::Experiment(refs) => {
                // Only a preceding comparison in this campaign can supply the incumbent.
                let target = candidates
                    .get(&(&refs.campaign, &refs.incumbent))
                    .copied()
                    .map(Endpoint::event)
                    .unwrap_or_else(|| external(&refs.incumbent));
                out.push(edge(
                    EdgeKind::CandidateVsIncumbent,
                    here(),
                    target,
                    event.at,
                ));
                candidates.insert((&refs.campaign, &refs.candidate), event);
            }
            EventRefs::Gate(refs) => {
                for changed in &refs.changed {
                    out.push(edge(
                        EdgeKind::ReceiptChanged,
                        here(),
                        row(changed),
                        event.at,
                    ));
                }
                if let Some(outer) = &refs.outer_call {
                    let source = calls
                        .get(outer)
                        .copied()
                        .map(Endpoint::event)
                        .unwrap_or_else(|| external(outer));
                    out.push(edge(EdgeKind::ReceiptOuter, source, here(), event.at));
                }
            }
        }
    }
    out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
    out.dedup_by(|a, b| a.at == b.at && a.id == b.id);
    out
}

fn build_markers(events: &[TimelineEvent]) -> Vec<TimelineMarkerRef> {
    let mut out = Vec::new();
    for event in events {
        for marker in &event.markers {
            out.push(TimelineMarkerRef {
                event_id: event.id.clone(),
                at: event.at,
                kind: *marker,
                label: marker_str(*marker).to_owned(),
            });
        }
    }
    out.sort_by(|a, b| {
        a.at.cmp(&b.at)
            .then_with(|| a.event_id.cmp(&b.event_id))
            .then_with(|| a.label.cmp(&b.label))
    });
    out
}

// --- The projection and its at-T queries ---

/// Project already-read values into one deterministic causal snapshot (CONTRACT.md).
/// Duplicate event ids keep the first occurrence in input order (receipts, then turns,
/// then wakes, then runs, then artifact versions, then verdicts); counts still report
/// every handed-in item.
pub fn project(inputs: &TimelineInputs) -> TimelineSnapshot {
    let mut artifact_versions: u64 = 0;
    for group in inputs.artifacts {
        artifact_versions += group.versions.len() as u64;
    }
    let input_counts = InputCounts {
        receipts: inputs.receipts.len() as u64,
        turns: inputs.turns.len() as u64,
        wakes: inputs.wakes.len() as u64,
        runs: inputs.runs.len() as u64,
        artifact_versions,
        verdicts: inputs.verdicts.len() as u64,
    };

    let mut by_id: BTreeMap<String, TimelineEvent> = BTreeMap::new();
    for receipt in inputs.receipts {
        let event = event_from_receipt(receipt);
        by_id.entry(event.id.clone()).or_insert(event);
    }
    for turn in inputs.turns {
        let event = event_from_turn_seen(turn.seen, turn.exchange);
        by_id.entry(event.id.clone()).or_insert(event);
    }
    for wake in inputs.wakes {
        let event = event_from_wake(wake.shown, wake.agent);
        by_id.entry(event.id.clone()).or_insert(event);
    }
    for run in inputs.runs {
        let event = event_from_run(run.run, run.at);
        by_id.entry(event.id.clone()).or_insert(event);
    }
    for group in inputs.artifacts {
        for version in group.versions {
            let event = event_from_artifact_version(group.artifact, version);
            by_id.entry(event.id.clone()).or_insert(event);
        }
    }
    for verdict in inputs.verdicts {
        let event = event_from_verdict(verdict);
        by_id.entry(event.id.clone()).or_insert(event);
    }

    let mut events: Vec<TimelineEvent> = by_id.into_values().collect();
    events.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
    let range = TimelineRange {
        from: events.first().map(|event| event.at),
        through: events.last().map(|event| event.at),
    };
    let clusters = build_clusters(&events);
    let edges = build_edges(&events);
    let markers = build_markers(&events);
    TimelineSnapshot {
        wire_version: TIMELINE_WIRE_VERSION,
        range,
        input_counts,
        events,
        clusters,
        edges,
        markers,
    }
}

/// The artifact head at `t` per artifact: the greatest `(written, version)` not after `t`.
/// Archived versions are kept as heads, flagged on the head itself.
pub fn artifact_heads_at(events: &[TimelineEvent], t: u64) -> Vec<ArtifactHead> {
    let mut by_artifact: BTreeMap<&RowKeyWire, ArtifactHead> = BTreeMap::new();
    for event in events {
        if event.at > t {
            continue;
        }
        if let EventRefs::Artifact(refs) = &event.refs {
            let key = &refs.artifact;
            let head = ArtifactHead {
                artifact: refs.artifact.clone(),
                version: refs.version,
                hash: refs.hash.clone(),
                name: refs.name.clone(),
                media_type: refs.media_type.clone(),
                archived: refs.archived,
                writer: refs.writer.clone(),
                written: refs.written,
                event_id: event.id.clone(),
            };
            match by_artifact.get(key) {
                Some(current)
                    if (refs.written, refs.version) <= (current.written, current.version) => {}
                _ => {
                    by_artifact.insert(key, head);
                }
            }
        }
    }
    by_artifact.into_values().collect()
}

/// The experiment head at `t` per campaign: the latest verdict not after `t`
/// (ties break by the greater event id). A voided latest verdict is the head.
pub fn experiment_heads_at(events: &[TimelineEvent], t: u64) -> Vec<ExperimentHead> {
    let mut by_campaign: BTreeMap<String, ExperimentHead> = BTreeMap::new();
    for event in events {
        if event.at > t {
            continue;
        }
        if let EventRefs::Experiment(refs) = &event.refs {
            let head = ExperimentHead {
                campaign: refs.campaign.clone(),
                candidate: refs.candidate.clone(),
                incumbent: refs.incumbent.clone(),
                word: refs.word,
                voided: refs.voided,
                verdict: refs.verdict.clone(),
                at: event.at,
                event_id: event.id.clone(),
            };
            match by_campaign.get(&refs.campaign) {
                Some(current)
                    if (event.at, event.id.as_str()) <= (current.at, current.event_id.as_str()) => {
                }
                _ => {
                    by_campaign.insert(refs.campaign.clone(), head);
                }
            }
        }
    }
    by_campaign.into_values().collect()
}

/// Everything the lens shows at moment `t`: events, clusters and edges not after `t`,
/// with cluster counts recomputed up to `t`, plus both heads at `t`.
pub fn snapshot_at(snapshot: &TimelineSnapshot, t: u64) -> SnapshotAt {
    let events: Vec<TimelineEvent> = snapshot
        .events
        .iter()
        .filter(|event| event.at <= t)
        .cloned()
        .collect();
    let clusters = build_clusters(&events);
    // Resolve references only against what was visible then.
    let edges = build_edges(&events);
    SnapshotAt {
        at: t,
        artifact_heads: artifact_heads_at(&events, t),
        experiment_heads: experiment_heads_at(&events, t),
        events,
        clusters,
        edges,
    }
}

impl TimelineSnapshot {
    /// [`snapshot_at`] as a method.
    pub fn at(&self, t: u64) -> SnapshotAt {
        snapshot_at(self, t)
    }
}

/// Names the fork/restore target for one event already in the snapshot, or `None` when the
/// event id is not there. Naming a target grants nothing: Grant/Check-in gating stays with
/// the caller.
pub fn fork_restore_target(
    snapshot: &TimelineSnapshot,
    event_id: &str,
) -> Option<ForkRestoreTarget> {
    let event = snapshot.events.iter().find(|event| event.id == event_id)?;
    let artifact = match &event.refs {
        EventRefs::Artifact(refs) => Some(ArtifactTarget {
            artifact: refs.artifact.clone(),
            version: refs.version,
            hash: refs.hash.clone(),
        }),
        _ => None,
    };
    Some(ForkRestoreTarget {
        event_id: event.id.clone(),
        at: event.at,
        artifact,
    })
}
