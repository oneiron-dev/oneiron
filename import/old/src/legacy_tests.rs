// COPIED FROM crates/oneiron-fingerprint/tests/fingerprint_rules.rs @ fc850abbb26, part (c), the legacy recipes
// (the imports changed: the five test purposes of crates/oneiron-fingerprint/src/purposes/testing.rs are made here
// with `LegacyPurpose::new`, as its `legacy_purposes!` registry made them).
//! The legacy recipes, each against its hand-written transcript.

use crate::legacy::{LegacyDigest, LegacyHash, LegacyPurpose, TagMode};
use sha2::Digest as _;

/// BLAKE3 derive-key, the tag as the context.
const BLAKE3_DERIVE_KEY: LegacyPurpose =
    LegacyPurpose::new("oneiron.testing.legacy.blake3_derive_key.v1", LegacyHash::Blake3, TagMode::DeriveKeyContext);
/// Plain BLAKE3, the tag hashed first. The tag ends in a NUL, as 166 tree literals do.
const BLAKE3_TAG_FIRST: LegacyPurpose =
    LegacyPurpose::new("oneiron.testing.legacy.blake3_tag_first.v1\0", LegacyHash::Blake3, TagMode::HashedFirst);
/// Plain BLAKE3, no tag written.
const BLAKE3_NO_TAG: LegacyPurpose =
    LegacyPurpose::new("oneiron.testing.legacy.blake3_no_tag.v1", LegacyHash::Blake3, TagMode::NotHashed);
/// SHA-256, the tag hashed first.
const SHA256_TAG_FIRST: LegacyPurpose =
    LegacyPurpose::new("oneiron.testing.legacy.sha256_tag_first.v1", LegacyHash::Sha256, TagMode::HashedFirst);
/// SHA-256, no tag written.
const SHA256_NO_TAG: LegacyPurpose =
    LegacyPurpose::new("oneiron.testing.legacy.sha256_no_tag.v1", LegacyHash::Sha256, TagMode::NotHashed);

