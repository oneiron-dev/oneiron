//! Wire types shared by name and encoding with gpu.scope, not by a production dependency.

use core_pack_api::base::{Id, register::Name};
use core_pack_api::rows::{scope::Moment, store::BlobHash};
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame, RequestKey};
use serde::{Deserialize, Serialize};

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

/// How a job is stopped. A force is the stronger one: nothing takes it back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StopKind {
    #[default]
    Graceful,
    Force,
}

/// The request of `gpu.scope.stop`. No kind is a graceful stop, and the bytes are then those of `ScopeKey`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeStop {
    pub key: Id,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "absent_at_the_end"
    )]
    pub kind: Option<StopKind>,
}

/// Reads a field at the END of a form that is left out of the bytes when absent. A tail that is no such field reads
/// as absent here, and the strict reader (`body::decode`) then refuses the bytes, which are not those of the form.
fn absent_at_the_end<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    Ok(Option::<T>::deserialize(from).unwrap_or(None))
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

/// A complete checkpoint of a resumable workload: its digest and the moment it was complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointSeen {
    pub digest: BlobHash,
    pub at: Moment,
}

/// What a scope can tell of a key beside its state: the strongest stop it put to the key's unit, and the workload's
/// latest complete checkpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeTold {
    pub stop: Option<StopKind>,
    pub checkpoint: Option<CheckpointSeen>,
}

/// The answer of `gpu.scope.look_up`: the state, then what else the host can tell, left out of the bytes when absent.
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

/// The key returned by Gate, not a locally allocated request number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub operation: Name,
    pub request: RequestKey,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalRow {
    pub key: Id,
    pub state: ScopeState,
    pub pending: Option<Pending>,
    pub updated_at: Moment,
}

pub(crate) mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("gpu.form.nothing");
    pub const SCOPE_FACTS: Name = Name::new("gpu.form.scope_facts");
    pub const SCOPE_LAUNCH: Name = Name::new("gpu.form.scope_launch");
    pub const SCOPE_KEY: Name = Name::new("gpu.form.scope_key");
    pub const SCOPE_STATE: Name = Name::new("gpu.form.scope_state");
    pub const SCOPE_SIGNAL: Name = Name::new("gpu.form.scope_signal");
    pub const SCOPE_OUTPUT_ASK: Name = Name::new("gpu.form.scope_output_ask");
    pub const SCOPE_OUTPUT_BYTES: Name = Name::new("gpu.form.scope_output_bytes");
    pub const REQUEST_FRAME: Name = Name::new("linux-scope.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("linux-scope.form.far_answer");
    pub const OUTCOME_TOLD: Name = Name::new("linux-scope.form.outcome_told");
}

pub(crate) fn walk<W: FormWalker>(w: &mut W) {
    w.form::<()>(names::NOTHING);
    w.form::<ScopeFacts>(names::SCOPE_FACTS);
    w.form::<ScopeLaunch>(names::SCOPE_LAUNCH);
    w.form::<ScopeStop>(names::SCOPE_KEY);
    w.form::<ScopeState>(names::SCOPE_STATE);
    w.form::<ScopeSignal>(names::SCOPE_SIGNAL);
    w.form::<ScopeOutputAsk>(names::SCOPE_OUTPUT_ASK);
    // Scope returns the output stretch itself, without a postcard length prefix.
    w.bytes(names::SCOPE_OUTPUT_BYTES);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
}
