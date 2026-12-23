//! The pack's rows, the inputs and outputs of its verbs (the `args` inside the core's frame; postcard) and the
//! forms of its three ports (postcard). The core reads none of them. A row is stored in the form that names its
//! fields, so a later field with a default reads the rows written before it.
//!
//! A machine, a line, a hold and a provider account are plain ids of other notions' things.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("gpu.form.nothing");
    pub const WORKLOAD_PIN: Name = Name::new("gpu.form.workload_pin");
    pub const WORKLOAD_REF: Name = Name::new("gpu.form.workload_ref");
    pub const WORKLOAD_SEEN: Name = Name::new("gpu.form.workload_seen");
    pub const JOB_TICKET: Name = Name::new("gpu.form.job_ticket");
    pub const TICKET_ID: Name = Name::new("gpu.form.ticket_id");
    pub const TICKET_SEEN: Name = Name::new("gpu.form.ticket_seen");
    pub const REDEMPTION: Name = Name::new("gpu.form.redemption");
    pub const BOUND_ORDER: Name = Name::new("gpu.form.bound_order");
    pub const PLACE_ARGS: Name = Name::new("gpu.form.place_args");
    pub const ORDER_QUERY: Name = Name::new("gpu.form.order_query");
    pub const ORDER_REF: Name = Name::new("gpu.form.order_ref");
    pub const ORDER_SEEN: Name = Name::new("gpu.form.order_seen");
    pub const CALLER_KEY: Name = Name::new("gpu.form.caller_key");
    pub const ORDER_FOUND: Name = Name::new("gpu.form.order_found");
    pub const CANCEL_ARGS: Name = Name::new("gpu.form.cancel_args");
    pub const STEER_ARGS: Name = Name::new("gpu.form.steer_args");
    pub const STEER_OUTCOME: Name = Name::new("gpu.form.steer_outcome");
    pub const ORDER_OUTCOME: Name = Name::new("gpu.form.order_outcome");
    pub const ORDERS_SEEN: Name = Name::new("gpu.form.orders_seen");
    pub const ADMISSION_ARGS: Name = Name::new("gpu.form.admission_args");
    pub const LANE_ADMISSION: Name = Name::new("gpu.form.lane_admission");
    pub const MACHINES_SEEN: Name = Name::new("gpu.form.machines_seen");
    pub const OUTPUT_ASK: Name = Name::new("gpu.form.output_ask");
    pub const OUTPUTS_SEEN: Name = Name::new("gpu.form.outputs_seen");
    pub const ATTEMPT_REF: Name = Name::new("gpu.form.attempt_ref");
    pub const RENT_ARGS: Name = Name::new("gpu.form.rent_args");
    pub const BOX_REF: Name = Name::new("gpu.form.box_ref");
    pub const BOX_OUTCOME: Name = Name::new("gpu.form.box_outcome");
    pub const BOX_QUOTE: Name = Name::new("gpu.form.box_quote");
    pub const MACHINE_REF: Name = Name::new("gpu.form.machine_ref");
    pub const PASS_REPORT: Name = Name::new("gpu.form.pass_report");
    pub const SCOPE_FACTS: Name = Name::new("gpu.form.scope_facts");
    pub const SCOPE_LAUNCH: Name = Name::new("gpu.form.scope_launch");
    pub const SCOPE_KEY: Name = Name::new("gpu.form.scope_key");
    pub const SCOPE_STATE: Name = Name::new("gpu.form.scope_state");
    pub const SCOPE_SIGNAL: Name = Name::new("gpu.form.scope_signal");
    pub const SCOPE_OUTPUT_ASK: Name = Name::new("gpu.form.scope_output_ask");
    pub const SCOPE_OUTPUT_BYTES: Name = Name::new("gpu.form.scope_output_bytes");
    pub const RENT_QUOTE_ASK: Name = Name::new("gpu.form.rent_quote_ask");
    pub const RENT_TERMS: Name = Name::new("gpu.form.rent_terms");
    pub const RENT_UP: Name = Name::new("gpu.form.rent_up");
    pub const RENT_DOWN: Name = Name::new("gpu.form.rent_down");
    pub const RENT_LOOK_UP: Name = Name::new("gpu.form.rent_look_up");
    pub const UP_TOLD: Name = Name::new("gpu.form.up_told");
    pub const RENT_REPORT: Name = Name::new("gpu.form.rent_report");
    pub const UNKNOWN_BOX: Name = Name::new("gpu.form.unknown_box");
    pub const UNKNOWN_BOXES: Name = Name::new("gpu.form.unknown_boxes");
    pub const RENT_STATE: Name = Name::new("gpu.form.rent_state");
    pub const SLOT_ASK: Name = Name::new("gpu.form.slot_ask");
    pub const SLOT_ANSWER: Name = Name::new("gpu.form.slot_answer");
    pub const END_EVIDENCE: Name = Name::new("gpu.form.end_evidence");
    pub const COST: Name = Name::new("gpu.form.cost");
    pub const FINISH: Name = Name::new("gpu.form.finish");
    pub const RESULT_RECORD: Name = Name::new("gpu.form.result_record");
    pub const RESULT_SEEN: Name = Name::new("gpu.form.result_seen");
    pub const REPORT_FOUND: Name = Name::new("gpu.form.report_found");
    pub const DELIVERY: Name = Name::new("gpu.form.delivery");
    pub const ORDER_STATUS_SEEN: Name = Name::new("gpu.form.order_status_seen");
    pub const REPORT_PAGE_ASK: Name = Name::new("gpu.form.report_page_ask");
    pub const REPORT_PAGE_SEEN: Name = Name::new("gpu.form.report_page_seen");
    pub const REPORT_INTAKE: Name = Name::new("gpu.form.report_intake");
    pub const REPORT_ACK: Name = Name::new("gpu.form.report_ack");
    pub const REPORT_HANDOVER: Name = Name::new("gpu.form.report_handover");
    pub const REPORT_ID: Name = Name::new("gpu.form.report_id");
}

// ---- The typed request ----

/// What one attempt of an order needs of a machine. An order that claims threads and memory and no device is an
/// ordinary order: nothing here assumes a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Request {
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub devices: Vec<DeviceClaim>,
    /// The tools the machine must have, each by its name and, when it matters, its version.
    pub tools: Vec<Tool>,
    /// The attempt takes the machine to itself: nothing else runs there while it does (a timing job).
    pub whole_machine: bool,
}

/// Devices of one kind an attempt claims.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceClaim {
    /// The device's kind by name (`gpu`, `npu`); no vendor is named.
    pub kind: Name,
    pub count: u32,
    /// The least device memory; 0 takes any.
    pub memory_mib: u64,
    /// Each must be among the device's features.
    pub features: Vec<String>,
    pub sharing: Sharing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sharing {
    Exclusive,
    Shared,
}

/// A named tool: a machine's offer lists the ones it has, a request the ones it needs. An empty version takes any.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub version: String,
}

// ---- Rows ----

/// The network mode of a workload that opens none.
pub const NETWORK_NONE: Name = Name::new("none");

