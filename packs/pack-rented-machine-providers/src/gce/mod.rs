//! The GCE pack (`rented.gce`): boxes at Google Compute Engine for `gpu-jobs`' port `gpu.rent`.
//!
//! Every name the pack declares is here, as constants. The pack's account row names a GCE project and the HANDLE of
//! a kept login; the login is one that renews itself by a client (the kept value buys a short-lived one at the
//! issuer). A service account key that SIGNS a token is need G5, not built.

pub mod body;
pub mod classes;
pub mod declaration;
pub mod forms;
pub mod wire;

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it. gpu-jobs names it before the `/` of an entry of
/// `gpu.rent.accounts`.
pub const PACK: Name = Name::new("rented.gce");

/// The forms of the GCE verbs and the compute port.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// Its verbs. The four entries are called only by the core, as the filler of `gpu.rent`.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Fills `gpu.rent.quote`: the terms of one class at one region, from the rows of `rented.gce.classes`.
    pub const QUOTE: Name = Name::new("rented.gce.quote");
    /// Fills `gpu.rent.up`: find the box by its key, else create it with an end GCE enforces.
    pub const UP: Name = Name::new("rented.gce.up");
    /// Fills `gpu.rent.down`: delete the box, and say "gone" only when GCE says so.
    pub const DOWN: Name = Name::new("rented.gce.down");
    /// Fills `gpu.rent.look_up`: what became of the box of a key.
    pub const LOOK_UP: Name = Name::new("rented.gce.look_up");
    /// Where the core tells the outcome of a create or a delete: only the core calls it; it keeps nothing.
    pub const BOX_OUTCOME: Name = Name::new("rented.gce.box.outcome");
    /// The Owner names a GCE project and the handle of its kept login.
    pub const ACCOUNT_CONNECT: Name = Name::new("rented.gce.account.connect");
    /// The boxes at GCE under the vault's tag for an account: the sweep's half that needs nothing of gpu-jobs.
    pub const BOX_LIST: Name = Name::new("rented.gce.box.list");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("rented.gce.account.list");
    /// The sweep job: for each account inside the act's place, the boxes under the vault's tag, reported to gpu-jobs
    /// by `gpu.rent.report`. It deletes nothing.
    pub const BOX_SWEEP: Name = Name::new("rented.gce.box.sweep");
}

/// Its four kinds of row: the account, a create not told yet, the newest delete asked for a box, a box's own stop. It
/// keeps NO row of a box's state (gpu-jobs' is the one); the last three go when told, or when the box is gone.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A GCE account: its project and the id of its kept login (never a value). Keyed by the account's id.
    pub const ACCOUNT: Name = Name::new("rented.gce.account");
    /// A create journalled and not told yet: the box's key under the create's request. Deleted when told.
    pub const CREATE: Name = Name::new("rented.gce.create");
    /// The newest delete journalled for a box: its request id (`forms::DeleteAskedRow`). Keyed by gpu-jobs' key.
    pub const DELETE_ASKED: Name = Name::new("rented.gce.delete_asked");
    /// When GCE stopped a box of ours by itself (its `lastStopTimestamp`, read by a Down that saw it stopped): where
    /// the machine's billing ended. Keyed by gpu-jobs' key; deleted with the asked row.
    pub const BOX_STOPPED: Name = Name::new("rented.gce.box_stopped");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How far one connected account is trusted as a SOURCE, `standard` until it is set: a name at the account's own
    /// row. NORMAL, and no permission: no rent or sweep reads it.
    pub const SOURCE_LEVEL: Name = Name::new("rented.gce.source.level");
    /// For each class (a GCE machine type) and region: the rate, the zone, spot or not, the seconds, the reason.
    pub const CLASSES: Name = Name::new("rented.gce.classes");
    /// The image a box boots. RISKY: the host on it pairs and is then sent the vault's rows.
    pub const BOOT_IMAGE: Name = Name::new("rented.gce.boot_image");
    /// When the sweep job runs (a trigger; by default every ten minutes).
    pub const SWEEP_EVERY: Name = Name::new("rented.gce.sweep_every");
}