/// The writes each legacy fixture makes, in order.
enum Step {
    Raw(&'static [u8]),
    LenU64Be(usize),
    LenU64Le(usize),
    LenU32BeSaturating(usize),
}

fn legacy_fixture() -> Vec<Step> {
    vec![
        Step::Raw(b""),
        Step::LenU64Be(0),
        Step::Raw(b"field"),
        Step::LenU64Le(5),
        Step::Raw(b"field"),
        Step::LenU32BeSaturating(3),
        Step::Raw(b"abc"),
        Step::LenU32BeSaturating(u32::MAX as usize + 7),
        Step::LenU64Be(usize::MAX),
        Step::Raw(&[0xff; 40]),
    ]
}

fn replay(digest: &mut LegacyDigest, steps: &[Step]) {
    for step in steps {
        match step {
            Step::Raw(bytes) => digest.raw(bytes),
            Step::LenU64Be(len) => digest.len_u64_be(*len),
            Step::LenU64Le(len) => digest.len_u64_le(*len),
            Step::LenU32BeSaturating(len) => digest.len_u32_be_saturating(*len),
        };
    }
}

/// The bytes the steps put into the hash, by hand.
fn transcript(steps: &[Step]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for step in steps {
        match step {
            Step::Raw(raw) => bytes.extend_from_slice(raw),
            Step::LenU64Be(len) => bytes.extend_from_slice(&(*len as u64).to_be_bytes()),
            Step::LenU64Le(len) => bytes.extend_from_slice(&(*len as u64).to_le_bytes()),
            Step::LenU32BeSaturating(len) => {
                bytes.extend_from_slice(&u32::try_from(*len).unwrap_or(u32::MAX).to_be_bytes());
            }
        }
    }
    bytes
}

#[test]
fn each_legacy_recipe_equals_its_hand_transcript() {
    let steps = legacy_fixture();
    let body = transcript(&steps);
    assert_eq!(&body[body.len() - 48..body.len() - 40], &[0xff; 8]);
    assert_eq!(
        &body[body.len() - 52..body.len() - 48],
        &[0xff; 4],
        "a length above u32::MAX saturates"
    );

    let digest_of = |purpose| {
        let mut digest = LegacyDigest::new(purpose);
        replay(&mut digest, &steps);
        digest.finish()
    };

    let mut derive_key = blake3::Hasher::new_derive_key(BLAKE3_DERIVE_KEY.tag());
    derive_key.update(&body);
    assert_eq!(
        digest_of(BLAKE3_DERIVE_KEY),
        *derive_key.finalize().as_bytes()
    );

    let mut tag_first = blake3::Hasher::new();
    tag_first.update(BLAKE3_TAG_FIRST.tag().as_bytes());
    tag_first.update(&body);
    assert_eq!(
        digest_of(BLAKE3_TAG_FIRST),
        *tag_first.finalize().as_bytes()
    );

    assert_eq!(digest_of(BLAKE3_NO_TAG), *blake3::hash(&body).as_bytes());

    let mut sha_tag_first = sha2::Sha256::new();
    sha_tag_first.update(SHA256_TAG_FIRST.tag().as_bytes());
    sha_tag_first.update(&body);
    let expected: [u8; 32] = sha_tag_first.finalize().into();
    assert_eq!(digest_of(SHA256_TAG_FIRST), expected);

    let expected: [u8; 32] = sha2::Sha256::digest(&body).into();
    assert_eq!(digest_of(SHA256_NO_TAG), expected);
}

#[test]
fn a_legacy_digest_can_finish_twice_and_continue() {
    let mut digest = LegacyDigest::new(SHA256_TAG_FIRST);
    digest.raw(b"first");
    let first = digest.finish();
    assert_eq!(first, digest.finish());
    digest.raw(b"second");
    assert_ne!(first, digest.finish());
}

#[test]
fn legacy_purposes_report_their_recipe() {
    assert_eq!(BLAKE3_DERIVE_KEY.hash(), LegacyHash::Blake3);
    assert_eq!(BLAKE3_DERIVE_KEY.tag_mode(), TagMode::DeriveKeyContext);
    assert_eq!(BLAKE3_TAG_FIRST.tag_mode(), TagMode::HashedFirst);
    assert!(BLAKE3_TAG_FIRST.tag().ends_with('\0'));
    assert_eq!(BLAKE3_NO_TAG.tag_mode(), TagMode::NotHashed);
    assert_eq!(SHA256_TAG_FIRST.hash(), LegacyHash::Sha256);
    assert_eq!(SHA256_NO_TAG.tag_mode(), TagMode::NotHashed);
    // A recipe that writes no tag: two such purposes give one digest for one input,
    // as today's untagged sites do. The registry name is the only difference.
    let mut plain = LegacyDigest::new(BLAKE3_NO_TAG);
    plain.raw(b"same");
    assert_eq!(plain.finish(), *blake3::hash(b"same").as_bytes());
}

// Not of the old file: the digests of the fixture above, pinned as hex at the copy, so that old bytes stay readable
// even if a hash crate under this one changed (the hand transcripts above use the same crates as the recipes).
#[test]
fn each_legacy_recipe_keeps_the_digest_it_had_when_copied() {
    let steps = legacy_fixture();
    let hex_of = |purpose| {
        let mut digest = LegacyDigest::new(purpose);
        replay(&mut digest, &steps);
        digest.finish().iter().map(|byte| format!("{byte:02x}")).collect::<String>()
    };
    let pinned = [
        (BLAKE3_DERIVE_KEY, "e6810852d2efc5fa5fe6a74a48676e94b0c4ab90ca52c8501d855bf3127bb0ff"),
        (BLAKE3_TAG_FIRST, "8a88966c9d73534c2cb52c836d8b99626b2bbb4ece1ea1fdab4fd6afd1901bb7"),
        (BLAKE3_NO_TAG, "853a451408a7a2bb685e192e84a602b07b9e07eb8be7355c372a27ef505a1605"),
        (SHA256_TAG_FIRST, "96fd90a5d3dfd34c9198230936e47d268d9efcc0b9d918264eb4ea34bb3e7ed7"),
        (SHA256_NO_TAG, "10b1b7f637635f8929e016decf8a4f90c840693fed1652938db749d280c6957f"),
    ];
    let found: Vec<(&str, String)> = pinned.iter().map(|(purpose, _)| (purpose.tag(), hex_of(*purpose))).collect();
    let expected: Vec<(&str, String)> = pinned.iter().map(|(purpose, hex)| (purpose.tag(), (*hex).to_owned())).collect();
    assert_eq!(found, expected);
}

#[test]
fn a_digest_read_from_a_reader_equals_the_same_bytes_written_raw() {
    let body = vec![0x5a_u8; 70_000];
    for purpose in [BLAKE3_DERIVE_KEY, BLAKE3_TAG_FIRST, SHA256_NO_TAG] {
        let mut read = LegacyDigest::new(purpose);
        read.raw_reader(body.as_slice()).unwrap();
        let mut raw = LegacyDigest::new(purpose);
        raw.raw(&body);
        assert_eq!(read.finish(), raw.finish());
    }
}
