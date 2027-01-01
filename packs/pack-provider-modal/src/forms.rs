//! The pack's own forms: what names an account at Modal, and the core's frames under this pack's names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::rent;
use serde::{Deserialize, Serialize};

/// The names of the forms that are not the port's.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("provider.modal.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("provider.modal.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.modal.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.modal.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.modal.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.modal.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.modal.form.far_answer");
}

/// The input of `provider.modal.account.connect`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectArgs {
    pub v: u16,
    /// The workspace, as its name stands in the address of its control app.
    pub workspace: String,
    /// The address of the control app in that workspace.
    pub host: String,
    /// The handle of the kept bearer token of that app (never a value).
    pub login: Id,
}

/// An account as the pack's verbs answer it: with no handle of a login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub v: u16,
    pub account: Id,
    /// What stands for its row (`purposes::BINDING`): the scheduler's own account row pins it.
    pub binding_commit: Id,
    pub workspace: String,
    pub host: String,
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    rent::walk_box(w);
    rent::walk_exec(w);
    w.form::<()>(names::NOTHING);
    w.form::<ConnectArgs>(names::CONNECT_ARGS);
    w.form::<AccountSeen>(names::ACCOUNT_SEEN);
    w.form::<Vec<AccountSeen>>(names::ACCOUNTS);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}