/// What a workload pins: the input of `gpu.workload.pin`; its digest is the id of these bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadPin {
    /// The scope's own form of what runs; this pack does not read it.
    pub spec: Vec<u8>,
    /// The scope that reads `spec`, by the name a machine's offer lists.
    pub scope_form: Name,
    /// The arguments handed to the workload.
    pub args: Vec<String>,
    /// The most an order of this workload may ask.
    pub request: Request,
    /// `none`, or a named mode that opens a network.
    pub network: Name,
    /// The bounds the workload requires of the scope, beside the default ones.
    pub require: Vec<Name>,
    /// The names of the outputs it may return.
    pub outputs: Vec<String>,
    pub retry_safe: bool,
    pub resumable: bool,
}

/// A `gpu.workload` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadRow {
    pub pin: WorkloadPin,
    pub withdrawn: bool,
}

/// How urgent an order is: the first key of the rank rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OrderClass {
    Interactive,
    Normal,
    Background,
}

/// How long an order waits for a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wait {
    /// Not at all: it is given up when nothing fits at its first look.
    No,
    Until(Moment),
    Open,
}

/// An order's hard limits: only these machines and devices (empty: any); the caps it counts against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Limits {
    pub machines: Vec<Id>,
    pub devices: Vec<String>,
    pub caps: Vec<String>,
}

/// Machine preference, required warm inputs and the work role of a lane order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Wishes {
    pub machine: Option<Id>,
    /// The warm inputs the order needs on one machine, by name.
    pub warm: Vec<WarmInput>,
    /// A nonempty role requires lane admission. Empty is a legacy order.
    pub role: String,
}

/// One warm input an order names. A cache may be absent (the order still starts); any other must be there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmInput {
    pub name: String,
    pub is_cache: bool,
}

/// The input of `gpu.order.place` and `gpu.order.place_open`, and with `placed_at` the `gpu.order` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceArgs {
    pub workload: Id,
    /// `None` takes the workload's.
    pub request: Option<Request>,
    // CHOICE[GQ-1]: a cutoff is needed only where money can leave (an order that names `rent_from`).
    pub cutoff_ms: Option<u64>,
    pub limits: Limits,
    pub wishes: Wishes,
    pub class: OrderClass,
    pub wait: Wait,
    /// The end causes after which the order is tried again by itself.
    pub retry_on: Vec<Name>,
    /// The line a rented box would be paid from; `None`: the order never rents.
    pub rent_from: Option<Id>,
    /// The order that must be done first.
    pub after: Option<Id>,
    /// What the asking pack binds the outputs to; this pack keeps it and reads nothing from it.
    pub output_to: Option<Id>,
}

/// Opt-in suffix to `tasks.get`, mirrored here to keep packs independent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchQuery {
    pub task: Id,
    pub dispatch_view: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchSeen {
    pub task: Id,
    pub place: Place,
    pub given: Id,
    pub by: Id,
    pub to: Id,
    pub attempt: Option<Id>,
    pub revision: u32,
    pub digest: [u8; 32],
    pub versions: Vec<(RowKey, Id)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnPath {
    pub place: Place,
    pub lead: Id,
    pub carrier: Id,
    pub room: Id,
    pub request: Id,
    pub task: Id,
    pub dispatch: Id,
    pub attempt: Option<Id>,
    pub grant: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Hardest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobTicket {
    pub ticket: Id,
    pub target: ReturnPath,
    pub assignment: DispatchSeen,
    pub need: String,
    pub prompt: String,
    pub difficulty: Difficulty,
    pub deliverable: String,
    pub budget: u64,
    pub unit: String,
    pub deadline: Moment,
    pub entry: String,
    pub inputs: Vec<(String, [u8; 32])>,
    pub model: String,
    pub revision: String,
    pub rule: String,
    pub verdict_file: String,
    pub recipient: Id,
    pub order: PlaceArgs,
}

/// Ends the route in the `rule` of a lane job's ticket. The kind and the admission epoch follow it:
/// `<route>;lane-v1:<kind>:<epoch>`.
pub const LANE_V1: &str = ";lane-v1:";

/// The route a ticket's `rule` names: all of it, but for the lane part of a lane job.
pub fn route_of(rule: &str) -> &str {
    rule.split_once(LANE_V1).map_or(rule, |(route, _)| route)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redemption {
    pub ticket: Id,
    pub request: Id,
    pub expected: Option<JobTicket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundOrder {
    pub order: OrderSeen,
    pub ticket: JobTicket,
    pub authorised_by: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketSeen {
    pub authorised_at: Moment,
    pub order: Option<Id>,
}

/// A `gpu.order` row. Written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRow {
    pub workload: Id,
    pub request: Request,
    pub cutoff_ms: Option<u64>,
    pub limits: Limits,
    pub wishes: Wishes,
    pub class: OrderClass,
    pub wait: Wait,
    pub retry_on: Vec<Name>,
    pub rent_from: Option<Id>,
    pub after: Option<Id>,
    pub output_to: Option<Id>,
    /// The workload opens a network: the order came through `gpu.order.place_open`.
    pub network: Name,
    /// The moment of the placing act: the rank rule's age.
    pub placed_at: Moment,
}

/// A `gpu.open` row: the order is open since this moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRow {
    pub since: Moment,
}

/// How a job is stopped. The order is the strength: the strongest kind asked so far is in force. So a repeat changes
/// nothing, a graceful request after a force changes nothing, and a force takes the place of a graceful one under way.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum StopKind {
    /// A resumable workload is told to write a checkpoint first. Then its whole unit is told to end, and is killed
    /// once the job's own grace has passed. A request that names no kind asks for this one.
    #[default]
    Graceful,
    /// The whole unit is killed at once: no checkpoint is asked for and no grace is waited out.
    Force,
}

impl StopKind {
    fn is_graceful(&self) -> bool {
        *self == StopKind::Graceful
    }
}

/// A complete checkpoint of a resumable workload, as its scope tells of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointSeen {
    pub digest: BlobHash,
    /// The moment it was complete.
    pub at: Moment,
}

/// A `gpu.cancel` row as it is STORED: the stop somebody asked for, and what became of it. `why` is a word of the
/// caller's choice among this pack's words, or `gpu.stopped`. A stored row reads only when its bytes are the ones its
/// form writes. So what is not known is left out, and a row from before the two kinds reads as what it was: a graceful
/// stop of which nothing more is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelRow {
    pub why: Name,
    /// The moment of the first request. A stronger one that follows does not move it.
    pub at: Moment,
    /// The strongest kind asked for.
    #[serde(default, skip_serializing_if = "StopKind::is_graceful")]
    pub kind: StopKind,
    /// The moment the workload was told to write a checkpoint before a graceful stop. The job's grace counts from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_asked_at: Option<Moment>,
    /// The latest complete checkpoint newer than the request: what a resume starts from. `None`: none was recorded
    /// after the request, and a resume starts from the `checkpoint` of the attempt's end, when that names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointSeen>,
    /// The strongest stop sent to the scope and not refused there. It proves no end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<StopKind>,
    /// The kind of the stop that ended the job. It is written with the job's end and never before it; `None` when the
    /// job ended by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_by: Option<StopKind>,
}

