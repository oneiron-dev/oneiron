//! The pack's own forms: what names an account at Modal, and the core's frames under this pack's names.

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
    pub const NOTHING: Name = Name::new("provider.modal.form.nothing");
    pub const BIND_ARGS: Name = Name::new("provider.modal.form.bind_args");
    pub const UNBIND_ARGS: Name = Name::new("provider.modal.form.unbind_args");
    pub const ACCOUNT_SEEN: Name = Name::new("provider.modal.form.account_seen");
    pub const ACCOUNTS: Name = Name::new("provider.modal.form.accounts");
    pub const OUTCOME_TOLD: Name = Name::new("provider.modal.form.outcome_told");
    pub const REQUEST_FRAME: Name = Name::new("provider.modal.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("provider.modal.form.far_answer");
}

/// The input of `provider.modal.account.bind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub v: u16,
    /// The workspace, as its name stands in the address of its control app.
    pub workspace: String,
    /// The handle of the kept bearer token of that app (never a value).
    pub login: Id,
    pub terms: Terms,
}

/// What the Owner states of a workspace that no answer of Modal says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    /// The bytes its volumes stay under. Above Modal's own cap it changes nothing.
    pub volume_cap_bytes: u64,
    /// The credit Modal gives it anew each month, in millionths of a dollar. It is drawn down first.
    pub monthly_credit: Option<u64>,
    /// A credit given once, and its end. It is drawn down after the month's.
    pub promo_credit: Option<(u64, Moment)>,
}

/// The input of `provider.modal.account.unbind`.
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
    pub workspace: String,
    /// The address of its control app: the one its token is to be bound to.
    pub host: String,
}

/// The row of an account: one workspace, and the token of the one control app in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBindingRow {
    pub workspace: String,
    pub login: Id,
    pub terms: Terms,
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
    /// A box is known to have stood for it.
    pub stood: bool,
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
        /// By then nothing of it stands: Modal ends the box.
        ends_at: Moment,
        /// The volumes made with it, and what they may grow to in sum.
        volumes: Vec<String>,
        growth_bytes: u64,
    },
    End {
        account: Id,
    },
    Exec {
        ctx: RequestCtx,
        exec_id: Id,
        lease: RowKey,
    },
}

impl About {
    /// The effect of a create, whose hold pays for the box.
    pub fn effect(&self) -> Option<Id> {
        match self {
            About::Create { effect, .. } => Some(*effect),
            _ => None,
        }
    }

    pub fn account(&self) -> Id {
        match self {
            About::Create { ctx, .. } | About::Exec { ctx, .. } => ctx.account,
            About::End { account } => *account,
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
