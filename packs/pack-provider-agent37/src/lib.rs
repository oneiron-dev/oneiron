//! The provider pack `provider.agent37`: instances at Agent37, for the port `compute.rent` of the pack `compute`.
//!
//! The one decision it hides: how Agent37 is asked for a box, told to end it, and read for what it cost. Which box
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
pub const PACK: Name = forms_compute::names::provider::AGENT37;

pub const VERSION: Version = Version::new(0, 2, 0);

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> body::ProviderBody {
    body::ProviderBody {
        declaration: declaration(),
    }
}

/// Walks every form the declaration names, once each.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// Its verbs. The entries of the port and the outcome are called by the core alone.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Fills `compute.rent.quote`. What it offers for a workload.
    pub const QUOTE: Name = Name::new("provider.agent37.quote");
    /// Fills `compute.rent.up`. Makes one box for one key.
    pub const UP: Name = Name::new("provider.agent37.up");
    /// Fills `compute.rent.down`. Ends a box, or deletes a volume.
    pub const DOWN: Name = Name::new("provider.agent37.down");
    /// Fills `compute.rent.look_up`. What became of the box of a key.
    pub const LOOK_UP: Name = Name::new("provider.agent37.look_up");
    /// Fills `compute.rent.meter`. One page of the account's meter.
    pub const METER: Name = Name::new("provider.agent37.meter");
    /// Where the core tells what became of a request that left: only the core calls it.
    pub const OUTCOME: Name = Name::new("provider.agent37.outcome");
    /// The Owner names an account at Agent37 and the handle of its kept login.
    pub const ACCOUNT_CONNECT: Name = Name::new("provider.agent37.account.connect");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("provider.agent37.account.list");
}

/// Its kinds of row. None holds the state of a box: that is the scheduler's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An account and the handle of its kept login (never a value).
    pub const ACCOUNT: Name = Name::new("provider.agent37.account");
    /// A request that left, under the create's key or the id of the end: what it was about, and what the core said of it.
    pub const REQUEST: Name = Name::new("provider.agent37.request");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The template an instance starts from, by Agent37's id. Empty: Agent37's own. RISKY: what stands in it runs.
    pub const TEMPLATE: Name = Name::new("provider.agent37.template");
}

/// The port to Agent37, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const API: Name = Name::new("provider.agent37.api");
    /// A read outside.
    pub const GET: Name = Name::new("provider.agent37.api.get");
    /// The paid create of a box (an effect outside; asked about again by its key).
    pub const CREATE: Name = Name::new("provider.agent37.api.create");
    /// The stop or the delete of a box, a volume or a disk (an effect outside).
    pub const END: Name = Name::new("provider.agent37.api.end");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("provider.agent37.rows");
    /// Something at Agent37: its making, its use and its end.
    pub const BOX: Name = Name::new("provider.agent37.box");
    pub const ACCOUNT_ROWS: Name = Name::new("provider.agent37.account_rows");
    pub const ALL: [Name; 3] = [ROWS, BOX, ACCOUNT_ROWS];
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: what names it at Agent37.
    pub const ACCOUNT: Purpose = Purpose::new("provider.agent37.account.v1");
    /// The id of a request's row: its act and its number.
    pub const REQUEST: Purpose = Purpose::new("provider.agent37.request.v1");
    /// What stands for an account's row at the scheduler: another login or another name is another one.
    pub const BINDING: Purpose = Purpose::new("provider.agent37.binding.v1");
    /// An answer of Agent37, kept by its digest.
    pub const EVIDENCE: Purpose = Purpose::new("provider.agent37.evidence.v1");
    /// The rates a price is worked out from.
    pub const TARIFF: Purpose = Purpose::new("provider.agent37.tariff.v1");
    pub const ALL: [Purpose; 5] = [ACCOUNT, REQUEST, BINDING, EVIDENCE, TARIFF];
}

/// Its words: what its entries refuse with, and what they tell the scheduler.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An ask, a row or an answer of Agent37 does not read as its form.
    pub const UNREADABLE: Name = Name::new("provider.agent37.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("provider.agent37.no_such_entry");
    /// The account is not connected inside the call's place.
    pub const NO_SUCH_ACCOUNT: Name = Name::new("provider.agent37.no_such_account");
    /// The port is answered to the pack `compute` alone.
    pub const NOT_THE_SCHEDULER: Name = Name::new("provider.agent37.not_the_scheduler");
    /// The name of a quota: the memory of everything awake, in GB.
    pub const AWAKE_MEMORY_GB: Name = Name::new("provider.agent37.awake_memory_gb");
    /// Agent37 refused the login: connect the account again.
    pub const LOGIN_REFUSED: Name = Name::new("provider.agent37.login_refused");
    /// The account buys more credit by itself, or does not say that it does not: nothing is made.
    pub const AUTO_TOP_UP_ON: Name = Name::new("provider.agent37.auto_top_up_on");
    /// The account owes money: nothing is made.
    pub const PAST_DUE: Name = Name::new("provider.agent37.past_due");
    /// What is left in the wallet does not cover the most the box may cost.
    pub const BALANCE_TOO_LOW: Name = Name::new("provider.agent37.balance_too_low");
    /// The request names an account, or an enrolment of it, that this pack does not hold.
    pub const WRONG_ACCOUNT: Name = Name::new("provider.agent37.wrong_account");
    /// What stands there is of another create, or nobody here knows who made it.
    pub const NOT_ITS_OWN: Name = Name::new("provider.agent37.not_its_own");
    /// The request could not leave in time.
    pub const TOO_LATE: Name = Name::new("provider.agent37.too_late");
    /// The create's key does not follow from the offer and the effect.
    pub const WRONG_KEYS: Name = Name::new("provider.agent37.wrong_keys");
    pub const ALL: [Name; 13] = [
        UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_ACCOUNT,
        NOT_THE_SCHEDULER,
        AWAKE_MEMORY_GB,
        LOGIN_REFUSED,
        AUTO_TOP_UP_ON,
        PAST_DUE,
        BALANCE_TOO_LOW,
        WRONG_ACCOUNT,
        NOT_ITS_OWN,
        TOO_LATE,
        WRONG_KEYS,
    ];
}
