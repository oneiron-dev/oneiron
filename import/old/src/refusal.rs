//! The refusals of the import edge. Each names what it refused; none is a partial success.

use std::path::PathBuf;

/// Why the importer refused an archive or a piece of old bytes.
///
/// Every refusal of the archive's shape comes before the new folder exists. Only [`ImportRefusal::WriteFailed`]
/// and [`ImportRefusal::SourceChanged`] can come after it was made, and the importer then removes the folder it
/// made in that same call (it never existed before the call; nothing else is removed).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportRefusal {
    /// The destination exists already. The importer writes only into a folder it makes itself, so a live vault's
    /// folder, or any folder with content, is never written.
    #[error("the destination {0:?} exists already: the importer writes only into a folder it makes")]
    DestinationExists(PathBuf),
    /// The destination would lie inside a vault's folder: the named file marks that folder as a vault's.
    #[error("the destination {destination:?} lies inside a vault's folder {vault:?} (it holds {marker})")]
    DestinationInsideVault { destination: PathBuf, vault: PathBuf, marker: &'static str },
    /// The destination's parent folder does not exist (the importer makes one folder, not a chain).
    #[error("the destination's parent folder {0:?} does not exist")]
    DestinationParentMissing(PathBuf),
    /// The source could not be opened or read.
    #[error("the archive cannot be read: {0}")]
    Unreadable(String),
    /// The source is not a whole ZIP: cut short, or its directory does not hold together.
    #[error("the archive is not a whole ZIP: {0}")]
    NotAWholeZip(String),
    /// A length or a count the archive declares is over the ceiling fixed in code for it.
    #[error("{what} is {found}, over its ceiling of {ceiling}")]
    OverCeiling { what: &'static str, found: u64, ceiling: u64 },
    /// A member's name is not a path the pinned archive may hold.
    #[error("the member {0:?} is not a path the archive may hold")]
    PathRefused(String),
    /// A member name appears twice.
    #[error("the member {0:?} appears twice")]
    MemberTwice(String),
    /// A member is stored encrypted or with a method other than stored or deflated.
    #[error("the member {0:?} is encrypted or stored with a method other than stored or deflated")]
    MethodRefused(String),
    /// The members are not in the pinned order: the manifest, then the record files in the manifest's order, then
    /// the attached files in the manifest's order.
    #[error("member {position} is {found:?} where the pinned order puts {expected:?}")]
    OutOfOrder { position: u64, expected: String, found: String },
    /// The manifest lists a member the archive does not hold.
    #[error("the member {0:?} is listed in the manifest and absent from the archive")]
    ListedButAbsent(String),
    /// The archive holds a member the manifest does not list.
    #[error("the member {0:?} is not in the manifest")]
    NotListed(String),
    /// A member's length, digest or row count is not what the manifest lists.
    #[error("the member {name:?}: its {what} disagrees with the manifest")]
    Disagrees { name: String, what: &'static str },
    /// The manifest is not the pinned form.
    #[error("the manifest is not the pinned form: {0}")]
    ManifestRefused(String),
    /// The archive's format or version is not one this reader reads.
    #[error("the archive is {format:?} version {version}; this reader reads oneiron-vault-archive 5 and 6")]
    FormatUnknown { format: String, version: u16 },
    /// The archive names another vault than the one expected.
    #[error("the archive names the vault {claimed}, not {expected}")]
    IdentityDisagrees { claimed: String, expected: String },
    /// The archive names no vault, or names it in a form that is not a vault id.
    #[error("the archive names no vault id that can be read: {0}")]
    IdentityUnreadable(String),
    /// An old body (a claim, a Grant, an entry of the signed log) is not the pinned form: the reason names the rule.
    #[error("the old {body} body is refused: {reason}")]
    OldBodyRefused { body: &'static str, reason: &'static str },
    /// Old bytes of a kind this importer cannot check yet: refused by its name, never passed.
    #[error("{0} is not checked by this importer yet: refused by name, never passed")]
    NotCheckedYet(String),
    /// The source changed between the check and the copy: what was written is removed.
    #[error("the member {0:?} changed while it was read: the new folder is removed")]
    SourceChanged(String),
    /// Writing the new folder failed: the folder this call made is removed.
    #[error("writing the new folder failed: {0}")]
    WriteFailed(String),
}

/// Refuses `found` over `ceiling`, naming `what`.
pub(crate) fn over(what: &'static str, found: u64, ceiling: u64) -> Result<(), ImportRefusal> {
    if found > ceiling { Err(ImportRefusal::OverCeiling { what, found, ceiling }) } else { Ok(()) }
}
