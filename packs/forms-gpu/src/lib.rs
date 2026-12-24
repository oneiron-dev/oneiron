//! The forms of an order for a machine and of the ports `gpu.scope` and `gpu.rent`: the request, the order and its
//! attempts, what a scope runs, a rented box. Every other crate that sends or reads one names this crate: `pack-gpu-
//! jobs` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order
//! written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use serde::ser::SerializeStruct as _;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What one attempt of an order needs of a machine. An order that claims threads and memory and no device is an
/// ordinary order: nothing here assumes a device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The least device memory; 0 takes any. An attempt that shares takes this much of the device: others run beside it
    /// while what each states fits together. With 0 it does not say what it takes, and nothing runs beside it.
    pub memory_mib: u64,
    /// Each must be among the device's features.
    pub features: Vec<String>,
    /// A claim that does not say it takes its devices alone shares them.
    #[serde(default)]
    pub sharing: Sharing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sharing {
    /// Alone: the attempt starts on an empty device, and nothing else starts there until it ends.
    Exclusive,
    #[default]
    Shared,
}

/// A named tool: a machine's offer lists the ones it has, a request the ones it needs. An empty version takes any.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub version: String,
}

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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub machines: Vec<Id>,
    pub devices: Vec<String>,
    pub caps: Vec<String>,
}

/// Machine preference, required warm inputs and the work role of a lane order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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

/// How a job is stopped. The order is the strength: the strongest kind asked so far is in force. So a repeat changes
/// nothing, a graceful request after a force changes nothing, and a force takes the place of a graceful one under way.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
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

/// A complete checkpoint of a resumable workload, as its scope tells of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointSeen {
    pub digest: BlobHash,
    /// The moment it was complete.
    pub at: Moment,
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
    Open {
        blocked: Vec<Blocker>,
        earliest: Option<Moment>,
    },
    /// Attempt `n` is placed.
    Placed {
        n: u16,
    },
    Done,
    GivenUp {
        why: Name,
    },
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
    /// was. No answer tells it ([`told`]).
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
    /// or the machine did not serve them). Such an output holds no bytes and is never asked for again. The one word
    /// under which it holds bytes is `gpu.attempt_open`: they are what the run had written when its machine last told
    /// of it, and the end's take their place.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadRef {
    pub workload: Id,
}

/// The input of `gpu.order.read` and `gpu.order.list`'s item; the output of `place`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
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
    pub cancelled: Option<CancelSeen>,
    pub placements: Vec<(u16, PlacementRow)>,
    #[serde(with = "told::list")]
    pub attempts: Vec<(u16, AttemptRow)>,
    /// The outputs of the order that have a row: the attempt's number, the output's name, and the row (hash, bytes,
    /// declared, refused). A stretch of one output's bytes is read with `gpu.output.read`.
    pub outputs: Vec<(u16, String, OutputRow)>,
}

/// Where a waiting order stands, and why. `gpu.order.read` answers it right after [`OrderSeen`] while the order waits for
/// a card or behind another order, and nothing in its place otherwise: who reads `OrderSeen` alone reads the bytes it
/// always read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStands {
    /// The order served before it: one that waits too, or one that has the card it waits for. `None`: no order.
    pub waits_behind: Option<Id>,
    /// The rule that put it there: `by_share` or `first_come`, as `gpu.rank.rule` says; `fit`, where it waits for device
    /// memory to free; `alone`, where it waits for an order that takes a card alone, or for an empty card.
    pub rule: Name,
    /// Why `rule` is `first_come` though `gpu.rank.rule` says `by_share`: the word with which the lane economy's port
    /// (`lane.share_used`) ended, when it gave no answer. `None`: the rule is the one the Setting names, or none of the two.
    pub why: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderListed {
    pub order: Id,
    pub class: OrderClass,
    pub state: OrderState,
}

/// The input of `gpu.output.read`: one output's stretch of bytes, read by its key, or (`name: None`) the list of an
/// order's outputs, and what its attempt `n` ran on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputAsk {
    pub order: Id,
    pub n: u16,
    pub name: Option<String>,
    pub from: u64,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct OutputsSeen {
    /// With no name asked: every output of the order that has a row. With a name: that one output's row alone.
    pub outputs: Vec<(u16, String, OutputRow)>,
    /// The stretch asked for, when one output was named.
    pub bytes: Vec<u8>,
    /// With no name asked: what the attempt `n` ran on, when its scope told it. At the end of the form and left out of
    /// the bytes when absent.
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub ran_on: Option<RanOn>,
    /// With no name asked: what the host of the attempt `n` said when it failed to make or start its unit, when its
    /// scope told it. At the end of the form and left out of the bytes when absent.
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub said: Option<String>,
}

