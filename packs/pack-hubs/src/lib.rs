//! The pack `hubs`: it fetches installable bytes from hubs, pins them by content hash, and keeps what is known
//! about a hash: where it came from and what scanners said. A hub gives bytes and no power: what is taken lands by
//! its taker's rule. A host adds it with [`declaration`] and [`body`]. Every name it declares is a constant here;
//! `PORTED.md` says which old file each pure module stands for.

pub mod advisory;
mod body;
mod declaration;
pub mod first_hub;
pub mod forms;
pub mod hub_index;
pub mod package_tree;
pub mod ref_policy;
pub mod signal;
pub mod skill_archive;
pub mod static_scan;
pub mod update_proposal;

#[cfg(test)]
mod tests;

pub use body::{HubsBody, hub_key, package_key, ref_key};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("hubs");

/// The three ports it offers. A port and its forms are names, not Rust items: a filler spells them again.
pub mod ports {
    use core_pack_api::base::register::Name;
    /// How a hub is read. `get` leaves the vault (this pack's own index over HTTP); `list` and `fetch` are filled by
    /// a pack that brings a protocol of its own, named in the hub's row.
    pub const TRANSPORT: Name = Name::new("hubs.transport");
    pub const TRANSPORT_GET: Name = Name::new("hubs.transport.get");
    pub const TRANSPORT_LIST: Name = Name::new("hubs.transport.list");
    pub const TRANSPORT_FETCH: Name = Name::new("hubs.transport.fetch");
    /// What a scanner says of a package. `scan` is filled by a pack (this pack fills it first, with the static
    /// pass); `advisory` leaves the vault (the advisory lookup by dependency name and version).
    pub const SCANNER: Name = Name::new("hubs.scanner");
    pub const SCANNER_SCAN: Name = Name::new("hubs.scanner.scan");
    pub const SCANNER_ADVISORY: Name = Name::new("hubs.scanner.advisory");
    /// Who takes fetched bytes of one kind into its own rows, by its own rule, as the caller.
    pub const TAKER: Name = Name::new("hubs.taker");
    pub const TAKER_TAKE: Name = Name::new("hubs.taker.take");
}

/// Its kinds of row; each table of its own carries the kind's name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A source: its transport, its endpoint, the label an Owner gave it. An Entity of Memory's, found by its name.
    pub const HUB: Name = Name::new("hubs.hub");
    /// One followed entry of a hub, keyed `<the hub's id>/ref/<the ref's fingerprint>`: it goes with its hub.
    pub const REF: Name = Name::new("hubs.ref");
    /// This hash came from this hub at this ref: one row per source of the same bytes, keyed under the hash. Ids,
    /// hashes, the ref's text and its pin.
    pub const ORIGIN: Name = Name::new("hubs.origin");
    /// What one scanner said of a hash, keyed under the hash; a newer word of the same scanner stands and the
    /// older row goes.
    pub const SIGNAL: Name = Name::new("hubs.signal");
    /// Fetched bytes of one source, until taken or dropped, keyed `<the hub's id>/package/<the ref's
    /// fingerprint>/<the content hash>`: it goes with its hub. The row uses the large bytes, shared by their hash.
    pub const PACKAGE: Name = Name::new("hubs.package");
    /// A newer hash seen for a followed ref, keyed `<the hub's id>/update/<the ref's fingerprint>/<the act>`: it
    /// goes with its hub.
    pub const UPDATE: Name = Name::new("hubs.update");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const PUT: Name = Name::new("hubs.put");
    pub const REMOVE: Name = Name::new("hubs.remove");
    pub const REF_SET: Name = Name::new("hubs.ref.set");
    pub const FETCH: Name = Name::new("hubs.fetch");
    pub const DROP: Name = Name::new("hubs.drop");
    pub const SCAN: Name = Name::new("hubs.scan");
    pub const TAKE: Name = Name::new("hubs.take");
    pub const LIST: Name = Name::new("hubs.list");
    pub const ORIGIN: Name = Name::new("hubs.origin");
    pub const SIGNALS: Name = Name::new("hubs.signals");
    pub const DISCOVER: Name = Name::new("hubs.discover");
    /// The words a person typed are sent to the hub's transport: a guarded write, its listing kept nowhere.
    pub const SEARCH: Name = Name::new("hubs.search");
    pub const UPDATES: Name = Name::new("hubs.updates");
    pub const UPDATE_CHECK: Name = Name::new("hubs.update.check");
    pub const UPDATE_SETTLE: Name = Name::new("hubs.update.settle");
    /// The job that looks for updates of every followed ref, and its verb.
    pub const JOB_UPDATE: Name = Name::new("hubs.update");
    /// The entry that fills `hubs.scanner` / `hubs.scanner.scan` with the static pass: a read only the core calls.
    pub const STATIC_SCAN: Name = Name::new("hubs.static_scan");
}