/// The port to GCE's compute interface, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const COMPUTE: Name = Name::new("rented.gce.compute");
    /// One box by its name (a read outside).
    pub const GET: Name = Name::new("rented.gce.compute.get");
    /// The boxes of a project across its zones, by a filter (a read outside).
    pub const FIND: Name = Name::new("rented.gce.compute.find");
    /// The operations of a project across its zones, by the request id of a create or a delete (a read outside).
    pub const OPERATIONS: Name = Name::new("rented.gce.compute.operations");
    /// The create of a box (an effect outside; paid; asked again by its name).
    pub const INSERT: Name = Name::new("rented.gce.compute.insert");
    /// The delete of a box (an effect outside; asked again by its name).
    pub const DELETE: Name = Name::new("rented.gce.compute.delete");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ACCOUNT_ROWS: Name = Name::new("rented.gce.account_rows");
    /// A box at GCE: its create and its delete (no row of this pack).
    pub const BOX_AT_GCE: Name = Name::new("rented.gce.box_at_gce");
    /// The rows of creates not told yet and of failed deletes told.
    pub const REQUEST_ROWS: Name = Name::new("rented.gce.request_rows");
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: the GCE project it names.
    pub const ACCOUNT: Purpose = Purpose::new("rented.gce.account");
    /// A box's name, its key label and the request ids of its create and delete: gpu-jobs' key.
    pub const BOX: Purpose = Purpose::new("rented.gce.box");
    /// The tag on every box: the connected account's row.
    pub const VAULT_TAG: Purpose = Purpose::new("rented.gce.vault_tag");
    /// The id of a create's row: the create's request (its act and number).
    pub const CREATE: Purpose = Purpose::new("rented.gce.create");
    /// The id of a box's asked row: gpu-jobs' key.
    pub const DELETE_ASKED: Purpose = Purpose::new("rented.gce.delete_asked");
    /// The id of a box's stop row: gpu-jobs' key.
    pub const BOX_STOPPED: Purpose = Purpose::new("rented.gce.box_stopped");
    pub const ALL: [Purpose; 6] = [ACCOUNT, BOX, VAULT_TAG, CREATE, DELETE_ASKED, BOX_STOPPED];
}

/// Its words.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const UNREADABLE: Name = Name::new("rented.gce.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("rented.gce.no_such_entry");
    /// The account is not connected inside the call's place.
    pub const NO_SUCH_ACCOUNT: Name = Name::new("rented.gce.no_such_account");
    /// The project does not read as a GCE project id.
    pub const BAD_PROJECT: Name = Name::new("rented.gce.bad_project");
    /// No row of `rented.gce.classes` offers the class at the region (or meets the request).
    pub const NO_SUCH_CLASS: Name = Name::new("rented.gce.no_such_class");
    /// `rented.gce.boot_image` is not set: no box is asked for.
    pub const NO_BOOT_IMAGE: Name = Name::new("rented.gce.no_boot_image");
    /// The start carries no terms of a quote, or terms of another class or zone than it asks: no box is asked for.
    pub const TERMS_NOT_HANDED: Name = Name::new("rented.gce.terms_not_handed");
    /// GCE answered the create with its quota refusal (403 `quotaExceeded`, or the operation's `QUOTA_EXCEEDED`).
    pub const QUOTA: Name = Name::new("rented.gce.quota");
    /// GCE refused the request for another reason; the box was not made.
    pub const PROVIDER_REFUSED: Name = Name::new("rented.gce.provider_refused");
    /// GCE's login ended: connect the account again.
    pub const LOGIN_REFUSED: Name = Name::new("rented.gce.login_refused");
    /// A box of the key's name stands at GCE without this account's tag and the key's label: not ours.
    pub const UNKNOWN_BOX: Name = Name::new("rented.gce.unknown_box");
    /// Nobody can say whether the create made a box (the core could not confirm it, or GCE's answer does not say):
    /// told `sent: false, not_confirmed: true`, so gpu-jobs looks the box up by its key and never writes it gone.
    pub const CREATE_NOT_CONFIRMED: Name = Name::new("rented.gce.create_not_confirmed");
    pub const ERROR_WORDS: [Name; 7] = [UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_ACCOUNT, BAD_PROJECT, NO_SUCH_CLASS, NO_BOOT_IMAGE, TERMS_NOT_HANDED];
    /// Words an answer carries in `RentState::Refused`, not a refusal of the act.
    /// The receipt word of a sweep that could not sweep every account (its answer names which, and why).
    pub const SWEEP_NOT_WHOLE: Name = Name::new("rented.gce.sweep_not_whole");
    pub const STATE_WORDS: [Name; 5] = [QUOTA, PROVIDER_REFUSED, LOGIN_REFUSED, UNKNOWN_BOX, CREATE_NOT_CONFIRMED];
}

pub use declaration::declaration;
