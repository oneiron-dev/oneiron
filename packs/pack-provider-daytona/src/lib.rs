//! The provider pack `provider.daytona`: sandboxes at Daytona, for the port `compute.rent` of the pack `compute`.
//!
//! The one decision it hides: how Daytona is asked for a box, told to end it, and read for what it cost. Which box
//! is made, for whom and from what money is the scheduler's.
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
pub const PACK: Name = forms_compute::names::provider::DAYTONA;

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
    pub const QUOTE: Name = Name::new("provider.daytona.quote");
    /// Fills `compute.rent.up`. Makes one box for one key.
    pub const UP: Name = Name::new("provider.daytona.up");
    /// Fills `compute.rent.down`. Stops or deletes a box.
    pub const DOWN: Name = Name::new("provider.daytona.down");
    /// Fills `compute.rent.look_up`. What became of the box of a key.
    pub const LOOK_UP: Name = Name::new("provider.daytona.look_up");
    /// Fills `compute.rent.meter`. One page of the account's meter.
    pub const METER: Name = Name::new("provider.daytona.meter");
    /// Fills `compute.rent.exec`. Runs one command in a box.
    pub const EXEC: Name = Name::new("provider.daytona.exec");
    /// Fills `compute.rent.exec_read`. A command's state and output.
    pub const EXEC_READ: Name = Name::new("provider.daytona.exec_read");
    /// Where the core tells what became of a request that left: only the core calls it.
    pub const OUTCOME: Name = Name::new("provider.daytona.outcome");
    /// The Owner names an organization at Daytona and the handle of its kept key.
    pub const ACCOUNT_BIND: Name = Name::new("provider.daytona.account.bind");
    /// The Owner lets an account go: nothing is asked for it any more.
    pub const ACCOUNT_UNBIND: Name = Name::new("provider.daytona.account.unbind");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("provider.daytona.account.list");
}

/// Its kinds of row. None holds the state of a box: that is the scheduler's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An account and the handle of its kept login (never a value).
    pub const ACCOUNT: Name = Name::new("provider.daytona.account");
    /// A request that left, under the create's key or the id of the end: what it was about, and what the core said
    /// of it.
    pub const REQUEST: Name = Name::new("provider.daytona.request");
}

/// The port to Daytona, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const API: Name = Name::new("provider.daytona.api");
    /// A read outside.
    pub const GET: Name = Name::new("provider.daytona.api.get");
    /// The paid create of a box (an effect outside; asked about again by its key).
    pub const CREATE: Name = Name::new("provider.daytona.api.create");
    /// The stop or the delete of a box, a volume or a disk (an effect outside).
    pub const END: Name = Name::new("provider.daytona.api.end");
    /// One command in a box (an effect outside).
    pub const EXEC: Name = Name::new("provider.daytona.api.exec");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("provider.daytona.rows");
    /// Something at Daytona: its making, its use and its end.
    pub const BOX: Name = Name::new("provider.daytona.box");
    pub const ACCOUNT_ROWS: Name = Name::new("provider.daytona.account_rows");
    pub const ALL: [Name; 3] = [ROWS, BOX, ACCOUNT_ROWS];
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: what names it at Daytona.
    pub const ACCOUNT: Purpose = Purpose::new("provider.daytona.account.v1");
    /// The id of a request's row: its act and its number.
    pub const REQUEST: Purpose = Purpose::new("provider.daytona.request.v1");
    /// What stands for an account's row at the scheduler: another login or another name is another one.
    pub const BINDING: Purpose = Purpose::new("provider.daytona.binding.v1");
    /// An answer of Daytona, kept by its digest.
    pub const EVIDENCE: Purpose = Purpose::new("provider.daytona.evidence.v1");
    pub const ALL: [Purpose; 4] = [ACCOUNT, REQUEST, BINDING, EVIDENCE];
}

/// Its words: what its entries refuse with, and what they tell the scheduler.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An ask, a row or an answer of Daytona does not read as its form.
    pub const UNREADABLE: Name = Name::new("provider.daytona.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("provider.daytona.no_such_entry");
    /// The account is not bound inside the call's place.
    pub const NO_SUCH_ACCOUNT: Name = Name::new("provider.daytona.no_such_account");
    /// The port is answered to the pack `compute` alone.
    pub const NOT_THE_SCHEDULER: Name = Name::new("provider.daytona.not_the_scheduler");
    /// Daytona refused the key: bind the account again.
    pub const LOGIN_REFUSED: Name = Name::new("provider.daytona.login_refused");
    /// The key is of another organization than the account names.
    pub const WRONG_ORGANIZATION: Name = Name::new("provider.daytona.wrong_organization");
    /// The sandbox would not be stopped when idle: it is not made.
    pub const NO_IDLE_STOP: Name = Name::new("provider.daytona.no_idle_stop");
    /// The request names an account, or an enrolment of it, that this pack does not hold.
    pub const WRONG_ACCOUNT: Name = Name::new("provider.daytona.wrong_account");
    /// The key may not make a sandbox, or may not delete one: one that nobody can delete is not made.
    pub const KEY_TOO_WEAK: Name = Name::new("provider.daytona.key_too_weak");
    /// The key may not read the organization's limits: what is left of them is not known, and not taken for nothing.
    pub const QUOTA_UNKNOWN: Name = Name::new("provider.daytona.quota_unknown");
    /// A sandbox stands that is not the one offered: it is shown to others, or does not end as it was asked to.
    pub const NOT_AS_OFFERED: Name = Name::new("provider.daytona.not_as_offered");
    /// A stopped sandbox of this vault still stands, and its disk bills.
    pub const STOPPED_DISK_BILLS: Name = Name::new("provider.daytona.stopped_disk_bills");
    /// The sandbox stands under another vault's tag.
    pub const NOT_ITS_OWN: Name = Name::new("provider.daytona.not_its_own");
    /// The request could not leave in time.
    pub const TOO_LATE: Name = Name::new("provider.daytona.too_late");
    /// The create's key does not follow from its effect.
    pub const WRONG_KEYS: Name = Name::new("provider.daytona.wrong_keys");
    pub const ALL: [Name; 15] = [
        UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_ACCOUNT,
        NOT_THE_SCHEDULER,
        LOGIN_REFUSED,
        WRONG_ORGANIZATION,
        NO_IDLE_STOP,
        WRONG_ACCOUNT,
        KEY_TOO_WEAK,
        QUOTA_UNKNOWN,
        NOT_AS_OFFERED,
        STOPPED_DISK_BILLS,
        NOT_ITS_OWN,
        TOO_LATE,
        WRONG_KEYS,
    ];
}
