//! The sentences of the gate (brief section 6) as far as the core as it is reaches them, each named as its part.

use crate::*;
use pack_git_bridge::forms::{LfsBytes, LfsGetArgs, LfsVerified, LfsVerifyArgs};

/// Sentence 3, through the verbs (the git-lfs HTTP paths wait for G16, a host's staging of a large body for G3): a
/// body that does not match its SHA-256, or its size, answers `git.lfs_digest_differs` and stores nothing; a true one
/// comes back down whole and in stretches; the same bytes in two repositories are one copy in the Store.
#[test]
fn sentence_3_a_large_file_up_and_down_a_body_that_does_not_match_its_sha256_answers_git_lfs_digest_differs_and_the_bytes_are_one_copy() {
    let mut vault = vault();
    let first = repository(&mut vault);
    let second = repository(&mut vault);
    let bytes = b"large-file-marker-wren: the bytes of one large file".to_vec();
    let other = lfs_oid(b"other bytes");
    assert_eq!(refused_word(&lfs_put(&mut vault, first, other, bytes.len() as u64, &bytes)), "git.lfs_digest_differs");
    assert_eq!(refused_word(&lfs_put(&mut vault, first, lfs_oid(&bytes), bytes.len() as u64 + 1, &bytes)), "git.lfs_digest_differs");
    assert!(vault.large_bytes_holding(b"large-file-marker-wren").is_empty(), "a refused body leaves no byte");
    vault.reopen();
    assert!(lfs_put_true(&mut vault, first, &bytes));
    assert!(!lfs_put_true(&mut vault, first, &bytes), "a second put of the same file writes nothing");
    let down: LfsBytes = owner(&mut vault, verbs::LFS_GET, &LfsGetArgs { repository: first, oid: lfs_oid(&bytes), from: 0, len: u64::MAX });
    assert_eq!(down, LfsBytes { size: bytes.len() as u64, bytes: bytes.clone() });
    let stretch: LfsBytes = owner(&mut vault, verbs::LFS_GET, &LfsGetArgs { repository: first, oid: lfs_oid(&bytes), from: 5, len: 4 });
    assert_eq!(stretch.bytes, bytes[5..9].to_vec());
    let verified: LfsVerified = owner(&mut vault, verbs::LFS_VERIFY, &LfsVerifyArgs { repository: first, oid: lfs_oid(&bytes), size: bytes.len() as u64 });
    assert!(verified.present);
    let wrong_size: LfsVerified = owner(&mut vault, verbs::LFS_VERIFY, &LfsVerifyArgs { repository: first, oid: lfs_oid(&bytes), size: 1 });
    assert!(!wrong_size.present);
    let elsewhere_first: LfsVerified = owner(&mut vault, verbs::LFS_VERIFY, &LfsVerifyArgs { repository: second, oid: lfs_oid(&bytes), size: bytes.len() as u64 });
    assert!(!elsewhere_first.present, "a file of one repository is not here for another");
    assert!(lfs_put_true(&mut vault, second, &bytes));
    assert_eq!(vault.large_bytes_holding(b"large-file-marker-wren").len(), 1, "the bytes of two repositories' rows are one copy");
}
