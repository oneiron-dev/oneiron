//! The pack's own forms: what names an account at AWS, and the core's frames under this pack's names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::Versioned;
use forms_compute::rent::{self, RequestCtx, UpOutcome};
use serde::{Deserialize, Serialize};

/// The names of the forms that are not the port's.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("provider.aws.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("provider.aws.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.aws.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.aws.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.aws.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.aws.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.aws.form.far_answer");
}

/// The input of `provider.aws.account.connect`.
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
    pub owner_id: String,
    pub region: String,
}

/// The row of an account: one account of AWS, in the region its machines are made in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    /// The number of the AWS account: what AWS itself must answer as the owner of everything here.
    pub owner_id: String,
    pub region: String,
    /// The handle of the kept login (never a value).
    pub login: Id,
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
    /// The instance this very create made, once AWS named it.
    pub made: Option<Made>,
}

/// An instance, and when AWS named it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub id: String,
    pub at: Moment,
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