impl CancelRow {
    /// The row as the verbs answer it.
    pub fn seen(self) -> CancelSeen {
        CancelSeen {
            why: self.why,
            at: self.at,
            kind: self.kind,
            checkpoint_asked_at: self.checkpoint_asked_at,
            checkpoint: self.checkpoint,
            sent: self.sent,
            ended_by: self.ended_by,
        }
    }
}

/// A `gpu.cancel` row as the verbs answer it: the fields of `CancelRow`. An answer is read by the order of its fields,
/// so it leaves none out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelSeen {
    pub why: Name,
    pub at: Moment,
    pub kind: StopKind,
    pub checkpoint_asked_at: Option<Moment>,
    pub checkpoint: Option<CheckpointSeen>,
    pub sent: Option<StopKind>,
    pub ended_by: Option<StopKind>,
}

/// Within one company's share only. An order with no steering row starts at Middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SteerLevel {
    Critical,
    High,
    #[default]
    Middle,
    Low,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteerRow {
    pub held: bool,
    pub level: SteerLevel,
    pub reason: String,
    pub at: Moment,
}

/// One reason an order waits: a word of `words`, the machine it is about, and the earliest moment it could clear.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Blocker {
    pub word: Name,
    pub machine: Option<Id>,
    /// The Setting key that would let the order through, when the reason is a Setting.
    pub key: Option<Name>,
    pub clears_at: Option<Moment>,
}

/// The state of an order, as the placing side writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderState {
    /// It waits: every reason, and the earliest moment one of them could clear.
    Open { blocked: Vec<Blocker>, earliest: Option<Moment> },
    /// Attempt `n` is placed.
    Placed { n: u16 },
    Done,
    GivenUp { why: Name },
    Cancelled,
}

/// A `gpu.order_state` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStateRow {
    pub state: OrderState,
    /// How many attempts ended with each cause.
    pub tries_by_cause: BTreeMap<String, u32>,
    pub retry_not_before: Option<Moment>,
}

/// One decision of a slot, with its reason in one phrase.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub options: Vec<String>,
    pub pick: String,
    /// `gpu.decide.default` for the default rule, else the pack that decided.
    pub by: Name,
    pub why: String,
}

/// A `gpu.placement` row. Written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementRow {
    pub machine: Id,
    pub devices: Vec<String>,
    pub box_id: Option<Id>,
    pub hold: Option<Id>,
    /// The key the scope and the provider know this attempt by.
    pub key: Id,
    pub ranked: Decision,
    pub placed: Decision,
    pub at: Moment,
}

/// The phase of an attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttemptPhase {
    /// The launch was asked of the scope; its answer is not known.
    Asked,
    Running,
    Stopping,
    Ended,
    /// Its end cannot be confirmed: it is not launched again until an Owner writes it off.
    Unconfirmed,
}

/// How an attempt ended, as the serving machine states it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// A word of `words` (`gpu.exited`, `gpu.time_limit`, ...).
    pub cause: Name,
    pub occupied_ms: u64,
    pub exit: Option<i32>,
    /// The digest of the latest complete checkpoint of a resumable workload.
    pub checkpoint: Option<BlobHash>,
}

/// A `gpu.attempt` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRow {
    pub phase: AttemptPhase,
    pub key: Id,
    pub machine: Id,
    pub try_number: u32,
    pub cutoff_at: Option<Moment>,
    pub started_at: Moment,
    pub end: Option<End>,
    /// The moment the attempt's end was first found unconfirmed: the wait before a write-off counts from it.
    pub unconfirmed_since: Option<Moment>,
    /// No machine's launch stands behind this row: its start window passed with no attempt row, and the row was
    /// written unconfirmed. Only for such a row is the serving machine's "I do not hold this key" the word that
    /// nothing started. Old: a dispatch the node's journal never took (`journaled` of `issuer/connector/sends.rs`).
    #[serde(default)]
    pub launch_not_asked: bool,
    /// The moment since which every look-up of the key at the scope erred; `None` after one that answered.
    #[serde(default)]
    pub lookup_erred_since: Option<Moment>,
    /// The moment since which the scope tells the end and an output is not home; `None` while none is owed.
    #[serde(default)]
    pub output_owed_since: Option<Moment>,
    /// The end rests on the scope of the attempt's own machine, which was asked for the key and did not know it:
    /// nothing was written under the key, and nothing will be. The end of a cancel or of a write-off has no such
    /// word. Left out of the stored row when false, so a row from before this field reads, and is written, as it
    /// was. No answer tells it (`forms/told.rs`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scope_not_known: bool,
}

/// A `gpu.output` row; its bytes are large bytes bound to the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputRow {
    pub hash: BlobHash,
    pub bytes: u64,
    /// The workload's pin names this output.
    pub declared: bool,
    /// Why the output did not come home (`gpu.output_mismatch`: its bytes were not of the stated length and hash,
    /// or the machine did not serve them). Such an output holds no bytes and is never asked for again.
    pub refused: Option<Name>,
}

/// A `gpu.output` row as it is STORED: the fields every verb answers (`OutputRow`, whose form the answers keep), and
/// at its end the parts of an output that came home in several staged parts. A part's hash opens nothing and is in
/// no answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputStored {
    pub hash: BlobHash,
    pub bytes: u64,
    pub declared: bool,
    pub refused: Option<Name>,
    /// The hash of each staged part, in order; every part but the last holds 64 MiB (the bound on one staging).
    /// Empty, and left out of the stored form, for an output in one part, whose bytes are staged under `hash`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stretches: Vec<BlobHash>,
}

impl OutputStored {
    /// The row as the verbs answer it.
    pub fn seen(self) -> OutputRow {
        OutputRow { hash: self.hash, bytes: self.bytes, declared: self.declared, refused: self.refused }
    }
}

/// One device a machine offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceFacts {
    pub id: String,
    pub kind: Name,
    pub memory_mib: u64,
    pub features: Vec<String>,
    /// The key of the attempt that holds it; `None` while it is free.
    pub held_by: Option<Id>,
    /// When that attempt reaches its cutoff.
    pub busy_until: Option<Moment>,
}

/// A running workload as its machine lists it, by its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningHere {
    pub key: Id,
    pub cutoff_at: Option<Moment>,
}

/// What `gpu.machine.keep_free` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KeepFree {
    pub threads: u32,
    pub memory_mib: u64,
}

/// What a machine measures of itself: the answer of `gpu.scope.describe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeFacts {
    /// The machine this scope fences.
    pub machine: Id,
    /// The forms of workload it reads (a pin's `scope_form`).
    pub scopes: Vec<Name>,
    /// The bounds it can hold a workload to (`gpu.require.file_wall`, ...).
    pub bounds: Vec<Name>,
    pub tools: Vec<Tool>,
    /// The warm inputs it has, by name.
    pub warm: Vec<String>,
    pub devices: Vec<DeviceFacts>,
    pub threads_total: u32,
    pub threads_free: u32,
    pub memory_total_mib: u64,
    pub memory_free_mib: u64,
    pub disk_free_mib: u64,
    pub running: Vec<RunningHere>,
    /// The keys that ended and whose payload the scope still keeps.
    pub ended: Vec<Id>,
    pub ready: bool,
    /// The moment a drain of the machine began, when it is drained.
    pub drained_since: Option<Moment>,
}

