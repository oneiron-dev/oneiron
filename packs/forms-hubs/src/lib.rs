//! The forms of `hubs.origin`: the sources one package came from, each with its pin; and the input of a verb that
//! takes nothing. Every other crate that sends or reads one names this crate: `pack-hubs` is the publisher, and no
//! other crate spells a type of it. Postcard, the fields and the cases in the order written here.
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
