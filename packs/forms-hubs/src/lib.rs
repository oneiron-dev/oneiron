//! The forms of `hubs.origin`: the sources one package came from, each with its pin; the input of a verb that takes
//! nothing; and what a bundle of packs, its owners and a linked repository are on the wire. Every other crate that
//! sends or reads one names this crate: `pack-hubs` is the publisher, and no other crate spells a type of it. Postcard,
//! the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-hubs` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To name a
//! kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The kinds of row `hubs` keeps; each table of its own carries the kind's name.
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
    /// A bundle of packs that is installed: its manifest, whether it is on, and what was approved with it.
    pub const BUNDLE: Name = Name::new("hubs.bundle");
    /// One owner of one pack, keyed by the pack, the kind of the owner and the owner. A pack's count of owners is
    /// the count of these rows and is kept nowhere.
    pub const BUNDLE_OWNER: Name = Name::new("hubs.bundle_owner");
    /// A linked repository outside: its address, its pin, its trust and where its last sync stands.
    pub const REPO: Name = Name::new("hubs.repo");
    /// A bundle a linked repository offers, checked and scanned, and not installed by that.
    pub const REPO_BUNDLE: Name = Name::new("hubs.repo_bundle");
    /// An approval that was given to one exact plan, by the plan's digest.
    pub const BUNDLE_APPROVAL: Name = Name::new("hubs.bundle_approval");
}

/// The pin of a ref.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
// A plain enum: a port's form is postcard, which reads no tag by name.
pub enum HubPin {
    Semver(String),
    Tag(String),
    Commit(String),
    ContentHash(String),
    None,
}

/// The input of `hubs.origin` and `hubs.signals`: what is known of a content hash, lowercase hex.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageArgs {
    pub content_hash: String,
}

/// The input of a verb that takes nothing: `hubs.list`, and such a verb of another pack. It gains no field: a verb that
/// comes to take something names a form of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing {}

/// One entry of the output of `hubs.origin` (`Vec<OriginRow>`): this hash came from this hub at this ref.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginRow {
    pub content_hash: String,
    pub hub: Id,
    pub ref_string: String,
    pub pin: HubPin,
    /// The commit or hash the hub resolved the ref to at the fetch.
    pub revision: String,
}

impl HubPin {
    /// The pinned word of the pin's kind.
    #[must_use]
    pub const fn pin_type(&self) -> &'static str {
        match self {
            Self::Semver(_) => "semver",
            Self::Tag(_) => "tag",
            Self::Commit(_) => "commit",
            Self::ContentHash(_) => "content_hash",
            Self::None => "none",
        }
    }
}

/// The transport a hub is read through (design choice 2: git, an index over HTTP, a local folder).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HubKind {
    Git,
    HttpIndex,
    LocalDir,
}

/// What a followed ref does when the hub moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HubSyncPolicy {
    /// Follows a tag or a version: what it names is pinned at each fetch.
    PinnedRef,
    /// One commit.
    PinnedCommit,
    /// One content hash: drift is a failure.
    ContentHashFrozen,
    /// Whatever the hub serves: it has no pin of its own.
    MirrorOfHub,
}

impl HubSyncPolicy {
    /// Whether an update that needs nothing more may be taken without a person.
    #[must_use]
    pub const fn allows_automatic_update(self) -> bool {
        matches!(self, Self::PinnedRef | Self::MirrorOfHub)
    }
}

/// One pack a bundle names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackRef {
    /// The pack's own name, as its declaration says it.
    pub pack_id: String,
    pub min_version: Option<String>,
    pub pin: HubPin,
    /// The hash of the pack's file tree, 64 lowercase hex characters. A pack from outside names one.
    pub integrity: Option<String>,
    pub required: bool,
}

/// A flat list of packs under one name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleManifest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub packs: Vec<PackRef>,
    pub tags: Vec<String>,
    /// Where the manifest comes from: `oneiron.default`, or the id of a linked repository.
    pub origin_hub: String,
    pub publisher: String,
    pub revision: String,
    /// The digest the publisher states. A reader computes it again and never takes it at its word.
    pub manifest_digest: String,
}

/// What holds a pack in the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PackOwnerKind {
    /// An installed bundle.
    Bundle,
    /// A person's own pin.
    DirectPin,
    /// The vault itself.
    System,
}

/// One owner of one pack.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PackOwnerEdge {
    pub pack_id: String,
    pub owner_kind: PackOwnerKind,
    /// The bundle's id, `user` or `system`.
    pub owner_id: String,
    pub requested_pin: HubPin,
    /// Whether this owner wants the pack on. An owner that does not still owns it.
    pub enabled_intent: bool,
}

/// Which rule a repository's address is read by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoSourceClass {
    /// A public address over HTTPS.
    RemoteHttps,
    /// A folder the host was told it may read, by its path inside the host's own root.
    LocalAuthorized,
}

/// A linked repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRecord {
    /// Made from the address, so one repository has one id.
    pub repo_id: String,
    pub display_name: String,
    pub canonical_url: String,
    pub kind: HubKind,
    pub source_class: RepoSourceClass,
    pub pin: HubPin,
    pub policy: HubSyncPolicy,
    /// The one key whose signature counts for this repository.
    pub trusted_pubkey_hex: Option<String>,
    pub require_signed: bool,
    pub last_synced_revision: Option<String>,
    /// The digest of everything the last sync brought.
    pub last_manifest_digest: Option<String>,
    pub synced_bundle_ids: Vec<String>,
}