/// A `gpu.offer` row: the machine's facts, with its own Settings as read there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferRow {
    pub facts: ScopeFacts,
    /// `gpu.machine.execution`, as read on the machine.
    pub execution: Name,
    /// `gpu.machine.network`, as read on the machine.
    pub network: Vec<Name>,
    pub roles: Vec<String>,
    pub accepts: Name,
    pub keep_free: KeepFree,
    /// The moment `gpu.machine.clear_drain` last cleared a drain of this machine.
    pub drain_cleared_at: Option<Moment>,
    /// The box this machine is, when it is a rented one.
    pub rented: Option<Id>,
    pub seen_at: Moment,
}

/// A `gpu.drain_clear` row: the Owner cleared the machine's drain at this moment. The serving loop reads it into
/// its offer; the clear writes no other row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainClearRow {
    pub at: Moment,
}

/// The state of a rented box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxState {
    /// The hold stands and the provider was asked; what became of it is not known.
    Asked,
    Up,
    /// The attempt ended; the disk is kept until `keep_until`.
    Stopped,
    LettingGo,
    Gone,
    /// The provider refused or took it away.
    Lost,
    /// The word on the box's create (`gpu.rent.up_told`) did not come within the offer's stale time: nothing is
    /// known of the box, nothing is asked of its provider, and silence settles nothing.
    UpNotTold,
    /// The word on the box's create came as "not confirmed": the create may have made a box. The box is not gone:
    /// its provider is asked at each pass what it shows under the key, and only a box it shows settles the doubt.
    CreateNotKnown,
}

/// A `gpu.box` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxRow {
    /// The pack that fills `gpu.rent` for it.
    pub provider: Name,
    pub account: Id,
    pub line: Id,
    pub order: Id,
    pub n: u16,
    pub state: BoxState,
    pub resource: Option<String>,
    pub machine: Option<Id>,
    pub ends_at: Moment,
    pub keep_until: Option<Moment>,
    /// Per second, in the line's unit.
    pub rate: u64,
    pub quote: u64,
    pub hold: Option<Id>,
    /// The core's word on the box's create, as its provider's pack handed it on (`gpu.rent.up_told`): `None` until
    /// it came, `Some(true)` the create was sent, `Some(false)` it was not and no box was made. Until it came no
    /// let-go is sent and no look-up settles the box as gone. A word "not confirmed" is no such word: it leaves
    /// `None` here, and the state says `CreateNotKnown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_told: Option<bool>,
    /// A let-go was asked before the create's word came: it is owed, and is sent in the pass after the word.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub let_go_owed: bool,
    /// The moment of the rent: the wait for the create's word counts from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rented_at: Option<Moment>,
    /// How many requests to take the box down went out (`gpu.rent.down`), the loop's and a person's alike. A count,
    /// never a rule: no number of requests settles a box as gone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub downs: u32,
    /// The moment of the last such request: the wait of `gpu.rent.down_again_after_ms` counts from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down_at: Option<Moment>,
}

/// A `gpu.box_down` row, beside its box (`<box id>/`): a request of the placing loop to take the box down is HELD
/// for an ask and has not gone out. The held request is bound to the box's row as the loop read it, so the act that
/// is told "held" writes this row and never the box's: the Owner's yes sends the request only while the box's row
/// still stands so. The mark STANDS for the wait of `gpu.rent.down_again_after_ms` counted from `at`: so long the box
/// is letting go and the loop sends nothing (one ask stands for a box); past it the loop sends one new request. It
/// goes when the box's row is written (a request was answered, or the box is gone or lost) and with the box's erase. A held request is not counted in the box's `downs`, also when it runs later on the
/// Owner's yes: the loop kept it without waiting on it and is not handed its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxDownRow {
    /// The moment the request was held.
    pub at: Moment,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

// ---- Inputs and outputs of the verbs ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadRef {
    pub workload: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadSeen {
    pub workload: Id,
    pub row: WorkloadRow,
}

/// The input of `gpu.order.read` and `gpu.order.list`'s item; the output of `place`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRef {
    pub order: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelArgs {
    /// The order's id. Not read when `key` is present.
    pub order: Id,
    pub why: Name,
    /// The caller's key, in the place of the order's id: the order that stands under it is cancelled, and when none
    /// stands nothing is placed. The same bytes as on `gpu.order.place`. At the end of the form and left out of the
    /// bytes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "absent_at_the_end")]
    pub key: Option<Vec<u8>>,
}

/// The whole input of `gpu.order.cancel`: `CancelArgs`, then the kind of the stop at the end of the form. With no kind
/// its bytes are those of `CancelArgs`, so the callers and the frames of before the kind ask for a graceful stop.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CancelRequest {
    /// The order's id. Not read when `key` is present.
    pub order: Id,
    pub why: Name,
    /// The caller's key, in the place of the order's id, as in `CancelArgs`.
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub key: Option<Vec<u8>>,
    /// `graceful` or `force`. Left out: graceful.
    #[serde(default, deserialize_with = "kind_at_the_end")]
    pub kind: Option<StopKind>,
}

// A field left out of the bytes has no tag, so a kind can follow only a key whose tag is written, present or not.
impl Serialize for CancelRequest {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let with_kind = self.kind.is_some();
        let with_key = with_kind || self.key.is_some();
        let fields = 2 + usize::from(with_key) + usize::from(with_kind);
        let mut form = to.serialize_struct("CancelRequest", fields)?;
        form.serialize_field("order", &self.order)?;
        form.serialize_field("why", &self.why)?;
        if with_key {
            form.serialize_field("key", &self.key)?;
        }
        if with_kind {
            form.serialize_field("kind", &self.kind)?;
        }
        form.end()
    }
}

/// Reads the kind of a stop at the END of its form: bytes that end before it name none. Anything else there is one
/// whole kind or the form does not read: a kind this pack does not know is never taken for a graceful stop.
fn kind_at_the_end<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<StopKind>, D::Error> {
    if from.is_human_readable() {
        return Option::deserialize(from);
    }
    let bytes = remaining_bytes(from)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    match postcard::take_from_bytes(&bytes) {
        Ok((kind, [])) => Ok(kind),
        _ => Err(serde::de::Error::custom("unknown kind of stop")),
    }
}

/// What `place`, `place_open` and `cancel` answer: the order and its state. Ids and states, no word of content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderOutcome {
    pub order: Id,
    pub state: OrderState,
}

/// One order as `gpu.order.read` gives it: "why it waits" is `state`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderSeen {
    pub order: Id,
    pub row: OrderRow,
    pub state: OrderStateRow,
    pub cancelled: Option<CancelSeen>,
    pub placements: Vec<(u16, PlacementRow)>,
    #[serde(with = "told::list")]
    pub attempts: Vec<(u16, AttemptRow)>,
    /// The outputs of the order that have a row: the attempt's number, the output's name, and the row (hash, bytes,
    /// declared, refused). A stretch of one output's bytes is read with `gpu.output.read`.
    pub outputs: Vec<(u16, String, OutputRow)>,
}

