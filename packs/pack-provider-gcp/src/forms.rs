//! The pack's own forms: what names an account at Google Cloud, and the core's frames under this pack's names.

use crate::wire::{Budget, Cost};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::Versioned;
use forms_compute::rent::{self, RequestCtx, UpOutcome};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    pub row: AccountRow,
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

/// The row of an account: one project on one billing account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub project: String,
    /// The billing account the project must be on, as Google names it (`billingAccounts/` and the number): another one
    /// is another bucket.
    pub billing_account: String,
    /// The handle of the kept login, which renews itself by its client (never a value).
    pub login: Id,
    /// Which kinds of machine the credit may pay for.
    pub sku_policy: Name,
}

/// The row of a request that was journalled. It stays when the request is told: one key makes one machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRow {
    /// The act it left under and its number in it.
    pub request: Id,
    pub about: About,
    /// It may leave for the first time before this moment alone: the core cannot be told so yet (COMPUTE-N4).
    pub not_after: Moment,
    /// What the core said of it; `None`: nothing yet.
    pub told: Option<UpOutcome>,
}

/// What a request was for, as its outcome is told by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum About {
    Create(Box<Create>),
    /// The end of this id.
    End(Id),
    /// Cost messages, under the login of this account.
    Pull(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Create {
    pub ctx: RequestCtx,
    pub create_key: Id,
    pub effect: Id,
    pub offer_digest: Id,
}

/// The last figure of each budget of an account, as a message told it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadoutRow {
    pub costs: BTreeMap<Budget, Cost>,
    /// When the last message came that does not read: until a later figure, more may stand than is known.
    pub unread: Option<Moment>,
}

/// An input of the pack's own says its version, as one of the port does.
impl Versioned for ConnectArgs {
    fn v(&self) -> u16 {
        self.v
    }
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
