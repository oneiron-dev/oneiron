//! The GCE pack's own forms: its account and box rows, and the input and output of its account verbs.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms its verbs declare.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("rented.gce.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("rented.gce.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("rented.gce.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("rented.gce.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("rented.gce.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("rented.gce.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("rented.gce.form.far_answer");
}

/// `rented.gce.account.connect`'s input: a GCE project id and the HANDLE of its kept login (never a value).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectArgs {
    pub project: String,
    pub login: Id,
}

/// An account as its verbs answer it. The account's id is `Id::of("rented.gce.account", [project])`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub account: Id,
    pub project: String,
}

/// The row of an account (form by name: a field may be added later).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub project: String,
    pub login: Id,
}

/// How a box this pack asked for stands, as far as this pack knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxStand {
    /// The create was journalled; its outcome is not told yet.
    CreateAsked,
    /// GCE took the create (its answer was an operation on the box).
    Created,
    /// GCE refused the create, with this pack's word: nothing was made.
    CreateRefused { word: Name },
    /// The delete was journalled; GCE has not said the box is gone.
    DeleteAsked,
}

/// The row of a box (form by name). Keyed by gpu-jobs' key; ids and states only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxRow {
    pub account: Id,
    pub name: String,
    pub zone: String,
    pub class: String,
    pub region: String,
    pub rate: u64,
    pub stand: BoxStand,
    /// The act whose create or delete is out: its outcome is told under it.
    pub act: Id,
    pub at: Moment,
}