/// Each of the two last fields is left out when absent, but where `said` is written `ran_on` is too: left out, it would
/// be read from the bytes of `said`.
impl Serialize for OutputsSeen {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let fields = match (&self.ran_on, &self.said) {
            (_, Some(_)) => 4,
            (Some(_), None) => 3,
            (None, None) => 2,
        };
        let mut form = to.serialize_struct("OutputsSeen", fields)?;
        form.serialize_field("outputs", &self.outputs)?;
        form.serialize_field("bytes", &self.bytes)?;
        if fields > 2 {
            form.serialize_field("ran_on", &self.ran_on)?;
        }
        if fields > 3 {
            form.serialize_field("said", &self.said)?;
        }
        form.end()
    }
}

/// What an attempt's program ran on, as its scope read it from the machine when it started the unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RanOn {
    /// `None`: the attempt was given no card, and saw none.
    pub card: Option<GivenCard>,
    pub kernel: MachineText,
    /// Every tool the request names, with its version on the machine.
    pub tools: Vec<(String, MachineText)>,
}

/// The one card an attempt was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenCard {
    /// Its id on the machine, by which the placement names it.
    pub id: String,
    /// What the tool of the card's driver calls it.
    pub name: MachineText,
    /// The version of that driver.
    pub driver: MachineText,
}

/// A text of the machine's own. What could not be read is said to be so, and never guessed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineText {
    NotRead,
    Read(String),
}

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
    Running {
        cutoff_at: Option<Moment>,
    },
    Stopping,
    Ended {
        end: End,
        outputs: Vec<ScopeOutput>,
    },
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

/// The answer of `gpu.scope.look_up` of a scope that does not tell what the unit runs on: the state, then what else the
/// scope can tell. A scope that can tell nothing more answers the bytes of `ScopeState`. At the end of the form and left
/// out of the bytes when absent.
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

/// The whole answer of `gpu.scope.look_up`: a [`ScopeSeen`], and after it what the unit runs on, read when it was
/// started, what it has written so far, and what its host said when it failed to make or start the unit. A scope that
/// tells none of them answers the bytes of `ScopeSeen`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ScopeLookedUp {
    pub state: ScopeState,
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub told: Option<ScopeTold>,
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub ran_on: Option<RanOn>,
    /// While the unit of a rented box runs: each output of its workload that stands by now, with the length and the
    /// hash its file has at this moment. It may still grow or be written again.
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub so_far: Option<Vec<ScopeOutput>>,
    /// The host's own words of a unit it failed to make or start, which never ran: the command it ran, how it ended
    /// and what it said.
    #[serde(default, deserialize_with = "absent_at_the_end")]
    pub said: Option<String>,
}

/// Each of the four last fields is left out when absent, but where one is written those before it are too: left out,
/// they would be read from its bytes.
impl Serialize for ScopeLookedUp {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let fields = match (&self.told, &self.ran_on, &self.so_far, &self.said) {
            (_, _, _, Some(_)) => 5,
            (_, _, Some(_), None) => 4,
            (_, Some(_), None, None) => 3,
            (Some(_), None, None, None) => 2,
            (None, None, None, None) => 1,
        };
        let mut form = to.serialize_struct("ScopeLookedUp", fields)?;
        form.serialize_field("state", &self.state)?;
        if fields > 1 {
            form.serialize_field("told", &self.told)?;
        }
        if fields > 2 {
            form.serialize_field("ran_on", &self.ran_on)?;
        }
        if fields > 3 {
            form.serialize_field("so_far", &self.so_far)?;
        }
        if fields > 4 {
            form.serialize_field("said", &self.said)?;
        }
        form.end()
    }
}

/// The request of `gpu.scope.output`: a stretch of one output's bytes. The answer is the bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeOutputAsk {
    pub key: Id,
    pub name: String,
    pub from: u64,
    pub len: u64,
}

