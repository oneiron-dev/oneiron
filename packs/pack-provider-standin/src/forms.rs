//! The pack's own forms: what names an account at the stand-in, and the core's frames under this pack's names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::Versioned;
use forms_compute::rent::{self, RequestCtx, UpOutcome};
use serde::{Deserialize, Serialize};

/// The names of the forms that are not the port's.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("provider.standin.form.nothing");
    pub const CONNECT_ARGS: Name = Name::new("provider.standin.form.connect_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.standin.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.standin.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.standin.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.standin.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.standin.form.far_answer");
}

/// The input of `provider.standin.account.connect`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectArgs {
    pub v: u16,
    /// The workspace at the stand-in.
    pub workspace: String,
    /// The handle of its kept key (never a value).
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
}

/// The row of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub workspace: String,
    pub login: Id,
}

/// The row of a request that was journalled, under the create's key or the id of the end or the command. It stays when
/// the request is told: one key makes one box, and one id runs one command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRow {
    /// The act it left under and its number in it.
    pub request: Id,
    pub about: About,
    /// When it was asked for; it leaves after that act.
    pub asked_at: Moment,
    /// What the core said of it; `None`: nothing yet.
    pub told: Option<UpOutcome>,
}

/// What a request was for, as its outcome is told by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum About {
    Create {
        ctx: RequestCtx,
        create_key: Id,
        effect: Id,
        offer_digest: Id,
    },
    End {
        op_id: Id,
    },
    Exec {
        ctx: RequestCtx,
        exec_id: Id,
        lease: RowKey,
    },
}

impl About {
    pub fn effect(&self) -> Option<Id> {
        match self {
            About::Create { effect, .. } => Some(*effect),
            _ => None,
        }
    }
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
    rent::walk_exec(w);
    w.form::<()>(names::NOTHING);
    w.form::<ConnectArgs>(names::CONNECT_ARGS);
    w.form::<AccountSeen>(names::ACCOUNT_SEEN);
    w.form::<Vec<AccountSeen>>(names::ACCOUNTS);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}