/// The input of `gpu.order.by_key`: the caller's key, the same bytes as after the form of `gpu.order.place`.
pub type CallerKey = Vec<u8>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SteerAction {
    Priority(SteerLevel),
    Withdraw(String),
    Release(SteerLevel),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteerArgs {
    pub key: Vec<u8>,
    pub action: SteerAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteerOutcome {
    pub order: Id,
    pub held: bool,
    pub level: SteerLevel,
}

/// The answer of `gpu.order.by_key`: the order that stands under the key, or nothing.
pub type OrderFound = Option<OrderSeen>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderListed {
    pub order: Id,
    pub class: OrderClass,
    pub state: OrderState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineSeen {
    pub machine: Id,
    pub offer: OfferRow,
}

/// The input of `gpu.output.read`: one output's stretch of bytes, read by its key, or (`name: None`) the list of an
/// order's outputs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputAsk {
    pub order: Id,
    pub n: u16,
    pub name: Option<String>,
    pub from: u64,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputsSeen {
    /// With no name asked: every output of the order that has a row. With a name: that one output's row alone.
    pub outputs: Vec<(u16, String, OutputRow)>,
    /// The stretch asked for, when one output was named.
    pub bytes: Vec<u8>,
}

/// The input of `gpu.attempt.launch` and `gpu.attempt.stop`: one attempt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRef {
    pub order: Id,
    pub n: u16,
}

/// The input of `gpu.box.rent`: a box for attempt `n` of `order`. The amount and the payer's line are in the
/// core's frame; the body checks that the amount covers the quote it makes from the provider's terms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentArgs {
    pub order: Id,
    pub n: u16,
    /// The pack that fills `gpu.rent`, and the account at that provider: an entry of `gpu.rent.accounts`.
    pub provider: Name,
    pub account: Id,
    /// A class and a region of the provider's; empty: the provider picks what meets the order's request.
    pub class: String,
    pub region: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxRef {
    pub box_id: Id,
}

/// The answer of `gpu.box.quote`: the provider's quote of a box for the order's next attempt. `amount` is the
/// amount the frame of `gpu.box.rent` carries, in the unit of the payer's line; the terms it was made from were
/// read at `quoted_at` and stand for `gpu.quote.valid_ms`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxQuote {
    pub amount: u64,
    pub ends_at: Moment,
    pub quoted_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxOutcome {
    pub box_id: Id,
    pub state: BoxState,
    pub ends_at: Moment,
}

/// The input of `gpu.machine.clear_drain`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineRef {
    pub machine: Id,
}

/// The issuer asks at exactly this place, for one machine and work role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmissionArgs {
    pub machine: Id,
    pub role: String,
    pub place: Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneExpiry {
    pub revision: u64,
    pub expires_at: Moment,
}

/// Pins are scoped; retiring a machine must account for all its obligations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneAdmission {
    /// The signed act that set the machine's execution; the machine's own id while nobody set it.
    pub epoch: Option<Id>,
    pub allowed: Vec<Id>,
    pub blockers: Vec<Name>,
    pub active: u32,
    pub unconfirmed: u32,
    pub expiry: Option<LaneExpiry>,
    pub draining: bool,
    pub ack: Option<Id>,
    pub outputs_pending: u32,
    pub accounting_pending: u32,
}

/// What one pass of a loop did: counts and ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PassReport {
    pub placed: Vec<(Id, u16, Id)>,
    pub closed: Vec<Id>,
    pub waiting: u32,
    pub launched: Vec<(Id, u16)>,
    pub ended: Vec<(Id, u16)>,
    pub stopped: Vec<(Id, u16)>,
    pub rented: Vec<(Id, u16, Id)>,
    pub let_go: Vec<Id>,
}

// ---- The wait history: one crossing per pre-start wait and per backlog with no start ----

/// The names of the wait history, which the declaration registers beside the pack's own: its Setting, its
/// kinds, the selector of `gpu.order.read` and the purposes of its ids.
pub mod waits {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    /// Vault Int, normal: how long an order's wait for its first start, and a backlog of the issuer queue with no
    /// real start, run before each crosses, once. Zero: the first observation that may cross. Below zero reads as
    /// zero. Both detectors read the value in force at each pass; no order carries a value of its own.
    pub const AFTER_MS: Name = Name::new("gpu.wait.after_ms");
    /// Its default: an hour.
    pub const AFTER_MS_DEFAULT: i64 = 3_600_000;
    /// What crossed, written once each: beside an order (`<order>/...`) its crossings, its place at a crossing of
    /// the queue, the starts the serving side proved and the notices it anchors; the queue's own crossings are
    /// keyed by the incident id and name their members by id alone.
    pub const HISTORY: Name = Name::new("gpu.wait_history");
    /// Where each wait stands: one row beside each order the placing pass saw (`<order>/`), one per place
    /// for the share of the issuer queue there.
    pub const CURSOR: Name = Name::new("gpu.wait_cursor");
    /// Pending changes between placing passes, removed when the pass consumes them.
    pub const CHANGE: Name = Name::new("gpu.wait_change");
    pub const ALL: &[Name] = &[HISTORY, CURSOR, CHANGE];
    /// The selector of `gpu.order.read`: these four bytes, as they are, right after the order's reference.
    pub const SELECTOR: [u8; 4] = *b"wait";
    pub const TAG: &[u8] = &SELECTOR;
    /// The id of an order's crossing: from the vault's place, the order and the spell's generation.
    pub const ORDER_SPELL: Purpose = Purpose::new("gpu.wait_order");
    /// The id of a crossing of the queue: from the vault's place and the spell's generation.
    pub const QUEUE_SPELL: Purpose = Purpose::new("gpu.wait_queue");
    /// The id of a notice owed to a return destination: from the vault's place, its order and its causes.
    pub const NOTICE: Purpose = Purpose::new("gpu.wait_notice");
    pub const PURPOSES: &[Purpose] = &[ORDER_SPELL, QUEUE_SPELL, NOTICE];
}

/// The answer of `gpu.order.read` with the selector `wait`: the crossings of the order's own waits and those of the
/// queue's backlogs it was a member of, by `(at, id)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitHistory {
    pub order: Id,
    pub events: Vec<WaitEvent>,
}

/// One crossing: of the issuer queue's backlog with no start (`queue`), else of the order's own wait for its first
/// start. `since`: when the wait began; `at`: when it crossed; `active`: that wait still goes on. `members`: each
/// order as it waited at the crossing, cut to what the reader is shown, by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitEvent {
    pub id: Id,
    pub queue: bool,
    pub since: Moment,
    pub at: Moment,
    pub active: bool,
    pub members: Vec<WaitMember>,
}

/// One order at a crossing: its reasons as its state gave them for the machines it may run on, by machine (none
/// first), word, key and time, each once; and the earliest moment one of them clears, when one says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitMember {
    pub order: Id,
    pub blocked: Vec<Blocker>,
    pub earliest: Option<Moment>,
}

