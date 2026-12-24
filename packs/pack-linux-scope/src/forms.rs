//! The forms of the port `gpu.scope`, from the crate of the forms `gpu-jobs` publishes, and this pack's own row: the
//! journal of what it asked the host.

use core_pack_api::base::{Id, register::Name};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame, RequestKey};
use serde::{Deserialize, Serialize};

pub use forms_gpu::{
    CheckpointSeen, DeviceClaim, DeviceFacts, End, Request, RunningHere, ScopeFacts, ScopeKey,
    ScopeLaunch, ScopeLookedUp, ScopeOutput, ScopeOutputAsk, ScopeSeen, ScopeSignal, ScopeState,
    ScopeStop, ScopeTold, Sharing, Signal, StopKind, Tool,
};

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
