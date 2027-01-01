//! The provider pack `provider.aws`: machines at Amazon EC2, for the port `compute.rent` of the pack `compute`.
//!
//! The one decision it hides: how AWS is asked for a box, told to end it, and read for what it cost. Which box is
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
mod xml;

#[cfg(test)]
mod tests;

use core_pack_api::base::register::Name;
use core_pack_api::{FormWalker, Version};

pub use declaration::declaration;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = forms_compute::names::provider::AWS;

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
    pub const QUOTE: Name = Name::new("provider.aws.quote");
    /// Fills `compute.rent.up`. Makes one box for one key.
    pub const UP: Name = Name::new("provider.aws.up");
    /// Fills `compute.rent.down`. Ends a box, or deletes a volume.
    pub const DOWN: Name = Name::new("provider.aws.down");
    /// Fills `compute.rent.look_up`. What became of the box of a key.
    pub const LOOK_UP: Name = Name::new("provider.aws.look_up");
    /// Fills `compute.rent.meter`. One page of the account's meter.
    pub const METER: Name = Name::new("provider.aws.meter");
    /// Where the core tells what became of a request that left: only the core calls it.
    pub const OUTCOME: Name = Name::new("provider.aws.outcome");
    /// The Owner names an account at AWS and the handle of its kept login.
    pub const ACCOUNT_CONNECT: Name = Name::new("provider.aws.account.connect");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("provider.aws.account.list");
}

/// Its kinds of row. None holds the state of a box: that is the scheduler's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An account and the handle of its kept login (never a value).
    pub const ACCOUNT: Name = Name::new("provider.aws.account");
    /// A request that left, under the create's key or the id of the end: what it was about, and what the core said of it.
    pub const REQUEST: Name = Name::new("provider.aws.request");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The image a machine boots. RISKY: the host on it pairs and is then sent the vault's rows.
    pub const BOOT_IMAGE: Name = Name::new("provider.aws.boot_image");
    /// What may be made, where, and what it costs: Amazon's price list as the Owner wrote it down. Empty: nothing is
    /// offered.
    pub const CLASSES: Name = Name::new("provider.aws.classes");
}

/// The port to AWS, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const API: Name = Name::new("provider.aws.api");
    /// A read outside.
    pub const GET: Name = Name::new("provider.aws.api.get");
    /// The paid create of a box (an effect outside; asked about again by its key).
    pub const CREATE: Name = Name::new("provider.aws.api.create");
    /// The stop or the delete of a box, a volume or a disk (an effect outside).
    pub const END: Name = Name::new("provider.aws.api.end");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("provider.aws.rows");
    /// Something at AWS: its making, its use and its end.
    pub const BOX: Name = Name::new("provider.aws.box");
    pub const ACCOUNT_ROWS: Name = Name::new("provider.aws.account_rows");
    pub const ALL: [Name; 3] = [ROWS, BOX, ACCOUNT_ROWS];
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: what names it at AWS.
    pub const ACCOUNT: Purpose = Purpose::new("provider.aws.account.v1");
    /// The id of a request's row: its act and its number.
    pub const REQUEST: Purpose = Purpose::new("provider.aws.request.v1");
    /// What stands for an account's row at the scheduler: another login or another name is another one.
    pub const BINDING: Purpose = Purpose::new("provider.aws.binding.v1");
    /// An answer of AWS, kept by its digest.
    pub const EVIDENCE: Purpose = Purpose::new("provider.aws.evidence.v1");
    /// The token EC2 knows a create by.
    pub const CLIENT_TOKEN: Purpose = Purpose::new("provider.aws.client_token.v1");
    /// The rates of one class.
    pub const TARIFF: Purpose = Purpose::new("provider.aws.tariff.v1");
    pub const ALL: [Purpose; 6] = [ACCOUNT, REQUEST, BINDING, EVIDENCE, CLIENT_TOKEN, TARIFF];
}

/// Its words: what its entries refuse with, and what they tell the scheduler.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An ask, a row or an answer of AWS does not read as its form.
    pub const UNREADABLE: Name = Name::new("provider.aws.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("provider.aws.no_such_entry");
    /// The account is not connected inside the call's place.
    pub const NO_SUCH_ACCOUNT: Name = Name::new("provider.aws.no_such_account");
    /// The port is answered to the pack `compute` alone.
    pub const NOT_THE_SCHEDULER: Name = Name::new("provider.aws.not_the_scheduler");
    /// AWS refused the login: connect the account again.
    pub const LOGIN_REFUSED: Name = Name::new("provider.aws.login_refused");
    /// A request to AWS must be signed, and the core signs none yet (need G5): nothing leaves.
    pub const NOT_SIGNED: Name = Name::new("provider.aws.not_signed");
    /// The key is of another account than the one enrolled.
    pub const WRONG_ACCOUNT: Name = Name::new("provider.aws.wrong_account");
    /// What stands there is of another create, or nobody here knows who made it.
    pub const NOT_ITS_OWN: Name = Name::new("provider.aws.not_its_own");
    /// The request could not leave in time.
    pub const TOO_LATE: Name = Name::new("provider.aws.too_late");
    /// The create's key does not follow from the offer and the effect.
    pub const WRONG_KEYS: Name = Name::new("provider.aws.wrong_keys");
    /// `provider.aws.boot_image` is not set: no machine is asked for.
    pub const NO_BOOT_IMAGE: Name = Name::new("provider.aws.no_boot_image");
    /// The body of this entry is not written yet.
    pub const NOT_BUILT: Name = Name::new("provider.aws.not_built");
    pub const ALL: [Name; 12] = [
        NOT_BUILT,
        UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_ACCOUNT,
        NOT_THE_SCHEDULER,
        LOGIN_REFUSED,
        NOT_SIGNED,
        WRONG_ACCOUNT,
        NOT_ITS_OWN,
        TOO_LATE,
        WRONG_KEYS,
        NO_BOOT_IMAGE,
    ];
}
