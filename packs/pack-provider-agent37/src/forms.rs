//! The pack's own forms: what names an account at Agent37, and the core's frames under this pack's names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::Versioned;
use forms_compute::rent::{self, RequestCtx, UpOutcome};
use serde::{Deserialize, Serialize};

/// The names of the forms that are not the port's.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("provider.agent37.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("provider.agent37.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.agent37.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.agent37.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.agent37.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.agent37.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.agent37.form.far_answer");
}

/// The input of `provider.agent37.account.connect`.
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
    pub workspace: String,
}

/// The row of an account: one workspace, which has one wallet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    /// The workspace the key is of.
    pub workspace: String,
    /// The handle of the key kept for `api.agent37.com`, where it goes as a bearer token (never a value).
    pub billing_login: Id,
    /// The handle of the key kept for `sandbox.agent37.app`, where it goes in `X-Agent37-Key`.
    pub sandbox_login: Id,
}

/// The row of a request that was journalled. It stays when the request is told: one key makes one instance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRow {
    /// The act it left under and its number in it.
    pub request: Id,
    pub about: About,
    /// It may leave for the first time before this moment alone: the core cannot be told so yet (COMPUTE-N4).
    pub not_after: Moment,
    /// What the core said of it; `None`: nothing yet.
    pub told: Option<UpOutcome>,
    /// The id of the instance that this very create was answered with.
    pub made: Option<String>,
}

/// What a request was for, as its outcome is told by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum About {
    Create(Box<Create>),
    /// The end of this id.
    End(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Create {
    pub ctx: RequestCtx,
    pub create_key: Id,
    pub effect: Id,
    pub offer_digest: Id,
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
