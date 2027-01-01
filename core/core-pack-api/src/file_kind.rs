//! What a pack that keeps files declares of them (`Declaration::file_kinds`), so the core reads a
//! file (for a person's picture face, or a pack's check of one) by what the pack declared, never
//! by spelling any pack's name.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// One kind of file a pack keeps (`Declaration::file_kinds`): the entity kind of a file, the plain
/// table kind of its versions, the fields by which a version row names its version number, its
/// bytes' hash, and whether it is archived, and the read verb whose power admits reading a file at
/// its place.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FileKindDecl {
    /// The entity kind of a file (`TABLE_ENTITY`), declared by this pack.
    pub kind: Name,
    /// The plain table kind of one version of a file, declared by this pack.
    pub version_kind: Name,
    /// The field of a version row's stored form (`Draft::in_form`) that holds its `u64` version
    /// number.
    pub number_field: String,
    /// The field of a version row's stored form that holds the `BlobHash` of its bytes.
    pub bytes_field: String,
    /// The field of a version row's stored form that holds whether the version is archived
    /// (`bool`).
    pub archived_field: String,
    /// The read verb of this pack whose power admits reading a file at its place.
    pub read_verb: Name,
}

/// The key of one version of a file in `table`: the file's stored id, then `/v/` and the version
/// number as 8 bytes, big-endian. Every pack that declares a [`FileKindDecl`] keys its version
/// rows by this rule so the core finds a file's version row without naming any pack.
pub fn file_version_key(table: Name, file: Id, version: u64) -> RowKey {
    RowKey::new(
        table,
        [file.to_stored().as_slice(), b"/v/", &version.to_be_bytes()].concat(),
    )
}
