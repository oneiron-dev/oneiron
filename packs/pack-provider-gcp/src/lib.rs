//! The provider pack `provider.gcp`: machines at Google Compute Engine, for the port `compute.rent` of the pack `compute`.
//!
//! The one decision it hides: how Google Cloud is asked for a box, told to end it, and read for what it cost. Which
//! box is made, for whom and from what money is the scheduler's.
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
pub const PACK: Name = forms_compute::names::provider::GCP;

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
    pub const QUOTE: Name = Name::new("provider.gcp.quote");
    /// Fills `compute.rent.up`. Makes one box for one key.
    pub const UP: Name = Name::new("provider.gcp.up");
    /// Fills `compute.rent.down`. Ends a box, or deletes a volume.
    pub const DOWN: Name = Name::new("provider.gcp.down");
    /// Fills `compute.rent.look_up`. What became of the box of a key.
    pub const LOOK_UP: Name = Name::new("provider.gcp.look_up");
    /// Fills `compute.rent.meter`. One page of the account's meter.
    pub const METER: Name = Name::new("provider.gcp.meter");
    /// Where the core tells what became of a request that left: only the core calls it.
    pub const OUTCOME: Name = Name::new("provider.gcp.outcome");
    /// The job that takes the cost messages and acknowledges them.
    pub const COLLECT: Name = Name::new("provider.gcp.collect");
    /// The Owner names an account at Google Cloud and the handle of its kept login.
    pub const ACCOUNT_CONNECT: Name = Name::new("provider.gcp.account.connect");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("provider.gcp.account.list");
}

/// Its kinds of row. None holds the state of a box: that is the scheduler's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An account and the handle of its kept login (never a value).
    pub const ACCOUNT: Name = Name::new("provider.gcp.account");
    /// A request that left, under the create's key, the id of the end or its own: what it was about, and what the core
    /// said of it.
    pub const REQUEST: Name = Name::new("provider.gcp.request");
    /// The last cost figure of each budget, as a message told it, by account.
    pub const READOUT: Name = Name::new("provider.gcp.readout");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The image a machine boots. RISKY: the host on it pairs and is then sent the vault's rows.
    pub const BOOT_IMAGE: Name = Name::new("provider.gcp.boot_image");
    /// What may be made, where, and what it costs: Google's price list as the Owner wrote it down, in US dollars, in yen
    /// or in both. Empty: nothing is offered.
    pub const CLASSES: Name = Name::new("provider.gcp.classes");
    /// When the job `collect` runs.
    pub const COLLECT_EVERY: Name = Name::new("provider.gcp.collect_every");
}

/// The port to Google Cloud, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const API: Name = Name::new("provider.gcp.api");
    /// A read outside.
    pub const GET: Name = Name::new("provider.gcp.api.get");
    /// The paid create of a box (an effect outside; asked about again by its key).
    pub const CREATE: Name = Name::new("provider.gcp.api.create");
    /// The stop or the delete of a box, a volume or a disk (an effect outside).
    pub const END: Name = Name::new("provider.gcp.api.end");
    /// Takes cost messages: the next pull gives others, so it is an effect outside.
    pub const PULL: Name = Name::new("provider.gcp.api.pull");
    /// Gives taken messages back as read (an effect outside).
    pub const ACKNOWLEDGE: Name = Name::new("provider.gcp.api.acknowledge");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("provider.gcp.rows");
    /// Something at Google Cloud: its making, its use and its end.
    pub const BOX: Name = Name::new("provider.gcp.box");
    pub const ACCOUNT_ROWS: Name = Name::new("provider.gcp.account_rows");
    pub const ALL: [Name; 3] = [ROWS, BOX, ACCOUNT_ROWS];
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: what names it at Google Cloud.
    pub const ACCOUNT: Purpose = Purpose::new("provider.gcp.account.v1");
    /// The id of a request's row: its act and its number.
    pub const REQUEST: Purpose = Purpose::new("provider.gcp.request.v1");
    /// What stands for an account's row at the scheduler: another login or another name is another one.
    pub const BINDING: Purpose = Purpose::new("provider.gcp.binding.v1");
    /// An answer of Google Cloud, kept by its digest.
    pub const EVIDENCE: Purpose = Purpose::new("provider.gcp.evidence.v1");
    /// The id Google keeps one of our requests by.
    pub const REQUEST_ID: Purpose = Purpose::new("provider.gcp.request_id.v1");
    /// The rates of one class.
    pub const TARIFF: Purpose = Purpose::new("provider.gcp.tariff.v1");
    pub const ALL: [Purpose; 6] = [ACCOUNT, REQUEST, BINDING, EVIDENCE, REQUEST_ID, TARIFF];
}

