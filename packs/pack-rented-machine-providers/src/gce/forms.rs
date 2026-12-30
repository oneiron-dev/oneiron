//! The GCE pack's own forms: its account row, and the input and output of its account verbs.

use crate::rent_port as rent;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use serde::{Deserialize, Serialize};

/// The names of the forms its verbs and compute port declare.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("rented.gce.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("rented.gce.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("rented.gce.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("rented.gce.form.accounts");
    pub const ACCOUNT_ASK: Name = Name::new("rented.gce.form.account_ask");
    pub const BOXES_SEEN: Name = Name::new("rented.gce.form.boxes_seen");
    pub const OUTCOME_TOLD: Name = Name::new("rented.gce.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("rented.gce.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("rented.gce.form.far_answer");
    pub const NOT_SWEPT: Name = Name::new("rented.gce.form.not_swept");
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

/// The row of a create the core has not told yet, keyed by the create's request (`act`, `number`): the box's key,
/// which the outcome entry hands to `gpu.rent.up_told`. Deleted when told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateRow {
    pub key: Id,
}

/// The row of a box GCE stopped by itself: the moment its machine stopped billing, in ms since the epoch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedRow {
    pub stopped_ms: u64,
}

/// The row of the newest delete this pack journalled for a box (keyed by gpu-jobs' key): the key, the account, the
/// delete's request id. Deleted with the box's stop row by a Down that finds the box gone, or by a sweep whose whole
/// listing of the account no longer shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteAskedRow {
    pub key: Id,
    pub account: Id,
    pub delete: String,
    /// The box's `zone/name` when no key of ours names it (an unknown box the Owner let go): the sweep forgets the
    /// row by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
}

/// One account the sweep could not sweep, and the word of the refusal (no content).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotSwept {
    pub account: Id,
    pub word: core_pack_api::base::register::Name,
}

/// `rented.gce.box.list`'s answer: the boxes under the vault's tag, and whether GCE's listing was whole (a listing
/// that is not whole proves no box absent).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxesSeen {
    pub whole: bool,
    pub boxes: Vec<crate::rent_port::ReportedBox>,
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<rent::RentQuoteAsk>(rent::FORM_QUOTE_ASK);
    w.form::<rent::RentTerms>(rent::FORM_TERMS);
    w.form::<rent::RentUp>(rent::FORM_UP);
    w.form::<rent::RentDown>(rent::FORM_DOWN);
    w.form::<rent::RentLookUp>(rent::FORM_LOOK_UP);
    w.form::<rent::RentState>(rent::FORM_STATE);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
    w.form::<()>(names::NOTHING);
    w.form::<ConnectArgs>(names::CONNECT_ARGS);
    w.form::<AccountSeen>(names::ACCOUNT_SEEN);
    w.form::<Vec<AccountSeen>>(names::ACCOUNTS);
    w.form::<Id>(names::ACCOUNT_ASK);
    w.form::<BoxesSeen>(names::BOXES_SEEN);
    w.form::<Vec<NotSwept>>(names::NOT_SWEPT);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}

#[cfg(test)]
mod tests {
    #[test]
    fn rented_gce_form_walker_covers_every_declared_verb() {
        let mut probe = core_pack_api::FormNames::default();
        crate::gce::forms(&mut probe);
        probe.against(&crate::gce::declaration()).unwrap();
    }
}
