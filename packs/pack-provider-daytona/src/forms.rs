//! The pack's own forms: what names an account at Daytona, and the core's frames under this pack's names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use forms_compute::Versioned;
use forms_compute::rent::{self, RequestCtx, UpOutcome};
use serde::{Deserialize, Serialize};

/// The names of the forms that are not the port's.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("provider.daytona.form.nothing");
    pub const BIND_ARGS: Name = Name::new("provider.daytona.form.bind_args");
    pub const UNBIND_ARGS: Name = Name::new("provider.daytona.form.unbind_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.daytona.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.daytona.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.daytona.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.daytona.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.daytona.form.far_answer");
}

/// The input of `provider.daytona.account.bind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub v: u16,
    /// The organization the key is of.
    pub organization: String,
    /// The handle of its kept API key (never a value).
    pub login: Id,
}

/// The input of `provider.daytona.account.unbind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnbindArgs {
    pub v: u16,
    pub account: Id,
}

/// An account as the pack's verbs answer it: with no handle of a login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub v: u16,
    pub account: Id,
    /// What stands for its row (`purposes::BINDING`): the scheduler's own account row pins it.
    pub binding_commit: Id,
    pub organization: String,
}

/// The row of an account: one organization, and the one key that reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBindingRow {
    pub organization: String,
    pub login: Id,
}

/// The row of a request that was journalled, under the create's key or the id of the end. It stays when the request is
/// told: one key makes one box.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRow {
    /// The act it left under and its number in it.
    pub request: Id,
    pub about: About,
    /// When it was asked for; it leaves after that act.
    pub asked_at: Moment,
    /// What the core said of it; `None`: nothing yet.
    pub told: Option<UpOutcome>,
    /// The id of the box it made or ends, once that is known: the meter names a box by its id alone.
    pub sandbox: Option<String>,
}

/// What a request was for, as its outcome is told by it.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum About {
    Create {
        ctx: RequestCtx,
        create_key: Id,
        effect: Id,
        offer_digest: Id,
    },
    End {
        account: Id,
        create_key: Id,
    },
}

impl About {
    /// The create the box came from, which its lease label is made of.
    pub fn create_key(&self) -> Id {
        match self {
            About::Create { create_key, .. } | About::End { create_key, .. } => *create_key,
        }
    }

    /// The effect of a create, whose hold pays for the box.
    pub fn effect(&self) -> Option<Id> {
        match self {
            About::Create { effect, .. } => Some(*effect),
            About::End { .. } => None,
        }
    }

    pub fn account(&self) -> Id {
        match self {
            About::Create { ctx, .. } => ctx.account,
            About::End { account, .. } => *account,
        }
    }
}

/// An input of the pack's own says its version, as one of the port does.
impl Versioned for BindArgs {
    fn v(&self) -> u16 {
        self.v
    }
}

impl Versioned for UnbindArgs {
    fn v(&self) -> u16 {
        self.v
    }
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    rent::walk_box(w);
    rent::walk_exec(w);
    w.form::<()>(names::NOTHING);
    w.form::<BindArgs>(names::BIND_ARGS);
    w.form::<UnbindArgs>(names::UNBIND_ARGS);
    w.form::<AccountSeen>(names::ACCOUNT_SEEN);
    w.form::<Vec<AccountSeen>>(names::ACCOUNTS);
    w.form::<OutcomeTold>(names::OUTCOME_TOLD);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}