/// Its words: what its entries refuse with, and what they tell the scheduler.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An ask, a row or an answer of Google Cloud does not read as its form.
    pub const UNREADABLE: Name = Name::new("provider.gcp.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("provider.gcp.no_such_entry");
    /// The account is not connected inside the call's place.
    pub const NO_SUCH_ACCOUNT: Name = Name::new("provider.gcp.no_such_account");
    /// The port is answered to the pack `compute` alone.
    pub const NOT_THE_SCHEDULER: Name = Name::new("provider.gcp.not_the_scheduler");
    /// Google Cloud refused the login: connect the account again.
    pub const LOGIN_REFUSED: Name = Name::new("provider.gcp.login_refused");
    /// Google Cloud refused for its quota, and made nothing.
    pub const QUOTA: Name = Name::new("provider.gcp.quota");
    /// The project is on another billing account than the one enrolled.
    pub const BILLING_ACCOUNT_CHANGED: Name = Name::new("provider.gcp.billing_account_changed");
    /// Billing is off for the project: nothing is made, and nothing here switches it on.
    pub const BILLING_OFF: Name = Name::new("provider.gcp.billing_off");
    /// A cost stands that no credit covers.
    pub const UNCOVERED_COST: Name = Name::new("provider.gcp.uncovered_cost");
    /// The credit does not pay for this kind of machine.
    pub const SKU_NOT_COVERED: Name = Name::new("provider.gcp.sku_not_covered");
    /// `provider.gcp.boot_image` is not set: no machine is asked for.
    pub const NO_BOOT_IMAGE: Name = Name::new("provider.gcp.no_boot_image");
    /// The request names an account, or an enrolment of it, that this pack does not hold.
    pub const WRONG_ACCOUNT: Name = Name::new("provider.gcp.wrong_account");
    /// Google refused, and made nothing.
    pub const PROVIDER_REFUSED: Name = Name::new("provider.gcp.provider_refused");
    /// What stands there carries another tag, or is another one under the same name.
    pub const NOT_ITS_OWN: Name = Name::new("provider.gcp.not_its_own");
    /// The request could not leave in time.
    pub const TOO_LATE: Name = Name::new("provider.gcp.too_late");
    /// The create's key does not follow from the offer and the effect.
    pub const WRONG_KEYS: Name = Name::new("provider.gcp.wrong_keys");
    /// The body of this entry is not written yet.
    pub const NOT_BUILT: Name = Name::new("provider.gcp.not_built");
    pub const ALL: [Name; 17] = [
        NOT_BUILT,
        UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_ACCOUNT,
        NOT_THE_SCHEDULER,
        LOGIN_REFUSED,
        QUOTA,
        BILLING_ACCOUNT_CHANGED,
        BILLING_OFF,
        UNCOVERED_COST,
        SKU_NOT_COVERED,
        NO_BOOT_IMAGE,
        WRONG_ACCOUNT,
        PROVIDER_REFUSED,
        NOT_ITS_OWN,
        TOO_LATE,
        WRONG_KEYS,
    ];
}
