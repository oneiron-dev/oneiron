//! The pack's rows, the inputs and outputs of its verbs (the `args` inside the core's frame; postcard) and the
//! forms of its three ports (postcard). The core reads none of them. A row is stored in the form that names its
//! fields, so a later field with a default reads the rows written before it.
//!
//! A machine, a line, a hold and a provider account are plain ids of other notions' things.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("gpu.form.nothing");
    pub const WORKLOAD_PIN: Name = Name::new("gpu.form.workload_pin");
    pub const WORKLOAD_REF: Name = Name::new("gpu.form.workload_ref");
    pub const WORKLOAD_SEEN: Name = Name::new("gpu.form.workload_seen");
    pub const PLACE_ARGS: Name = Name::new("gpu.form.place_args");
    pub const ORDER_REF: Name = Name::new("gpu.form.order_ref");
    pub const ORDER_SEEN: Name = Name::new("gpu.form.order_seen");
    pub const CALLER_KEY: Name = Name::new("gpu.form.caller_key");
    pub const ORDER_FOUND: Name = Name::new("gpu.form.order_found");
    pub const CANCEL_ARGS: Name = Name::new("gpu.form.cancel_args");
    pub const ORDER_OUTCOME: Name = Name::new("gpu.form.order_outcome");
    pub const ORDERS_SEEN: Name = Name::new("gpu.form.orders_seen");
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

/// What an order would like; a wish breaks ties and refuses nothing, except a warm input that is no cache.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Wishes {
    pub machine: Option<Id>,
    /// The warm inputs the order needs on one machine, by name.
    pub warm: Vec<WarmInput>,
    /// The work role the order is of (`training`, `inference`); empty: any.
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

/// A `gpu.cancel` row. `why` is a word of the caller's choice among this pack's words, or `gpu.stopped`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelRow {
    pub why: Name,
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
    pub cancelled: Option<CancelRow>,
    pub placements: Vec<(u16, PlacementRow)>,
    pub attempts: Vec<(u16, AttemptRow)>,
    /// The outputs of the order that have a row: the attempt's number, the output's name, and the row (hash, bytes,
    /// declared, refused). A stretch of one output's bytes is read with `gpu.output.read`.
    pub outputs: Vec<(u16, String, OutputRow)>,
}

/// The input of `gpu.order.by_key`: the caller's key, the same bytes as after the form of `gpu.order.place`.
pub type CallerKey = Vec<u8>;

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

/// The request of `gpu.scope.stop` and `gpu.scope.look_up`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeKey {
    pub key: Id,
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

/// The request of `gpu.scope.output`: a stretch of one output's bytes. The answer is the bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeOutputAsk {
    pub key: Id,
    pub name: String,
    pub from: u64,
    pub len: u64,
}

// ---- The forms of the port `gpu.rent` ----

/// The request of `gpu.rent.quote`: what the attempt needs of a box. The provider knows its own classes and
/// regions: with `class` or `region` empty it picks, among those the vault rents, the cheapest that meets the
/// request, and says in its terms which it quoted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentQuoteAsk {
    pub account: Id,
    pub request: Request,
    pub class: String,
    pub region: String,
}

/// What a provider asks for a box of one class at one region: the answer of `gpu.rent.quote`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentTerms {
    /// The class and the region these terms are for: a start is asked with them.
    pub class: String,
    pub region: String,
    /// Per second, in the unit of the payer's line.
    pub rate: u64,
    pub startup_ms: u64,
    pub teardown_ms: u64,
    /// The provider bills in steps of this length; 0: by the millisecond.
    pub rounding_ms: u64,
    /// The provider ends a box by itself at an asked end. A provider that cannot is not asked for a box.
    pub provider_ends_box: bool,
    /// The moment the provider's price list was read.
    pub quoted_at: Moment,
    /// Per second, in the unit of the payer's line: what the disk costs that a stop keeps, for as long as it is
    /// kept. A kept disk bills at the provider until the vault lets the box go. A provider that keeps none leaves
    /// it out. At the end of the form and left out of the bytes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "absent_at_the_end")]
    pub kept_disk_rate: Option<u64>,
}

/// Reads a field that stands at the END of a port's form and is left out of the bytes when absent: bytes that end
/// before it read as `None`, so a form written before the field was added still reads. Port forms are postcard,
/// which has no word for "no more fields": a last field that does not read is read as absent.
fn absent_at_the_end<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    Ok(Option::<T>::deserialize(from).unwrap_or(None))
}

/// The request of `gpu.rent.up`. It has no field for a secret: the account's login is the provider pack's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentUp {
    /// One key makes at most one box: a repeat under the same key finds the box and answers its state.
    pub key: Id,
    pub account: Id,
    pub class: String,
    pub region: String,
    /// The provider must end the box by itself no later than this.
    pub ends_at: Moment,
    /// The pairing link the box redeems to join the vault as a temporary machine; empty until the core gives one.
    pub link: Vec<u8>,
    /// The terms the box is rented by, exactly as `gpu.rent.quote` answered them: the provider rents by the terms it
    /// is handed, and refuses with `gpu.rent_terms_changed` when it no longer gives them. At the end of the form and
    /// left out of the bytes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "absent_at_the_end")]
    pub terms: Option<RentTerms>,
}

