// The old fingerprint_rules.rs vectors from fc850abbb26, including the NUL in
// the BLAKE3 domain and the saturated u32 length before the final field.
#[test]
fn each_legacy_recipe_keeps_the_digest_it_had_when_copied() {
    use sha2::{Digest, Sha256};

    let body = [
        &0u64.to_be_bytes()[..],
        b"field",
        &5u64.to_le_bytes(),
        b"field",
        &3u32.to_be_bytes(),
        b"abc",
        &u32::MAX.to_be_bytes(),
        &u64::MAX.to_be_bytes(),
        &[0xff; 40],
    ]
    .concat();
    let context = "oneiron.testing.legacy.blake3_derive_key.v1";
    let blake_tag = b"oneiron.testing.legacy.blake3_tag_first.v1\0";
    let sha_tag = b"oneiron.testing.legacy.sha256_tag_first.v1";
    let mut tagged = blake3::Hasher::new();
    tagged.update(blake_tag).update(&body);
    let vectors: [([u8; 32], &str); 5] = [
        (
            blake3::derive_key(context, &body),
            "e6810852d2efc5fa5fe6a74a48676e94b0c4ab90ca52c8501d855bf3127bb0ff",
        ),
        (
            *tagged.finalize().as_bytes(),
            "8a88966c9d73534c2cb52c836d8b99626b2bbb4ece1ea1fdab4fd6afd1901bb7",
        ),
        (
            *blake3::hash(&body).as_bytes(),
            "853a451408a7a2bb685e192e84a602b07b9e07eb8be7355c372a27ef505a1605",
        ),
        (
            Sha256::new()
                .chain_update(sha_tag)
                .chain_update(&body)
                .finalize()
                .into(),
            "96fd90a5d3dfd34c9198230936e47d268d9efcc0b9d918264eb4ea34bb3e7ed7",
        ),
        (
            Sha256::digest(&body).into(),
            "10b1b7f637635f8929e016decf8a4f90c840693fed1652938db749d280c6957f",
        ),
    ];
    for (digest, expected) in vectors {
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, expected);
    }
}
