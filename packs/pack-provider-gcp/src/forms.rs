//! The pack's own forms: what names an account at Google Cloud, and the core's frames under this pack's names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::rent;
use serde::{Deserialize, Serialize};

/// The names of the forms that are not the port's.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("provider.gcp.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("provider.gcp.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.gcp.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.gcp.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.gcp.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.gcp.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.gcp.form.far_answer");
}

/// The input of `provider.gcp.account.connect`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectArgs {
    pub v: u16,
    /// The project.
    pub project: String,
    /// The billing account the project must be on: another one is another bucket.
    pub billing_account: String,
    /// The handle of the kept login, which renews itself by its client (never a value).
    pub login: Id,
    /// Which kinds of machine the credit may pay for.
    pub sku_policy: Name,
}

/// An account as the pack's verbs answer it: with no handle of a login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub v: u16,
    pub account: Id,
    /// What stands for its row (`purposes::BINDING`): the scheduler's own account row pins it.
    pub binding_commit: Id,
    pub project: String,
    pub billing_account: String,
    pub sku_policy: Name,
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    rent::walk_box(w);
    w.form::<()>(names::NOTHING);
    w.form::<ConnectArgs>(names::CONNECT_ARGS);
    w.form::<AccountSeen>(names::ACCOUNT_SEEN);
    w.form::<Vec<AccountSeen>>(names::ACCOUNTS);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}