/// The request of `gpu.rent.down`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentDown {
    pub key: Id,
    pub account: Id,
    pub resource: Option<String>,
    /// The core's word on the box's create, from the box's row: `Some(true)` it was sent, `Some(false)` it was not.
    /// Only on this word may a provider answer `Gone` or `NotThere` for a key it finds nothing under. At the end of
    /// the form and left out of the bytes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "absent_at_the_end")]
    pub up_told: Option<bool>,
}

/// The request of `gpu.rent.look_up`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentLookUp {
    pub key: Id,
    pub account: Id,
    /// As `RentDown::up_told`. At the end of the form and left out of the bytes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "absent_at_the_end")]
    pub up_told: Option<bool>,
}

/// The request of `gpu.rent.up_told`, which this pack fills itself: the provider's pack hands on, from the outcome
/// entry of its create, what the core told it. No answer bytes. The core tells a create in three ways, and each has
/// its own bytes: sent (`sent: true`); failed, so that no box was or will be made (`sent: false` alone); and not
/// confirmed, so that a box may have been made (`sent: false, not_confirmed: true`). A doubt is never told as
/// "not sent": on that word the box is written gone and nothing is asked of the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpTold {
    /// The key of the rent, as in `RentUp`.
    pub key: Id,
    /// The create was sent to the provider. `false` with `not_confirmed` left out is the filler's word that no box
    /// was or will be made.
    pub sent: bool,
    /// The core's word when the create failed or is not confirmed; empty when it was sent.
    pub word: String,
    /// The core could not confirm the create: it may have happened. At the end of the form and left out of the
    /// bytes when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not", deserialize_with = "doubt_at_the_end")]
    pub not_confirmed: bool,
}

/// Reads `UpTold::not_confirmed`: bytes that end before it read as false, so a form written before the field was
/// added still reads; a byte there that is not the byte of "false" reads as a doubt, the side on which a box is
/// looked for and never written gone.
fn doubt_at_the_end<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    Ok(u8::deserialize(from).is_ok_and(|byte| byte != 0))
}

/// What a provider answers about one key (`up`, `down`, `look_up`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RentState {
    /// The provider has no box under the key, and says so as proof.
    NotThere,
    /// The request was taken; the box is not up yet.
    Asked,
    Up { resource: String, rate: u64, machine: Option<Id> },
    /// The box is down and its disk is gone; `billed_ms` is the provider's own measure, when it gives one.
    Gone { billed_ms: Option<u64> },
    /// The provider refused, with a word of this pack (`gpu.box_has_no_end`) or of its own.
    Refused { word: Name },
    /// The provider took the box away.
    TakenAway,
    CannotTell,
}

/// The request of `gpu.rent.report`, which this pack fills itself: what a provider's sweep shows under the vault's
/// label at one account. No answer bytes. A report that is not `whole` proves no absence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentReport {
    pub account: Id,
    pub whole: bool,
    pub boxes: Vec<ReportedBox>,
}

/// One box a sweep shows: the provider's name of it, the label of its key (`key_label`) and the provider's status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedBox {
    pub resource: String,
    pub key_label: String,
    pub status: String,
}

/// The label a box carries of its key (`RentUp.key`): the key's 32 bytes in base32 (`a` to `z`, then `2` to `7`; no
/// padding), 52 characters, so that it fits a provider's label of 63.
pub fn key_label(key: Id) -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let bits: Vec<usize> = key.as_bytes().iter().flat_map(|byte| (0..8).rev().map(move |bit| usize::from(byte >> bit & 1))).collect();
    bits.chunks(5).map(|five| LETTERS[five.iter().fold(0, |index, bit| index << 1 | bit) << (5 - five.len())] as char).collect()
}

/// The state of a box a sweep showed that no row of the vault knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnknownBoxState {
    /// A sweep showed it. Nothing was asked of its provider.
    Shown,
    /// The Owner let it go; the provider has not said that it is gone.
    LettingGo,
    /// The provider said it is gone, or a whole report no longer shows it.
    Gone,
}

/// A `gpu.unknown_box` row: ids, the provider's name of the box and its status. No content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownBoxRow {
    pub provider: Name,
    pub account: Id,
    pub resource: String,
    pub key_label: String,
    pub status: String,
    /// The moment of the report that first showed it.
    pub since: Moment,
    pub state: UnknownBoxState,
}

/// One unknown box as `gpu.unknown_box.list` gives it; `unknown` is the id `gpu.unknown_box.let_go` takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownBoxSeen {
    pub unknown: Id,
    pub row: UnknownBoxRow,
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