/// Its Setting keys: every bound the old code held as a constant. The sizes of a package, of an index and of an
/// advisory answer are not set: each is as large as the hub or the service sends it until the Owner sets a bound.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// When updates are looked for without being asked: the cadence of the job `hubs.update`.
    pub const UPDATE_EVERY: Name = Name::new("hubs.update.every");
    pub const PACKAGE_MAX_BYTES: Name = Name::new("hubs.package.max_bytes");
    pub const PACKAGE_FILE_MAX_BYTES: Name = Name::new("hubs.package.file_max_bytes");
    pub const PACKAGE_EXPANDED_MAX_BYTES: Name = Name::new("hubs.package.expanded_max_bytes");
    pub const PACKAGE_MAX_FILES: Name = Name::new("hubs.package.max_files");
    pub const INDEX_MAX_BYTES: Name = Name::new("hubs.index.max_bytes");
    pub const SCAN_ON_TAKE: Name = Name::new("hubs.scan.on_take");
    pub const SCAN_ADVISORY_BATCH: Name = Name::new("hubs.scan.advisory_batch");
    pub const SCAN_ADVISORY_ANSWER_MAX_BYTES: Name = Name::new("hubs.scan.advisory_answer_max_bytes");
    pub const SIGNAL_FUTURE_SKEW_SECONDS: Name = Name::new("hubs.signal.future_skew_seconds");
}

/// The effects its verbs reach. Its rows change (unguarded); a request leaves to a hub (a read); dependency names
/// and versions leave to the advisory service, and the words of a search leave to a hub (a secret leaving: guarded).
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("hubs.rows");
    pub const HUB_REQUEST: Name = Name::new("hubs.hub_request");
    pub const ADVISORY_REQUEST: Name = Name::new("hubs.advisory_request");
    pub const SEARCH_REQUEST: Name = Name::new("hubs.search_request");
}

/// The purposes of its fingerprints, and the same words as the names the declaration lists. (A hub's own id is
/// Memory's: an Entity's, made from the act that put it.)
pub mod purposes {
    use super::{Name, Purpose};
    /// The key part of a ref under its hub.
    pub const REF: Purpose = Purpose::new("hubs.ref");
    /// The key part of an origin under its hash: the hub and the ref.
    pub const ORIGIN: Purpose = Purpose::new("hubs.origin");
    /// The key part of a signal under its hash: the scanner.
    pub const SIGNAL: Purpose = Purpose::new("hubs.signal");
    pub const ALL: &[Name] = &[Name::new("hubs.ref"), Name::new("hubs.origin"), Name::new("hubs.signal")];
}

/// The words a receipt of this pack can end in.
pub mod receipt_words {
    use core_pack_api::base::register::Name;
    pub const FETCHED: Name = Name::new("hubs.fetched");
    pub const TAKEN: Name = Name::new("hubs.taken");
    pub const UPDATE_PROPOSED: Name = Name::new("hubs.update_proposed");
    pub const ALL: &[Name] = &[FETCHED, TAKEN, UPDATE_PROPOSED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not read as the verb's input form.
    pub const UNREADABLE: Name = Name::new("hubs.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("hubs.no_such_entry");
    /// No hub with that id is shown at the call's place.
    pub const NO_SUCH_HUB: Name = Name::new("hubs.no_such_hub");
    /// No followed ref of that name under the hub.
    pub const NO_SUCH_REF: Name = Name::new("hubs.no_such_ref");
    /// No fetched package with that hash is shown at the call's place.
    pub const NO_SUCH_PACKAGE: Name = Name::new("hubs.no_such_package");
    /// A hub's or a ref's row breaks a rule of its form (the text names the rule).
    pub const ROW_INVALID: Name = Name::new("hubs.row_invalid");
    /// The fetched bytes are not the bytes the ref is pinned to: they were dropped before anything read them.
    pub const PIN_MISMATCH: Name = Name::new("hubs.pin_mismatch");
    /// The hub's answer could not be read under its bounds (the text names the bound's key).
    pub const HUB_ANSWER_UNREADABLE: Name = Name::new("hubs.hub_answer_unreadable");
    /// The package breaks a bound or a rule of a package (the text names the key).
    pub const PACKAGE_INVALID: Name = Name::new("hubs.package_invalid");
    /// A transport this build cannot use yet (the text names the need).
    pub const TRANSPORT_NOT_BUILT: Name = Name::new("hubs.transport_not_built");
    /// The advisory service's answer could not be read.
    pub const ADVISORY_UNREADABLE: Name = Name::new("hubs.advisory_unreadable");
    /// No update of that ref is proposed, or it was taken already.
    pub const NO_SUCH_UPDATE: Name = Name::new("hubs.no_such_update");
    /// The proposal or its ref is not what the settlement names: another proposal replaced the one shown, or the
    /// ref's row changed since (its pin, its policy, what was taken from it). Nothing was taken.
    pub const UPDATE_CHANGED: Name = Name::new("hubs.update_changed");
    pub const ALL: &[Name] = &[UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_HUB, NO_SUCH_REF, NO_SUCH_PACKAGE, ROW_INVALID, PIN_MISMATCH, HUB_ANSWER_UNREADABLE, PACKAGE_INVALID, TRANSPORT_NOT_BUILT, ADVISORY_UNREADABLE, NO_SUCH_UPDATE, UPDATE_CHANGED];
}

/// The host of the advisory service: the one outside host the pack names itself.
pub const ADVISORY_HOST: &str = "api.osv.dev";
/// The path of its batch query.
pub const ADVISORY_PATH: &str = "/v1/querybatch";

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> HubsBody {
    HubsBody::new()
}
