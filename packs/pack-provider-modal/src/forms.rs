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
    /// Its box is proved gone.
    pub ended: bool,
}

/// The names of volumes and the bytes each may grow to.
pub type Reserved = Vec<(String, u64)>;

impl RequestRow {
    /// It is proved that the request did nothing.
    pub fn made_none(&self) -> bool {
        use UpOutcome::{DefinitelyUnsent, RejectedFinal};
        matches!(self.told, Some(DefinitelyUnsent | RejectedFinal))
    }

    /// Whether the account's token is still needed for it: its box may stand, or it has no end yet. A box that is known
    /// to have stood is ended by Modal at its time; one that nobody confirmed stays open until it is proved.
    pub fn is_open(&self, now: Moment) -> bool {
        let Some(create) = self.about.create() else {
            return self.told.is_none();
        };
        let over = self.ended || (self.stood && create.ends_at <= now);
        !over && !self.made_none()
    }
}

/// What a request was for, as its outcome is told by it.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum About {
    Create(CreateRow),
    End(Id),
    Exec(ExecRow),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateRow {
    pub ctx: RequestCtx,
    pub create_key: Id,
    /// Its hold pays for the box.
    pub effect: Id,
    pub offer_digest: Id,
    /// By then nothing of it stands: Modal ends the box.
    pub ends_at: Moment,
    /// The control app makes nothing after this moment.
    pub accept_by: Moment,
    /// What is held for its volumes until each is confirmed under the id Modal gave it.
    pub reserved: Reserved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecRow {
    pub ctx: RequestCtx,
    pub exec_id: Id,
    pub lease: RowKey,
}

impl About {
    pub fn create(&self) -> Option<&CreateRow> {
        match self {
            About::Create(one) => Some(one),
            _ => None,
        }
    }

    pub fn account(&self) -> Id {
        match self {
            About::Create(one) => one.ctx.account,
            About::Exec(one) => one.ctx.account,
            About::End(account) => *account,
        }
    }
}

/// An input of the pack's own says its version, as one of the port does.
macro_rules! versioned {
    ($($form:ty),+) => { $(impl Versioned for $form { fn v(&self) -> u16 { self.v } })+ };
}
versioned!(BindArgs, UnbindArgs);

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
