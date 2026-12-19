//! The RunPod pack's own forms: its lease row, the statement's ask and answer, and the walk of
//! every form its verbs and its port name.

use crate::rent_port::RentUp;
use crate::rent_port::{self as rent, RentDown, RentLookUp, RentQuoteAsk, RentState, RentTerms};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use serde::{Deserialize, Serialize};

/// The names of the forms its verbs and its port declare.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("rented.runpod.form.nothing");
    pub const OUTCOME_TOLD: Name = Name::new("rented.runpod.form.outcome_told");
    /// The guard takes the core's frame of the lease it was armed for (`armed_about`).
    pub const ARMED_LEASE: Name = Name::new("rented.runpod.form.armed_lease");
    pub const STATEMENT: Name = Name::new("rented.runpod.form.statement");
    pub const REQUEST_FRAME: Name = Name::new("rented.runpod.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("rented.runpod.form.far_answer");
}

/// The row of one lease: the pod asked of RunPod under its idempotency key `(account, key)`, and
/// the money it holds. Kept when the pod is gone: `max_new` counts every lease ever made, and a
/// closed lease counts what it measured against `owner_cents`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRow {
    pub account: Id,
    /// gpu-jobs' key: one key makes at most one pod.
    pub key: Id,
    pub class: String,
    pub region: String,
    /// The booked pod's own catalogue listed rate, in cents an hour (used by the stop rule).
    pub listed: u64,
    /// The dearest eligible candidate's listed rate, in cents an hour (used for opening/booked).
    pub priced: u64,
    /// RunPod's absolute end of the pod, ms since the epoch. Never moved: a late boot shortens the
    /// run.
    pub stop_at: u64,
    /// The opening amount, in cents.
    pub opening: u64,
    /// What the lease reserves, in cents.
    pub booked: u64,
    /// What RunPod billed, in cents, once the pod is gone from `pods` and billed (unclamped).
    pub measured: Option<u64>,
    /// The create's request (its act and number, see `body::request_id`).
    pub create: Id,
    /// The in-flight end request, if any.
    pub end: Option<Id>,
    /// The pod id for which a DELETE has already been sent or journalled (never sent twice).
    pub ended_resource: Option<String>,
    /// RunPod's id of the pod, once RunPod named it for the key.
    pub resource: Option<String>,
    /// True once a seen pod is no longer listed in `snapshot.pods`.
    pub gone: bool,
    /// A Down, `stopAt`, or overpricing asked for the pod's end.
    pub stop: bool,
    /// Open from the create POST until the bill is measured, closed after.
    pub open: bool,
    /// The key of the recorded quote row used to price this lease.
    #[serde(default)]
    pub quote_key: Option<Vec<u8>>,
}

/// `rented.runpod.statement`'s answer to gpu-jobs' look-up form (the lease of its key under an
/// account), in cents, each shown apart: the opening amount, what is booked (reserved), what RunPod
/// billed (`None` until measured), and the listed rate of the dearest eligible candidate priced
/// from, in cents an hour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    pub opening: u64,
    pub booked: u64,
    pub measured: Option<u64>,
    pub priced: u64,
}

/// Every form the pack's verbs and its port name, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<RentQuoteAsk>(rent::FORM_QUOTE_ASK);
    w.form::<RentTerms>(rent::FORM_TERMS);
    w.form::<RentUp>(rent::FORM_UP);
    w.form::<RentDown>(rent::FORM_DOWN);
    w.form::<RentLookUp>(rent::FORM_LOOK_UP);
    w.form::<RentState>(rent::FORM_STATE);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
    w.form::<()>(names::NOTHING);
    w.form::<RowKey>(names::ARMED_LEASE);
    w.form::<Statement>(names::STATEMENT);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}
