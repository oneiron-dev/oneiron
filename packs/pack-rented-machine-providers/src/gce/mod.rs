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

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it. gpu-jobs names it before the `/` of an entry of
/// `gpu.rent.accounts`.
pub const PACK: Name = Name::new("rented.gce");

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
    /// Where the core tells the outcome of a create or a delete: only the core calls it.
    pub const BOX_OUTCOME: Name = Name::new("rented.gce.box.outcome");
    /// The Owner names a GCE project and the handle of its kept login.
    pub const ACCOUNT_CONNECT: Name = Name::new("rented.gce.account.connect");
    /// The accounts inside the call's place.
    pub const ACCOUNT_LIST: Name = Name::new("rented.gce.account.list");
}

/// Its kinds of row: each a table of its own name. Ids, states and moments; no content.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A GCE account: its project and the id of its kept login (never a value). Keyed by the account's id.
    pub const ACCOUNT: Name = Name::new("rented.gce.account");
    /// One box this pack asked GCE for: its name, its zone, how its create or delete stands. Keyed by gpu-jobs' key.
    pub const BOX: Name = Name::new("rented.gce.box");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// For each class (a GCE machine type) and region: the rate, the zone, spot or not, the seconds, the reason.
    pub const CLASSES: Name = Name::new("rented.gce.classes");
    /// The image a box boots. RISKY: the host on it pairs and is then sent the vault's rows.
    pub const BOOT_IMAGE: Name = Name::new("rented.gce.boot_image");
}

/// The port to GCE's compute interface, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const COMPUTE: Name = Name::new("rented.gce.compute");
    /// One box by its name (a read outside).
    pub const GET: Name = Name::new("rented.gce.compute.get");
    /// The boxes of a project across its zones, by a filter (a read outside).
    pub const FIND: Name = Name::new("rented.gce.compute.find");
    /// The create of a box (an effect outside; paid; asked again by its name).
    pub const INSERT: Name = Name::new("rented.gce.compute.insert");
    /// The delete of a box (an effect outside; asked again by its name).
    pub const DELETE: Name = Name::new("rented.gce.compute.delete");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ACCOUNT_ROWS: Name = Name::new("rented.gce.account_rows");
    pub const BOX_ROWS: Name = Name::new("rented.gce.box_rows");
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An account's id: the GCE project it names.
    pub const ACCOUNT: Purpose = Purpose::new("rented.gce.account");
    /// A box's name and the create's request id: gpu-jobs' key.
    pub const BOX: Purpose = Purpose::new("rented.gce.box");
    /// The vault's tag on every box: the place's world.
    pub const VAULT_TAG: Purpose = Purpose::new("rented.gce.vault_tag");
    pub const ALL: [Purpose; 3] = [ACCOUNT, BOX, VAULT_TAG];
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
    /// GCE answered the create with its quota refusal (403 `quotaExceeded`, or the operation's `QUOTA_EXCEEDED`).
    pub const QUOTA: Name = Name::new("rented.gce.quota");
    /// GCE refused the request for another reason; the box was not made.
    pub const PROVIDER_REFUSED: Name = Name::new("rented.gce.provider_refused");
    /// GCE's login ended: connect the account again.
    pub const LOGIN_REFUSED: Name = Name::new("rented.gce.login_refused");
    pub const ERROR_WORDS: [Name; 6] = [UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_ACCOUNT, BAD_PROJECT, NO_SUCH_CLASS, NO_BOOT_IMAGE];
    /// Words an answer carries in `RentState::Refused`, not a refusal of the act.
    pub const STATE_WORDS: [Name; 3] = [QUOTA, PROVIDER_REFUSED, LOGIN_REFUSED];
}

pub use declaration::declaration;