/// What one box is asked for, bound to the one attempt it would serve.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub rent: RentQuoteAsk,
    pub order: Id,
    pub count: u16,
    /// The most the workload runs, in ms.
    pub span: u64,
    /// The unit of the line that pays.
    pub currency: Name,
    /// When the lead's job is over, by his deadline or a sooner end he bound: nothing of the box bills after it.
    pub limit: Moment,
    /// The ticket the order stands under.
    pub scope: Id,
    /// The key of the attempt.
    pub job: Id,
    /// The classes that would do; empty: the provider picks.
    pub candidates: Vec<String>,
}

/// One exact offer for an [`Ask`]. Any other value of any field is another offer and is authorised again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub ask: Ask,
    /// The pack that offers.
    pub pack: Name,
    pub class: String,
    pub region: String,
    pub read_at: Moment,
    pub expires: Moment,
    /// The absolute end the provider keeps by itself.
    pub ends_at: Moment,
    pub tariff: Id,
    pub opening: u64,
    /// The most everything of the box may bill, in the ask's currency.
    pub maximum: u64,
    pub supported: bool,
    /// Until when the box's disk is kept and paid inside the maximum.
    pub custody_until: Moment,
    /// The provider's own terms: opaque here, compared byte for byte.
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub terms: Vec<u8>,
}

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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
    pub kept_disk_rate: Option<u64>,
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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
    pub up_told: Option<bool>,
}

/// The request of `gpu.rent.look_up`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentLookUp {
    pub key: Id,
    pub account: Id,
    /// As `RentDown::up_told`. At the end of the form and left out of the bytes when absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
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
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "doubt_at_the_end"
    )]
    pub not_confirmed: bool,
}

/// What a provider answers about one key (`up`, `down`, `look_up`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RentState {
    /// The provider has no box under the key, and says so as proof.
    NotThere,
    /// The request was taken; the box is not up yet.
    Asked,
    Up {
        resource: String,
        rate: u64,
        machine: Option<Id>,
    },
    /// The box is down and its disk is gone; `billed_ms` is the provider's own measure, when it gives one.
    Gone {
        billed_ms: Option<u64>,
    },
    /// The provider refused, with a word of this pack (`gpu.box_has_no_end`) or of its own.
    Refused {
        word: Name,
    },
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

impl StopKind {
    pub fn is_graceful(&self) -> bool {
        *self == StopKind::Graceful
    }
}

impl Offer {
    /// Why this is no offer for `ask` that may be taken at `now`; `None` when it is.
    pub fn refuses(&self, ask: &Ask, now: Moment) -> Option<&'static str> {
        let ask_at = &ask.rent;
        let checks = [
            (self.ask == *ask, "it answers another ask"),
            (
                ask.count == 1 && ask.span > 0,
                "it is not for one box and a bounded run",
            ),
            (self.supported, "the provider does not support it"),
            (
                self.read_at <= now && now < self.expires,
                "its price is not current",
            ),
            (
                self.maximum > 0 && self.opening <= self.maximum,
                "its maximum does not cover it",
            ),
            (
                now < self.ends_at && self.ends_at <= self.custody_until,
                "its end is not after now and before its custody's",
            ),
            (
                self.custody_until <= ask.limit,
                "it bills past the deadline",
            ),
            (
                ask.candidates.is_empty() || ask.candidates.contains(&self.class),
                "it is of another class",
            ),
            (
                ask_at.region.is_empty() || ask_at.region == self.region,
                "it is in another region",
            ),
        ];
        checks
            .into_iter()
            .find(|(holds, _)| !holds)
            .map(|(_, why)| why)
    }
}

/// Reads a field that stands at the END of a port's form and is left out of the bytes when absent: bytes that end
/// before it read as `None`, so a form written before the field was added still reads. Port forms are postcard,
/// which has no word for "no more fields": a last field that does not read is read as absent.
fn absent_at_the_end<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    Ok(Option::<T>::deserialize(from).unwrap_or(None))
}

/// Reads `UpTold::not_confirmed`: bytes that end before it read as false, so a form written before the field was
/// added still reads; a byte there that is not the byte of "false" reads as a doubt, the side on which a box is
/// looked for and never written gone.
fn doubt_at_the_end<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    Ok(u8::deserialize(from).is_ok_and(|byte| byte != 0))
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

// Postcard has no deserialize_any. At the end of a top-level form every remaining
// byte reads as a u8, with no length or option tag before it.
fn remaining_bytes<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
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

pub mod told;
