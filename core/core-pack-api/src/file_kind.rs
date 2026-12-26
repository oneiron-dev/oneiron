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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Declaration, Version};
    use core_base::fingerprint::Purpose;

    fn n(s: &str) -> Name {
        Name::parse(s).expect("valid name")
    }

    #[test]
    fn file_kinds_omits_when_empty_and_canonicalizes_in_one_order() {
        let plain = Declaration::new(n("cabinet"), Version::new(0, 1, 0));
        let plain_bytes = plain.encode();
        let needle = b"file_kinds";
        assert!(
            !plain_bytes.windows(needle.len()).any(|w| w == needle),
            "empty file_kinds must not appear in encoded declaration bytes"
        );

        let a = FileKindDecl {
            kind: n("cabinet.a"),
            version_kind: n("cabinet.a_ver"),
            number_field: "rev".into(),
            bytes_field: "digest".into(),
            archived_field: "retired".into(),
            read_verb: n("cabinet.look"),
        };
        let b = FileKindDecl {
            kind: n("cabinet.b"),
            version_kind: n("cabinet.b_ver"),
            number_field: "rev".into(),
            bytes_field: "digest".into(),
            archived_field: "retired".into(),
            read_verb: n("cabinet.look"),
        };

        let mut forward = plain.clone();
        forward.file_kinds = vec![a.clone(), b.clone()];
        let mut reversed = plain;
        reversed.file_kinds = vec![b.clone(), a.clone()];

        assert_eq!(forward.encode(), reversed.encode());
        let back = Declaration::decode_pinned(&reversed.encode(), &forward.content_hash())
            .expect("decodes under its own pin");
        assert_eq!(back.file_kinds, vec![a, b]);
    }

    #[test]
    fn file_version_key_encodes_id_slash_v_slash_big_endian_version() {
        let id = Id::of(Purpose::new("test.file.kind"), &[b"pic"]);
        let key = file_version_key(n("cabinet.edition"), id, 42);
        assert_eq!(key.table, n("cabinet.edition"));
        let expected = [id.to_stored().as_slice(), b"/v/", &42u64.to_be_bytes()].concat();
        assert_eq!(key.key, expected);
    }
}