/// Only `gpu.order.read` has this selector. Other verbs still take exactly `OrderRef`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrderQuery {
    pub order: Id,
    #[serde(default, serialize_with = "write_selector", deserialize_with = "read_selector")]
    pub wait: bool,
}

fn write_selector<S: serde::Serializer>(wait: &bool, to: S) -> Result<S::Ok, S::Error> {
    if to.is_human_readable() {
        wait.serialize(to)
    } else if *wait {
        waits::SELECTOR.serialize(to)
    } else {
        to.serialize_unit()
    }
}

fn read_selector<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    if from.is_human_readable() {
        return bool::deserialize(from);
    }
    match remaining_bytes(from)?.as_slice() {
        [] => Ok(false),
        waits::TAG => Ok(true),
        _ => Err(serde::de::Error::custom("unknown order read selector")),
    }
}

/// The answer has no extra discriminant. The request chooses the response shape at
/// the Gate. A form walker sees only the response, so it must consume a whole form.
#[derive(Serialize)]
#[serde(untagged)]
enum OrderAnswer {
    Plain(OrderSeen),
    Wait(WaitHistory),
}

impl<'de> Deserialize<'de> for OrderAnswer {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(untagged)]
            enum Text {
                Plain(OrderSeen),
                Wait(WaitHistory),
            }
            return Ok(match Text::deserialize(from)? {
                Text::Plain(value) => Self::Plain(value),
                Text::Wait(value) => Self::Wait(value),
            });
        }
        let bytes = remaining_bytes(from)?;
        let plain = postcard::take_from_bytes::<OrderSeen>(&bytes);
        let wait = postcard::take_from_bytes::<WaitHistory>(&bytes);
        match (plain, wait) {
            (Ok((_, [])), Ok((_, []))) => Err(serde::de::Error::custom("ambiguous order answer")),
            (Ok((order, [])), _) => Ok(Self::Plain(order)),
            (_, Ok((history, []))) => Ok(Self::Wait(history)),
            _ => Err(serde::de::Error::custom("invalid order answer")),
        }
    }
}

// Postcard has no deserialize_any. At the end of a top-level form every remaining
// byte reads as a u8, with no length or option tag before it.
pub(crate) fn remaining_bytes<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Vec<u8>, D::Error> {
    struct Tail;
    impl<'de> serde::de::Visitor<'de> for Tail {
        type Value = Vec<u8>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("the remaining postcard bytes")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
            let mut bytes = Vec::new();
            while let Ok(Some(byte)) = seq.next_element::<u8>() {
                bytes.push(byte);
            }
            Ok(bytes)
        }
    }
    from.deserialize_tuple(usize::MAX, Tail)
}

/// A `gpu.wait_cursor` row beside an order: where its waits stand as the last placing pass that saw it left them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderWaitCursor {
    /// The generation of its current or last spell: how many it began.
    pub generation: u32,
    /// The start of its current spell; `None` between spells.
    pub since: Option<Moment>,
    /// The current spell crossed: it crosses no more.
    pub crossed: bool,
    /// The last blocked pass of the spell named a condition, not only a retry's or an attempt's wait: an admission
    /// after it is progress, and closes the spell.
    pub held: bool,
    /// The spell is the watch for a first start that began at such an admission: a wait the order falls back into
    /// before any start begins a spell of its own.
    pub cleared: bool,
    /// A start of the order is proved: no crossing of its own follows, whatever waits later.
    pub started: bool,
    /// Last assignment inspected, and last proved start taken as progress. Assignments
    /// are sequential, with one immutable key each. A retry has a new number and key.
    pub assigned: u16,
    pub starts_seen: u16,
    /// Since when it is in the queue's backlog; `None` while it is not.
    pub queued_since: Option<Moment>,
}

/// The `gpu.wait_cursor` row of the issuer queue.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueWaitCursor {
    /// The vault-specific basis of the queue generation. Retained through turnover.
    pub issuer: Option<Id>,
    /// The generation of its current or last spell.
    pub generation: u32,
    /// The start of the backlog's current spell with no start; `None` while nobody waits.
    pub since: Option<Moment>,
    pub crossed: bool,
    /// The share of the backlog at this place, by id.
    pub members: Vec<Id>,
    /// The issuer's time at the last write: no later pass reads its time as earlier.
    pub at: Moment,
}

/// A `gpu.wait_history` row beside an order: one crossing as this order waited at it, written once. Of its own
/// spell (`<order>/c<generation>`), or of the queue's (`<order>/q<incident>`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitMark {
    pub id: Id,
    pub generation: u32,
    pub since: Moment,
    pub at: Moment,
    pub blocked: Vec<Blocker>,
    pub earliest: Option<Moment>,
}

/// A `gpu.wait_history` row of the queue (by incident id): one crossing, its members by id. Written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueCrossing {
    pub id: Id,
    pub since: Moment,
    pub at: Moment,
    pub members: Vec<Id>,
}

/// A `gpu.wait_history` row beside an attempt (`<order>/s<n>`): the serving side saw attempt `n` run, under this
/// key on this machine, at `at`. Written once, before a later observation can write over the attempt's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitStart {
    pub key: Id,
    pub machine: Id,
    pub at: Moment,
}

/// A `gpu.wait_history` row beside the order it is anchored to (`<order>/n<id>`): a notice owed to the return
/// destination of that order's binding, for these crossings. Written once; another part delivers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitNotice {
    pub id: Id,
    pub causes: Vec<Id>,
}

// ---- The forms of the port `gpu.scope` ----

/// The bounds every launch requires by default: each workload is kept out of the others' files, signals and
/// traces, and the network is closed.
pub const REQUIRE_DEFAULT: &[Name] = &[Name::new("gpu.require.file_wall"), Name::new("gpu.require.own_account"), Name::new("gpu.require.closed_network")];
/// The bound a workload that opens a network does not require.
pub const REQUIRE_CLOSED_NETWORK: Name = Name::new("gpu.require.closed_network");

/// The request of `gpu.scope.launch`. It has no field for a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeLaunch {
    /// One key starts at most once: a repeat under the same key does no more and answers the state.
    pub key: Id,
    pub scope_form: Name,
    pub spec: Vec<u8>,
    pub args: Vec<String>,
    pub request: Request,
    /// The devices leased to it, by the ids of the machine's facts.
    pub devices: Vec<String>,
    pub cutoff_at: Option<Moment>,
    /// The bounds the scope must hold it to; a scope that cannot hold one refuses with `gpu.bound_missing`.
    pub require: Vec<Name>,
    pub network: Name,
    /// The outputs it may return, by name.
    pub outputs: Vec<String>,
}

/// The request of `gpu.scope.look_up` and `gpu.scope.forget`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeKey {
    pub key: Id,
}

/// The request of `gpu.scope.stop`: the key, then the kind of the stop. No kind is a graceful stop, and the bytes are
/// then those of `ScopeKey`. At the end of the form and left out of the bytes when absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeStop {
    pub key: Id,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "kind_at_the_end"
    )]
    pub kind: Option<StopKind>,
}

/// What the serving machine tells a running workload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    /// Write a checkpoint now: this percent of the attempt's maximum has passed.
    Checkpoint(u8),
    /// The attempt is close to its maximum and is stopped there.
    Warning,
}

