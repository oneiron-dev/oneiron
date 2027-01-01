//! The provider pack `provider.modal`: sandboxes at Modal, through a small control app in each workspace, for the port
//! `compute.rent` of the pack `compute`.
//!
//! The one decision it hides: how Modal is asked for a box, told to end it, and read for what it cost. Which box is
//! made, for whom and from what money is the scheduler's.
//!
//! Where to look: [`declaration`] is what the core carries the pack by; [`wire`] the requests and the reading of the
//! answers; [`price`] what a box costs; [`guard`] what must hold before anything leaves; [`body`] the entries.

pub mod body;
pub mod declaration;
pub mod forms;
pub mod guard;
pub mod price;
pub mod wire;

#[cfg(test)]
mod tests;

use core_pack_api::base::register::Name;
use core_pack_api::{FormWalker, Version};

pub use declaration::declaration;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = forms_compute::names::provider::MODAL;

pub const VERSION: Version = Version::new(0, 1, 0);

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> body::ProviderBody {
    body::ProviderBody::new()
}

/// Walks every form the declaration names, once each.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// Its verbs. The entries of the port and the outcome are called by the core alone.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Fills `compute.rent.quote`. What it offers for a workload.
    pub const QUOTE: Name = Name::new("provider.modal.quote");
    /// Fills `compute.rent.up`. Makes one box for one key.
    pub const UP: Name = Name::new("provider.modal.up");
    /// Fills `compute.rent.down`. Ends a box, or deletes a volume.
    pub const DOWN: Name = Name::new("provider.modal.down");
    /// Fills `compute.rent.look_up`. What became of the box of a key.
    pub const LOOK_UP: Name = Name::new("provider.modal.look_up");
    /// Fills `compute.rent.meter`. One page of the account's meter.
    pub const METER: Name = Name::new("provider.modal.meter");
    /// Fills `compute.rent.exec`. Runs one command in a box.
    pub const EXEC: Name = Name::new("provider.modal.exec");
    /// Fills `compute.rent.exec_read`. A command's state and output.
    pub const EXEC_READ: Name = Name::new("provider.modal.exec_read");
    /// Where the core tells what became of a request that left: only the core calls it.
    pub const OUTCOME: Name = Name::new("provider.modal.outcome");
    /// The Owner names a workspace at Modal and the handle of the kept token of its control app.
    pub const ACCOUNT_BIND: Name = Name::new("provider.modal.account.bind");
    /// The Owner lets an account go: nothing is asked for it any more.
    pub const ACCOUNT_UNBIND: Name = Name::new("provider.modal.account.unbind");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("provider.modal.account.list");
}

/// Its kinds of row. None holds the state of a box: that is the scheduler's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An account and the handle of its kept login (never a value).
    pub const ACCOUNT: Name = Name::new("provider.modal.account");
    /// A request that left, under the create's key or the id of the end or the command: what it was about, and what
    /// the core said of it.
    pub const REQUEST: Name = Name::new("provider.modal.request");
}

/// The port to Modal, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const API: Name = Name::new("provider.modal.api");
    /// A read outside.
    pub const GET: Name = Name::new("provider.modal.api.get");
    /// The paid create of a box (an effect outside; asked about again by its key).
    pub const CREATE: Name = Name::new("provider.modal.api.create");
    /// The end of a box, or the delete of a volume (an effect outside).
    pub const END: Name = Name::new("provider.modal.api.end");
    /// One command in a box (an effect outside).
    pub const EXEC: Name = Name::new("provider.modal.api.exec");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("provider.modal.rows");
    /// Something at Modal: its making, its use and its end.
    pub const BOX: Name = Name::new("provider.modal.box");
    pub const ACCOUNT_ROWS: Name = Name::new("provider.modal.account_rows");
    pub const ALL: [Name; 3] = [ROWS, BOX, ACCOUNT_ROWS];
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: what names it at Modal.
    pub const ACCOUNT: Purpose = Purpose::new("provider.modal.account.v1");
    /// The id of a request's row: its act and its number.
    pub const REQUEST: Purpose = Purpose::new("provider.modal.request.v1");
    /// What stands for an account's row at the scheduler: another login or another name is another one.
    pub const BINDING: Purpose = Purpose::new("provider.modal.binding.v1");
    /// An answer of Modal, kept by its digest.
    pub const EVIDENCE: Purpose = Purpose::new("provider.modal.evidence.v1");
    pub const ALL: [Purpose; 4] = [ACCOUNT, REQUEST, BINDING, EVIDENCE];
}

/// Its words: what its entries refuse with, and what they tell the scheduler.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An ask, a row or an answer of the control app does not read as its form.
    pub const UNREADABLE: Name = Name::new("provider.modal.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("provider.modal.no_such_entry");
    /// The account is not bound inside the call's place.
    pub const NO_SUCH_ACCOUNT: Name = Name::new("provider.modal.no_such_account");
    /// The port is answered to the pack `compute` alone.
    pub const NOT_THE_SCHEDULER: Name = Name::new("provider.modal.not_the_scheduler");
    /// The control app refused the token: bind the account again.
    pub const LOGIN_REFUSED: Name = Name::new("provider.modal.login_refused");
    /// The request names an account, or an enrolment of it, that this pack does not hold.
    pub const WRONG_ACCOUNT: Name = Name::new("provider.modal.wrong_account");
    /// The control app answers for another workspace than the account names.
    pub const WRONG_WORKSPACE: Name = Name::new("provider.modal.wrong_workspace");
    /// The control app in the workspace is not the one this pack carries: the Owner deploys it again.
    pub const WRONG_CONTROL_APP: Name = Name::new("provider.modal.wrong_control_app");
    /// Modal refused the create for the workspace's usage limit, and made nothing.
    pub const USAGE_LIMIT: Name = Name::new("provider.modal.usage_limit");
    /// The workspace's volumes would reach the cap: nothing is made.
    pub const VOLUME_CAP: Name = Name::new("provider.modal.volume_cap");
    /// Only a scratch volume made for a lease is deleted here.
    pub const NOT_SCRATCH: Name = Name::new("provider.modal.not_scratch");
    /// Modal billed the workspace money: nothing more is made.
    pub const BILLED: Name = Name::new("provider.modal.billed");
    /// It stands under another vault's tag.
    pub const NOT_ITS_OWN: Name = Name::new("provider.modal.not_its_own");
    /// The request could not leave, or arrive, in time.
    pub const TOO_LATE: Name = Name::new("provider.modal.too_late");
    /// The create's key does not follow from its effect.
    pub const WRONG_KEYS: Name = Name::new("provider.modal.wrong_keys");
    pub const ALL: [Name; 15] = [
        UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_ACCOUNT,
        NOT_THE_SCHEDULER,
        LOGIN_REFUSED,
        WRONG_ACCOUNT,
        WRONG_WORKSPACE,
        WRONG_CONTROL_APP,
        USAGE_LIMIT,
        VOLUME_CAP,
        NOT_SCRATCH,
        BILLED,
        NOT_ITS_OWN,
        TOO_LATE,
        WRONG_KEYS,
    ];
}