/// The request of `gpu.scope.signal`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeSignal {
    pub key: Id,
    pub signal: Signal,
}

/// One output a scope holds for a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeOutput {
    pub name: String,
    pub hash: BlobHash,
    pub bytes: u64,
}

/// What a scope answers about one key (`launch`, `stop`, `look_up`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScopeState {
    /// The scope never saw the key.
    NotKnown,
    Running { cutoff_at: Option<Moment> },
    Stopping,
    Ended { end: End, outputs: Vec<ScopeOutput> },
    /// The scope cannot tell (it lost its own record): the attempt stays unconfirmed.
    CannotTell,
}

/// What a scope can tell of a key beside its state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeTold {
    /// The strongest stop it put to the key's unit; `None`: it put none.
    pub stop: Option<StopKind>,
    /// The workload's latest COMPLETE checkpoint.
    pub checkpoint: Option<CheckpointSeen>,
}

/// The answer of `gpu.scope.look_up`: the state, then what else the scope can tell. A scope that can tell nothing more
/// answers the bytes of `ScopeState`. At the end of the form and left out of the bytes when absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeSeen {
    pub state: ScopeState,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
    pub told: Option<ScopeTold>,
}

/// The request of `gpu.scope.output`: a stretch of one output's bytes. The answer is the bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeOutputAsk {
    pub key: Id,
    pub name: String,
    pub from: u64,
    pub len: u64,
}

// ---- An attempt as the answers tell it: `forms/told.rs` ----

mod told;

// ---- The forms of the port `gpu.rent`: `forms/rent.rs` ----

pub mod all_in;
mod rent;
use rent::absent_at_the_end;
pub use rent::*;

/// A frame of the port in the ordinary form, or in the managed codec (`all_in`), which its first bytes tell.
#[derive(Serialize)]
#[serde(untagged)]
enum InEither<P, M> {
    Ordinary(P),
    AllIn([u8; all_in::HEADER.len()], M),
}

impl<'de, P, M> Deserialize<'de> for InEither<P, M>
where
    P: serde::de::DeserializeOwned,
    M: Serialize + serde::de::DeserializeOwned,
{
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(untagged)]
            enum Text<P, M> {
                Ordinary(P),
                AllIn([u8; all_in::HEADER.len()], M),
            }
            return Ok(match Text::deserialize(from)? {
                Text::Ordinary(value) => InEither::Ordinary(value),
                Text::AllIn(header, value) => InEither::AllIn(header, value),
            });
        }
        let bytes = remaining_bytes(from)?;
        if bytes.starts_with(&all_in::HEADER) {
            let value =
                all_in::decode(&bytes).ok_or_else(|| D::Error::custom("no all-in frame"))?;
            return Ok(InEither::AllIn(all_in::HEADER, value));
        }
        let (value, rest) = postcard::take_from_bytes(&bytes).map_err(D::Error::custom)?;
        if !rest.is_empty() {
            return Err(D::Error::custom("bytes are left over"));
        }
        Ok(InEither::Ordinary(value))
    }
}

/// `RentArgs`, followed by the exact offer when the order is one a lead authorised: the offer's bytes, with no tag.
#[derive(Serialize, Deserialize)]
struct RentAtDoor {
    order: Id,
    n: u16,
    provider: Name,
    account: Id,
    class: String,
    region: String,
    #[serde(
        default,
        serialize_with = "write_offer",
        deserialize_with = "read_offer"
    )]
    offer: Option<all_in::Offer>,
}

/// `BoxQuote`, followed by the exact offer when the order is one a lead authorised.
#[derive(Serialize, Deserialize)]
struct QuoteAtDoor {
    amount: u64,
    ends_at: Moment,
    quoted_at: Moment,
    #[serde(
        default,
        serialize_with = "write_offer",
        deserialize_with = "read_offer"
    )]
    offer: Option<all_in::Offer>,
}

fn write_offer<S: serde::Serializer>(
    offer: &Option<all_in::Offer>,
    to: S,
) -> Result<S::Ok, S::Error> {
    match offer {
        Some(offer) => offer.serialize(to),
        None => to.serialize_unit(),
    }
}

fn read_offer<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<all_in::Offer>, D::Error> {
    if from.is_human_readable() {
        Option::deserialize(from)
    } else {
        Ok(all_in::Offer::deserialize(from).ok())
    }
}

// ---- The forms of the port `gpu.decide` ----

/// The slots a decider may be asked about.
pub mod slots {
    use core_pack_api::base::register::Name;
    /// Which waiting order starts first.
    pub const RANK: Name = Name::new("gpu.slot.rank");
    /// Which machine takes an order.
    pub const PLACE: Name = Name::new("gpu.slot.place");
    /// What follows an attempt's end.
    pub const AFTER: Name = Name::new("gpu.slot.after");
}

/// The default rule's name in a decision's `by`.
pub const DECIDED_BY_DEFAULT: Name = Name::new("gpu.decide.default");

/// One lawful option of a slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotOption {
    pub id: String,
    /// What the default rule knows of it, in one phrase.
    pub facts: String,
}

/// The request of `gpu.decide.choose`: asked only when a slot lists two or more lawful options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotAsk {
    pub slot: Name,
    /// The question of the slot, in one sentence for a model.
    pub question: String,
    pub options: Vec<SlotOption>,
    /// The default rule's pick: what stands when the answer is none of the options.
    pub default: String,
    pub deadline_ms: u64,
}

/// The answer of `gpu.decide.choose`. A `pick` that is none of the options is the default rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotAnswer {
    pub pick: String,
    pub why: String,
}

/// The door accepts the fields of `PlaceArgs` plus an optional `key`. Keep them flat so
/// the door can describe and check every field, including the key, in its JSON schema.
#[derive(Serialize, Deserialize)]
struct PlaceAtDoor {
    workload: Id,
    request: Option<Request>,
    cutoff_ms: Option<u64>,
    limits: Limits,
    wishes: Wishes,
    class: OrderClass,
    wait: Wait,
    retry_on: Vec<Name>,
    rent_from: Option<Id>,
    after: Option<Id>,
    output_to: Option<Id>,
    #[serde(default, serialize_with = "write_key", deserialize_with = "read_key")]
    key: Option<CallerKey>,
}

// `body::orders` reads PlaceArgs followed by a CallerKey or nothing, not an Option tag.
fn write_key<S: serde::Serializer>(key: &Option<CallerKey>, to: S) -> Result<S::Ok, S::Error> {
    match key {
        Some(key) => key.serialize(to),
        None => to.serialize_unit(),
    }
}

fn read_key<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<CallerKey>, D::Error> {
    if from.is_human_readable() {
        Option::deserialize(from)
    } else {
        // An unkeyed postcard ends immediately after PlaceArgs.
        Ok(CallerKey::deserialize(from).ok())
    }
}


#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeRef {
    pub line: Id,
    pub generation: u64,
    pub hold: Id,
    pub take: u32,
    pub effect: Id,
    pub receipt: Id,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndEvidence {
    pub attempt: AttemptRef,
    pub key: Id,
    pub machine: Id,
    pub devices: Vec<String>,
    pub start: Moment,
    pub empty: Moment,
    pub end: End,
    pub evidence: Id,
    pub evaluated_model: String,
    pub worker_model: Option<String>,
    pub outputs: Vec<ScopeOutput>,
    pub charge: Option<ChargeRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub observed: EndEvidence,
    pub seconds: u64,
    pub cash: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub order: Id,
    pub last: Option<u16>,
    pub verdict: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRecord {
    pub handle: Id,
    pub order: Id,
    pub target: ReturnPath,
    pub state: OrderState,
    pub verdict: String,
    pub costs: Vec<Cost>,
    pub outputs: Vec<(u16, String, OutputRow)>,
    pub report: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Delivery {
    Due,
    Unknown,
    Applied { receipt: Id, turn: Id },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub id: Id,
    pub order: Id,
    pub call: String,
    pub args: Vec<u8>,
    pub status: Delivery,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub order: OrderSeen,
    pub costs: Vec<Cost>,
    pub result: Option<ResultRecord>,
    pub report: Option<Report>,
    pub unread: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusPhase {
    Waiting,
    PlacedNoAttempt,
    Asked,
    Running,
    Stopping,
    Unconfirmed,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReportState {
    None,
    Unread(Id),
    Received(Id),
    Acked(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStatusSeen {
    pub order: Id,
    pub phase: StatusPhase,
    pub machine: Option<Id>,
    pub observed: Moment,
    #[serde(default, with = "told::latest")]
    pub latest: Option<AttemptRow>,
    pub blocker: Option<Blocker>,
    pub reason: Option<Name>,
    pub remaining_ms: Option<u64>,
    pub reservation: Option<Id>,
    pub maximum: Option<u64>,
    pub result: Option<Id>,
    pub delivery: Option<Delivery>,
    pub report: ReportState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportPageAsk {
    pub after: Option<(Moment, Id)>,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportItem {
    pub at: Moment,
    pub report: Id,
    pub order: Id,
    pub handle: Id,
    pub state: ReportState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportPageSeen {
    pub items: Vec<ReportItem>,
    pub next: Option<(Moment, Id)>,
    pub unread_total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportIntake {
    pub report: Id,
    pub lead: Id,
    pub opening: Id,
    pub receipt: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportAck {
    pub report: Id,
    pub intake: Id,
    pub key: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportHandover {
    pub report: Id,
    pub from: Id,
    pub to: Id,
    pub revision: Id,
}

/// The input and output forms of the verbs and the three ports, once per declared name.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<()>(names::NOTHING);
    w.form::<WorkloadPin>(names::WORKLOAD_PIN);
    w.form::<WorkloadRef>(names::WORKLOAD_REF);
    w.form::<WorkloadSeen>(names::WORKLOAD_SEEN);
    w.form::<JobTicket>(names::JOB_TICKET);
    w.form::<Id>(names::TICKET_ID);
    w.form::<TicketSeen>(names::TICKET_SEEN);
    w.form::<Redemption>(names::REDEMPTION);
    w.form::<BoundOrder>(names::BOUND_ORDER);
    w.form::<PlaceAtDoor>(names::PLACE_ARGS);
    w.form::<OrderRef>(names::ORDER_REF);
    w.form::<OrderQuery>(names::ORDER_QUERY);
    w.form::<OrderAnswer>(names::ORDER_SEEN);
    w.form::<CallerKey>(names::CALLER_KEY);
    w.form::<OrderFound>(names::ORDER_FOUND);
    w.form::<CancelRequest>(names::CANCEL_ARGS);
    w.form::<SteerArgs>(names::STEER_ARGS);
    w.form::<SteerOutcome>(names::STEER_OUTCOME);
    w.form::<OrderOutcome>(names::ORDER_OUTCOME);
    w.form::<Vec<OrderListed>>(names::ORDERS_SEEN);
    w.form::<Vec<MachineSeen>>(names::MACHINES_SEEN);
    w.form::<OutputAsk>(names::OUTPUT_ASK);
    w.form::<OutputsSeen>(names::OUTPUTS_SEEN);
    w.form::<AttemptRef>(names::ATTEMPT_REF);
    w.form::<RentAtDoor>(names::RENT_ARGS);
    w.form::<BoxRef>(names::BOX_REF);
    w.form::<BoxOutcome>(names::BOX_OUTCOME);
    w.form::<QuoteAtDoor>(names::BOX_QUOTE);
    w.form::<MachineRef>(names::MACHINE_REF);
    w.form::<AdmissionArgs>(names::ADMISSION_ARGS);
    w.form::<LaneAdmission>(names::LANE_ADMISSION);
    w.form::<PassReport>(names::PASS_REPORT);
    w.form::<ScopeFacts>(names::SCOPE_FACTS);
    w.form::<ScopeLaunch>(names::SCOPE_LAUNCH);
    w.form::<ScopeStop>(names::SCOPE_KEY);
    w.form::<ScopeState>(names::SCOPE_STATE);
    w.form::<ScopeSignal>(names::SCOPE_SIGNAL);
    w.form::<ScopeOutputAsk>(names::SCOPE_OUTPUT_ASK);
    // Scope returns the output stretch itself, without a postcard length prefix.
    w.bytes(names::SCOPE_OUTPUT_BYTES);
    w.form::<InEither<RentQuoteAsk, all_in::Ask>>(names::RENT_QUOTE_ASK);
    w.form::<InEither<RentTerms, all_in::Offer>>(names::RENT_TERMS);
    w.form::<InEither<RentUp, all_in::Up>>(names::RENT_UP);
    w.form::<RentDown>(names::RENT_DOWN);
    w.form::<RentLookUp>(names::RENT_LOOK_UP);
    w.form::<UpTold>(names::UP_TOLD);
    w.form::<RentReport>(names::RENT_REPORT);
    w.form::<UnknownBoxRow>(names::UNKNOWN_BOX);
    w.form::<Vec<UnknownBoxSeen>>(names::UNKNOWN_BOXES);
    w.form::<RentState>(names::RENT_STATE);
    w.form::<SlotAsk>(names::SLOT_ASK);
    w.form::<SlotAnswer>(names::SLOT_ANSWER);
    w.form::<EndEvidence>(names::END_EVIDENCE);
    w.form::<Cost>(names::COST);
    w.form::<Finish>(names::FINISH);
    w.form::<ResultRecord>(names::RESULT_RECORD);
    w.form::<ResultSeen>(names::RESULT_SEEN);
    w.form::<Option<Report>>(names::REPORT_FOUND);
    w.form::<Delivery>(names::DELIVERY);
    w.form::<OrderStatusSeen>(names::ORDER_STATUS_SEEN);
    w.form::<ReportPageAsk>(names::REPORT_PAGE_ASK);
    w.form::<ReportPageSeen>(names::REPORT_PAGE_SEEN);
    w.form::<ReportIntake>(names::REPORT_INTAKE);
    w.form::<ReportAck>(names::REPORT_ACK);
    w.form::<ReportHandover>(names::REPORT_HANDOVER);
    w.form::<Id>(names::REPORT_ID);
}
